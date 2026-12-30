//! The outgoing services against our own listener.
mod common;
use common::*;

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use dicom_core::{DataElement, PrimitiveValue, VR};
use dicom_dictionary_std::{tags, uids};
use dicom_object::open_file;
use dicom_ul::association::client::ClientAssociationOptions;
use dicom_ul::association::server::ServerAssociationOptions;
use modality_emulator::compress::Compression;
use modality_emulator::dimse::{Connection, Operation, request, response, u16_of};
use modality_emulator::scp::{Event, Listener};
use modality_emulator::scu::{self, Compressed, Peer, Sent};

/// For messages that `scu` would not send.
fn connect(listener: &Listener, sop_class: &str) -> Connection {
    let association = ClientAssociationOptions::new()
        .with_abstract_syntax(sop_class)
        .called_ae_title("CT1")
        .establish(("127.0.0.1", listener.port()))
        .unwrap();
    Connection::new(association)
}

#[test]
fn echo_is_answered() {
    let (listener, events) = listener(&dir("echo"));
    scu::echo("RIS", &peer("CT1", listener.port())).unwrap();
    assert!(matches!(next(&events), Event::Echo { from } if from == "RIS"));
}

#[test]
fn echo_to_an_unknown_station_is_rejected() {
    let (listener, events) = listener(&dir("reject"));
    let error = scu::echo("RIS", &peer("OTHER", listener.port())).unwrap_err();
    assert!(
        format!("{error:#}").contains("called AE title not recognized"),
        "{error:#}"
    );
    assert!(matches!(next(&events), Event::Failed { .. }));
}

#[test]
fn echo_to_a_closed_port_is_an_error() {
    let port = listener(&dir("closed")).0.port(); // the listener stops here
    assert!(scu::echo("RIS", &peer("CT1", port)).is_err());
}

#[test]
fn stored_file_is_identical_to_the_one_sent() {
    let (from, to) = (dir("same-from"), dir("same-to"));
    let (listener, events) = listener(&to);
    let sent = ct(&from, "2.25.1");
    let results = scu::store("PACS", &peer("CT1", listener.port()), &[&sent]).unwrap();
    assert_eq!(results[0].as_ref().unwrap().status, 0);
    let Event::Stored {
        from,
        sop_instance,
        path,
    } = next(&events)
    else {
        panic!()
    };
    assert_eq!((from.as_str(), sop_instance.as_str()), ("PACS", "2.25.1"));
    assert_eq!(path, to.join("2.25.1.dcm"));
    assert_eq!(*open_file(&sent).unwrap(), *open_file(&path).unwrap());
}

#[test]
fn one_association_carries_several_classes_and_syntaxes() {
    let (from, to) = (dir("mix-from"), dir("mix-to"));
    let (listener, _events) = listener(&to);
    let files = [
        ct(&from, "2.25.1"),
        image(
            &from,
            uids::MR_IMAGE_STORAGE,
            "2.25.2",
            uids::IMPLICIT_VR_LITTLE_ENDIAN,
        ),
        image(
            &from,
            uids::CT_IMAGE_STORAGE,
            "2.25.3",
            uids::IMPLICIT_VR_LITTLE_ENDIAN,
        ),
    ];
    let results = scu::store("PACS", &peer("CT1", listener.port()), &files).unwrap();
    assert!(
        results
            .iter()
            .all(|r| matches!(r, Ok(Sent { status: 0, .. }))),
        "{results:?}"
    );
    let kept = open_file(to.join("2.25.3.dcm")).unwrap();
    assert_eq!(
        kept.meta().transfer_syntax(),
        uids::IMPLICIT_VR_LITTLE_ENDIAN
    );
}

