//! Slices and scans without X-rays: magnetic resonance, nuclear medicine and ultrasound.

use std::f32::consts::{PI, TAU};

use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_dictionary_std::{tags, uids};

use super::image::{CINE_FRAMES, Format, cine, ellipse, grey, noise, short, shorts};
use super::{Elements, acquired, clock, code, kind_of};
use crate::dimse::Dataset;
use crate::mpps::{SIMULATED, sequence, text};
use crate::workflow::Exam;

/// Where slice `number` of a volume is, for square slices this many millimetres apart, from the
/// feet up.
fn place(exam: &Exam, number: usize, format: Format, pixel: f32, apart: i32) -> Elements {
    let corner = (1.0 - format.width as f32) * pixel / 2.0;
    let height = (number as i32 - 1) * apart;
    vec![
        text(tags::FRAME_OF_REFERENCE_UID, VR::UI, &exam.frame_uid),
        DataElement::empty(tags::POSITION_REFERENCE_INDICATOR, VR::LO),
        text(tags::SLICE_THICKNESS, VR::DS, &apart.to_string()),
        text(tags::SLICE_LOCATION, VR::DS, &height.to_string()),
        text(
            tags::IMAGE_POSITION_PATIENT,
            VR::DS,
            &format!("{corner}\\{corner}\\{height}"),
        ),
        text(tags::IMAGE_ORIENTATION_PATIENT, VR::DS, "1\\0\\0\\0\\1\\0"),
        text(tags::PIXEL_SPACING, VR::DS, &format!("{pixel}\\{pixel}")),
    ]
}

/// How far up the volume slice `number` is, from -1 to 1. Starts anew after the usual number.
fn level(modality: &str, number: usize) -> f32 {
    let usual = kind_of(modality).usual;
    ((number - 1) % usual) as f32 * 2.0 / (usual - 1) as f32 - 1.0
}

/// One slice of a head, T2-weighted: 5 mm thick, from the feet up, 20 different ones.
pub(super) fn mr(exam: &Exam, number: usize) -> Elements {
    let format = grey(256, 256, 12);
    let level = level("MR", number);
    let size = (1.0 - 0.75 * level * level).sqrt();
    let pixels = format.draw(|x, y| {
        let head = ellipse(x, y, (0.0, 0.0), (0.68 * size, 0.85 * size));
        let folds = (x * 38.0 + (y * 21.0).sin() * 2.0).sin() * (y * 33.0).cos();
        let ventricle = ellipse(x.abs(), y, (0.1, -0.05), (0.07, 0.28)) < 1.0;
        let grain = 0.02 * noise(x, y, number);
        grain
            + match () {
                _ if head > 1.0 => 0.0,
                _ if head > 0.92 => 0.5,  // skin
                _ if head > 0.82 => 0.04, // skull
                _ if head > 0.76 => 0.75, // fluid
                _ if ventricle && level.abs() < 0.5 => 0.8,
                _ if head > 0.5 && folds > 0.2 => 0.42,
                _ => 0.28,
            }
    });
    let mut image = format.image(uids::MR_IMAGE_STORAGE, "ORIGINAL\\PRIMARY\\OTHER", pixels);
    image.extend(place(exam, number, format, 0.9375, 5));
    image.extend([
        text(tags::BODY_PART_EXAMINED, VR::CS, "HEAD"),
        text(tags::PATIENT_POSITION, VR::CS, "HFS"),
        text(tags::SCANNING_SEQUENCE, VR::CS, "SE"),
        text(tags::SEQUENCE_VARIANT, VR::CS, "SK"),
        DataElement::empty(tags::SCAN_OPTIONS, VR::CS),
        text(tags::MR_ACQUISITION_TYPE, VR::CS, "2D"),
        text(tags::REPETITION_TIME, VR::DS, "4000"),
        text(tags::ECHO_TIME, VR::DS, "100"),
        text(tags::ECHO_TRAIN_LENGTH, VR::IS, "16"),
        text(tags::MAGNETIC_FIELD_STRENGTH, VR::DS, "1.5"),
        text(tags::FLIP_ANGLE, VR::DS, "90"),
        text(tags::ACQUISITION_NUMBER, VR::IS, "1"),
        text(tags::WINDOW_CENTER, VR::DS, "1700"),
        text(tags::WINDOW_WIDTH, VR::DS, "3400"),
    ]);
    image
}

