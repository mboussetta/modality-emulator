#![allow(dead_code)] // each test binary uses a part of this
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use dicom_core::{DataElement, PrimitiveValue, VR};
use dicom_dictionary_std::{tags, uids};
use dicom_object::{FileMetaTableBuilder, InMemDicomObject};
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
