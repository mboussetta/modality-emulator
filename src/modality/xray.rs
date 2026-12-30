//! Everything that uses X-rays, and what it costs the patient.

use dicom_core::{DataElement, PrimitiveValue, VR};
use dicom_dictionary_std::{tags, uids};

use super::image::{CINE_FRAMES, Format, cine, ellipse, grey, noise};
use super::{Elements, code, kind_of};
use crate::dimse::Dataset;
use crate::mpps::{SIMULATED, sequence, text};
use crate::workflow::Exam;

/// Millimetres from one CT slice to the next.
pub(super) const CT_SLICE: u8 = 5;
/// CTDIvol in mGy.
pub(super) const CT_DOSE_INDEX: f64 = 10.0;
/// What it was measured in.
pub(super) const CT_PHANTOM: (&str, &str, &str) =
    ("113691", "DCM", "IEC 320mm Body CT Dosimetry Phantom");

/// How the X-rays for an image are made, and the dose they give.
pub(super) struct Exposure {
    pub kilovolts: u16,
    pub milliamperes: u16,
    /// Of all pulses together.
    pub milliseconds: u16,
    pub pulses: u16,
    /// Dose area product in Gy.m2.
    pub area_dose: f64,
    /// Dose at the reference point in Gy.
    pub dose: f64,
}

/// `None` for what does not use X-rays.
pub(super) fn exposure(modality: &str) -> Option<Exposure> {
    let (kilovolts, milliamperes, milliseconds, pulses, area_dose, dose) = match modality {
        // one turn of the tube; the dose of CT is measured in another way
        "CT" => (120, 200, 500, 1, 0.0, 0.0),
        "CR" | "DX" => (120, 200, 10, 1, 1e-5, 1e-4),
        "MG" => (28, 100, 800, 1, 3e-5, 5e-3),
        "IO" => (65, 7, 100, 1, 3e-6, 1e-3),
        "PX" => (70, 10, 14000, 1, 1e-5, 1e-3),
        "RF" => (70, 20, 240, 30, 5e-5, 2e-3),
        "XA" => (80, 500, 240, 30, 3e-4, 3e-2),
        _ => return None,
    };
    Some(Exposure {
        kilovolts,
        milliamperes,
        milliseconds,
        pulses,
        area_dose,
        dose,
    })
}

impl Exposure {
    fn elements(&self) -> Elements {
        vec![
            text(tags::KVP, VR::DS, &self.kilovolts.to_string()),
            text(
                tags::X_RAY_TUBE_CURRENT,
                VR::IS,
                &self.milliamperes.to_string(),
            ),
            text(tags::EXPOSURE_TIME, VR::IS, &self.milliseconds.to_string()),
        ]
    }
}

/// The irradiation that image `number` comes from: a whole scan for CT, its own for any other.
pub(super) fn irradiation_event(
    exam: &Exam,
    modality: &str,
    number: usize,
    sop_instance: &str,
) -> Option<String> {
    exposure(modality)?;
    Some(match modality {
        "CT" => ct_event(exam, (number - 1) / kind_of(modality).usual),
        _ => event_of(sop_instance),
    })
}

/// The irradiation of scan `scan` of a CT exam, counted from 0.
pub(super) fn ct_event(exam: &Exam, scan: usize) -> String {
    format!("{}.{}", exam.series_uid, scan + 1)
}

/// The irradiation of an image that has one of its own.
pub(super) fn event_of(sop_instance: &str) -> String {
    format!("{sop_instance}.1")
}