/// How much of a tracer the body holds, seen from the front: 0 outside, 1 for hot spots.
fn skeleton(x: f32, y: f32, seed: usize) -> f32 {
    let limb = |from: f32, to: f32, at: f32, width: f32| {
        (from..to).contains(&y) && (x.abs() - at).abs() < width
    };
    let head = ellipse(x, y, (0.0, -0.82), (0.1, 0.13)) < 1.0;
    let ribs = ellipse(x, y, (0.0, -0.4), (0.22, 0.27)) < 1.0 && (y * 70.0).sin() > 0.1;
    let pelvis = ellipse(x, y, (0.0, 0.0), (0.2, 0.1)) < 1.0;
    let spine = (-0.7..0.0).contains(&y) && x.abs() < 0.035;
    let limbs = limb(-0.62, 0.1, 0.32, 0.025) || limb(0.05, 0.95, 0.12, 0.035);
    let flesh = ellipse(x, y, (0.0, -0.3), (0.32, 0.45)) < 1.0 || limb(0.0, 0.97, 0.13, 0.08);
    let level = match () {
        _ if spine || pelvis => 0.75,
        _ if head || ribs || limbs => 0.5,
        _ if flesh => 0.12,
        _ => 0.01,
    };
    level * (0.5 + noise(x, y, seed))
}

/// The whole skeleton from the front and from behind, one frame each.
pub(super) fn nm(_: &Exam, number: usize) -> Elements {
    let format = grey(256, 1024, 16);
    // the shorter side is the unit: four of them make the height
    let frame = |view: usize| {
        let turn = if view == 0 { 1.0 } else { -1.0 };
        let seed = number * 2 + view;
        format.draw(move |x, y| {
            let bladder = view == 0 && ellipse(x, y, (0.0, 0.25), (0.15, 0.15)) < 1.0;
            // counts, far fewer than the pixels have room for
            let counts = skeleton(turn * x * 0.45, y * 0.25, seed);
            (if bladder { 1.0 } else { counts }) * 200.0 / 65535.0
        })
    };
    let pixels: Vec<u16> = (0..2).flat_map(frame).collect();
    let counts: u32 = pixels.iter().map(|&p| u32::from(p)).sum();
    let class = uids::NUCLEAR_MEDICINE_IMAGE_STORAGE;
    let mut image = format.image(class, "ORIGINAL\\PRIMARY\\WHOLE BODY\\EMISSION", pixels);
    let detector = |view: Dataset, orientation: &str| {
        Dataset::from_element_iter([
            text(tags::COLLIMATOR_TYPE, VR::CS, "PARA"),
            text(tags::FOCAL_DISTANCE, VR::IS, "0"),
            text(tags::IMAGE_ORIENTATION_PATIENT, VR::DS, orientation),
            DataElement::empty(tags::IMAGE_POSITION_PATIENT, VR::DS),
            sequence(tags::VIEW_CODE_SEQUENCE, vec![view]),
        ])
    };
    let window = Dataset::from_element_iter([
        text(tags::ENERGY_WINDOW_NAME, VR::SH, "Tc-99m"),
        sequence(
            tags::ENERGY_WINDOW_RANGE_SEQUENCE,
            vec![Dataset::from_element_iter([
                text(tags::ENERGY_WINDOW_LOWER_LIMIT, VR::DS, "126"),
                text(tags::ENERGY_WINDOW_UPPER_LIMIT, VR::DS, "154"),
            ])],
        ),
    ]);
    let tracer = Dataset::from_element_iter([
        sequence(
            tags::RADIONUCLIDE_CODE_SEQUENCE,
            vec![code("72454006", "SCT", "^99m^Technetium")],
        ),
        sequence(
            tags::RADIOPHARMACEUTICAL_CODE_SEQUENCE,
            vec![code("96390006", "SCT", "Technetium Tc^99m^ medronate")],
        ),
        text(tags::RADIOPHARMACEUTICAL, VR::LO, SIMULATED),
        text(tags::RADIONUCLIDE_TOTAL_DOSE, VR::DS, "600"),
    ]);
    let pointer = [tags::ENERGY_WINDOW_VECTOR, tags::DETECTOR_VECTOR];
    image.extend([
        text(tags::NUMBER_OF_FRAMES, VR::IS, "2"),
        DataElement::new(
            tags::FRAME_INCREMENT_POINTER,
            VR::AT,
            PrimitiveValue::Tags(pointer.into_iter().collect()),
        ),
        shorts(tags::ENERGY_WINDOW_VECTOR, &[1, 1]),
        short(tags::NUMBER_OF_ENERGY_WINDOWS, 1),
        shorts(tags::DETECTOR_VECTOR, &[1, 2]),
        short(tags::NUMBER_OF_DETECTORS, 2),
        text(tags::PIXEL_SPACING, VR::DS, "2\\2"),
        text(tags::COUNTS_ACCUMULATED, VR::IS, &counts.to_string()),
        text(tags::SCAN_VELOCITY, VR::DS, "2.5"),
        text(tags::SCAN_LENGTH, VR::IS, "2048"),
        text(tags::WHOLE_BODY_TECHNIQUE, VR::CS, "1PS"),
        text(tags::ACTUAL_FRAME_DURATION, VR::IS, "819200"), // the length at that velocity
        text(tags::BODY_PART_EXAMINED, VR::CS, "WHOLEBODY"),
        sequence(tags::ENERGY_WINDOW_INFORMATION_SEQUENCE, vec![window]),
        sequence(tags::RADIOPHARMACEUTICAL_INFORMATION_SEQUENCE, vec![tracer]),
        sequence(
            tags::DETECTOR_INFORMATION_SEQUENCE,
            vec![
                detector(
                    code("399321004", "SCT", "Anterior projection"),
                    "1\\0\\0\\0\\0\\-1",
                ),
                detector(
                    code("399001007", "SCT", "Posterior projection"),
                    "-1\\0\\0\\0\\0\\-1",
                ),
            ],
        ),
        DataElement::empty(tags::PATIENT_ORIENTATION, VR::CS),
        text(tags::WINDOW_CENTER, VR::DS, "100"),
        text(tags::WINDOW_WIDTH, VR::DS, "200"),
        lying(),
        headfirst(),
    ]);
    image
}

