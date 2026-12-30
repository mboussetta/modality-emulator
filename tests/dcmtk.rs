//! Exchanges with DCMTK, an independent implementation, in both directions; and with pynetdicom,
//! for what DCMTK does not have. Run with `cargo test -- --include-ignored`. Needs DCMTK in
//! /usr/bin, and a python3 with pynetdicom.
mod common;
use common::*;

use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::Duration;

use dicom_core::VR;
use dicom_dictionary_std::{tags, uids};
use dicom_object::{FileMetaTableBuilder, open_file};
use modality_emulator::archive::{self, Keys, Selection};
use modality_emulator::modality::KINDS;
use modality_emulator::print::{Printed, print};
use modality_emulator::scp::{Event, Listener};
use modality_emulator::scu::{self, Peer, Query, Secret, Sent};
use modality_emulator::tls::{self, Protection, Stranger};
use modality_emulator::workflow::{Exam, unscheduled};

fn run(program: &str, args: &[&str]) {
    // Absolute: pynetdicom installs programs with the same names.
    let output = Command::new(format!("/usr/bin/{program}"))
        .args(args)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{program} {args:?}\n{text}");
}

/// A DCMTK server and its port.
struct Server(Child, u16);

impl Server {
    fn storescp(dir: &Path, options: &[&str]) -> Self {
        let dir = dir.to_str().unwrap();
        Self::start(
            "storescp",
            &[options, &["-aet", "ARCHIVE", "-od", dir]].concat(),
        )
    }

    fn start(program: &str, args: &[&str]) -> Self {
        Self::launch(|port| {
            let mut command = Command::new(format!("/usr/bin/{program}"));
            command.args(args).arg(port.to_string());
            command
        })
    }

    /// tests/scp.py checks what it gets, and says in `log` what that was.
    fn pynetdicom(log: &Path) -> Self {
        Self::launch(|port| {
            let mut command = Command::new("python3");
            let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scp.py");
            command.arg(script).arg(port.to_string());
            command.stdout(std::fs::File::create(log).unwrap());
            command
        })
    }

