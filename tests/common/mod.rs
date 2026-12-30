#![allow(dead_code)] // each test binary uses a part of this
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dicom_core::value::DataSetSequence;
use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_dictionary_std::{tags, uids};
use dicom_object::{FileMetaTableBuilder, InMemDicomObject};
use dicom_ul::association::server::{Negotiation, ServerAssociationOptions};
use dicom_ul::pdu::RequestorRoles;
use modality_emulator::config::{Config, Remote, Station};
use modality_emulator::dimse::{
    Connection, Dataset, Operation, command_field, decode_data, encode_data, request, response,
    uid_of,
};
use modality_emulator::scp::{Event, Listener};
use modality_emulator::scu::Peer;
use modality_emulator::tls::Protection;
use rustls::ServerConfig;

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
        ..Peer::default()
    }
}

/// A listener for the station CT1 on a free port.
pub fn listener(dir: &Path) -> (Listener, Receiver<Event>) {
    let (sender, events) = channel();
    let stations = vec!["CT1".into()];
    let listener = Listener::start(("127.0.0.1", 0), stations, dir.into(), sender, None).unwrap();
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
    answer: impl FnMut(&Dataset, Option<Dataset>) -> Vec<Reply> + Send + 'static,
) -> u16 {
    secure_peer(None, answer)
}

fn secure_peer(
    tls: Option<Arc<ServerConfig>>,
    mut answer: impl FnMut(&Dataset, Option<Dataset>) -> Vec<Reply> + Send + 'static,
) -> u16 {
    raw_peer(tls, move |command, data| {
        let data = data.map(|d| decode_data(&d, SYNTAX).unwrap());
        let replies = answer(command, data).into_iter();
        let encode = |d: Dataset| encode_data(&d, SYNTAX).unwrap();
        replies.map(|(c, d)| (c, d.map(encode))).collect()
    })
}

/// An archive that gives its objects, as they are, over the association that asks for them.
pub fn fake_archive(
    answer: impl Fn(&Dataset) -> Vec<(Dataset, Option<Vec<u8>>)> + Send + 'static,
) -> u16 {
    raw_peer(None, move |command, _| answer(command))
}

const SYNTAX: &str = uids::IMPLICIT_VR_LITTLE_ENDIAN;

struct Consent;

impl Negotiation for Consent {
    fn negotiate_roles(&self, _class: &str, scu: bool, scp: bool) -> Option<RequestorRoles> {
        Some(RequestorRoles { scu, scp })
    }
}