/// One slice of a chest: 5 mm thick, from the feet up, 20 different ones.
pub(super) fn ct(exam: &Exam, number: usize) -> Elements {
    let format = grey(512, 512, 12);
    let level = ((number - 1) % 20) as f32 / 9.5 - 1.0;
    let lung = (1.0 - 0.6 * level * level).sqrt();
    let hounsfield = |x: f32, y: f32| {
        let body = ellipse(x, y, (0.0, 0.0), (0.85, 0.6));
        let lungs = ellipse(x.abs(), y, (0.4, -0.05), (0.28 * lung, 0.42 * lung));
        let grain = noise(x, y, number) * 20.0 - 10.0;
        grain
            + match () {
                _ if body > 1.0 => return -1000.0,
                _ if body > 0.88 => -100.0,
                _ if x.hypot(y - 0.38) < 0.1 => 500.0,
                _ if ellipse(x, y, (0.08, -0.15), (0.17, 0.2)) < 1.0 => 45.0,
                _ if lungs < 1.0 => -850.0,
                _ => 40.0,
            }
    };
    let pixels = format.draw(|x, y| (hounsfield(x, y) + 1024.0) / 4095.0);
    let position = (number as i32 - 1) * i32::from(CT_SLICE);
    let mut image = format.image(uids::CT_IMAGE_STORAGE, "ORIGINAL\\PRIMARY\\AXIAL", pixels);
    image.extend([
        text(tags::BODY_PART_EXAMINED, VR::CS, "CHEST"),
        DataElement::new(tags::CTD_IVOL, VR::FD, PrimitiveValue::from(CT_DOSE_INDEX)),
        sequence(
            tags::CTDI_PHANTOM_TYPE_CODE_SEQUENCE,
            vec![code(CT_PHANTOM.0, CT_PHANTOM.1, CT_PHANTOM.2)],
        ),
        text(tags::PATIENT_POSITION, VR::CS, "HFS"),
        text(tags::ACQUISITION_NUMBER, VR::IS, "1"),
        text(tags::FRAME_OF_REFERENCE_UID, VR::UI, &exam.frame_uid),
        DataElement::empty(tags::POSITION_REFERENCE_INDICATOR, VR::LO),
        text(tags::SLICE_THICKNESS, VR::DS, &CT_SLICE.to_string()),
        text(tags::SLICE_LOCATION, VR::DS, &position.to_string()),
        text(
            tags::IMAGE_POSITION_PATIENT,
            VR::DS,
            &format!("-199.609375\\-199.609375\\{position}"),
        ),
        text(tags::IMAGE_ORIENTATION_PATIENT, VR::DS, "1\\0\\0\\0\\1\\0"),
        text(tags::PIXEL_SPACING, VR::DS, "0.78125\\0.78125"),
        text(tags::RESCALE_INTERCEPT, VR::DS, "-1024"),
        text(tags::RESCALE_SLOPE, VR::DS, "1"),
        text(tags::RESCALE_TYPE, VR::LO, "HU"),
        text(tags::WINDOW_CENTER, VR::DS, "40"),
        text(tags::WINDOW_WIDTH, VR::DS, "400"),
    ]);
    image.extend(exposure("CT").iter().flat_map(Exposure::elements));
    image
}

/// A chest from the front.
fn chest(format: Format) -> Vec<u16> {
    format.draw(|x, y| {
        let lungs = ellipse(x.abs(), y, (0.45, -0.05), (0.3, 0.7));
        let rib = (y * 22.0 + x.abs() * 5.0).sin() > 0.55;
        let tissue = match () {
            _ if ellipse(x, y, (0.0, 0.3), (0.95, 1.4)) > 1.0 => return 0.02,
            _ if x.abs() < 0.1 => 0.78,
            _ if ellipse(x, y, (0.16, 0.35), (0.32, 0.3)) < 1.0 => 0.68,
            _ if lungs < 1.0 => 0.22,
            _ => 0.55,
        };
        tissue + if rib { 0.1 } else { 0.0 } + noise(x, y, 0) * 0.03
    })
}

/// What the images of digital detectors have in common, ready to be looked at.
fn digital(
    modality: &str,
    format: Format,
    sop_class: &str,
    pixels: Vec<u16>,
    region: Dataset,
    millimetres: &str,
) -> Elements {
    let mut image = format.image(sop_class, "ORIGINAL\\PRIMARY\\", pixels);
    image.extend([
        text(tags::PRESENTATION_INTENT_TYPE, VR::CS, "FOR PRESENTATION"),
        sequence(tags::ANATOMIC_REGION_SEQUENCE, vec![region]),
        text(tags::DETECTOR_TYPE, VR::CS, "DIRECT"),
        text(
            tags::IMAGER_PIXEL_SPACING,
            VR::DS,
            &format!("{millimetres}\\{millimetres}"),
        ),
        text(tags::PIXEL_INTENSITY_RELATIONSHIP, VR::CS, "LOG"),
        DataElement::new(
            tags::PIXEL_INTENSITY_RELATIONSHIP_SIGN,
            VR::SS,
            PrimitiveValue::from(-1_i16),
        ),
        text(tags::RESCALE_INTERCEPT, VR::DS, "0"),
        text(tags::RESCALE_SLOPE, VR::DS, "1"),
        text(tags::RESCALE_TYPE, VR::LO, "US"),
        text(tags::PRESENTATION_LUT_SHAPE, VR::CS, "IDENTITY"),
        text(tags::LOSSY_IMAGE_COMPRESSION, VR::CS, "00"),
        // it asks whether the patient can be identified by it
        text(tags::BURNED_IN_ANNOTATION, VR::CS, "NO"),
        text(tags::WINDOW_CENTER, VR::DS, "2048"),
        text(tags::WINDOW_WIDTH, VR::DS, "4096"),
        DataElement::empty(tags::ACQUISITION_CONTEXT_SEQUENCE, VR::SQ),
    ]);
    image.extend(exposure(modality).iter().flat_map(Exposure::elements));
    image
}

