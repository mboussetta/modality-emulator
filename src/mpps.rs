//! The data sets that tell a RIS about an exam: Modality Performed Procedure Step (DICOM PS3.4,
//! annex F) and Instance Availability Notification (annex R). Also the helpers that fill objects
//! from a worklist item.

use dicom_core::header::HasLength;
use dicom_core::value::DataSetSequence;
use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_dictionary_std::{tags, uids};

use crate::dimse::Dataset;
use crate::modality::{code, is_image};
use crate::scu::reference;
use crate::workflow::{Exam, Image, ImageState};

pub(crate) fn text(tag: Tag, vr: VR, value: &str) -> DataElement<Dataset> {
    DataElement::new(tag, vr, PrimitiveValue::from(value))
}

pub(crate) fn sequence(tag: Tag, items: Vec<Dataset>) -> DataElement<Dataset> {
    DataElement::new(tag, VR::SQ, DataSetSequence::from(items))
}

/// The element of the worklist item, or an empty one.
pub(crate) fn copy(from: &Dataset, tag: Tag, vr: VR) -> DataElement<Dataset> {
    let element = from.get(tag).cloned();
    element.unwrap_or_else(|| DataElement::empty(tag, vr))
}

/// The value of the worklist item under another tag, or an empty element.
pub(crate) fn copy_as(from: &Dataset, tag: Tag, to: Tag, vr: VR) -> DataElement<Dataset> {
    let element = copy(from, tag, vr);
    // a sequence where text belongs, or the reverse, cannot be encoded
    if (vr == VR::SQ) != (element.vr() == VR::SQ) {
        return DataElement::empty(to, vr);
    }
    DataElement::new(to, vr, element.into_value())
}

/// Copies the elements that have a value, for those that may be left out but not be empty.
pub(crate) fn copy_present(from: &Dataset, tags: &[Tag], to: &mut Dataset) {
    for element in tags.iter().filter_map(|&tag| from.get(tag)) {
        if element
            .items()
            .map_or(!element.is_empty(), |i| !i.is_empty())
        {
            to.put(element.clone());
        }
    }
}

/// The scheduled procedure step within a worklist item.
pub(crate) fn scheduled_step(item: &Dataset) -> Dataset {
    let steps = item.get(tags::SCHEDULED_PROCEDURE_STEP_SEQUENCE);
    let first = steps
        .and_then(|e| e.items())
        .and_then(|items| items.first());
    first.cloned().unwrap_or_else(Dataset::new_empty)
}

/// What the text of a worklist item, and its patient ID, cannot be understood without.
pub(crate) const IDENTITY: [Tag; 2] = [tags::SPECIFIC_CHARACTER_SET, tags::ISSUER_OF_PATIENT_ID];

/// N-CREATE: the exam has started.
pub(crate) fn in_progress(exam: &Exam) -> Dataset {
    let item = &exam.item;
    let step = scheduled_step(item);
    let scheduled = Dataset::from_element_iter([
        copy(item, tags::ACCESSION_NUMBER, VR::SH),
        copy(item, tags::REFERENCED_STUDY_SEQUENCE, VR::SQ),
        text(tags::STUDY_INSTANCE_UID, VR::UI, &exam.study_uid),
        copy(item, tags::REQUESTED_PROCEDURE_DESCRIPTION, VR::LO),
        copy(&step, tags::SCHEDULED_PROCEDURE_STEP_DESCRIPTION, VR::LO),
        copy(&step, tags::SCHEDULED_PROTOCOL_CODE_SEQUENCE, VR::SQ),
        copy(&step, tags::SCHEDULED_PROCEDURE_STEP_ID, VR::SH),
        copy(item, tags::REQUESTED_PROCEDURE_ID, VR::SH),
    ]);
    let empty = |tag, vr| DataElement::empty(tag, vr);
    let mut data = Dataset::from_element_iter([
        text(tags::MODALITY, VR::CS, &exam.modality()),
        copy_as(
            item,
            tags::REQUESTED_PROCEDURE_CODE_SEQUENCE,
            tags::PROCEDURE_CODE_SEQUENCE,
            VR::SQ,
        ),
        copy(item, tags::REFERENCED_PATIENT_SEQUENCE, VR::SQ),
        copy(item, tags::PATIENT_NAME, VR::PN),
        copy(item, tags::PATIENT_ID, VR::LO),
        copy(item, tags::PATIENT_BIRTH_DATE, VR::DA),
        copy(item, tags::PATIENT_SEX, VR::CS),
        copy_as(item, tags::REQUESTED_PROCEDURE_ID, tags::STUDY_ID, VR::SH),
        text(tags::PERFORMED_STATION_AE_TITLE, VR::AE, &exam.station),
        empty(tags::PERFORMED_STATION_NAME, VR::SH),
        empty(tags::PERFORMED_LOCATION, VR::SH),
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
        empty(tags::PERFORMED_PROCEDURE_STEP_END_DATE, VR::DA),
        empty(tags::PERFORMED_PROCEDURE_STEP_END_TIME, VR::TM),
        text(tags::PERFORMED_PROCEDURE_STEP_STATUS, VR::CS, "IN PROGRESS"),
        text(tags::PERFORMED_PROCEDURE_STEP_ID, VR::SH, &exam.step_id()),
        copy_as(
            &step,
            tags::SCHEDULED_PROCEDURE_STEP_DESCRIPTION,
            tags::PERFORMED_PROCEDURE_STEP_DESCRIPTION,
            VR::LO,
        ),
        empty(tags::PERFORMED_PROCEDURE_TYPE_DESCRIPTION, VR::LO),
        copy_as(
            &step,
            tags::SCHEDULED_PROTOCOL_CODE_SEQUENCE,
            tags::PERFORMED_PROTOCOL_CODE_SEQUENCE,
            VR::SQ,
        ),
        sequence(tags::SCHEDULED_STEP_ATTRIBUTES_SEQUENCE, vec![scheduled]),
        // N-SET may only change what is there already
        empty(
            tags::PERFORMED_PROCEDURE_STEP_DISCONTINUATION_REASON_CODE_SEQUENCE,
            VR::SQ,
        ),
        empty(tags::PERFORMED_SERIES_SEQUENCE, VR::SQ),
    ]);
    copy_present(item, &IDENTITY, &mut data);
    data
}