fn lying() -> DataElement<Dataset> {
    let mut lying = code("102538003", "SCT", "recumbent");
    let supine = code("40199007", "SCT", "supine");
    lying.put(sequence(
        tags::PATIENT_ORIENTATION_MODIFIER_CODE_SEQUENCE,
        vec![supine],
    ));
    sequence(tags::PATIENT_ORIENTATION_CODE_SEQUENCE, vec![lying])
}

fn headfirst() -> DataElement<Dataset> {
    sequence(
        tags::PATIENT_GANTRY_RELATIONSHIP_CODE_SEQUENCE,
        vec![code("102540008", "SCT", "headfirst")],
    )
}

/// One slice of a trunk after FDG, with a warm spot: 5 mm thick, from the feet up, 20 different
/// ones.
pub(super) fn pt(exam: &Exam, number: usize) -> Elements {
    let format = grey(128, 128, 16);
    let level = level("PT", number);
    // becquerels per millilitre
    let activity = |x: f32, y: f32| {
        let body = ellipse(x, y, (0.0, 0.0), (0.75, 0.5));
        let heart = ellipse(x, y, (0.15, -0.12), (0.2, 0.18));
        let spot = (x + 0.35).hypot(y) < 0.09 * (1.0 - (level - 0.3).abs() * 2.0);
        let level = match () {
            _ if spot => 25000.0,
            _ if (0.4..1.0).contains(&heart) && level < 0.2 => 18000.0,
            _ if ellipse(x.abs(), y, (0.38, 0.0), (0.22, 0.32)) < 1.0 => 1500.0,
            _ if body < 1.0 => 5000.0,
            _ => 100.0,
        };
        level * (0.8 + 0.4 * noise(x, y, number))
    };
    let pixels = format.draw(|x, y| activity(x, y) / 65535.0);
    let class = uids::POSITRON_EMISSION_TOMOGRAPHY_IMAGE_STORAGE;
    let mut image = format.image(class, "ORIGINAL\\PRIMARY", pixels);
    let usual = kind_of("PT").usual;
    let tracer = Dataset::from_element_iter([
        sequence(
            tags::RADIONUCLIDE_CODE_SEQUENCE,
            vec![code("77004003", "SCT", "^18^Fluorine")],
        ),
        sequence(
            tags::RADIOPHARMACEUTICAL_CODE_SEQUENCE,
            vec![code("35321007", "SCT", "Fluorodeoxyglucose F^18^")],
        ),
        text(tags::RADIOPHARMACEUTICAL, VR::LO, SIMULATED),
        // what a viewer needs for uptake values, together with the weight of the patient
        text(tags::RADIOPHARMACEUTICAL_START_TIME, VR::TM, &exam.time),
        text(
            tags::RADIOPHARMACEUTICAL_START_DATE_TIME,
            VR::DT,
            &format!("{}{}", exam.date, exam.time),
        ),
        text(tags::RADIONUCLIDE_TOTAL_DOSE, VR::DS, "350000000"),
        text(tags::RADIONUCLIDE_HALF_LIFE, VR::DS, "6586.2"),
        text(tags::RADIONUCLIDE_POSITRON_FRACTION, VR::DS, "0.967"),
    ]);
    image.extend(place(exam, number, format, 4.0, 5));
    image.extend([
        text(tags::BODY_PART_EXAMINED, VR::CS, "CHEST"),
        text(tags::UNITS, VR::CS, "BQML"),
        text(tags::COUNTS_SOURCE, VR::CS, "EMISSION"),
        text(tags::SERIES_TYPE, VR::CS, "STATIC\\IMAGE"),
        short(tags::NUMBER_OF_SLICES, usual.max(number) as u16),
        short(tags::IMAGE_INDEX, number as u16),
        text(tags::CORRECTED_IMAGE, VR::CS, "DECY\\ATTN\\SCAT\\DTIM"),
        text(tags::DECAY_CORRECTION, VR::CS, "START"),
        text(tags::DECAY_FACTOR, VR::DS, "1"),
        text(tags::COLLIMATOR_TYPE, VR::CS, "NONE"),
        text(tags::RANDOMS_CORRECTION_METHOD, VR::CS, "DLYD"),
        text(tags::ATTENUATION_CORRECTION_METHOD, VR::LO, SIMULATED),
        text(tags::SCATTER_CORRECTION_METHOD, VR::LO, SIMULATED),
        text(tags::RESCALE_INTERCEPT, VR::DS, "0"),
        text(tags::RESCALE_SLOPE, VR::DS, "1"),
        text(tags::FRAME_REFERENCE_TIME, VR::DS, "60000"),
        text(tags::ACTUAL_FRAME_DURATION, VR::IS, "120000"),
        text(tags::ACQUISITION_DATE, VR::DA, &exam.date),
        text(tags::ACQUISITION_TIME, VR::TM, &exam.time),
        text(tags::WINDOW_CENTER, VR::DS, "10000"),
        text(tags::WINDOW_WIDTH, VR::DS, "20000"),
        sequence(tags::RADIOPHARMACEUTICAL_INFORMATION_SEQUENCE, vec![tracer]),
        lying(),
        headfirst(),
    ]);
    image
}