/// A chest from the front.
pub(super) fn dx(_: &Exam, _: usize) -> Elements {
    let format = grey(1024, 1280, 12);
    let class = uids::DIGITAL_X_RAY_IMAGE_STORAGE_FOR_PRESENTATION;
    let region = code("816094009", "SCT", "Chest");
    let mut image = digital("DX", format, class, chest(format), region, "0.3");
    image.extend([
        text(tags::BODY_PART_EXAMINED, VR::CS, "CHEST"),
        text(tags::VIEW_POSITION, VR::CS, "PA"),
        sequence(
            tags::VIEW_CODE_SEQUENCE,
            vec![code("272479007", "SCT", "postero-anterior")],
        ),
        text(tags::POSITIONER_TYPE, VR::CS, "COLUMN"),
        text(tags::IMAGE_LATERALITY, VR::CS, "U"),
        text(tags::PATIENT_ORIENTATION, VR::CS, "L\\F"),
    ]);
    image
}

/// The same chest on an imaging plate.
pub(super) fn cr(_: &Exam, _: usize) -> Elements {
    let format = grey(1024, 1280, 10);
    let class = uids::COMPUTED_RADIOGRAPHY_IMAGE_STORAGE;
    let mut image = format.image(class, "ORIGINAL\\PRIMARY", chest(format));
    image.extend([
        text(tags::BODY_PART_EXAMINED, VR::CS, "CHEST"),
        text(tags::VIEW_POSITION, VR::CS, "PA"),
        text(tags::PATIENT_ORIENTATION, VR::CS, "L\\F"),
        text(tags::IMAGER_PIXEL_SPACING, VR::DS, "0.3\\0.3"),
        text(tags::WINDOW_CENTER, VR::DS, "512"),
        text(tags::WINDOW_WIDTH, VR::DS, "1024"),
    ]);
    image.extend(exposure("CR").iter().flat_map(Exposure::elements));
    image
}

/// The breast that view `number` of a mammography shows: `true` for the right one.
pub(super) fn is_right(number: usize) -> bool {
    number % 2 == 1
}

/// The four views of a screening in turn: both breasts from above, then both from the side.
pub(super) fn mg(_: &Exam, number: usize) -> Elements {
    let format = grey(1024, 1280, 12);
    let right = is_right(number);
    let from_above = (number - 1) % 4 < 2;
    let pixels = format.draw(|x, y| {
        // the chest wall is where the two breasts would touch
        let x = if right { 1.0 - x } else { x + 1.0 };
        let sag = if from_above { 0.0 } else { 0.25 };
        let breast = ellipse(x, y, (0.0, sag), (1.45, 0.95));
        let muscle = !from_above && x < 0.55 - (y + 1.25) * 0.4;
        let gland = ellipse(x, y, (0.6, sag), (0.6, 0.5)) + noise(x, y, number) * 0.5;
        match () {
            _ if muscle => 0.75,
            _ if breast > 1.0 => 0.0,
            _ if gland < 1.0 => 0.6 + 0.1 * (x * 17.0).sin() * (y * 23.0).cos(),
            _ => 0.35 * (1.0 - breast * breast) + 0.1,
        }
    });
    let (position, view, orientation) = match (from_above, right) {
        (true, true) => ("CC", ("399162004", "cranio-caudal"), "P\\L"),
        (true, false) => ("CC", ("399162004", "cranio-caudal"), "A\\R"),
        (false, true) => ("MLO", ("399368009", "medio-lateral oblique"), "P\\FL"),
        (false, false) => ("MLO", ("399368009", "medio-lateral oblique"), "A\\FR"),
    };
    let mut view = code(view.0, "SCT", view.1);
    view.put(DataElement::empty(
        tags::VIEW_MODIFIER_CODE_SEQUENCE,
        VR::SQ,
    ));
    let class = uids::DIGITAL_MAMMOGRAPHY_X_RAY_IMAGE_STORAGE_FOR_PRESENTATION;
    let region = code("76752008", "SCT", "Breast");
    let mut image = digital("MG", format, class, pixels, region, "0.2");
    image.extend([
        text(tags::BODY_PART_EXAMINED, VR::CS, "BREAST"),
        text(tags::ORGAN_EXPOSED, VR::CS, "BREAST"),
        text(tags::POSITIONER_TYPE, VR::CS, "MAMMOGRAPHIC"),
        text(
            tags::IMAGE_LATERALITY,
            VR::CS,
            if right { "R" } else { "L" },
        ),
        text(tags::VIEW_POSITION, VR::CS, position),
        text(tags::PATIENT_ORIENTATION, VR::CS, orientation),
        sequence(tags::VIEW_CODE_SEQUENCE, vec![view]),
    ]);
    image
}