    /// Starts what `command` makes for a free port.
    fn launch(command: impl Fn(u16) -> Command) -> Self {
        // Below the range that systems hand out for port 0, which the other tests use.
        static PORT: AtomicU16 = AtomicU16::new(0);
        let port = loop {
            let port = 20000 + PORT.fetch_add(1, Ordering::Relaxed);
            // Not by listening on it: a program that another test starts at that moment
            // keeps a copy of the listener for an instant, which looks like our server.
            if TcpStream::connect(("127.0.0.1", port)).is_err() {
                break port;
            }
        };
        let mut command = command(port);
        let program = command.get_program().to_owned();
        let child = command.spawn().unwrap();
        let mut server = Server(child, port);
        for _ in 0..600 {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return server;
            }
            assert!(
                server.0.try_wait().unwrap().is_none(),
                "{program:?} has stopped"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("{program:?} did not start");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The encoded data set of a file: what follows the preamble and the meta group.
fn data_set(path: &Path) -> Vec<u8> {
    let bytes = std::fs::read(path).unwrap();
    let meta_length = u32::from_le_bytes(bytes[140..144].try_into().unwrap());
    bytes[144 + meta_length as usize..].to_vec()
}

/// The only file in a directory.
fn only_file(dir: &Path) -> std::path::PathBuf {
    let mut files = std::fs::read_dir(dir).unwrap();
    let file = files.next().expect("nothing was stored").unwrap().path();
    assert!(files.next().is_none());
    file
}

#[test]
#[ignore = "needs DCMTK"]
fn dcmtk_echoes_us() {
    let (listener, events) = listener(&dir("tk-echo"));
    run(
        "echoscu",
        &[
            "-aet",
            "RIS",
            "-aec",
            "CT1",
            "127.0.0.1",
            &listener.port().to_string(),
        ],
    );
    assert!(matches!(next(&events), Event::Echo { from } if from == "RIS"));
}

#[test]
#[ignore = "needs DCMTK"]
fn we_echo_dcmtk() {
    let server = Server::storescp(&dir("tk-echo-scp"), &[]);
    scu::echo("CT1", &peer("ARCHIVE", server.1)).unwrap();
}

#[test]
#[ignore = "needs DCMTK"]
fn dcmtk_stores_to_us() {
    let (from, to) = (dir("tk-in-from"), dir("tk-in-to"));
    let (listener, events) = listener(&to);
    let sent = ct(&from, "2.25.1");
    let port = listener.port().to_string();
    run(
        "storescu",
        &["-aec", "CT1", "127.0.0.1", &port, sent.to_str().unwrap()],
    );
    let Event::Stored { path, .. } = next(&events) else {
        panic!()
    };
    assert_eq!(*open_file(&sent).unwrap(), *open_file(&path).unwrap());
    run("dcmdump", &[path.to_str().unwrap()]);
}

#[test]
#[ignore = "needs DCMTK"]
fn dcmtk_stores_jpeg_to_us() {
    let (from, to) = (dir("tk-jpeg-from"), dir("tk-jpeg-to"));
    let (listener, events) = listener(&to);
    let (raw, jpeg) = (ct(&from, "2.25.1"), from.join("jpeg.dcm"));
    run(
        "dcmcjpeg",
        &["+e1", "+un", raw.to_str().unwrap(), jpeg.to_str().unwrap()],
    );
    let port = listener.port().to_string();
    run(
        "storescu",
        &[
            "-xs",
            "-aec",
            "CT1",
            "127.0.0.1",
            &port,
            jpeg.to_str().unwrap(),
        ],
    );
    let Event::Stored { path, .. } = next(&events) else {
        panic!()
    };
    assert_eq!(
        open_file(&path).unwrap().meta().transfer_syntax(),
        uids::JPEG_LOSSLESS_SV1
    );
    // not the objects: dicom-rs finds undefined lengths different from each other
    assert_eq!(data_set(&jpeg), data_set(&path));
}

#[test]
#[ignore = "needs DCMTK"]
fn we_store_to_dcmtk() {
    let (from, to) = (dir("tk-out-from"), dir("tk-out-to"));
    let server = Server::storescp(&to, &[]);
    let sent = ct(&from, "2.25.1");
    let results = scu::store("CT1", &peer("ARCHIVE", server.1), &[&sent]).unwrap();
    assert_eq!(results[0].as_ref().unwrap().status, 0);
    assert_eq!(
        *open_file(&sent).unwrap(),
        *open_file(only_file(&to)).unwrap()
    );
}

/// The archive takes Implicit VR only, so an Explicit VR file has to be converted on the way.
#[test]
#[ignore = "needs DCMTK"]
fn we_convert_for_an_implicit_only_archive() {
    let (from, to) = (dir("tk-conv-from"), dir("tk-conv-to"));
    let server = Server::storescp(&to, &["+xi"]);
    let sent = ct(&from, "2.25.1");
    let results = scu::store("CT1", &peer("ARCHIVE", server.1), &[&sent]).unwrap();
    assert_eq!(results[0].as_ref().unwrap().status, 0);
    let kept = open_file(only_file(&to)).unwrap();
    assert_eq!(
        kept.meta().transfer_syntax(),
        uids::IMPLICIT_VR_LITTLE_ENDIAN
    );
    let pixels = |o: &dicom_object::DefaultDicomObject| {
        o.element(dicom_dictionary_std::tags::PIXEL_DATA)
            .unwrap()
            .to_bytes()
            .unwrap()
            .into_owned()
    };
    assert_eq!(pixels(&kept), pixels(&open_file(&sent).unwrap()));
}

/// Small PDUs of an odd size force many fragments.
#[test]
#[ignore = "needs DCMTK"]
fn we_respect_a_small_pdu_size() {
    let (from, to) = (dir("tk-pdu-from"), dir("tk-pdu-to"));
    let server = Server::storescp(&to, &["-pdu", "4097"]);
    let sent = ct(&from, "2.25.1");
    let results = scu::store("CT1", &peer("ARCHIVE", server.1), &[&sent]).unwrap();
    assert_eq!(results[0].as_ref().unwrap().status, 0);
    assert_eq!(
        *open_file(&sent).unwrap(),
        *open_file(only_file(&to)).unwrap()
    );
}

/// Compressed files go out as they are.
#[test]
#[ignore = "needs DCMTK"]
fn we_store_jpeg() {
    let (from, to) = (dir("tk-jpeg-out-from"), dir("tk-jpeg-out-to"));
    let (listener, _events) = listener(&to);
    let (raw, jpeg) = (ct(&from, "2.25.1"), from.join("jpeg.dcm"));
    run(
        "dcmcjpeg",
        &["+e1", "+un", raw.to_str().unwrap(), jpeg.to_str().unwrap()],
    );
    let results = scu::store("CT1", &peer("CT1", listener.port()), &[&jpeg]).unwrap();
    assert!(
        matches!(results[..], [Ok(Sent { status: 0, .. })]),
        "{results:?}"
    );
    let kept = only_file(&to);
    assert_eq!(data_set(&jpeg), data_set(&kept));
    let meta = open_file(&kept).unwrap().meta().clone();
    assert_eq!(meta.transfer_syntax(), uids::JPEG_LOSSLESS_SV1);
}

/// A real worklist server applies the station, date and accession number asked for, and the
/// names come back in the character set of the RIS.
#[test]
#[ignore = "needs DCMTK"]
fn we_query_a_dcmtk_worklist() {
    let root = dir("tk-worklist");
    let ris = root.join("RIS");
    std::fs::create_dir(&ris).unwrap();
    std::fs::write(ris.join("lockfile"), "").unwrap();
    let names = [
        ("ISO_IR 192", "بوستة^منير"),
        ("ISO_IR 100", "BÉNARD^Zoé"),
        ("ISO_IR 127", "بوستة^منير"),
    ];
    for (n, (charset, name)) in names.iter().enumerate() {
        let mut item = worklist_item(charset, name);
        item.put_str(tags::ACCESSION_NUMBER, VR::SH, format!("ACC{n}"));
        let meta = FileMetaTableBuilder::new()
            .transfer_syntax(uids::EXPLICIT_VR_LITTLE_ENDIAN)
            .media_storage_sop_class_uid(uids::MODALITY_WORKLIST_INFORMATION_MODEL_FIND)
            .media_storage_sop_instance_uid(format!("2.25.{}", n + 1));
        let file = item.with_exact_meta(meta.build().unwrap());
        file.write_to_file(ris.join(format!("{n}.wl"))).unwrap();
    }
    let options = ["-q", "-s", "-csk", "-dfp", root.to_str().unwrap()];
    let server = Server::start("wlmscpfs", &options);
    let find = |station: &str, date: &str, accession: Option<&str>| {
        let query = Query {
            station: Some(station.into()),
            modality: Some("CT".into()),
            date: Some(date.into()),
            accession: accession.map(Into::into),
        };
        scu::worklist("CT1", &peer("RIS", server.1), &query).unwrap()
    };
    for (n, (charset, name)) in names.iter().enumerate() {
        let found = find("CT1", "20200101-20200103", Some(&format!("ACC{n}")));
        assert_eq!(found.len(), 1, "{charset}");
        assert_eq!(text(&found[0], tags::PATIENT_NAME), *name);
        assert_eq!(text(&found[0], tags::SPECIFIC_CHARACTER_SET), *charset);
    }
    assert_eq!(find("CT1", "20200102", None).len(), 3);
    assert_eq!(find("CT2", "20200102", None).len(), 0);
    assert_eq!(find("CT1", "20200103", None).len(), 0);
}

/// An archive that knows CT1, at the port of our listener.
fn dcmqrscp(root: &Path, listener: u16) -> Server {
    let (config, area) = (root.join("dcmqrscp.cfg"), root.join("area"));
    std::fs::create_dir(&area).unwrap();
    let text = format!(
        "MaxPDUSize = 16384\nMaxAssociations = 16\n\
         HostTable BEGIN\nct1 = (CT1, 127.0.0.1, {listener})\nHostTable END\n\
         VendorTable BEGIN\nVendorTable END\n\
         AETable BEGIN\nARCHIVE {} RW (9, 1024mb) ANY\nAETable END\n",
        area.display()
    );
    std::fs::write(&config, text).unwrap();
    Server::start("dcmqrscp", &["-c", config.to_str().unwrap()])
}

#[test]
#[ignore = "needs DCMTK"]
fn we_find_and_retrieve_from_dcmtk() {
    let root = dir("tk-archive");
    let (from, got, moved) = (root.join("from"), root.join("got"), root.join("moved"));
    std::fs::create_dir(&from).unwrap();
    let (listener, _events) = listener(&moved);
    let server = dcmqrscp(&root, listener.port());
    let archive = peer("ARCHIVE", server.1);
    let files = [ct(&from, "2.25.1"), ct(&from, "2.25.2")];
    for result in scu::store("CT1", &archive, &files).unwrap() {
        assert_eq!(result.unwrap().status, 0);
    }

    let some = |text: &str| Some(text.to_owned());
    let find = |keys: &Keys| archive::find("CT1", &archive, keys).unwrap();
    for keys in [
        Keys {
            patient_id: some("SIM-0001"),
            ..Keys::default()
        },
        Keys {
            patient_name: some("SIMULATED*"),
            ..Keys::default()
        },
    ] {
        let studies = find(&keys);
        assert_eq!(studies.len(), 1, "{keys:?}");
        assert_eq!(text(&studies[0], tags::STUDY_INSTANCE_UID), "2.25.100");
        assert_eq!(text(&studies[0], tags::PATIENT_NAME), "SIMULATED^Élodie");
    }
    let mut keys = Keys {
        patient_id: some("SOMEBODY"),
        ..Keys::default()
    };
    assert!(find(&keys).is_empty());
    keys.study = some("2.25.100");
    let series = find(&keys);
    assert_eq!(text(&series[0], tags::SERIES_INSTANCE_UID), "2.25.101");
    keys.series = some("2.25.101");
    assert_eq!(find(&keys).len(), 2);

    let mut what = Selection {
        study: "2.25.100".into(),
        ..Selection::default()
    };
    let count = |dir: &Path| std::fs::read_dir(dir).unwrap().count();
    let result = archive::get("CT1", &archive, &what, &got).unwrap();
    assert_eq!((result.done, result.failed, count(&got)), (2, 0, 2));
    let result = archive::move_to("CT1", &archive, &what, "CT1").unwrap();
    assert_eq!((result.done, result.failed, count(&moved)), (2, 0, 2));
    for file in &files {
        let name = file.file_name().unwrap();
        for kept in [got.join(name), moved.join(name)] {
            assert_eq!(*open_file(file).unwrap(), *open_file(kept).unwrap());
        }
    }
    let error = archive::move_to("CT1", &archive, &what, "ELSEWHERE").unwrap_err();
    assert!(format!("{error:#}").contains("ELSEWHERE"), "{error:#}");
    what.series = some("2.25.101");
    what.image = some("2.25.2");
    let one = root.join("one");
    assert_eq!(archive::get("CT1", &archive, &what, &one).unwrap().done, 1);
    what.study = "2.25.999".into();
    assert!(archive::get("CT1", &archive, &what, &one).is_err());
}

/// An exam with everything that its kind usually has.
fn exam(root: &Path, modality: &str) -> Exam {
    let mut exam = Exam::create(root, "ST1", unscheduled(modality)).unwrap();
    exam.start(None).unwrap();
    exam.acquire_usual(true, None).unwrap();
    exam
}

/// dcmprscp keeps each film as a "stored print", and each image that is on it.
#[test]
#[ignore = "needs DCMTK"]
fn we_print_on_a_dcmtk_printer() {
    let root = dir("tk-print");
    let spool = root.join("database");
    std::fs::create_dir(&spool).unwrap();
    let server = Server::launch(|port| {
        let config = root.join("dcmpstat.cfg");
        let text = format!(
            "[[GENERAL]]\n[DATABASE]\nDirectory = {0}\n[PRINT]\nDirectory = {0}\n\
             [[COMMUNICATION]]\n[P]\nAetitle = PRINTER\nDescription = test\n\
             Hostname = localhost\nPort = {port}\nType = LOCALPRINTER\n\
             DisplayFormat = 1,1\\1,2\\2,2\\2,3\\3,4\\4,5\nMaxPDU = 32768\n",
            spool.display()
        );
        std::fs::write(&config, text).unwrap();
        let mut command = Command::new("/usr/bin/dcmprscp");
        command.arg("-c").arg(config).args(["-p", "P"]);
        command.current_dir(&root);
        command
    });
    let exam = exam(&root, "CT"); // 20 images, and a report that is not printed
    let printed = exam.print(&peer("PRINTER", server.1)).unwrap();
    assert_eq!((printed.images, printed.films), (20, 1));
    let names = std::fs::read_dir(&spool).unwrap();
    let names: Vec<String> = names
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    let count = |start: &str| names.iter().filter(|n| n.starts_with(start)).count();
    assert_eq!((count("SP_"), count("HG_")), (1, 20), "{names:?}");
}

#[test]
#[ignore = "needs pynetdicom"]
fn pynetdicom_takes_our_prints_and_notifications() {
    let root = dir("py-scp");
    let log = root.join("log");
    let server = Server::pynetdicom(&log);
    let scp = peer("SCP", server.1);
    let said = || {
        let lines = std::fs::read_to_string(&log).unwrap();
        std::fs::write(&log, "").unwrap();
        lines
    };
    let files = |exam: &Exam| -> Vec<_> {
        let count = exam.printable().count();
        (0..count).map(|i| exam.image_path(i)).collect()
    };
    // more than fit on one film, and in colour
    let (mr, us) = (exam(&root, "MR"), exam(&root, "ES"));
    let mut all = files(&mr);
    all.extend(files(&mr).into_iter().take(1));
    all.extend(files(&us));
    let printed = print("CT1", &scp, &all).unwrap();
    assert_eq!(
        printed,
        Printed {
            images: 22,
            films: 3
        }
    );
    let said_of_prints = said();
    let count = |what: &str| said_of_prints.matches(what).count();
    assert_eq!(count("WRONG"), 0, "{said_of_prints}");
    assert_eq!((count("SESSION 1"), count("DELETE")), (2, 2));
    assert_eq!((count("FILM STANDARD\\4,5"), count("PRINT")), (1, 3));
    assert_eq!((count("grey"), count("colour")), (21, 1));

    for kind in &KINDS {
        let exam = self::exam(&root, kind.code);
        let images = exam.printable().count();
        assert_eq!(
            images > 0,
            !["ECG", "EPS", "HD", "DOC"].contains(&kind.code)
        );
        if images > 0 {
            let printed = exam.print(&scp).unwrap();
            assert_eq!(printed.images, images, "{}", kind.code);
        }
        assert!(!said().contains("WRONG"), "{}", kind.code);
    }

    let store = dir("py-scp-store");
    let (listener, _events) = listener(&store);
    let (ris, _seen) = hospital(Hospital::default());
    let mut exam = Exam::create(&root, "ST1", unscheduled("CT")).unwrap();
    exam.start(Some(&peer("RIS", ris))).unwrap(); // so that there is a step to refer to
    exam.acquire_usual(true, None).unwrap();
    exam.store(&peer("CT1", listener.port())).unwrap();
    exam.announce(&scp, &peer("PACS", 1)).unwrap();
    assert_eq!(
        said().trim_start_matches('\0').trim(),
        "AVAILABLE 21 at PACS, steps: 1"
    );
    assert_eq!(exam.announced, 21);
}

#[test]
#[ignore = "needs DCMTK"]
fn dcmtk_reads_our_dicomdir() {
    let root = dir("tk-media");
    let to = root.join("disc");
    exam(&root, "US").export(&to).unwrap();
    run("dcmdump", &["+E", to.join("DICOMDIR").to_str().unwrap()]);
    // reads it, checks it, and adds a file to it
    let extra = ct(&root, "2.25.1");
    let name = to.join("DICOM").join("EXTRA");
    std::fs::copy(extra, &name).unwrap();
    run(
        "dcmmkdir",
        &[
            "+A",
            "+I",
            "-Pgp",
            "+D",
            to.join("DICOMDIR").to_str().unwrap(),
            "+id",
            to.to_str().unwrap(),
            "DICOM/EXTRA",
        ],
    );
}

/// A folder with a certificate, and the options with which DCMTK uses it and trusts the other's.
fn tls_folder(name: &str) -> std::path::PathBuf {
    let folder = dir(name);
    tls::listener(Protection::Tls, &folder).unwrap(); // makes the certificate
    folder
}

fn tls_options(own: &Path, other: &Path) -> Vec<String> {
    let path = |folder: &Path, file: &str| folder.join(file).to_str().unwrap().to_owned();
    let (key, certificate) = (path(own, "key.pem"), path(own, "certificate.pem"));
    let trusted = path(other, "certificate.pem");
    vec!["+tls".into(), key, certificate, "+cf".into(), trusted]
}

/// Each asks for the certificate of the other, as the "mutual authentication" of the standard.
#[test]
#[ignore = "needs DCMTK"]
fn we_store_to_dcmtk_over_tls() {
    let (here, there, store) = (
        tls_folder("tk-tls-out"),
        tls_folder("tk-tls-scp"),
        dir("tk-tls-store"),
    );
    let options = tls_options(&there, &here);
    let options: Vec<_> = options.iter().map(String::as_str).collect();
    let server = Server::storescp(&store, &options);
    let archive = Peer {
        tls: Some(here.clone()),
        ..peer("ARCHIVE", server.1)
    };
    let error = scu::echo("CT1", &archive).unwrap_err();
    tls::trust(&here, error.downcast_ref::<Stranger>().unwrap()).unwrap();
    let sent = ct(&here, "2.25.1");
    let results = scu::store("CT1", &archive, &[&sent]).unwrap();
    assert_eq!(results[0].as_ref().unwrap().status, 0);
    assert_eq!(data_set(&sent), data_set(&only_file(&store)));

    // one that it does not know
    let stranger = Peer {
        tls: Some(tls_folder("tk-tls-stranger")),
        ..archive
    };
    let error = scu::echo("CT1", &stranger).unwrap_err();
    tls::trust(
        stranger.tls.as_ref().unwrap(),
        error.downcast_ref::<Stranger>().unwrap(),
    )
    .unwrap();
    let said = format!("{:#}", scu::echo("CT1", &stranger).unwrap_err());
    assert!(
        said.contains("does not trust the certificate of this computer"),
        "{said}"
    );
}

#[test]
#[ignore = "needs DCMTK"]
fn dcmtk_stores_to_us_over_tls() {
    let (here, there) = (tls_folder("tk-tls-in"), tls_folder("tk-tls-scu"));
    std::fs::create_dir(here.join("trusted")).unwrap();
    std::fs::copy(
        there.join("certificate.pem"),
        here.join("trusted/dcmtk.pem"),
    )
    .unwrap();
    let sent = ct(&there, "2.25.1");
    let options = tls_options(&there, &here);
    for protection in [Protection::Tls, Protection::KnownOnly] {
        let (sender, events) = std::sync::mpsc::channel();
        let config = tls::listener(protection, &here).unwrap();
        let received = here.join(format!("{protection:?}"));
        let stations = vec!["CT1".into()];
        let listener =
            Listener::start(("127.0.0.1", 0), stations, received, sender, config).unwrap();
        let port = listener.port().to_string();
        // anybody may say who they are, but with -rsp storescu would insist on an answer, which
        // dicom-ul cannot give
        let user = ["-usr", "sim", "-pwd", "mis"];
        let mut args: Vec<_> = options.iter().map(String::as_str).collect();
        args.extend(user);
        args.extend(["-aec", "CT1", "127.0.0.1", &port, sent.to_str().unwrap()]);
        run("storescu", &args);
        let Event::Stored { path, .. } = next(&events) else {
            panic!()
        };
        assert_eq!(*open_file(&sent).unwrap(), *open_file(&path).unwrap());

        // without a certificate
        let output = Command::new("/usr/bin/echoscu")
            .args(["+tla", "-ic", "-aec", "CT1", "127.0.0.1", &port])
            .output()
            .unwrap();
        let known_only = protection == Protection::KnownOnly;
        assert_eq!(output.status.success(), !known_only, "{output:?}");
        assert_eq!(matches!(next(&events), Event::Failed { .. }), known_only);
    }
}

#[test]
#[ignore = "needs pynetdicom"]
fn pynetdicom_checks_our_user() {
    let log = dir("py-user").join("log");
    let server = Server::pynetdicom(&log);
    let mut scp = peer("SCP", server.1);
    scu::echo("CT1", &scp).unwrap();
    scp.user = "sim".into();
    scp.password = Secret("mis".into());
    scu::echo("CT1", &scp).unwrap();
    scp.password = Secret("wrong".into());
    let said = format!("{:#}", scu::echo("CT1", &scp).unwrap_err());
    assert!(!said.contains("wrong"), "{said}");
    let log = std::fs::read_to_string(&log).unwrap();
    assert_eq!(log, "USER sim welcome\nUSER sim refused\n");
}

/// The first TLS profile of the standard, now retired. The TLS port of a new dcm4chee archive has it.
#[test]
#[ignore = "needs DCMTK"]
fn outdated_ciphers_are_named_as_the_reason() {
    let (here, there) = (tls_folder("tk-old-out"), tls_folder("tk-old-scp"));
    let mut options = tls_options(&there, &here);
    options.push("+pa".into());
    let options: Vec<_> = options.iter().map(String::as_str).collect();
    let server = Server::storescp(&dir("tk-old-store"), &options);
    let archive = Peer {
        tls: Some(here),
        ..peer("ARCHIVE", server.1)
    };
    let said = format!("{:#}", scu::echo("CT1", &archive).unwrap_err());
    assert!(said.contains("only what is out of use"), "{said}");
}
