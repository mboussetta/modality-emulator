#![allow(dead_code)] // each test binary uses a part of this
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use dicom_core::value::DataSetSequence;
use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_dictionary_std::{tags, uids};
use dicom_object::{FileMetaTableBuilder, InMemDicomObject};
use dicom_ul::association::server::ServerAssociationOptions;
use modality_emulator::dimse::{Connection, Dataset, decode_data, encode_data};
use modality_emulator::scp::{Event, Listener};
use modality_emulator::scu::Peer;

/// An empty directory of its own for each test.
pub fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn peer(ae_title: &str, port: u16) -> Peer {
    Peer {
        ae_title: ae_title.into(),
        host: "127.0.0.1".into(),
        port,
    }
}

/// A listener for the station CT1 on a free port.
pub fn listener(dir: &Path) -> (Listener, Receiver<Event>) {
    let (sender, events) = channel();
    let listener =
        Listener::start(("127.0.0.1", 0), vec!["CT1".into()], dir.into(), sender).unwrap();
    (listener, events)
}

pub fn next(events: &Receiver<Event>) -> Event {
    events
        .recv_timeout(Duration::from_secs(10))
        .expect("no event from the listener")
}

/// A synthetic image, 256 x 256 x 16 bits: large enough to need several PDUs.
pub fn image(dir: &Path, sop_class: &str, sop_instance: &str, transfer_syntax: &str) -> PathBuf {
    let text = |tag, vr, value: &str| DataElement::new(tag, vr, PrimitiveValue::from(value));
    let number = |tag, value: u16| DataElement::new(tag, VR::US, PrimitiveValue::from(value));
    let pixels: Vec<u16> = (0..256u32 * 256).map(|i| (i % 4096) as u16).collect();
    let object = InMemDicomObject::from_element_iter([
        text(tags::SPECIFIC_CHARACTER_SET, VR::CS, "ISO_IR 192"),
        text(tags::SOP_CLASS_UID, VR::UI, sop_class),
        text(tags::SOP_INSTANCE_UID, VR::UI, sop_instance),
        text(tags::MODALITY, VR::CS, "CT"),
        text(tags::PATIENT_NAME, VR::PN, "SIMULATED^Élodie"),
        text(tags::PATIENT_ID, VR::LO, "SIM-0001"),
        text(tags::STUDY_INSTANCE_UID, VR::UI, "2.25.100"),
        text(tags::SERIES_INSTANCE_UID, VR::UI, "2.25.101"),
        number(tags::SAMPLES_PER_PIXEL, 1),
        text(tags::PHOTOMETRIC_INTERPRETATION, VR::CS, "MONOCHROME2"),
        number(tags::ROWS, 256),
        number(tags::COLUMNS, 256),
        number(tags::BITS_ALLOCATED, 16),
        number(tags::BITS_STORED, 12),
        number(tags::HIGH_BIT, 11),
        number(tags::PIXEL_REPRESENTATION, 0),
        DataElement::new(tags::PIXEL_DATA, VR::OW, PrimitiveValue::U16(pixels.into())),
    ]);
    let meta = FileMetaTableBuilder::new().transfer_syntax(transfer_syntax);
    let path = dir.join(format!("{sop_instance}.dcm"));
    object
        .with_meta(meta)
        .unwrap()
        .write_to_file(&path)
        .unwrap();
    path
}

pub fn ct(dir: &Path, sop_instance: &str) -> PathBuf {
    image(
        dir,
        uids::CT_IMAGE_STORAGE,
        sop_instance,
        uids::EXPLICIT_VR_LITTLE_ENDIAN,
    )
}

/// A message to send: a command and its data set.
pub type Reply = (Dataset, Option<Dataset>);