/// What lets a viewer measure on an ultrasound image.
fn region(format: Format, centimetres: f64) -> DataElement<Dataset> {
    let long = |tag, value: u32| DataElement::new(tag, VR::UL, PrimitiveValue::from(value));
    let double = |tag: Tag, value: f64| DataElement::new(tag, VR::FD, PrimitiveValue::from(value));
    let region = Dataset::from_element_iter([
        short(tags::REGION_SPATIAL_FORMAT, 1),
        short(tags::REGION_DATA_TYPE, 1),
        long(tags::REGION_FLAGS, 0),
        long(tags::REGION_LOCATION_MIN_X0, 0),
        long(tags::REGION_LOCATION_MIN_Y0, 0),
        long(tags::REGION_LOCATION_MAX_X1, format.width as u32 - 1),
        long(tags::REGION_LOCATION_MAX_Y1, format.height as u32 - 1),
        short(tags::PHYSICAL_UNITS_X_DIRECTION, 3), // centimetres
        short(tags::PHYSICAL_UNITS_Y_DIRECTION, 3),
        double(tags::PHYSICAL_DELTA_X, centimetres),
        double(tags::PHYSICAL_DELTA_Y, centimetres),
    ]);
    sequence(tags::SEQUENCE_OF_ULTRASOUND_REGIONS, vec![region])
}