fn raw_peer(
    tls: Option<Arc<ServerConfig>>,
    mut answer: impl FnMut(&Dataset, Option<Vec<u8>>) -> Vec<(Dataset, Option<Vec<u8>>)>
    + Send
    + 'static,
) -> u16 {
    let socket = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = socket.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in socket.incoming() {
            let mut options = ServerAssociationOptions::new()
                .accept_any()
                .with_negotiation(Consent)
                .with_transfer_syntax(SYNTAX);
            for class in [
                uids::MODALITY_WORKLIST_INFORMATION_MODEL_FIND,
                uids::MODALITY_PERFORMED_PROCEDURE_STEP,
                uids::INSTANCE_AVAILABILITY_NOTIFICATION,
                uids::STORAGE_COMMITMENT_PUSH_MODEL,
                uids::STUDY_ROOT_QUERY_RETRIEVE_INFORMATION_MODEL_FIND,
                uids::STUDY_ROOT_QUERY_RETRIEVE_INFORMATION_MODEL_MOVE,
                uids::STUDY_ROOT_QUERY_RETRIEVE_INFORMATION_MODEL_GET,
                uids::BASIC_GRAYSCALE_PRINT_MANAGEMENT_META,
                uids::SECONDARY_CAPTURE_IMAGE_STORAGE,
                uids::CT_IMAGE_STORAGE,
                uids::TWELVE_LEAD_ECG_WAVEFORM_STORAGE,
                uids::X_RAY_RADIATION_DOSE_SR_STORAGE,
                uids::ENCAPSULATED_PDF_STORAGE,
                uids::VERIFICATION,
            ] {
                options = options.with_abstract_syntax(class);
            }
            let stream = stream.unwrap();
            let connection = match tls.clone() {
                None => options.establish(stream).map(Connection::new),
                Some(tls) => {
                    let options = options.tls_config(tls);
                    options.establish_tls(stream).map(Connection::new)
                }
            };
            let Ok(mut connection) = connection else {
                continue;
            };
            while let Ok(Some(message)) = connection.receive() {
                for (command, data) in answer(&message.command, message.data) {
                    // an object goes through the context of its own class
                    let class = uid_of(&command, tags::AFFECTED_SOP_CLASS_UID).unwrap_or_default();
                    let mut contexts = connection.association.presentation_contexts().iter();
                    let own = contexts.find(|c| c.abstract_syntax == class);
                    let context_id = own.map_or(message.context_id, |c| c.id);
                    connection
                        .send(context_id, &command, data.as_deref())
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
            "20200102",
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

pub fn uid_element(tag: Tag, uid: &str) -> DataElement<Dataset> {
    DataElement::new(tag, VR::UI, PrimitiveValue::from(uid))
}

/// The report for a commitment request: all is safe, or all but the last object.
pub fn report(asked: &Dataset, lose_last: bool) -> Reply {
    let mut objects = asked
        .get(tags::REFERENCED_SOP_SEQUENCE)
        .unwrap()
        .items()
        .unwrap()
        .to_vec();
    let mut lost = objects.split_off(objects.len() - usize::from(lose_last));
    for object in &mut lost {
        object.put(DataElement::new(
            tags::FAILURE_REASON,
            VR::US,
            PrimitiveValue::from(0x0112_u16),
        ));
    }
    let transaction = text(asked, tags::TRANSACTION_UID);
    let list =
        |tag, items: Vec<Dataset>| DataElement::new(tag, VR::SQ, DataSetSequence::from(items));
    let mut data = Dataset::from_element_iter([
        uid_element(tags::TRANSACTION_UID, &transaction),
        list(tags::REFERENCED_SOP_SEQUENCE, objects),
    ]);
    if lose_last {
        data.put(list(tags::FAILED_SOP_SEQUENCE, lost));
    }
    let class = uids::STORAGE_COMMITMENT_PUSH_MODEL;
    let mut command = request(
        Operation::NEventReport,
        9,
        class,
        Some(uids::STORAGE_COMMITMENT_PUSH_MODEL_INSTANCE),
    );
    command.put(DataElement::new(
        tags::EVENT_TYPE_ID,
        VR::US,
        PrimitiveValue::from(1 + u16::from(lose_last)),
    ));
    (command, Some(data))
}

const SCHEDULED_STEP: Tag = tags::SCHEDULED_PROCEDURE_STEP_SEQUENCE;

/// What an archive returns for a study of the patient of `worklist_item`.
pub fn study(uid: &str, date: &str, patient_id: &str, accession: &str) -> Dataset {
    let text = |tag, vr, value: &str| DataElement::new(tag, vr, PrimitiveValue::from(value));
    Dataset::from_element_iter([
        text(tags::SPECIFIC_CHARACTER_SET, VR::CS, "ISO_IR 192"),
        text(tags::STUDY_INSTANCE_UID, VR::UI, uid),
        text(tags::STUDY_DATE, VR::DA, date),
        text(tags::STUDY_TIME, VR::TM, "0915"),
        text(tags::MODALITIES_IN_STUDY, VR::CS, "CT\\SR"),
        text(tags::STUDY_DESCRIPTION, VR::LO, "Old thorax"),
        text(tags::PATIENT_NAME, VR::PN, "SECRET^NAME"),
        text(tags::PATIENT_ID, VR::LO, patient_id),
        text(tags::ACCESSION_NUMBER, VR::SH, accession),
        text(tags::NUMBER_OF_STUDY_RELATED_INSTANCES, VR::IS, "1"),
    ])
}

/// Whether a study has what was asked for. A name may end with a star.
fn matches_study(asked: &Dataset, study: &Dataset) -> bool {
    let keys = [
        tags::STUDY_DATE,
        tags::PATIENT_NAME,
        tags::PATIENT_ID,
        tags::ACCESSION_NUMBER,
    ];
    keys.iter().all(|&tag| {
        let (asked, has) = (text(asked, tag), text(study, tag));
        match asked.strip_suffix('*') {
            Some(start) => has.starts_with(&start.replace('*', "^")),
            None => asked.is_empty() || asked == has,
        }
    })
}

/// The last answer to a retrieval: this many objects were sent.
fn sent(command: &Dataset, count: u16) -> Reply {
    let mut answer = response(command, 0).unwrap();
    answer.put(DataElement::new(
        tags::NUMBER_OF_COMPLETED_SUBOPERATIONS,
        VR::US,
        PrimitiveValue::from(count),
    ));
    (answer, None)
}

/// A film with room for twenty images.
pub fn film(command: &Dataset) -> Reply {
    let place = |n: usize| {
        Dataset::from_element_iter([
            uid_element(
                tags::REFERENCED_SOP_CLASS_UID,
                uids::BASIC_GRAYSCALE_IMAGE_BOX,
            ),
            uid_element(tags::REFERENCED_SOP_INSTANCE_UID, &format!("2.25.{n}")),
        ])
    };
    let places: Vec<Dataset> = (1..=20).map(place).collect();
    let data = Dataset::from_element_iter([DataElement::new(
        tags::REFERENCED_IMAGE_BOX_SEQUENCE,
        VR::SQ,
        DataSetSequence::from(places),
    )]);
    (response(command, 0).unwrap(), Some(data))
}

/// How the hospital behaves: what it answers with, and whether it loses the last object.
pub struct Hospital {
    pub items: Vec<Dataset>,
    /// What the archive has of earlier. Each study has one object, with the UID 2.25.5.
    pub studies: Vec<Dataset>,
    pub status: fn(u16) -> u16,
    pub lose_last: bool,
    /// Never says what became of a commitment request.
    pub silent: bool,
    pub tls: Option<Arc<ServerConfig>>,
}

impl Default for Hospital {
    fn default() -> Self {
        Hospital {
            items: vec![worklist_item("ISO_IR 192", "SECRET^NAME")],
            studies: vec![
                study("2.25.901", "20190102", "SIM-0001", "OLD1"),
                study("2.25.902", "20190304", "SIM-0001", "OLD2"),
                study("2.25.903", "20190203", "SIM-0002", "OLD3"),
            ],
            status: |_| 0,
            lose_last: false,
            silent: false,
            tls: None,
        }
    }
}

/// A RIS and PACS in one. Reports the operations that it was asked for.
pub fn hospital(hospital: Hospital) -> (u16, Receiver<u16>) {
    let (sender, seen) = channel();
    let tls = hospital.tls.clone();
    let hospital = Arc::new(Mutex::new(hospital));
    let port = secure_peer(tls, move |command, data| {
        let hospital = hospital.lock().unwrap();
        let field = command_field(command).unwrap();
        if field >= 0x8000 {
            return vec![]; // the answer to our report
        }
        sender.send(field).unwrap();
        let status = (hospital.status)(field);
        let mut replies: Vec<Reply> = Vec::new();
        let is = |operation: Operation| field == operation as u16 && status == 0;
        let level = |d: &Dataset| d.get(tags::QUERY_RETRIEVE_LEVEL).is_some();
        if is(Operation::CFind) && data.as_ref().is_some_and(level) {
            let asked = data.as_ref().unwrap();
            let studies = hospital.studies.iter();
            let found = studies.filter(|study| matches_study(asked, study));
            replies.extend(found.map(|s| (response(command, 0xFF00).unwrap(), Some(s.clone()))));
        } else if is(Operation::CGet) {
            let class = uids::CT_IMAGE_STORAGE;
            let object = Dataset::from_element_iter([
                uid_element(tags::SOP_CLASS_UID, class),
                uid_element(tags::SOP_INSTANCE_UID, "2.25.5"),
            ]);
            let store = request(Operation::CStore, 9, class, Some("2.25.5"));
            return vec![(store, Some(object)), sent(command, 1)];
        } else if is(Operation::CMove) {
            return vec![sent(command, 1)];
        } else if is(Operation::NCreate)
            && uid_of(command, tags::AFFECTED_SOP_CLASS_UID).unwrap() == uids::BASIC_FILM_BOX
        {
            return vec![film(command)];
        } else if is(Operation::CFind) {
            let asked = item(data.as_ref().unwrap(), SCHEDULED_STEP);
            let matches = |i: &&Dataset| {
                let step = item(i, SCHEDULED_STEP);
                [
                    tags::SCHEDULED_STATION_AE_TITLE,
                    tags::SCHEDULED_PROCEDURE_STEP_START_DATE,
                ]
                .iter()
                .all(|&tag| ["", &text(&step, tag)].contains(&text(&asked, tag).as_str()))
            };
            let found = |i: &Dataset| (response(command, 0xFF00).unwrap(), Some(i.clone()));
            replies.extend(hospital.items.iter().filter(matches).map(found));
        }
        replies.push((response(command, status).unwrap(), None));
        // printing has no data in its action
        if let Some(data) = data.filter(|_| is(Operation::NAction) && !hospital.silent) {
            replies.push(report(&data, hospital.lose_last));
        }
        replies
    });
    (port, seen)
}

/// A port that is free now.
pub fn free_port() -> u16 {
    let socket = std::net::TcpListener::bind(("0.0.0.0", 0)).unwrap();
    socket.local_addr().unwrap().port()
}

pub fn config(port: u16) -> Config {
    let remote = |name: &str| Remote {
        port,
        ..Remote::new(name)
    };
    Config {
        protection: Protection::None,
        listen_port: free_port(),
        today_only: false,
        stations: ["CT", "ECG"]
            .map(|modality| Station {
                modality: modality.into(),
                ae_title: format!("{modality}1"),
                ris: if modality == "CT" { "RIS" } else { "" }.into(),
                pacs: "PACS".into(),
                reports: true,
                templates: String::new(),
            })
            .into(),
        peers: vec![remote("RIS"), remote("PACS")],
    }
}

pub const FULL: [u16; 4] = [
    Operation::NCreate as u16,
    Operation::CStore as u16,
    Operation::NSet as u16,
    Operation::NAction as u16,
];

/// What was asked, without repetitions.
pub fn operations(seen: &Receiver<u16>) -> Vec<u16> {
    let mut found: Vec<u16> = seen.try_iter().collect();
    found.dedup();
    found
}