/// N-SET: the exam has ended, one way or the other.
pub(crate) fn ended(exam: &Exam, completed: bool, date: &str, time: &str) -> Dataset {
    let status = if completed {
        "COMPLETED"
    } else {
        "DISCONTINUED"
    };
    let series = |(uid, objects): (&str, Vec<&Image>)| {
        let (images, others): (Vec<&Image>, Vec<&Image>) =
            objects.iter().partition(|i| is_image(&i.sop_class));
        let references = |objects: Vec<&Image>| {
            let objects = objects.iter();
            objects
                .map(|i| reference(&i.sop_class, &i.sop_instance))
                .collect()
        };
        Dataset::from_element_iter([
            DataElement::empty(tags::RETRIEVE_AE_TITLE, VR::AE),
            text(tags::SERIES_DESCRIPTION, VR::LO, SIMULATED),
            DataElement::empty(tags::PERFORMING_PHYSICIAN_NAME, VR::PN),
            DataElement::empty(tags::OPERATORS_NAME, VR::PN),
            sequence(tags::REFERENCED_IMAGE_SEQUENCE, references(images)),
            text(tags::PROTOCOL_NAME, VR::LO, SIMULATED),
            text(tags::SERIES_INSTANCE_UID, VR::UI, uid),
            sequence(
                tags::REFERENCED_NON_IMAGE_COMPOSITE_SOP_INSTANCE_SEQUENCE,
                references(others),
            ),
        ])
    };
    let series = exam.series().into_iter().map(series).collect();
    let mut data = Dataset::from_element_iter([
        text(tags::PERFORMED_PROCEDURE_STEP_END_DATE, VR::DA, date),
        text(tags::PERFORMED_PROCEDURE_STEP_END_TIME, VR::TM, time),
        text(tags::PERFORMED_PROCEDURE_STEP_STATUS, VR::CS, status),
        sequence(tags::PERFORMED_SERIES_SEQUENCE, series),
    ]);
    if !completed {
        // from DICOM PS3.16, CID 9300
        let reason = code("110513", "DCM", "Discontinued for unspecified reason");
        data.put(sequence(
            tags::PERFORMED_PROCEDURE_STEP_DISCONTINUATION_REASON_CODE_SEQUENCE,
            vec![reason],
        ));
    }
    data
}

/// N-CREATE: the archive with this AE title has the objects that are stored.
pub(crate) fn availability(exam: &Exam, archive: &str) -> Dataset {
    let mut steps = Vec::new();
    if exam.told {
        let mut step = step_reference(exam);
        step.put(DataElement::empty(
            tags::PERFORMED_WORKITEM_CODE_SEQUENCE,
            VR::SQ,
        ));
        steps.push(step);
    }
    let available = |image: &&Image| {
        let mut object = reference(&image.sop_class, &image.sop_instance);
        object.put(text(tags::INSTANCE_AVAILABILITY, VR::CS, "ONLINE"));
        object.put(text(tags::RETRIEVE_AE_TITLE, VR::AE, archive));
        object
    };
    let stored = |i: &&&Image| matches!(i.state, ImageState::Stored | ImageState::Committed);
    let series = exam.series().into_iter().filter_map(|(uid, objects)| {
        let objects: Vec<Dataset> = objects.iter().filter(stored).map(available).collect();
        (!objects.is_empty()).then(|| {
            Dataset::from_element_iter([
                text(tags::SERIES_INSTANCE_UID, VR::UI, uid),
                sequence(tags::REFERENCED_SOP_SEQUENCE, objects),
            ])
        })
    });
    Dataset::from_element_iter([
        sequence(tags::REFERENCED_PERFORMED_PROCEDURE_STEP_SEQUENCE, steps),
        text(tags::STUDY_INSTANCE_UID, VR::UI, &exam.study_uid),
        sequence(tags::REFERENCED_SERIES_SEQUENCE, series.collect()),
    ])
}

/// Says so in everything that has room for it.
pub(crate) const SIMULATED: &str = "SIMULATED";

/// The reference from an image to its performed procedure step.
pub(crate) fn step_reference(exam: &Exam) -> Dataset {
    reference(uids::MODALITY_PERFORMED_PROCEDURE_STEP, &exam.step_uid)
}