/// A beating heart chamber: a still image, then a cine of one beat, and so on in turn.
pub(super) fn us(_: &Exam, number: usize) -> Elements {
    let format = grey(640, 480, 8);
    let frame = |frame: usize| {
        let beat = (PI * frame as f32 / CINE_FRAMES as f32).sin();
        let size = 1.0 - 0.25 * beat * beat;
        format.draw(|x, y| {
            let depth = y + 0.95;
            let distance = x.hypot(depth);
            if x.abs() > depth * 0.9 || !(0.06..1.85).contains(&distance) {
                return 0.0;
            }
            let chamber = ellipse(x, y, (0.0, 0.0), (0.3 * size, 0.5 * size));
            let echo = match () {
                _ if chamber < 1.0 => 0.06,
                _ if chamber < 1.6 => 0.8,
                _ => 0.45 - distance * 0.12,
            };
            echo * (0.5 + 0.5 * noise(x, y, frame))
        })
    };
    let kind = "ORIGINAL\\PRIMARY\\TTE\\0001"; // a transthoracic echo, two-dimensional
    let mut image = if number % 2 == 1 {
        format.image(uids::ULTRASOUND_IMAGE_STORAGE, kind, frame(0))
    } else {
        let class = uids::ULTRASOUND_MULTI_FRAME_IMAGE_STORAGE;
        let mut image = format.image(class, kind, (0..CINE_FRAMES).flat_map(frame).collect());
        image.extend(cine("33.33"));
        image
    };
    image.extend([
        region(format, 0.04),
        text(tags::BODY_PART_EXAMINED, VR::CS, "HEART"),
        DataElement::empty(tags::PATIENT_ORIENTATION, VR::CS),
    ]);
    image
}

/// A catheter pulled back through a coronary artery that is narrow halfway.
pub(super) fn ivus(exam: &Exam, _: usize) -> Elements {
    let format = grey(480, 480, 8);
    let frame = |frame: usize| {
        let along = frame as f32 / CINE_FRAMES as f32;
        let plaque = (along * PI).sin() * 0.28;
        format.draw(|x, y| {
            let distance = x.hypot(y);
            let angle = y.atan2(x) + along;
            // the plaque is thicker on one side
            let lumen = 0.55 - plaque * (0.6 + 0.4 * angle.cos());
            let calcium = (angle.rem_euclid(TAU) - 1.0).abs() < 0.3 && plaque > 0.15;
            let echo = match distance {
                d if d < 0.1 => 0.0, // the catheter
                d if d < 0.13 => 0.9,
                d if d < lumen => 0.08,
                d if d < lumen + 0.04 => 0.75,
                _ if calcium => 0.02, // its shadow
                d if d < 0.62 => 0.35,
                d if d < 0.68 => 0.1,
                d if d < 1.0 => 0.6 - 0.35 * d,
                _ => return 0.0,
            };
            echo * (0.5 + 0.5 * noise(x, y, frame))
        })
    };
    let pixels = (0..CINE_FRAMES).flat_map(frame).collect();
    let class = uids::ULTRASOUND_MULTI_FRAME_IMAGE_STORAGE;
    let mut image = format.image(class, "ORIGINAL\\PRIMARY\\INTRAVASCULAR", pixels);
    image.extend(cine("33.33"));
    image.extend([
        region(format, 0.002),
        text(tags::BODY_PART_EXAMINED, VR::CS, "HEART"),
        text(tags::IVUS_ACQUISITION, VR::CS, "MOTOR_PULLBACK"),
        text(tags::IVUS_PULLBACK_RATE, VR::DS, "0.5"),
        text(tags::IVUS_PULLBACK_START_FRAME_NUMBER, VR::IS, "1"),
        text(
            tags::IVUS_PULLBACK_STOP_FRAME_NUMBER,
            VR::IS,
            &CINE_FRAMES.to_string(),
        ),
        acquired(exam),
        DataElement::empty(tags::PATIENT_ORIENTATION, VR::CS),
    ]);
    image.extend(clock());
    image
}
