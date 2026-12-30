//! Exchanges with DCMTK, an independent implementation, in both directions.
//! Run with `cargo test -- --include-ignored`. Needs DCMTK in /usr/bin.
mod common;
use common::*;

use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::Duration;

use dicom_dictionary_std::uids;
use dicom_object::open_file;
use modality_emulator::scp::Event;
use modality_emulator::scu;

fn run(program: &str, args: &[&str]) {
    // Absolute: pynetdicom installs programs with the same names.
    let output = Command::new(format!("/usr/bin/{program}"))
        .args(args)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{program} {args:?}\n{text}");
}

struct Storescp(Child, u16);

impl Storescp {
    fn start(dir: &Path, options: &[&str]) -> Self {
        // Below the range that systems hand out for port 0, which the other tests use.
        static PORT: AtomicU16 = AtomicU16::new(0);
        let port = loop {
            let port = 20000 + PORT.fetch_add(1, Ordering::Relaxed);
            if TcpListener::bind(("127.0.0.1", port)).is_ok() {
                break port;
            }
        };
        let child = Command::new("/usr/bin/storescp")
            .args(options)
            .args(["-aet", "ARCHIVE", "-od"])
            .arg(dir)
            .arg(port.to_string())
            .spawn()
            .unwrap();
        let mut server = Storescp(child, port);
        for _ in 0..600 {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return server;
            }
            assert!(
                server.0.try_wait().unwrap().is_none(),
                "storescp has stopped"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("storescp did not start");
    }
}

impl Drop for Storescp {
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
    let server = Storescp::start(&dir("tk-echo-scp"), &[]);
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
    let server = Storescp::start(&to, &[]);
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
    let server = Storescp::start(&to, &["+xi"]);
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
    let server = Storescp::start(&to, &["-pdu", "4097"]);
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