/// One bad file must not stop the others.
#[test]
fn files_fail_one_by_one() {
    let (from, to) = (dir("bad-from"), dir("bad-to"));
    let (listener, _events) = listener(&to);
    let text = from.join("notes.txt");
    std::fs::write(&text, "not DICOM").unwrap();
    let worklist = image(
        &from,
        uids::MODALITY_WORKLIST_INFORMATION_MODEL_FIND,
        "2.25.5",
        uids::EXPLICIT_VR_LITTLE_ENDIAN,
    );
    let files = [
        text,
        worklist,
        ct(&from, "2.25.6"),
        from.join("missing.dcm"),
    ];
    let results = scu::store("PACS", &peer("CT1", listener.port()), &files).unwrap();
    assert!(
        matches!(
            results[..],
            [Err(_), Err(_), Ok(Sent { status: 0, .. }), Err(_)]
        ),
        "{results:?}"
    );
}

#[test]
fn storing_nothing_does_not_connect() {
    assert!(
        scu::store::<&str>("PACS", &peer("CT1", 1), &[])
            .unwrap()
            .is_empty()
    );
}

/// The instance UID becomes a file name, so it must not lead out of the directory.
#[test]
fn a_uid_that_is_a_path_is_refused() {
    let to = dir("path-to");
    let (listener, events) = listener(&to);
    let mut connection = connect(&listener, uids::CT_IMAGE_STORAGE);
    let command = request(
        Operation::CStore,
        1,
        uids::CT_IMAGE_STORAGE,
        Some("../escaped"),
    );
    let answer = connection.call(1, &command, Some(&[0; 8])).unwrap();
    assert_eq!(u16_of(&answer.command, tags::STATUS).unwrap(), 0x0117);
    assert!(matches!(next(&events), Event::Failed { .. }));
    assert_eq!(std::fs::read_dir(&to).unwrap().count(), 0);
    assert!(!to.parent().unwrap().join("escaped.dcm").exists());
}

#[test]
fn the_listener_survives_garbage_and_serves_the_next_peer() {
    let (listener, events) = listener(&dir("garbage"));
    let mut socket = TcpStream::connect(("127.0.0.1", listener.port())).unwrap();
    socket.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
    drop(socket);
    assert!(matches!(next(&events), Event::Failed { .. }));
    scu::echo("RIS", &peer("CT1", listener.port())).unwrap();
}

/// A small object is two short writes. Nagle's algorithm holds the second one back until the peer
/// acknowledges the first, which it delays by about 40 ms: 4 s in all here, every time. A busy disk
/// can take as long, but not every time.
#[test]
fn small_objects_are_sent_without_a_network_stall() {
    let (from, to) = (dir("fast-from"), dir("fast-to"));
    let (listener, _events) = listener(&to);
    let mut small = open_file(ct(&from, "2.25.1")).unwrap();
    small.remove_element(tags::PIXEL_DATA);
    let file = from.join("small.dcm");
    small.write_to_file(&file).unwrap();
    let files = vec![file; 100];
    let fast = (0..5).any(|_| {
        let start = Instant::now();
        let results = scu::store("PACS", &peer("CT1", listener.port()), &files).unwrap();
        assert!(
            results
                .iter()
                .all(|r| matches!(r, Ok(Sent { status: 0, .. }))),
            "{results:?}"
        );
        start.elapsed() < Duration::from_secs(2)
    });
    assert!(fast);
}

#[test]
fn accents_survive_the_transfer() {
    let (from, to) = (dir("accent-from"), dir("accent-to"));
    let (listener, _events) = listener(&to);
    scu::store(
        "PACS",
        &peer("CT1", listener.port()),
        &[ct(&from, "2.25.1")],
    )
    .unwrap();
    let kept = open_file(to.join("2.25.1.dcm")).unwrap();
    assert_eq!(
        kept.element(tags::PATIENT_NAME).unwrap().to_str().unwrap(),
        "SIMULATED^Élodie"
    );
}

/// A modality must say so when it does not know a command, not hang up.
#[test]
fn an_unknown_operation_is_answered() {
    let (listener, _events) = listener(&dir("unknown"));
    let mut connection = connect(&listener, uids::VERIFICATION);
    let command = request(Operation::NGet, 1, uids::VERIFICATION, Some("1.2.3"));
    let answer = connection.call(1, &command, None).unwrap();
    assert_eq!(u16_of(&answer.command, tags::STATUS).unwrap(), 0x0211);
    // and the association is still usable
    let command = request(Operation::CEcho, 2, uids::VERIFICATION, None);
    let answer = connection.call(1, &command, None).unwrap();
    assert_eq!(u16_of(&answer.command, tags::STATUS).unwrap(), 0);
}

