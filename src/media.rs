//! Exams as a DICOM file-set: files and the DICOMDIR that lists them (DICOM PS3.10, and PS3.3,
//! annex F).

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use dicom_core::header::HasLength;
use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_dictionary_std::{tags, uids};
use dicom_object::{FileMetaTableBuilder, OpenFileOptions};

use crate::dimse::{Dataset, encode_data};
use crate::modality::is_image;
use crate::mpps::{copy, copy_present, sequence, text};
use crate::workflow::{Exam, new_uid};

const SYNTAX: &str = uids::EXPLICIT_VR_LITTLE_ENDIAN;
const FOLDER: &str = "DICOM";

/// A directory record, and where it is in the tree: patient, study, series, object.
struct Record {
    level: usize,
    data: Dataset,
}

/// Writes the exam in a folder that does not exist yet. Its DICOMDIR comes last: a folder without
/// one is not complete.
pub(crate) fn write(exam: &Exam, to: &Path) -> Result<()> {
    ensure!(!exam.images.is_empty(), "the exam has nothing to export");
    let failed = || format!("cannot write {}", to.display());
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).with_context(failed)?;
    }
    fs::create_dir(to).with_context(failed)?;
    let filled = fill(exam, to);
    if filled.is_err() {
        // it is new, so all that is in it came from here
        let _ = fs::remove_dir_all(to);
    }
    filled
}

fn fill(exam: &Exam, to: &Path) -> Result<()> {
    let failed = || format!("cannot write {}", to.display());
    fs::create_dir(to.join(FOLDER)).with_context(failed)?;
    let mut records: Vec<Record> = Vec::new();
    let mut count = 0;
    for (number, (uid, images)) in exam.series().into_iter().enumerate() {
        for (i, image) in images.into_iter().enumerate() {
            let path = exam.file(image);
            // without the pixels, which can be large
            let object = OpenFileOptions::new()
                .read_until(tags::PIXEL_DATA)
                .open_file(&path)?;
            if records.is_empty() {
                records.push(patient(&object));
                records.push(study(&object, exam));
            }
            if i == 0 {
                records.push(series(&object, uid, number + 1));
            }
            count += 1;
            let name = format!("IM{count:06}"); // at most 8 characters, for any medium
            fs::copy(&path, to.join(FOLDER).join(&name)).with_context(failed)?;
            let mut record = self::object(&object, &image.sop_class, i + 1)?;
            for element in [
                text(
                    tags::REFERENCED_FILE_ID,
                    VR::CS,
                    &format!("{FOLDER}\\{name}"),
                ),
                text(
                    tags::REFERENCED_SOP_CLASS_UID_IN_FILE,
                    VR::UI,
                    &image.sop_class,
                ),
                text(
                    tags::REFERENCED_SOP_INSTANCE_UID_IN_FILE,
                    VR::UI,
                    &image.sop_instance,
                ),
                text(
                    tags::REFERENCED_TRANSFER_SYNTAX_UID_IN_FILE,
                    VR::UI,
                    object.meta().transfer_syntax(),
                ),
            ] {
                record.data.put(element);
            }
            records.push(record);
        }
    }
    let mut file = File::create_new(to.join("DICOMDIR")).with_context(failed)?;
    file.write_all(&directory(records)?).with_context(failed)?;
    file.sync_all().with_context(failed)
}

/// A record with these elements of the object. Those without a value get the one given, if any.
fn record(level: usize, kind: &str, from: &Dataset, keys: &[(Tag, VR, &str)]) -> Record {
    let mut data = Dataset::from_element_iter([
        number(tags::OFFSET_OF_THE_NEXT_DIRECTORY_RECORD, 0),
        DataElement::new(
            tags::RECORD_IN_USE_FLAG,
            VR::US,
            PrimitiveValue::from(0xFFFF_u16),
        ),
        number(tags::OFFSET_OF_REFERENCED_LOWER_LEVEL_DIRECTORY_ENTITY, 0),
        text(tags::DIRECTORY_RECORD_TYPE, VR::CS, kind),
    ]);
    copy_present(from, &[tags::SPECIFIC_CHARACTER_SET], &mut data);
    for &(tag, vr, otherwise) in keys {
        let element = copy(from, tag, vr);
        let is_missing = element.items().is_none() && element.is_empty();
        data.put(if is_missing && !otherwise.is_empty() {
            text(tag, vr, otherwise)
        } else {
            element
        });
    }
    Record { level, data }
}

