//! Exchanges with DCMTK, an independent implementation, in both directions.
//! Run with `cargo test -- --include-ignored`. Needs DCMTK in /usr/bin.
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
use modality_emulator::scp::Event;
use modality_emulator::scu::{self, Query};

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
        let child = Command::new(format!("/usr/bin/{program}"))
            .args(args)
            .arg(port.to_string())
            .spawn()
            .unwrap();
        let mut server = Server(child, port);
        for _ in 0..600 {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return server;
            }
            assert!(
                server.0.try_wait().unwrap().is_none(),
                "{program} has stopped"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("{program} did not start");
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
    assert_eq!(*results[0].as_ref().unwrap(), 0);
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
    assert_eq!(*results[0].as_ref().unwrap(), 0);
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
    assert_eq!(*results[0].as_ref().unwrap(), 0);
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
    assert!(matches!(results[..], [Ok(0)]), "{results:?}");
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
