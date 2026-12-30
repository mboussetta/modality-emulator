//! Synthetic images. For now one kind for every modality: a secondary capture.

use dicom_core::{DataElement, PrimitiveValue, VR};
use dicom_dictionary_std::{tags, uids};

use crate::dimse::Dataset;
use crate::mpps::{
    IDENTITY, SIMULATED, copy, copy_as, copy_present, scheduled_step, sequence, step_reference,
    text,
};
use crate::workflow::Exam;

const SIZE: usize = 512;
const SCALE: usize = 8;
/// The letters of "SIMULATED", 5 by 7 dots, one byte per row.
const LETTERS: [[u8; 7]; 9] = [
    [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E], // S
    [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E], // I
    [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11], // M
    [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E], // U
    [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F], // L
    [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11], // A
    [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04], // T
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F], // E
    [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E], // D
];

/// A shaded disc that shrinks from one image to the next, with "SIMULATED" across the middle.
fn pixels(number: usize) -> Vec<u8> {
    let centre = SIZE as f32 / 2.0;
    let radius = 230.0 - (number % 10) as f32 * 15.0;
    let left = (SIZE - (LETTERS.len() * 6 - 1) * SCALE) / 2;
    let top = (SIZE - 7 * SCALE) / 2;
    let written = |x: usize, y: usize| {
        let (Some(x), Some(y)) = (x.checked_sub(left), y.checked_sub(top)) else {
            return false;
        };
        let (column, row) = (x / SCALE, y / SCALE);
        let letter = LETTERS.get(column / 6).and_then(|letter| letter.get(row));
        column % 6 < 5 && letter.is_some_and(|dots| dots >> (4 - column % 6) & 1 == 1)
    };
    let pixel = |i: usize| {
        let (x, y) = (i % SIZE, i / SIZE);
        let distance = (x as f32 - centre).hypot(y as f32 - centre);
        match distance {
            _ if written(x, y) => 255,
            d if d < radius => (160.0 - d / radius * 120.0) as u8,
            _ => 0,
        }
    };
    (0..SIZE * SIZE).map(pixel).collect()
}

/// Image `number`, counted from 1, of an exam.
pub(crate) fn image(exam: &Exam, number: usize, sop_instance: &str) -> Dataset {
    let item = &exam.item;
    let step = scheduled_step(item);
    let short = |tag, value: u16| DataElement::new(tag, VR::US, PrimitiveValue::from(value));
    let mut request = Dataset::from_element_iter([
        copy(item, tags::REQUESTED_PROCEDURE_DESCRIPTION, VR::LO),
        copy(&step, tags::SCHEDULED_PROCEDURE_STEP_DESCRIPTION, VR::LO),
        copy(&step, tags::SCHEDULED_PROCEDURE_STEP_ID, VR::SH),
        copy(item, tags::REQUESTED_PROCEDURE_ID, VR::SH),
    ]);
    copy_present(
        &step,
        &[tags::SCHEDULED_PROTOCOL_CODE_SEQUENCE],
        &mut request,
    );
    let mut image = Dataset::from_element_iter([
        text(tags::IMAGE_TYPE, VR::CS, "DERIVED\\SECONDARY"),
        text(
            tags::SOP_CLASS_UID,
            VR::UI,
            uids::SECONDARY_CAPTURE_IMAGE_STORAGE,
        ),
        text(tags::SOP_INSTANCE_UID, VR::UI, sop_instance),
        text(tags::STUDY_DATE, VR::DA, &exam.date),
        text(tags::SERIES_DATE, VR::DA, &exam.date),
        text(tags::CONTENT_DATE, VR::DA, &exam.date),
        text(tags::STUDY_TIME, VR::TM, &exam.time),
        text(tags::SERIES_TIME, VR::TM, &exam.time),
        text(tags::CONTENT_TIME, VR::TM, &exam.time),
        copy(item, tags::ACCESSION_NUMBER, VR::SH),
        text(tags::MODALITY, VR::CS, &exam.modality()),
        text(tags::CONVERSION_TYPE, VR::CS, "SYN"),
        text(tags::MANUFACTURER, VR::LO, SIMULATED),
        copy(item, tags::REFERRING_PHYSICIAN_NAME, VR::PN),
        text(tags::STATION_NAME, VR::SH, &exam.station),
        copy_as(
            item,
            tags::REQUESTED_PROCEDURE_DESCRIPTION,
            tags::STUDY_DESCRIPTION,
            VR::LO,
        ),
        text(tags::SERIES_DESCRIPTION, VR::LO, SIMULATED),
        sequence(
            tags::REFERENCED_PERFORMED_PROCEDURE_STEP_SEQUENCE,
            vec![step_reference(exam)],
        ),
        copy(item, tags::PATIENT_NAME, VR::PN),
        copy(item, tags::PATIENT_ID, VR::LO),
        copy(item, tags::PATIENT_BIRTH_DATE, VR::DA),
        copy(item, tags::PATIENT_SEX, VR::CS),
        text(tags::STUDY_INSTANCE_UID, VR::UI, &exam.study_uid),
        text(tags::SERIES_INSTANCE_UID, VR::UI, &exam.series_uid),
        copy_as(item, tags::REQUESTED_PROCEDURE_ID, tags::STUDY_ID, VR::SH),
        text(tags::SERIES_NUMBER, VR::IS, "1"),
        text(tags::INSTANCE_NUMBER, VR::IS, &number.to_string()),
        DataElement::empty(tags::PATIENT_ORIENTATION, VR::CS),
        DataElement::empty(tags::LATERALITY, VR::CS),
        text(tags::IMAGE_COMMENTS, VR::LT, SIMULATED),
        short(tags::SAMPLES_PER_PIXEL, 1),
        text(tags::PHOTOMETRIC_INTERPRETATION, VR::CS, "MONOCHROME2"),
        short(tags::ROWS, SIZE as u16),
        short(tags::COLUMNS, SIZE as u16),
        short(tags::BITS_ALLOCATED, 8),
        short(tags::BITS_STORED, 8),
        short(tags::HIGH_BIT, 7),
        short(tags::PIXEL_REPRESENTATION, 0),
        text(
            tags::PERFORMED_PROCEDURE_STEP_START_DATE,
            VR::DA,
            &exam.date,
        ),
        text(
            tags::PERFORMED_PROCEDURE_STEP_START_TIME,
            VR::TM,
            &exam.time,
        ),
        text(tags::PERFORMED_PROCEDURE_STEP_ID, VR::SH, &exam.step_id()),
        copy_as(
            &step,
            tags::SCHEDULED_PROCEDURE_STEP_DESCRIPTION,
            tags::PERFORMED_PROCEDURE_STEP_DESCRIPTION,
            VR::LO,
        ),
        sequence(tags::REQUEST_ATTRIBUTES_SEQUENCE, vec![request]),
        DataElement::new(
            tags::PIXEL_DATA,
            VR::OB,
            PrimitiveValue::U8(pixels(number).into()),
        ),
    ]);
    copy_present(item, &IDENTITY, &mut image);
    copy_present(item, &[tags::REFERENCED_STUDY_SEQUENCE], &mut image);
    image
}
