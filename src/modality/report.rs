//! Structured reports (DICOM PS3.16, templates 10001 and 10011 for the dose of X-rays and 5200 for
//! echocardiography).

use dicom_core::{DataElement, VR};
use dicom_dictionary_std::{tags, uids};

use super::xray::{
    CT_DOSE_INDEX, CT_PHANTOM, CT_SLICE, Exposure, ct_event, event_of, exposure, is_right,
};
use super::{Elements, clock, code, equipment, kind_of};
use crate::dimse::Dataset;
use crate::mpps::{SIMULATED, copy, sequence, text};
use crate::scu::reference;
use crate::workflow::{Exam, Image};

/// Code, coding scheme and meaning.
type Code = (&'static str, &'static str, &'static str);

fn coded((value, scheme, meaning): Code) -> Dataset {
    code(value, scheme, meaning)
}

/// A node of the report. Its parent contains it, unless told otherwise with `related`.
fn node(kind: &str, name: Code, value: Option<DataElement<Dataset>>) -> Dataset {
    let mut node = Dataset::from_element_iter([
        text(tags::RELATIONSHIP_TYPE, VR::CS, "CONTAINS"),
        text(tags::VALUE_TYPE, VR::CS, kind),
        sequence(tags::CONCEPT_NAME_CODE_SEQUENCE, vec![coded(name)]),
    ]);
    if let Some(value) = value {
        node.put(value);
    }
    node
}

fn related(relationship: &str, mut node: Dataset) -> Dataset {
    node.put(text(tags::RELATIONSHIP_TYPE, VR::CS, relationship));
    node
}

fn with(mut node: Dataset, children: Vec<Dataset>) -> Dataset {
    node.put(sequence(tags::CONTENT_SEQUENCE, children));
    node
}

fn container(name: Code, children: Vec<Dataset>) -> Dataset {
    let separate = text(tags::CONTINUITY_OF_CONTENT, VR::CS, "SEPARATE");
    with(node("CONTAINER", name, Some(separate)), children)
}

fn choice(name: Code, value: Code) -> Dataset {
    let value = sequence(tags::CONCEPT_CODE_SEQUENCE, vec![coded(value)]);
    node("CODE", name, Some(value))
}

fn words(name: Code, value: &str) -> Dataset {
    node("TEXT", name, Some(text(tags::TEXT_VALUE, VR::UT, value)))
}

fn uid(name: Code, value: &str) -> Dataset {
    node("UIDREF", name, Some(text(tags::UID, VR::UI, value)))
}

fn moment(name: Code, exam: &Exam) -> Dataset {
    let value = format!("{}{}", exam.date, exam.time);
    node(
        "DATETIME",
        name,
        Some(text(tags::DATE_TIME, VR::DT, &value)),
    )
}

/// A number with its unit and the name of the unit.
fn number(name: Code, value: f64, (unit, unit_name): (&'static str, &'static str)) -> Dataset {
    let digits = format!("{value:.7}");
    let digits = digits.trim_end_matches('0').trim_end_matches('.');
    let measured = Dataset::from_element_iter([
        sequence(
            tags::MEASUREMENT_UNITS_CODE_SEQUENCE,
            vec![code(unit, "UCUM", unit_name)],
        ),
        text(tags::NUMERIC_VALUE, VR::DS, digits),
    ]);
    let value = sequence(tags::MEASURED_VALUE_SEQUENCE, vec![measured]);
    node("NUM", name, Some(value))
}

const fn same(unit: &'static str) -> (&'static str, &'static str) {
    (unit, unit)
}

const COMMENT: Code = ("121106", "DCM", "Comment");
const EVENT_UID: Code = ("113769", "DCM", "Irradiation Event UID");
const REFERENCE_POINT: Code = ("113780", "DCM", "Reference Point Definition");
const LATERALITY: Code = ("272741003", "SCT", "Laterality");
const TARGET: Code = ("123014", "DCM", "Target Region");
const CHEST: Code = ("816094009", "SCT", "Chest");
const TUBE_VOLTAGE: Code = ("113733", "DCM", "KVP");
const TUBE_CURRENT: Code = ("113734", "DCM", "X-Ray Tube Current");
const EXPOSURE_TIME: Code = ("113824", "DCM", "Exposure Time");
const MGY: (&str, &str) = same("mGy");
const NONE: (&str, &str) = ("1", "no units");

/// The device is the observer: template 1002.
fn observer(exam: &Exam) -> [Dataset; 3] {
    // the program has no identity of its own, so the one for "the emulator" is always the same
    const DEVICE: &str = "2.25.231817093216740985421604352810946523871";
    [
        choice(
            ("121005", "DCM", "Observer Type"),
            ("121007", "DCM", "Device"),
        ),
        uid(("121012", "DCM", "Device Observer UID"), DEVICE),
        words(("121013", "DCM", "Device Observer Name"), &exam.station),
    ]
    .map(|node| related("HAS OBS CONTEXT", node))
}

/// What the total is about: the procedure step if the RIS knows of it, otherwise the study.
fn scope(exam: &Exam) -> Dataset {
    let (what, name, value) = if exam.told {
        (
            ("113016", "DCM", "Performed Procedure Step"),
            ("121126", "DCM", "Performed Procedure Step SOP Instance UID"),
            &exam.step_uid,
        )
    } else {
        (
            ("113014", "DCM", "Study"),
            ("110180", "DCM", "Study Instance UID"),
            &exam.study_uid,
        )
    };
    let scope = choice(("113705", "DCM", "Scope of Accumulation"), what);
    let scope = with(scope, vec![related("HAS PROPERTIES", uid(name, value))]);
    related("HAS OBS CONTEXT", scope)
}

fn procedure(what: Code) -> Dataset {
    let intent = choice(
        ("363703001", "SCT", "Has Intent"),
        ("261004008", "SCT", "Diagnostic Intent"),
    );
    let reported = choice(("121058", "DCM", "Procedure reported"), what);
    let intent = related("HAS CONCEPT MOD", intent);
    related("HAS CONCEPT MOD", with(reported, vec![intent]))
}

fn source_of_dose() -> Dataset {
    choice(
        ("113854", "DCM", "Source of Dose Information"),
        ("113856", "DCM", "Automated Data Collection"),
    )
}

/// The report as an object, from its tree.
fn document(exam: &Exam, class: &str, template: &str, mut tree: Dataset) -> Elements {
    tree.remove_element(tags::RELATIONSHIP_TYPE); // it has no parent
    let mut report = equipment();
    let item = &exam.item;
    let template = Dataset::from_element_iter([
        text(tags::MAPPING_RESOURCE, VR::CS, "DCMR"),
        text(tags::TEMPLATE_IDENTIFIER, VR::CS, template),
    ]);
    let images = exam
        .own_images()
        .map(|i| reference(&i.sop_class, &i.sop_instance));
    let series = Dataset::from_element_iter([
        text(tags::SERIES_INSTANCE_UID, VR::UI, &exam.series_uid),
        sequence(tags::REFERENCED_SOP_SEQUENCE, images.collect()),
    ]);
    let evidence = Dataset::from_element_iter([
        text(tags::STUDY_INSTANCE_UID, VR::UI, &exam.study_uid),
        sequence(tags::REFERENCED_SERIES_SEQUENCE, vec![series]),
    ]);
    report.extend([
        text(tags::SOP_CLASS_UID, VR::UI, class),
        text(tags::MODALITY, VR::CS, "SR"),
        text(tags::COMPLETION_FLAG, VR::CS, "COMPLETE"),
        text(tags::VERIFICATION_FLAG, VR::CS, "UNVERIFIED"),
        DataElement::empty(tags::PERFORMED_PROCEDURE_CODE_SEQUENCE, VR::SQ),
        sequence(tags::CONTENT_TEMPLATE_SEQUENCE, vec![template]),
        sequence(
            tags::CURRENT_REQUESTED_PROCEDURE_EVIDENCE_SEQUENCE,
            vec![evidence],
        ),
    ]);
    if item.get(tags::REQUESTED_PROCEDURE_ID).is_some() {
        let empty = |tag, vr| DataElement::empty(tag, vr);
        let request = Dataset::from_element_iter([
            text(tags::STUDY_INSTANCE_UID, VR::UI, &exam.study_uid),
            copy(item, tags::REFERENCED_STUDY_SEQUENCE, VR::SQ),
            copy(item, tags::ACCESSION_NUMBER, VR::SH),
            empty(tags::PLACER_ORDER_NUMBER_IMAGING_SERVICE_REQUEST, VR::LO),
            empty(tags::FILLER_ORDER_NUMBER_IMAGING_SERVICE_REQUEST, VR::LO),
            copy(item, tags::REQUESTED_PROCEDURE_ID, VR::SH),
            copy(item, tags::REQUESTED_PROCEDURE_DESCRIPTION, VR::LO),
            copy(item, tags::REQUESTED_PROCEDURE_CODE_SEQUENCE, VR::SQ),
        ]);
        report.push(sequence(tags::REFERENCED_REQUEST_SEQUENCE, vec![request]));
    }
    if !exam.told {
        let tag = tags::REFERENCED_PERFORMED_PROCEDURE_STEP_SEQUENCE;
        report.push(DataElement::empty(tag, VR::SQ));
    }
    report.extend(tree);
    report
}

const DOSE_CLASS: &str = uids::X_RAY_RADIATION_DOSE_SR_STORAGE;
const DOSE_REPORT: Code = ("113701", "DCM", "X-Ray Radiation Dose Report");

fn dose_document(exam: &Exam, template: &str, tree: Vec<Dataset>) -> Elements {
    let tree = container(DOSE_REPORT, tree);
    let mut report = document(exam, DOSE_CLASS, template, tree);
    report.extend(clock());
    report
}

/// The dose of a CT exam: template 10011. One spiral for every usual number of slices.
pub(super) fn ct_dose(exam: &Exam) -> Elements {
    let slices = exam.own_images().count();
    let usual = kind_of("CT").usual;
    let scans: Vec<usize> = (0..slices.div_ceil(usual))
        .map(|scan| usual.min(slices - scan * usual))
        .collect();
    let millimetres = |slices: usize| (slices * usize::from(CT_SLICE)) as f64;
    let product = |slices: usize| CT_DOSE_INDEX * millimetres(slices) / 10.0;
    let length_product = ("mGy.cm", "mGy.cm");
    let phantom = || choice(("113835", "DCM", "CTDIw Phantom Type"), CT_PHANTOM);
    let total = container(
        ("113811", "DCM", "CT Accumulated Dose Data"),
        vec![
            number(
                ("113812", "DCM", "Total Number of Irradiation Events"),
                scans.len() as f64,
                ("{events}", "events"),
            ),
            number(
                ("113813", "DCM", "CT Dose Length Product Total"),
                scans.iter().map(|&slices| product(slices)).sum(),
                length_product,
            ),
        ],
    );
    let Exposure {
        kilovolts,
        milliamperes,
        milliseconds,
        ..
    } = exposure("CT").expect("CT uses X-rays");
    const COLLIMATION: f64 = 40.0; // millimetres in one turn, at a pitch of 1
    let turn = f64::from(milliseconds) / 1000.0;
    let acquisition = |(scan, &slices): (usize, &usize)| {
        let source = container(
            ("113831", "DCM", "CT X-Ray Source Parameters"),
            vec![
                words(("113832", "DCM", "Identification of the X-Ray Source"), "A"),
                number(TUBE_VOLTAGE, kilovolts.into(), same("kV")),
                number(
                    ("113833", "DCM", "Maximum X-Ray Tube Current"),
                    milliamperes.into(),
                    same("mA"),
                ),
                number(TUBE_CURRENT, milliamperes.into(), same("mA")),
                number(
                    ("113834", "DCM", "Exposure Time per Rotation"),
                    turn,
                    same("s"),
                ),
            ],
        );
        let length = millimetres(slices);
        let parameters = container(
            ("113822", "DCM", "CT Acquisition Parameters"),
            vec![
                number(EXPOSURE_TIME, length / COLLIMATION * turn, same("s")),
                number(("113825", "DCM", "Scanning Length"), length, same("mm")),
                number(
                    ("113826", "DCM", "Nominal Single Collimation Width"),
                    0.625,
                    same("mm"),
                ),
                number(
                    ("113827", "DCM", "Nominal Total Collimation Width"),
                    COLLIMATION,
                    same("mm"),
                ),
                number(("113828", "DCM", "Pitch Factor"), 1.0, ("{ratio}", "ratio")),
                number(
                    ("113823", "DCM", "Number of X-Ray Sources"),
                    1.0,
                    ("{X-Ray sources}", "X-Ray sources"),
                ),
                source,
            ],
        );
        let dose = container(
            ("113829", "DCM", "CT Dose"),
            vec![
                number(("113830", "DCM", "Mean CTDIvol"), CT_DOSE_INDEX, MGY),
                phantom(),
                number(("113838", "DCM", "DLP"), product(slices), length_product),
            ],
        );
        container(
            ("113819", "DCM", "CT Acquisition"),
            vec![
                choice(TARGET, CHEST),
                choice(
                    ("113820", "DCM", "CT Acquisition Type"),
                    ("116152004", "SCT", "Spiral Acquisition"),
                ),
                uid(EVENT_UID, &ct_event(exam, scan)),
                parameters,
                dose,
            ],
        )
    };
    let mut tree = vec![procedure(("77477000", "SCT", "Computed tomography"))];
    tree.extend(observer(exam));
    tree.extend(
        [
            ("113809", "DCM", "Start of X-Ray Irradiation"),
            ("113810", "DCM", "End of X-Ray Irradiation"),
        ]
        .map(|name| related("HAS OBS CONTEXT", moment(name, exam))),
    );
    tree.extend([scope(exam), total]);
    tree.extend(scans.iter().enumerate().map(acquisition));
    tree.extend([words(COMMENT, SIMULATED), source_of_dose()]);
    dose_document(exam, "10011", tree)
}

const PLANE: Code = ("113764", "DCM", "Acquisition Plane");
const SINGLE_PLANE: Code = ("113622", "DCM", "Single Plane");
const GY: (&str, &str) = same("Gy");
const AREA: (&str, &str) = same("Gy.m2");
/// Average glandular dose of one view of a breast, in mGy.
const GLANDULAR: f64 = 1.5;

/// The dose of a projection: template 10001. Every image is an irradiation of its own.
pub(super) fn projection_dose(exam: &Exam) -> Elements {
    let modality = exam.modality();
    let exposure = exposure(&modality).expect("only what uses X-rays has this report");
    let mammography = modality == "MG";
    let fluoroscopy = modality == "RF";
    let dynamic = fluoroscopy || modality == "XA";
    let images: Vec<&Image> = exam.own_images().collect();
    let plane = || related("HAS CONCEPT MOD", choice(PLANE, SINGLE_PLANE));
    // the totals name the breast, the events only the side: so do their value sets
    let side = |of_total: bool, right: bool| {
        let side = match (of_total, right) {
            (true, true) => ("73056007", "SCT", "Right breast"),
            (true, false) => ("80248007", "SCT", "Left breast"),
            (false, true) => ("24028007", "SCT", "Right"),
            (false, false) => ("7771000", "SCT", "Left"),
        };
        related("HAS CONCEPT MOD", choice(LATERALITY, side))
    };
    let point = || {
        let point = if mammography {
            ("113865", "DCM", "4.2cm above Breast Support Surface")
        } else {
            ("113860", "DCM", "15cm from Isocenter toward Source")
        };
        choice(REFERENCE_POINT, point)
    };
    let count = images.len() as f64;
    let (area_dose, dose) = (exposure.area_dose * count, exposure.dose * count);
    let seconds = f64::from(exposure.milliseconds) / 1000.0 * count;

    let mut total = vec![plane()];
    if dynamic {
        // either all of it is fluoroscopy or none is
        let acquired = if fluoroscopy {
            total.extend([
                number(
                    ("113726", "DCM", "Fluoro Dose Area Product Total"),
                    area_dose,
                    AREA,
                ),
                number(("113728", "DCM", "Fluoro Dose (RP) Total"), dose, GY),
                number(("113730", "DCM", "Total Fluoro Time"), seconds, same("s")),
            ]);
            0.0
        } else {
            1.0
        };
        total.extend([
            number(
                ("113727", "DCM", "Acquisition Dose Area Product Total"),
                area_dose * acquired,
                AREA,
            ),
            number(
                ("113729", "DCM", "Acquisition Dose (RP) Total"),
                dose * acquired,
                GY,
            ),
            number(
                ("113855", "DCM", "Total Acquisition Time"),
                seconds * acquired,
                same("s"),
            ),
        ]);
    }
    if mammography {
        for right in [true, false] {
            let views = (1..=images.len()).filter(|&n| is_right(n) == right).count();
            if views > 0 {
                let name = ("111637", "DCM", "Accumulated Average Glandular Dose");
                let dose = number(name, GLANDULAR * views as f64, MGY);
                total.push(with(dose, vec![side(true, right)]));
            }
        }
    } else {
        total.extend([
            number(
                ("113722", "DCM", "Dose Area Product Total"),
                area_dose,
                AREA,
            ),
            number(("113725", "DCM", "Dose (RP) Total"), dose, GY),
            point(),
        ]);
    }

    let region = match modality.as_str() {
        "MG" => ("76752008", "SCT", "Breast"),
        "RF" => ("32849002", "SCT", "Esophagus"),
        "XA" => ("80891009", "SCT", "Heart"),
        _ => CHEST,
    };
    let irradiation = |(i, image): (usize, &&Image)| {
        let kind = if fluoroscopy {
            ("44491008", "SCT", "Fluoroscopy")
        } else {
            ("113611", "DCM", "Stationary Acquisition")
        };
        let mut target = choice(TARGET, region);
        if mammography {
            target = with(target, vec![side(false, is_right(i + 1))]);
        }
        let mut event = vec![
            plane(),
            uid(EVENT_UID, &event_of(&image.sop_instance)),
            moment(("111526", "DCM", "DateTime Started"), exam),
            choice(("113721", "DCM", "Irradiation Event Type"), kind),
            target,
        ];
        if mammography {
            let entrance = ("111636", "DCM", "Entrance Exposure at RP");
            event.extend([
                number(entrance, exposure.dose * 1000.0, MGY),
                point(),
                number(("111631", "DCM", "Average Glandular Dose"), GLANDULAR, MGY),
            ]);
        } else {
            event.extend([
                number(
                    ("122130", "DCM", "Dose Area Product"),
                    exposure.area_dose,
                    AREA,
                ),
                number(("113738", "DCM", "Dose (RP)"), exposure.dose, GY),
                point(),
            ]);
        }
        if fluoroscopy {
            event.extend([
                choice(
                    ("113732", "DCM", "Fluoro Mode"),
                    ("113631", "DCM", "Pulsed"),
                ),
                number(
                    ("113791", "DCM", "Pulse Rate"),
                    15.0,
                    ("{pulse}/s", "pulse/s"),
                ),
            ]);
        }
        let picture = reference(&image.sop_class, &image.sop_instance);
        let picture = sequence(tags::REFERENCED_SOP_SEQUENCE, vec![picture]);
        event.extend([
            number(
                ("113768", "DCM", "Number of Pulses"),
                exposure.pulses.into(),
                NONE,
            ),
            number(TUBE_VOLTAGE, exposure.kilovolts.into(), same("kV")),
            number(TUBE_CURRENT, exposure.milliamperes.into(), same("mA")),
            number(EXPOSURE_TIME, exposure.milliseconds.into(), same("ms")),
            node("IMAGE", ("113795", "DCM", "Acquired Image"), Some(picture)),
        ]);
        container(("113706", "DCM", "Irradiation Event X-Ray Data"), event)
    };

    let what = if mammography {
        ("71651007", "SCT", "Mammography")
    } else {
        ("113704", "DCM", "Projection X-Ray")
    };
    let mut tree = vec![procedure(what)];
    if !mammography {
        let device = if dynamic {
            (
                "113957",
                "DCM",
                "Fluoroscopy-Guided Projection Radiography System",
            )
        } else {
            ("113958", "DCM", "Integrated Projection Radiography System")
        };
        tree.push(choice(("122142", "DCM", "Acquisition Device Type"), device));
    }
    tree.extend(observer(exam));
    tree.push(scope(exam));
    let accumulated = ("113702", "DCM", "Accumulated X-Ray Dose Data");
    tree.push(container(accumulated, total));
    tree.extend(images.iter().enumerate().map(irradiation));
    tree.extend([words(COMMENT, SIMULATED), source_of_dose()]);
    dose_document(exam, "10001", tree)
}

/// The measurements of a heart: template 5200.
pub(super) fn echo(exam: &Exam) -> Elements {
    const DIASTOLE: f64 = 120.0;
    const SYSTOLE: f64 = 45.0;
    let measurements = container(
        ("125007", "DCM", "Measurement Group"),
        vec![
            related(
                "HAS CONCEPT MOD",
                choice(
                    ("399264008", "SCT", "Image Mode"),
                    ("399064001", "SCT", "2D mode"),
                ),
            ),
            related(
                "HAS CONCEPT MOD",
                words(("125203", "DCM", "Acquisition Protocol"), SIMULATED),
            ),
            number(
                (
                    "29436-3",
                    "LN",
                    "Left Ventricle Internal End Diastolic Dimension",
                ),
                4.8,
                same("cm"),
            ),
            number(
                (
                    "29438-9",
                    "LN",
                    "Left Ventricle Internal Systolic Dimension",
                ),
                3.2,
                same("cm"),
            ),
            number(
                ("18026-5", "LN", "Left Ventricular End Diastolic Volume"),
                DIASTOLE,
                same("ml"),
            ),
            number(
                ("18148-7", "LN", "Left Ventricular End Systolic Volume"),
                SYSTOLE,
                same("ml"),
            ),
            number(
                ("18043-0", "LN", "Left Ventricular Ejection Fraction by US"),
                (DIASTOLE - SYSTOLE) / DIASTOLE * 100.0,
                same("%"),
            ),
        ],
    );
    let site = choice(
        ("363698007", "SCT", "Finding Site"),
        ("87878005", "SCT", "Left Ventricle"),
    );
    let findings = container(
        ("59776-5", "LN", "Findings"),
        vec![related("HAS CONCEPT MOD", site), measurements],
    );
    let mut tree = observer(exam).to_vec();
    tree.push(findings);
    let name = ("125200", "DCM", "Adult Echocardiography Procedure Report");
    let class = uids::COMPREHENSIVE_SR_STORAGE;
    document(exam, class, "5200", container(name, tree))
}

/// So that no unit is written with more digits than DICOM has room for.
#[cfg(test)]
#[test]
fn numbers_fit() {
    for value in [0.0, 1e-5, 62.5, 1.0 / 3.0, 12345.678901234] {
        let node = number(COMMENT, value, NONE);
        let measured = node.get(tags::MEASURED_VALUE_SEQUENCE).unwrap();
        let measured = measured.items().unwrap()[0].clone();
        let digits = measured.get(tags::NUMERIC_VALUE).unwrap();
        let digits = digits.to_str().unwrap();
        assert!(digits.len() <= 16, "{digits}");
        assert!((digits.parse::<f64>().unwrap() - value).abs() < 1e-6);
    }
}