/// Events are logged, so they must not repeat what a peer sent.
#[test]
fn received_data_does_not_reach_the_events() {
    let (listener, events) = listener(&dir("leak"));
    let mut socket = TcpStream::connect(("127.0.0.1", listener.port())).unwrap();
    // P-DATA before any association; the library would print its bytes as numbers
    let fragment = [&[0, 0, 0, 10, 1, 2][..], b"SECRET^A"].concat();
    let pdu = [&[4, 0, 0, 0, 0, fragment.len() as u8][..], &fragment].concat();
    socket.write_all(&pdu).unwrap();
    let Event::Failed { error, .. } = next(&events) else {
        panic!()
    };
    assert!(!error.contains("83, 69, 67"), "{error}");
}

/// The class must be the one negotiated: the command alone could say anything.
#[test]
fn an_object_of_another_class_is_refused() {
    let to = dir("class");
    let (listener, _events) = listener(&to);
    let mut connection = connect(&listener, uids::VERIFICATION);
    let command = request(Operation::CStore, 1, uids::CT_IMAGE_STORAGE, Some("2.25.1"));
    let answer = connection.call(1, &command, Some(&[0; 8])).unwrap();
    assert_eq!(u16_of(&answer.command, tags::STATUS).unwrap(), 0x0122);
    assert_eq!(std::fs::read_dir(&to).unwrap().count(), 0);
}

#[test]
fn an_object_that_cannot_be_written_is_not_confirmed() {
    let (from, to) = (dir("full-from"), dir("full-to"));
    let (listener, _events) = listener(&to);
    std::fs::create_dir(to.join("2.25.1.dcm")).unwrap(); // in the way, even for root
    let peer = peer("CT1", listener.port());
    let results = scu::store("PACS", &peer, &[ct(&from, "2.25.1")]).unwrap();
    assert!(
        matches!(results[..], [Ok(Sent { status: 0xA700, .. })]),
        "{results:?}"
    );
    let left = std::fs::read_dir(&to).unwrap().count();
    assert_eq!(left, 1, "the partial file is still there");
}

/// Later answers could belong to earlier files, so nothing more is sent once one is missing.
#[test]
fn nothing_is_sent_after_a_lost_answer() {
    let from = dir("lost");
    let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = socket.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let association = ServerAssociationOptions::new()
            .accept_any()
            .with_abstract_syntax(uids::CT_IMAGE_STORAGE)
            .establish(socket.accept().unwrap().0)
            .unwrap();
        let mut connection = Connection::new(association);
        let mut received = 0;
        // answers every file as if it were another one
        while let Ok(Some(message)) = connection.receive() {
            received += 1;
            let mut answer = response(&message.command, 0).unwrap();
            answer.put(DataElement::new(
                tags::MESSAGE_ID_BEING_RESPONDED_TO,
                VR::US,
                PrimitiveValue::from(999_u16),
            ));
            let _ = connection.send(message.context_id, &answer, None);
        }
        received
    });
    let files = [ct(&from, "2.25.1"), ct(&from, "2.25.2")];
    let results = scu::store("CT1", &peer("PACS", port), &files).unwrap();
    assert!(matches!(results[..], [Err(_), Err(_)]), "{results:?}");
    assert_eq!(server.join().unwrap(), 1);
}

