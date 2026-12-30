//! Exams as a DICOM file-set, with its DICOMDIR.
mod common;
use common::*;

use dicom_core::Tag;
use dicom_dictionary_std::{tags, uids};
use dicom_object::open_file;
use modality_emulator::dimse::Dataset;
use modality_emulator::workflow::{Exam, unscheduled};

fn exam(name: &str, modality: &str) -> (std::path::PathBuf, Exam) {
    let root = dir(name);
    let mut exam = Exam::create(&root, "ST1", unscheduled(modality)).unwrap();
    exam.start(None).unwrap();
    exam.acquire_usual(true, None).unwrap();
    (root, exam)
}

/// The records below the one at this place in the file, each with its type, by following the links.
struct Directory {
    bytes: Vec<u8>,
    records: Vec<Dataset>,
}

impl Directory {
    fn open(path: &std::path::Path) -> (Self, usize) {
        let object = open_file(path).unwrap();
        assert_eq!(
            object.meta().media_storage_sop_class_uid(),
            uids::MEDIA_STORAGE_DIRECTORY_STORAGE
        );
        let records = object.get(tags::DIRECTORY_RECORD_SEQUENCE).unwrap();
        let first = number(
            &object,
            tags::OFFSET_OF_THE_FIRST_DIRECTORY_RECORD_OF_THE_ROOT_DIRECTORY_ENTITY,
        );
        let directory = Directory {
            bytes: std::fs::read(path).unwrap(),
            records: records.items().unwrap().to_vec(),
        };
        (directory, first)
    }

    /// The offsets of the items, found in the bytes without the help of the links.
    fn offsets(&self) -> Vec<usize> {
        let sequence = [4, 0, 0x20, 0x12, b'S', b'Q', 0, 0];
        let start = self.bytes.windows(8).position(|w| w == sequence).unwrap();
        let mut at = start + 12;
        let mut offsets = Vec::new();
        while at < self.bytes.len() {
            assert_eq!(self.bytes[at..at + 4], [0xFE, 0xFF, 0, 0xE0]);
            offsets.push(at);
            at += 8 + u32::from_le_bytes(self.bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        }
        offsets
    }

    fn below(&self, mut at: usize) -> Vec<(String, &Dataset, usize)> {
        let offsets = self.offsets();
        let mut found = Vec::new();
        while at != 0 {
            let record = &self.records[offsets.iter().position(|&o| o == at).unwrap()];
            let kind = text(record, tags::DIRECTORY_RECORD_TYPE).trim().to_owned();
            let lower = number(
                record,
                tags::OFFSET_OF_REFERENCED_LOWER_LEVEL_DIRECTORY_ENTITY,
            );
            found.push((kind, record, lower));
            at = number(record, tags::OFFSET_OF_THE_NEXT_DIRECTORY_RECORD);
        }
        found
    }
}

fn number(object: &Dataset, tag: Tag) -> usize {
    object.get(tag).unwrap().to_int().unwrap()
}

#[test]
fn the_directory_leads_to_every_object() {
    let (root, exam) = exam("media-ct", "CT");
    let to = root.join("disc");
    exam.export(&to).unwrap();
    let (directory, first) = Directory::open(&to.join("DICOMDIR"));
    let patients = directory.below(first);
    let [(kind, patient, studies)] = &patients[..] else {
        panic!()
    };
    assert_eq!(
        (kind.as_str(), text(patient, tags::PATIENT_NAME).as_str()),
        ("PATIENT", "SIMULATED^PATIENT")
    );
    let studies = directory.below(*studies);
    let [(kind, study, series)] = &studies[..] else {
        panic!()
    };
    assert_eq!(kind, "STUDY");
    assert_eq!(text(study, tags::STUDY_INSTANCE_UID), exam.study_uid);
    assert!(
        !text(study, tags::STUDY_ID).is_empty(),
        "it may not be empty here"
    );
    let series = directory.below(*series);
    assert_eq!(series.len(), 2, "images and dose report");
    let mut objects = Vec::new();
    for (kind, _, lower) in &series {
        assert_eq!(kind, "SERIES");
        objects.extend(directory.below(*lower));
    }
    let kinds: Vec<&str> = objects.iter().map(|o| o.0.as_str()).collect();
    assert_eq!(kinds, [&["IMAGE"; 20][..], &["SR DOCUMENT"]].concat());
    // what the title of a report cannot be understood without
    let concept = item(objects[20].1, tags::CONTENT_SEQUENCE);
    assert_eq!(text(&concept, tags::RELATIONSHIP_TYPE), "HAS CONCEPT MOD");
    for ((_, record, _), image) in objects.iter().zip(&exam.images) {
        let id = text(record, tags::REFERENCED_FILE_ID);
        let parts: Vec<&str> = id.trim().split('\\').collect();
        // names that every medium can have
        assert!(
            parts.iter().all(|p| p.len() <= 8 && !p.contains('.')),
            "{id}"
        );
        let file = parts.iter().fold(to.clone(), |path, part| path.join(part));
        let object = open_file(file).unwrap();
        assert_eq!(text(&object, tags::SOP_INSTANCE_UID), image.sop_instance);
        assert_eq!(
            text(record, tags::REFERENCED_SOP_INSTANCE_UID_IN_FILE),
            image.sop_instance
        );
    }
}

#[test]
fn waveforms_and_documents_have_records_of_their_own() {
    let (root, exam) = exam("media-ecg", "ECG");
    let to = root.join("disc");
    exam.export(&to).unwrap();
    let (directory, _) = Directory::open(&to.join("DICOMDIR"));
    let kinds = directory.records.iter();
    let kinds: Vec<String> = kinds
        .map(|r| text(r, tags::DIRECTORY_RECORD_TYPE).trim().into())
        .collect();
    assert_eq!(
        kinds,
        [
            "PATIENT",
            "STUDY",
            "SERIES",
            "WAVEFORM",
            "SERIES",
            "ENCAP DOC"
        ]
    );
}

#[test]
fn an_export_does_not_touch_one_that_is_there() {
    let (root, exam) = exam("media-again", "OT");
    let to = root.join("disc");
    exam.export(&to).unwrap();
    assert!(exam.export(&to).is_err());
    assert!(open_file(to.join("DICOMDIR")).is_ok());
}

/// Files of a patient without a directory would be of no use, and nobody would know of them.
#[test]
fn an_export_that_fails_leaves_nothing_behind() {
    let (root, mut exam) = exam("media-failed", "CT");
    let last = exam.images.last_mut().unwrap();
    last.sop_class = uids::RT_PLAN_STORAGE.into();
    let to = root.join("disc");
    let error = format!("{:#}", exam.export(&to).unwrap_err());
    assert!(error.contains(uids::RT_PLAN_STORAGE), "{error}");
    assert!(!to.exists());
}