/// A tooth with its crown at `y` = 0 and its roots down to 1, `x` from -1 to 1: how dense it is.
fn tooth(x: f32, y: f32) -> Option<f32> {
    let width = if y < 0.4 {
        0.9 - 0.3 * y
    } else {
        0.95 - 0.75 * y
    };
    let canal = x.abs() < 0.12 && y > 0.2;
    (x.abs() < width && (0.0..1.0).contains(&y)).then_some(match () {
        _ if y < 0.15 => 0.95,
        _ if canal => 0.4,
        _ => 0.72,
    })
}

/// Three upper molars.
pub(super) fn io(_: &Exam, _: usize) -> Elements {
    let format = grey(1024, 768, 12);
    let pixels = format.draw(|x, y| {
        let across = (x + 1.2).rem_euclid(0.8) / 0.4 - 1.0;
        let bone = 0.38 + 0.1 * noise(x, y, 0);
        match tooth(across, (0.3 - y) / 1.1) {
            Some(density) => density,
            None if y < 0.05 => bone,
            None => 0.05,
        }
    });
    let class = uids::DIGITAL_INTRA_ORAL_X_RAY_IMAGE_STORAGE_FOR_PRESENTATION;
    let region = code("661005", "SCT", "Jaw region");
    let mut image = digital("IO", format, class, pixels, region, "0.04");
    let molar = "Permanent maxillary right first molar tooth";
    image.extend([
        text(tags::POSITIONER_TYPE, VR::CS, "NONE"),
        text(tags::IMAGE_LATERALITY, VR::CS, "R"),
        text(tags::PATIENT_ORIENTATION, VR::CS, "A\\F"),
        sequence(
            tags::PRIMARY_ANATOMIC_STRUCTURE_SEQUENCE,
            vec![code("865995000", "SCT", molar)],
        ),
    ]);
    image
}

/// Both jaws, unrolled.
pub(super) fn px(_: &Exam, _: usize) -> Elements {
    let format = grey(2048, 1024, 12);
    let pixels = format.draw(|x, y| {
        // the bite is a smile
        let y = y + 0.15 * x * x;
        let across = (x + 2.0).rem_euclid(0.21) / 0.105 - 1.0;
        let teeth = (x.abs() < 1.45)
            .then(|| tooth(across, (y.abs() - 0.02) / 0.42))
            .flatten();
        let jaw = ellipse(x, y, (0.0, 0.0), (1.75, 0.75)) < 1.0;
        let spine = x.abs() > 1.85;
        match (teeth, jaw) {
            (Some(density), _) => density,
            (None, true) => 0.4 + 0.08 * noise(x, y, 0),
            _ if spine => 0.5,
            _ => 0.12,
        }
    });
    let class = uids::DIGITAL_X_RAY_IMAGE_STORAGE_FOR_PRESENTATION;
    let region = code("661005", "SCT", "Jaw region");
    let mut image = digital("PX", format, class, pixels, region, "0.1");
    image.extend([
        text(tags::BODY_PART_EXAMINED, VR::CS, "JAW"),
        text(tags::POSITIONER_TYPE, VR::CS, "PANORAMIC"),
        text(tags::IMAGE_LATERALITY, VR::CS, "B"),
        text(tags::PATIENT_ORIENTATION, VR::CS, "L\\F"),
    ]);
    image
}