fn patient(object: &Dataset) -> Record {
    let keys = [
        (tags::PATIENT_NAME, VR::PN, ""),
        (tags::PATIENT_ID, VR::LO, "UNKNOWN"),
    ];
    record(0, "PATIENT", object, &keys)
}

fn study(object: &Dataset, exam: &Exam) -> Record {
    let keys = [
        (tags::STUDY_DATE, VR::DA, &*exam.date),
        (tags::STUDY_TIME, VR::TM, &exam.time),
        (tags::STUDY_DESCRIPTION, VR::LO, ""),
        (tags::STUDY_INSTANCE_UID, VR::UI, &exam.study_uid),
        // unlike in the objects, it may not be empty here
        (tags::STUDY_ID, VR::SH, &exam.step_id()),
        (tags::ACCESSION_NUMBER, VR::SH, ""),
    ];
    record(1, "STUDY", object, &keys)
}

fn series(object: &Dataset, uid: &str, number: usize) -> Record {
    let keys = [
        (tags::MODALITY, VR::CS, "OT"),
        (tags::SERIES_INSTANCE_UID, VR::UI, uid),
        (tags::SERIES_NUMBER, VR::IS, &number.to_string()),
    ];
    record(2, "SERIES", object, &keys)
}

fn object(object: &Dataset, sop_class: &str, number: usize) -> Result<Record> {
    let number = number.to_string();
    let instance = (tags::INSTANCE_NUMBER, VR::IS, &*number);
    let content = [
        (tags::CONTENT_DATE, VR::DA, ""),
        (tags::CONTENT_TIME, VR::TM, ""),
    ];
    let concept = (tags::CONCEPT_NAME_CODE_SEQUENCE, VR::SQ, "");
    let class = sop_class.strip_prefix("1.2.840.10008.5.1.4.1.1.");
    let class = class.unwrap_or_default();
    let (kind, mut keys) = match class {
        "88.59" => ("KEY OBJECT DOC", vec![concept]),
        "104.1" => (
            "ENCAP DOC",
            vec![
                concept,
                (tags::DOCUMENT_TITLE, VR::ST, ""),
                (
                    tags::MIME_TYPE_OF_ENCAPSULATED_DOCUMENT,
                    VR::LO,
                    "application/pdf",
                ),
            ],
        ),
        _ if class.starts_with("88.") => (
            "SR DOCUMENT",
            vec![
                concept,
                (tags::COMPLETION_FLAG, VR::CS, "PARTIAL"),
                (tags::VERIFICATION_FLAG, VR::CS, "UNVERIFIED"),
            ],
        ),
        _ if class.starts_with("9.") && !class.starts_with("9.100.") => ("WAVEFORM", vec![]),
        _ if is_image(sop_class) && object.get(tags::ROWS).is_some() => ("IMAGE", vec![]),
        // ponytail: presentation states, plans and the like only come from the user's own files.
        // Each has a record of its own; add them when somebody wants them on a CD.
        _ => bail!("one of the files is of a kind that cannot be exported (class {sop_class})"),
    };
    keys.push(instance);
    if kind != "IMAGE" {
        keys.extend(content);
    }
    let mut record = record(3, kind, object, &keys);
    if matches!(kind, "SR DOCUMENT" | "KEY OBJECT DOC") {
        // what modifies the title belongs to it
        let content = object.get(tags::CONTENT_SEQUENCE).and_then(|e| e.items());
        let is_modifier = |item: &&Dataset| {
            let relation = item.get(tags::RELATIONSHIP_TYPE);
            let relation = relation.and_then(|e| e.to_str().ok());
            relation.is_some_and(|r| r.trim() == "HAS CONCEPT MOD")
        };
        let content = content.unwrap_or_default().iter().filter(is_modifier);
        let content: Vec<Dataset> = content.cloned().collect();
        if !content.is_empty() {
            record.data.put(sequence(tags::CONTENT_SEQUENCE, content));
        }
        let observers = object.get(tags::VERIFYING_OBSERVER_SEQUENCE);
        let observers = observers.and_then(|e| e.items()).unwrap_or_default();
        let times = observers
            .iter()
            .filter_map(|o| o.get(tags::VERIFICATION_DATE_TIME)?.to_str().ok());
        if let Some(latest) = times.max() {
            let latest = text(tags::VERIFICATION_DATE_TIME, VR::DT, &latest);
            record.data.put(latest);
        }
    }
    Ok(record)
}

