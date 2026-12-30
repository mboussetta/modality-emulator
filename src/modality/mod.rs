//! The objects that each kind of modality makes: synthetic images and waveforms.

mod image;
mod waveform;

use dicom_core::{DataElement, Tag, VR};
use dicom_dictionary_std::tags;

use crate::dimse::Dataset;
use crate::mpps::{
    IDENTITY, SIMULATED, copy, copy_as, copy_present, scheduled_step, sequence, step_reference,
    text,
};
use crate::workflow::Exam;

type Elements = Vec<DataElement<Dataset>>;

pub struct Kind {
    /// The value of Modality (0008,0060).
    pub code: &'static str,
    /// How many objects an exam has, unless told otherwise.
    pub usual: usize,
    /// What is particular to object `number` of an exam, counted from 1. Includes its SOP class.
    make: fn(&Exam, usize) -> Elements,
}

const fn kind(code: &'static str, usual: usize, make: fn(&Exam, usize) -> Elements) -> Kind {
    Kind { code, usual, make }
}

/// What a station can be.
pub const KINDS: [Kind; 6] = [
    kind("CT", 20, image::ct),
    kind("DX", 1, image::dx),
    kind("US", 2, image::us),
    kind("ECG", 1, waveform::ecg),
    kind("XA", 1, image::xa),
    kind("HD", 1, waveform::hd),
];

const OTHER: Kind = kind("OT", 1, image::secondary_capture);

/// The kind for a modality code. Secondary captures for those not made yet.
pub(crate) fn kind_of(code: &str) -> &'static Kind {
    KINDS.iter().find(|k| k.code == code).unwrap_or(&OTHER)
}

/// Waveform storage classes: 1.2.840.10008.5.1.4.1.1.9.*
pub(crate) fn is_waveform(sop_class: &str) -> bool {
    sop_class.starts_with("1.2.840.10008.5.1.4.1.1.9.")
}

/// An item that names something by its code.
pub(crate) fn code(value: &str, scheme: &str, meaning: &str) -> Dataset {
    Dataset::from_element_iter([
        text(tags::CODE_VALUE, VR::SH, value),
        text(tags::CODING_SCHEME_DESIGNATOR, VR::SH, scheme),
        text(tags::CODE_MEANING, VR::LO, meaning),
    ])
}

/// Object `number`, counted from 1, of an exam.
pub(crate) fn object(exam: &Exam, number: usize, sop_instance: &str) -> Dataset {
    let mut object = common(exam, number, sop_instance);
    for element in (kind_of(&exam.modality()).make)(exam, number) {
        object.put(element);
    }
    object
}

/// What every kind of object has: patient, study, series, request and performed procedure step.
fn common(exam: &Exam, number: usize, sop_instance: &str) -> Dataset {
    let item = &exam.item;
    let step = scheduled_step(item);
    let date = |tag: Tag| text(tag, VR::DA, &exam.date);
    let time = |tag: Tag| text(tag, VR::TM, &exam.time);
    let mut object = Dataset::from_element_iter([
        text(tags::SOP_INSTANCE_UID, VR::UI, sop_instance),
        date(tags::STUDY_DATE),
        date(tags::SERIES_DATE),
        date(tags::CONTENT_DATE),
        time(tags::STUDY_TIME),
        time(tags::SERIES_TIME),
        time(tags::CONTENT_TIME),
        copy(item, tags::ACCESSION_NUMBER, VR::SH),
        text(tags::MODALITY, VR::CS, &exam.modality()),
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
        copy(item, tags::PATIENT_NAME, VR::PN),
        copy(item, tags::PATIENT_ID, VR::LO),
        copy(item, tags::PATIENT_BIRTH_DATE, VR::DA),
        copy(item, tags::PATIENT_SEX, VR::CS),
        text(tags::STUDY_INSTANCE_UID, VR::UI, &exam.study_uid),
        text(tags::SERIES_INSTANCE_UID, VR::UI, &exam.series_uid),
        copy_as(item, tags::REQUESTED_PROCEDURE_ID, tags::STUDY_ID, VR::SH),
        text(tags::SERIES_NUMBER, VR::IS, "1"),
        text(tags::INSTANCE_NUMBER, VR::IS, &number.to_string()),
        date(tags::PERFORMED_PROCEDURE_STEP_START_DATE),
        time(tags::PERFORMED_PROCEDURE_STEP_START_TIME),
        text(tags::PERFORMED_PROCEDURE_STEP_ID, VR::SH, &exam.step_id()),
        copy_as(
            &step,
            tags::SCHEDULED_PROCEDURE_STEP_DESCRIPTION,
            tags::PERFORMED_PROCEDURE_STEP_DESCRIPTION,
            VR::LO,
        ),
    ]);
    if exam.told {
        object.put(sequence(
            tags::REFERENCED_PERFORMED_PROCEDURE_STEP_SEQUENCE,
            vec![step_reference(exam)],
        ));
    }
    copy_present(item, &IDENTITY, &mut object);
    copy_present(item, &[tags::REFERENCED_STUDY_SEQUENCE], &mut object);
    // an unscheduled exam has no request to refer to
    let mut request = Dataset::new_empty();
    copy_present(item, &[tags::REQUESTED_PROCEDURE_ID], &mut request);
    copy_present(&step, &[tags::SCHEDULED_PROCEDURE_STEP_ID], &mut request);
    if request.iter().next().is_some() {
        for (from, tag) in [
            (item, tags::REQUESTED_PROCEDURE_ID),
            (&step, tags::SCHEDULED_PROCEDURE_STEP_ID),
        ] {
            request.put(copy(from, tag, VR::SH));
        }
        for (from, tag) in [
            (item, tags::REQUESTED_PROCEDURE_DESCRIPTION),
            (&step, tags::SCHEDULED_PROCEDURE_STEP_DESCRIPTION),
        ] {
            request.put(copy(from, tag, VR::LO));
        }
        copy_present(
            &step,
            &[tags::SCHEDULED_PROTOCOL_CODE_SEQUENCE],
            &mut request,
        );
        object.put(sequence(tags::REQUEST_ATTRIBUTES_SEQUENCE, vec![request]));
    }
    object
}
