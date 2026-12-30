//! The objects that each kind of modality makes: synthetic images, waveforms, documents and
//! reports.

mod document;
mod image;
mod photo;
pub(crate) mod replay;
mod report;
mod scan;
mod waveform;
mod xray;

use dicom_core::{DataElement, Tag, VR};
use dicom_dictionary_std::tags;

use crate::dimse::Dataset;
use crate::mpps::{
    IDENTITY, SIMULATED, copy, copy_as, copy_present, scheduled_step, sequence, step_reference,
    text,
};
use crate::workflow::{Exam, new_uid};

pub(crate) type Elements = Vec<DataElement<Dataset>>;
pub(crate) type Report = fn(&Exam) -> Elements;

pub struct Kind {
    /// The value of Modality (0008,0060).
    pub code: &'static str,
    /// What a person calls it.
    pub name: &'static str,
    /// How many objects an exam has, unless told otherwise. Its report comes on top of them.
    pub usual: usize,
    /// What is particular to object `number` of an exam, counted from 1. Includes its SOP class.
    make: fn(&Exam, usize) -> Elements,
    /// What it says about the exam once it has the images, in a series of its own.
    pub(crate) report: Option<Report>,
}

const fn kind(
    code: &'static str,
    name: &'static str,
    usual: usize,
    make: fn(&Exam, usize) -> Elements,
    report: Option<Report>,
) -> Kind {
    Kind {
        code,
        name,
        usual,
        make,
        report,
    }
}

const DOSE: Option<Report> = Some(report::projection_dose);
const PDF: Option<Report> = Some(document::report);

/// What a station can be.
#[rustfmt::skip]
pub const KINDS: [Kind; 22] = [
    kind("CT", "Computed tomography", 20, xray::ct, Some(report::ct_dose)),
    kind("MR", "Magnetic resonance", 20, scan::mr, None),
    kind("CR", "Computed radiography", 1, xray::cr, None),
    kind("DX", "Digital radiography", 1, xray::dx, DOSE),
    kind("MG", "Mammography", 4, xray::mg, DOSE),
    kind("IO", "Intra-oral radiography", 1, xray::io, None),
    kind("PX", "Panoramic X-ray", 1, xray::px, None),
    kind("RF", "Radiofluoroscopy", 1, xray::rf, DOSE),
    kind("XA", "X-ray angiography", 1, xray::xa, DOSE),
    kind("US", "Ultrasound", 2, scan::us, Some(report::echo)),
    kind("IVUS", "Intravascular ultrasound", 1, scan::ivus, None),
    kind("ECG", "Electrocardiography", 1, waveform::ecg, PDF),
    kind("EPS", "Cardiac electrophysiology", 1, waveform::eps, None),
    kind("HD", "Hemodynamics", 1, waveform::hd, None),
    kind("NM", "Nuclear medicine", 1, scan::nm, None),
    kind("PT", "Positron emission tomography", 20, scan::pt, None),
    kind("ES", "Endoscopy", 1, photo::es, None),
    kind("XC", "Photography", 1, photo::xc, None),
    kind("OP", "Ophthalmic photography", 2, photo::op, None),
    kind("OPT", "Ophthalmic tomography", 2, photo::opt, PDF),
    OTHER,
    kind("DOC", "Documents (PDF)", 1, document::pdf, None),
];

const OTHER: Kind = kind("OT", "Secondary capture", 1, image::secondary_capture, None);

/// The kind for a modality code. Secondary captures for those that are not a kind of their own.
pub fn kind_of(code: &str) -> &'static Kind {
    KINDS.iter().find(|k| k.code == code).unwrap_or(&OTHER)
}