fn number(tag: Tag, value: u32) -> DataElement<Dataset> {
    DataElement::new(tag, VR::UL, PrimitiveValue::from(value))
}

/// The DICOMDIR. The records refer to each other by their places in the file, so it is put
/// together here rather than by the library.
fn directory(mut records: Vec<Record>) -> Result<Vec<u8>> {
    let mut bytes = vec![0; 128];
    bytes.extend(b"DICM");
    let meta = FileMetaTableBuilder::new()
        .media_storage_sop_class_uid(uids::MEDIA_STORAGE_DIRECTORY_STORAGE)
        .media_storage_sop_instance_uid(new_uid())
        .transfer_syntax(SYNTAX);
    meta.build()?.write(&mut bytes)?;
    let head = |root: u32| {
        let head = Dataset::from_element_iter([
            DataElement::empty(tags::FILE_SET_ID, VR::CS),
            number(
                tags::OFFSET_OF_THE_FIRST_DIRECTORY_RECORD_OF_THE_ROOT_DIRECTORY_ENTITY,
                root,
            ),
            number(
                tags::OFFSET_OF_THE_LAST_DIRECTORY_RECORD_OF_THE_ROOT_DIRECTORY_ENTITY,
                root,
            ),
            DataElement::new(
                tags::FILE_SET_CONSISTENCY_FLAG,
                VR::US,
                PrimitiveValue::from(0_u16),
            ),
        ]);
        encode_data(&head, SYNTAX)
    };
    // the offsets have a fixed length, so the places can be found before they are filled in
    const SEQUENCE_HEADER: usize = 12;
    const ITEM_HEADER: usize = 8;
    let mut place = bytes.len() + head(0)?.len() + SEQUENCE_HEADER;
    let mut places = Vec::new();
    for record in &records {
        places.push(u32::try_from(place).context("too many objects for a DICOMDIR")?);
        place += ITEM_HEADER + encode_data(&record.data, SYNTAX)?.len();
    }
    bytes.extend(head(places[0])?); // there is only one patient
    let levels: Vec<usize> = records.iter().map(|record| record.level).collect();
    let mut items = Vec::new();
    for (i, record) in records.iter_mut().enumerate() {
        let after = &levels[i + 1..];
        let end = after.iter().position(|&level| level <= record.level);
        let next = end.filter(|&n| after[n] == record.level);
        if let Some(next) = next {
            let place = places[i + 1 + next];
            let tag = tags::OFFSET_OF_THE_NEXT_DIRECTORY_RECORD;
            record.data.put(number(tag, place));
        }
        if after.first().is_some_and(|&level| level > record.level) {
            let tag = tags::OFFSET_OF_REFERENCED_LOWER_LEVEL_DIRECTORY_ENTITY;
            record.data.put(number(tag, places[i + 1]));
        }
        let item = encode_data(&record.data, SYNTAX)?;
        items.extend([0xFE, 0xFF, 0x00, 0xE0]);
        items.extend(u32::try_from(item.len())?.to_le_bytes());
        items.extend(item);
    }
    bytes.extend(b"\x04\x00\x20\x12SQ\0\0"); // Directory Record Sequence
    bytes.extend(u32::try_from(items.len())?.to_le_bytes());
    bytes.extend(items);
    Ok(bytes)
}