/// Images go compressed if the peer accepts that, and otherwise as they are. The rest is never
/// compressed, and what is compressed already stays as it is.
#[test]
fn images_are_compressed_for_a_peer_that_accepts_it() {
    let (from, to) = (dir("squeeze-from"), dir("squeeze-to"));
    let (listener, _events) = listener(&to);
    let mut report = open_file(ct(&from, "2.25.2")).unwrap();
    report.remove_element(tags::PIXEL_DATA);
    report.remove_element(tags::ROWS);
    let text = from.join("text.dcm");
    report.write_to_file(&text).unwrap();
    let files = [ct(&from, "2.25.1"), text];
    let implicit = fake_peer(|command, _| vec![(response(command, 0).unwrap(), None)]);
    for compression in Compression::ALL {
        let squeezing = |port| Peer {
            compression: Some(compression),
            ..peer("CT1", port)
        };
        let compressed = |port| -> Vec<_> {
            let results = scu::store("PACS", &squeezing(port), &files).unwrap();
            let sent = results.into_iter().map(Result::unwrap);
            sent.map(|sent| (sent.status, sent.compressed)).collect()
        };
        assert_eq!(
            compressed(listener.port()),
            [(0, Some(Compressed::Yes)), (0, None)]
        );
        let image = to.join("2.25.1.dcm");
        let kept = open_file(&image).unwrap();
        assert_eq!(kept.meta().transfer_syntax(), compression.uid());
        let name = kept.element(tags::PATIENT_NAME).unwrap().to_str().unwrap();
        assert_eq!(name, "SIMULATED^Élodie");
        let kept = open_file(to.join("2.25.2.dcm")).unwrap();
        assert_eq!(
            kept.meta().transfer_syntax(),
            uids::EXPLICIT_VR_LITTLE_ENDIAN
        );
        assert_eq!(
            compressed(implicit),
            [(0, Some(Compressed::Refused)), (0, None)]
        );

        let again = from.join("again.dcm");
        std::fs::copy(&image, &again).unwrap();
        let results = scu::store("PACS", &squeezing(listener.port()), &[again]).unwrap();
        assert_eq!(results[0].as_ref().unwrap().compressed, None);
    }
}

/// The others still go.
#[test]
fn an_image_that_cannot_be_compressed_without_loss_is_not_sent() {
    let (from, to) = (dir("overlay-from"), dir("overlay-to"));
    let (listener, _events) = listener(&to);
    let mut image = open_file(ct(&from, "2.25.1")).unwrap();
    let pixels = PrimitiveValue::U16(vec![0x8000; 256 * 256].into());
    image.put(DataElement::new(tags::PIXEL_DATA, VR::OW, pixels));
    let old = from.join("old.dcm");
    image.write_to_file(&old).unwrap();
    let peer = Peer {
        compression: Some(Compression::Rle),
        ..peer("CT1", listener.port())
    };
    let results = scu::store("PACS", &peer, &[old, ct(&from, "2.25.2")]).unwrap();
    let error = format!("{:#}", results[0].as_ref().unwrap_err());
    assert!(error.contains("outside of the stored bits"), "{error}");
    assert_eq!(
        results[1].as_ref().unwrap().compressed,
        Some(Compressed::Yes)
    );
}

/// Such as one with 32 bits for each pixel.
#[test]
fn an_image_that_cannot_be_compressed_goes_as_it_is_and_is_told_of() {
    let (from, to) = (dir("unfit-from"), dir("unfit-to"));
    let (listener, _events) = listener(&to);
    let mut image = open_file(ct(&from, "2.25.1")).unwrap();
    for (tag, value) in [(tags::BITS_ALLOCATED, 32_u16), (tags::COLUMNS, 128)] {
        image.put(DataElement::new(tag, VR::US, PrimitiveValue::from(value)));
    }
    let unfit = from.join("unfit.dcm");
    image.write_to_file(&unfit).unwrap();
    let peer = Peer {
        compression: Some(Compression::Rle),
        ..peer("CT1", listener.port())
    };
    let results = scu::store("PACS", &peer, &[unfit, ct(&from, "2.25.2")]).unwrap();
    let sent: Vec<_> = results.into_iter().map(Result::unwrap).collect();
    assert_eq!(sent[0].compressed, Some(Compressed::Unfit));
    assert_eq!(sent[1].compressed, Some(Compressed::Yes));
    let kept = open_file(to.join("2.25.1.dcm")).unwrap();
    assert_eq!(*kept, *image);
    let said = scu::not_compressed(&peer, &sent).unwrap();
    assert_eq!(said, "no RLE for such pixels, images sent uncompressed: 1");
}