/// A swallow of barium on its way down the oesophagus.
pub(super) fn rf(_: &Exam, _: usize) -> Elements {
    let format = grey(512, 512, 8);
    let frame = |frame: usize| {
        let bolus = -1.3 + 2.6 * frame as f32 / CINE_FRAMES as f32;
        format.draw(|x, y| {
            let spine = if (x + 0.25).abs() < 0.2 {
                0.18 + 0.05 * (y * 20.0).sin()
            } else {
                0.0
            };
            let gullet = 0.1 + 0.04 * (y * 3.0).sin();
            let barium = ellipse(x, y, (gullet, bolus), (0.09, 0.35)) < 1.0;
            let coating = (x - gullet).abs() < 0.02 && y < bolus;
            let contrast = match () {
                _ if barium => 0.55,
                _ if coating => 0.25,
                _ => 0.0,
            };
            0.75 - 0.15 * x * x - spine - contrast + noise(x, y, frame) * 0.08
        })
    };
    let pixels = (0..CINE_FRAMES).flat_map(frame).collect();
    let class = uids::X_RAY_RADIOFLUOROSCOPIC_IMAGE_STORAGE;
    let mut image = format.image(class, "ORIGINAL\\PRIMARY\\SINGLE PLANE", pixels);
    image.extend(cine("66.67"));
    image.extend([
        text(tags::BODY_PART_EXAMINED, VR::CS, "ESOPHAGUS"),
        text(tags::RADIATION_SETTING, VR::CS, "SC"),
        text(tags::CONTRAST_BOLUS_AGENT, VR::LO, SIMULATED),
        text(tags::PIXEL_INTENSITY_RELATIONSHIP, VR::CS, "DISP"),
        text(tags::IMAGER_PIXEL_SPACING, VR::DS, "0.5\\0.5"),
        DataElement::empty(tags::PATIENT_ORIENTATION, VR::CS),
    ]);
    image.extend(exposure("RF").iter().flat_map(Exposure::elements));
    image
}

/// A piece of vessel: from, to, when the contrast reaches either end, and its radius.
type Vessel = ((f32, f32), (f32, f32), (f32, f32), f32);

/// A left coronary artery, seen from the front.
const VESSELS: [Vessel; 7] = [
    ((-0.15, -0.6), (0.0, -0.4), (0.0, 0.15), 0.04),
    ((0.0, -0.4), (0.25, 0.0), (0.15, 0.45), 0.032),
    ((0.25, 0.0), (0.3, 0.7), (0.45, 0.9), 0.022),
    ((0.25, 0.0), (0.6, 0.3), (0.45, 0.8), 0.016),
    ((0.0, -0.4), (-0.35, -0.1), (0.15, 0.45), 0.028),
    ((-0.35, -0.1), (-0.4, 0.5), (0.45, 0.85), 0.02),
    ((-0.35, -0.1), (-0.65, 0.2), (0.45, 0.8), 0.015),
];

/// When the contrast reaches this point, from 0 to 1. `None` outside the vessels.
fn arrival(x: f32, y: f32) -> Option<f32> {
    VESSELS.iter().find_map(|&(from, to, time, radius)| {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let along = ((x - from.0) * dx + (y - from.1) * dy) / (dx * dx + dy * dy);
        let along = along.clamp(0.0, 1.0);
        let distance = (x - from.0 - along * dx).hypot(y - from.1 - along * dy);
        (distance < radius).then_some(time.0 + along * (time.1 - time.0))
    })
}

/// A coronary angiogram: contrast flows in and washes out.
pub(super) fn xa(_: &Exam, _: usize) -> Elements {
    let format = grey(512, 512, 8);
    let frame = |frame: usize| {
        let time = frame as f32 / CINE_FRAMES as f32;
        let contrast = (time - 0.6) * 3.0..time * 2.0;
        format.draw(|x, y| {
            let spine = if (x + 0.3).abs() < 0.14 { 0.12 } else { 0.0 };
            let background = 0.78 - 0.2 * (x * x + y * y) - spine;
            let filled = arrival(x, y).is_some_and(|at| contrast.contains(&at));
            background - if filled { 0.4 } else { 0.0 } + noise(x, y, frame) * 0.05
        })
    };
    let pixels = (0..CINE_FRAMES).flat_map(frame).collect();
    let class = uids::X_RAY_ANGIOGRAPHIC_IMAGE_STORAGE;
    let mut image = format.image(class, "ORIGINAL\\PRIMARY\\SINGLE PLANE", pixels);
    image.extend(cine("66.67"));
    image.extend([
        text(tags::BODY_PART_EXAMINED, VR::CS, "HEART"),
        text(tags::RADIATION_SETTING, VR::CS, "GR"),
        text(tags::CONTRAST_BOLUS_AGENT, VR::LO, SIMULATED),
        text(tags::PIXEL_INTENSITY_RELATIONSHIP, VR::CS, "DISP"),
        text(tags::IMAGER_PIXEL_SPACING, VR::DS, "0.3\\0.3"),
        text(tags::POSITIONER_MOTION, VR::CS, "STATIC"),
        text(tags::POSITIONER_PRIMARY_ANGLE, VR::DS, "0"),
        text(tags::POSITIONER_SECONDARY_ANGLE, VR::DS, "0"),
        DataElement::empty(tags::PATIENT_ORIENTATION, VR::CS),
    ]);
    image.extend(exposure("XA").iter().flat_map(Exposure::elements));
    image
}