/// A RIS or PACS that answers each message with what `answer` returns. It speaks Implicit VR.
pub fn fake_peer(
    mut answer: impl FnMut(&Dataset, Option<Dataset>) -> Vec<Reply> + Send + 'static,
) -> u16 {
    const SYNTAX: &str = uids::IMPLICIT_VR_LITTLE_ENDIAN;
    let socket = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = socket.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in socket.incoming() {
            let mut options = ServerAssociationOptions::new()
                .accept_any()
                .with_transfer_syntax(SYNTAX);
            for class in [
                uids::MODALITY_WORKLIST_INFORMATION_MODEL_FIND,
                uids::MODALITY_PERFORMED_PROCEDURE_STEP,
                uids::STORAGE_COMMITMENT_PUSH_MODEL,
                uids::SECONDARY_CAPTURE_IMAGE_STORAGE,
            ] {
                options = options.with_abstract_syntax(class);
            }
            let Ok(association) = options.establish(stream.unwrap()) else {
                continue;
            };
            let mut connection = Connection::new(association);
            while let Ok(Some(message)) = connection.receive() {
                let data = message.data.map(|d| decode_data(&d, SYNTAX).unwrap());
                for (command, data) in answer(&message.command, data) {
                    let data = data.map(|d| encode_data(&d, SYNTAX).unwrap());
                    connection
                        .send(message.context_id, &command, data.as_deref())
                        .unwrap();
                }
            }
            let _ = connection.association.send(&dicom_ul::Pdu::ReleaseRP);
        }
    });
    port
}

pub fn text(object: &Dataset, tag: Tag) -> String {
    object
        .get(tag)
        .unwrap_or_else(|| panic!("no {tag}"))
        .to_str()
        .unwrap()
        .into_owned()
}

/// The only item of a sequence.
pub fn item(object: &Dataset, tag: Tag) -> Dataset {
    let items = object
        .get(tag)
        .unwrap_or_else(|| panic!("no {tag}"))
        .items()
        .unwrap();
    assert_eq!(items.len(), 1, "{tag}");
    items[0].clone()
}

/// What a RIS returns for one scheduled exam.
pub fn worklist_item(charset: &str, patient_name: &str) -> Dataset {
    let text = |tag, vr, value: &str| DataElement::new(tag, vr, PrimitiveValue::from(value));
    let step = Dataset::from_element_iter([
        text(tags::MODALITY, VR::CS, "CT"),
        text(tags::SCHEDULED_STATION_AE_TITLE, VR::AE, "CT1"),
        text(
            tags::SCHEDULED_PROCEDURE_STEP_START_DATE,
            VR::DA,
            "20270102",
        ),
        text(tags::SCHEDULED_PROCEDURE_STEP_START_TIME, VR::TM, "0830"),
        text(
            tags::SCHEDULED_PERFORMING_PHYSICIAN_NAME,
            VR::PN,
            "SIMULATED^DOCTOR",
        ),
        text(tags::SCHEDULED_PROCEDURE_STEP_DESCRIPTION, VR::LO, "Thorax"),
        text(tags::SCHEDULED_PROCEDURE_STEP_ID, VR::SH, "SPS1"),
    ]);
    Dataset::from_element_iter([
        text(tags::SPECIFIC_CHARACTER_SET, VR::CS, charset),
        text(tags::ACCESSION_NUMBER, VR::SH, "ACC1"),
        text(tags::REFERRING_PHYSICIAN_NAME, VR::PN, ""),
        text(tags::PATIENT_NAME, VR::PN, patient_name),
        text(tags::PATIENT_ID, VR::LO, "SIM-0001"),
        text(tags::PATIENT_BIRTH_DATE, VR::DA, "19800101"),
        text(tags::PATIENT_SEX, VR::CS, "F"),
        text(tags::STUDY_INSTANCE_UID, VR::UI, "2.25.777"),
        text(tags::REQUESTED_PROCEDURE_DESCRIPTION, VR::LO, "CT thorax"),
        text(tags::REQUESTED_PROCEDURE_ID, VR::SH, "RP1"),
        text(tags::REQUESTED_PROCEDURE_PRIORITY, VR::SH, "ROUTINE"),
        DataElement::new(
            tags::SCHEDULED_PROCEDURE_STEP_SEQUENCE,
            VR::SQ,
            DataSetSequence::from(vec![step]),
        ),
    ])
}