/// Waveforms, presentation states, reports and documents are not images; nor are surfaces, eye
/// measurements and protocols, or the registrations and radiotherapy plans that come with images.
pub(crate) fn is_image(sop_class: &str) -> bool {
    const GROUPS: [&str; 9] = [
        "9.", "11.", "68.", "78.", "79.", "80.", "88.", "104.", "200.",
    ];
    const OTHERS: [&str; 15] = [
        "66", "66.1", "66.2", "66.3", "66.5", "66.6", "67", "77.1.5.3", "481.3", "481.4", "481.5",
        "481.6", "481.7", "481.8", "481.9",
    ];
    let class = sop_class.strip_prefix("1.2.840.10008.5.1.4.1.1.");
    !class.is_some_and(|class| {
        OTHERS.contains(&class) || GROUPS.iter().any(|group| class.starts_with(group))
    })
}

/// An item that names something by its code.
pub(crate) fn code(value: &str, scheme: &str, meaning: &str) -> Dataset {
    Dataset::from_element_iter([
        text(tags::CODE_VALUE, VR::SH, value),
        text(tags::CODING_SCHEME_DESIGNATOR, VR::SH, scheme),
        text(tags::CODE_MEANING, VR::LO, meaning),
    ])
}

/// What the newer kinds of objects want to know of the device.
fn equipment() -> Elements {
    let version = env!("CARGO_PKG_VERSION");
    vec![
        text(tags::MANUFACTURER_MODEL_NAME, VR::LO, "modality-emulator"),
        text(tags::DEVICE_SERIAL_NUMBER, VR::LO, SIMULATED),
        text(tags::SOFTWARE_VERSIONS, VR::LO, version),
    ]
}

fn acquired(exam: &Exam) -> DataElement<Dataset> {
    let moment = format!("{}{}", exam.date, exam.time);
    text(tags::ACQUISITION_DATE_TIME, VR::DT, &moment)
}

/// The clock that the times of an object were read from: that of this computer, by itself.
fn clock() -> Elements {
    vec![
        text(
            tags::SYNCHRONIZATION_FRAME_OF_REFERENCE_UID,
            VR::UI,
            &new_uid(),
        ),
        text(tags::SYNCHRONIZATION_TRIGGER, VR::CS, "NO TRIGGER"),
        text(tags::ACQUISITION_TIME_SYNCHRONIZED, VR::CS, "N"),
    ]
}

/// Object `number`, counted from 1, of an exam.
pub(crate) fn object(exam: &Exam, number: usize, sop_instance: &str) -> Dataset {
    let mut object = common(exam, number, sop_instance);
    let code = exam.modality();
    for element in (kind_of(&code).make)(exam, number) {
        object.put(element);
    }
    if let Some(event) = xray::irradiation_event(exam, &code, number, sop_instance) {
        object.put(text(tags::IRRADIATION_EVENT_UID, VR::UI, &event));
    }
    object
}

/// What `make` says about an exam, in a series of its own.
pub(crate) fn report(exam: &Exam, make: Report, series: &str, sop_instance: &str) -> Dataset {
    let mut object = common(exam, 1, sop_instance);
    let number = exam.series().len() + 1;
    object.put(text(tags::SERIES_INSTANCE_UID, VR::UI, series));
    object.put(text(tags::SERIES_NUMBER, VR::IS, &number.to_string()));
    for element in make(exam) {
        object.put(element);
    }
    if object.get(tags::VALUE_TYPE).is_some() {
        // a structured report refers to the request and the step in its own way
        for tag in [
            tags::REQUEST_ATTRIBUTES_SEQUENCE,
            tags::PERFORMED_PROCEDURE_STEP_START_DATE,
            tags::PERFORMED_PROCEDURE_STEP_START_TIME,
            tags::PERFORMED_PROCEDURE_STEP_ID,
            tags::PERFORMED_PROCEDURE_STEP_DESCRIPTION,
        ] {
            object.remove_element(tag);
        }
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
    copy_present(
        item,
        &[
            tags::REFERENCED_STUDY_SEQUENCE,
            tags::PATIENT_SIZE,
            tags::PATIENT_WEIGHT,
        ],
        &mut object,
    );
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
