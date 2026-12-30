//! Pictures made with light.

use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_dictionary_std::{tags, uids};

use super::image::{colour, ellipse, grey, noise, short};
use super::{Elements, acquired, clock, code, equipment};
use crate::dimse::Dataset;
use crate::mpps::{sequence, text};
use crate::workflow::{Exam, new_uid};

/// Between two colours, by how much of the second.
fn blend(from: [f32; 3], to: [f32; 3], share: f32) -> [f32; 3] {
    let share = share.clamp(0.0, 1.0);
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * share)
}

/// Looking down a bowel with a polyp.
pub(super) fn es(_: &Exam, number: usize) -> Elements {
    let format = colour(640, 480);
    let pixels = format.paint(|x, y| {
        let (dx, dy) = (x - 0.1, y + 0.1);
        let depth = dx.hypot(dy);
        if x.hypot(y) > 0.98 {
            return [0.0; 3]; // the round view of the endoscope
        }
        let folds = (depth.max(0.02).ln() * 9.0 + (dy.atan2(dx) * 3.0).sin() * 0.6).sin();
        let light = (depth * 1.3).min(1.0) * (0.85 + 0.15 * folds) + 0.03 * noise(x, y, number);
        let wall = blend([0.25, 0.05, 0.04], [0.95, 0.55, 0.45], light);
        let polyp = ellipse(x, y, (-0.45, 0.2), (0.2, 0.17));
        blend([1.0, 0.45, 0.4], wall, polyp * 4.0 - 3.0)
    });
    let class = uids::VL_ENDOSCOPIC_IMAGE_STORAGE;
    let mut image = format.image(class, "ORIGINAL\\PRIMARY", pixels);
    image.extend([
        text(tags::BODY_PART_EXAMINED, VR::CS, "COLON"),
        sequence(
            tags::ANATOMIC_REGION_SEQUENCE,
            vec![code("71854001", "SCT", "Colon")],
        ),
    ]);
    image.extend(visible_light());
    image
}

/// A mole on the skin.
pub(super) fn xc(_: &Exam, number: usize) -> Elements {
    let format = colour(800, 600);
    let pixels = format.paint(|x, y| {
        let grain = noise((x * 60.0).floor(), (y * 60.0).floor(), number);
        let skin = blend([0.87, 0.68, 0.56], [0.93, 0.76, 0.65], grain);
        let edge = 0.03 * (y.atan2(x) * 7.0).sin();
        let mole = (x.hypot(y * 1.15) + edge) / 0.3;
        let brown = blend([0.22, 0.12, 0.08], [0.45, 0.27, 0.18], grain);
        blend(brown, skin, mole * 6.0 - 5.0)
    });
    let class = uids::VL_PHOTOGRAPHIC_IMAGE_STORAGE;
    let mut image = format.image(class, "ORIGINAL\\PRIMARY", pixels);
    image.extend([
        text(tags::BODY_PART_EXAMINED, VR::CS, "BACK"),
        sequence(
            tags::ANATOMIC_REGION_SEQUENCE,
            vec![code("77568009", "SCT", "Back")],
        ),
    ]);
    image.extend(visible_light());
    image
}

fn visible_light() -> Elements {
    vec![
        text(tags::LOSSY_IMAGE_COMPRESSION, VR::CS, "00"),
        DataElement::empty(tags::PATIENT_ORIENTATION, VR::CS),
        DataElement::empty(tags::ACQUISITION_CONTEXT_SEQUENCE, VR::SQ),
    ]
}

/// The eye that image `number` shows: the right one first.
fn eye(number: usize) -> &'static str {
    if number % 2 == 1 { "R" } else { "L" }
}

/// The back of an eye.
pub(super) fn op(exam: &Exam, number: usize) -> Elements {
    let format = colour(1024, 1024);
    let eye = eye(number);
    // the optic disc is on the side of the nose, which is to the right in a right eye
    let nose = if eye == "R" { 1.0 } else { -1.0 };
    let pixels = format.paint(|x, y| {
        let distance = x.hypot(y);
        if distance > 0.95 {
            return [0.0; 3];
        }
        let (dx, dy) = (x * nose - 0.4, y);
        let grain = 0.05 * noise(x, y, number);
        let retina = blend(
            [0.80 + grain, 0.36, 0.14],
            [0.45, 0.14, 0.05],
            distance * distance,
        );
        let macula = blend([0.45, 0.14, 0.05], retina, (x * nose + 0.15).hypot(y) * 5.0);
        // the vessels leave the disc up and down, then bend around the macula
        let bend = 0.75 * (1.0 - (-dx.abs() * 2.2).exp());
        let width = 0.02 / (1.0 + dx.abs() * 1.5);
        let vessel = [1.0, 0.45]
            .iter()
            .any(|share| (dy.abs() - bend * share - 0.02).abs() < width * share);
        let background = if vessel { [0.42, 0.06, 0.04] } else { macula };
        blend([1.0, 0.85, 0.55], background, dx.hypot(dy) * 9.0 - 0.6)
    });
    let class = uids::OPHTHALMIC_PHOTOGRAPHY8_BIT_IMAGE_STORAGE;
    let mut image = format.image(class, "ORIGINAL\\PRIMARY", pixels);
    let empty = |tag| DataElement::empty(tag, VR::SQ);
    image.extend([
        acquired(exam),
        text(tags::IMAGE_LATERALITY, VR::CS, eye),
        text(tags::BODY_PART_EXAMINED, VR::CS, "EYE"),
        sequence(
            tags::ANATOMIC_REGION_SEQUENCE,
            vec![code("81745001", "SCT", "Eye")],
        ),
        sequence(
            tags::PRIMARY_ANATOMIC_STRUCTURE_SEQUENCE,
            vec![code("5665001", "SCT", "Retina")],
        ),
        sequence(
            tags::ACQUISITION_DEVICE_TYPE_CODE_SEQUENCE,
            vec![code("409898007", "SCT", "Fundus Camera")],
        ),
        empty(tags::ILLUMINATION_TYPE_CODE_SEQUENCE),
        empty(tags::LIGHT_PATH_FILTER_TYPE_STACK_CODE_SEQUENCE),
        empty(tags::IMAGE_PATH_FILTER_TYPE_STACK_CODE_SEQUENCE),
        empty(tags::LENSES_CODE_SEQUENCE),
        DataElement::empty(tags::PATIENT_EYE_MOVEMENT_COMMANDED, VR::CS),
        DataElement::empty(tags::EMMETROPIC_MAGNIFICATION, VR::FL),
        DataElement::empty(tags::INTRA_OCULAR_PRESSURE, VR::FL),
        DataElement::empty(tags::PUPIL_DILATED, VR::CS),
        number_element(tags::HORIZONTAL_FIELD_OF_VIEW, 45.0),
        empty(tags::REFRACTIVE_STATE_SEQUENCE),
        text(tags::DETECTOR_TYPE, VR::CS, "CMOS"),
        text(tags::PIXEL_SPACING, VR::DS, "0.0125\\0.0125"),
        // one picture, in a class that allows for more
        text(tags::NUMBER_OF_FRAMES, VR::IS, "1"),
        text(tags::FRAME_TIME, VR::DS, "0"),
        pointer(tags::FRAME_INCREMENT_POINTER, tags::FRAME_TIME),
        // it asks whether the patient can be identified by it
        text(tags::BURNED_IN_ANNOTATION, VR::CS, "NO"),
    ]);
    image.extend(visible_light());
    image.extend(clock());
    image
}

fn pointer(tag: Tag, to: Tag) -> DataElement<Dataset> {
    DataElement::new(tag, VR::AT, PrimitiveValue::from(to))
}

fn number_element(tag: Tag, value: f32) -> DataElement<Dataset> {
    DataElement::new(tag, VR::FL, PrimitiveValue::from(value))
}

/// Sixteen cuts through the layers of a retina.
pub(super) fn opt(exam: &Exam, number: usize) -> Elements {
    const FRAMES: usize = 16;
    let format = grey(512, 480, 8);
    let eye = eye(number);
    let frame = |frame: usize| {
        let from_centre = (frame as f32 - 7.5) / 7.5;
        format.draw(|x, y| {
            let centre = (x * x * 4.0 + from_centre * from_centre * 3.0) * 1.5;
            let pit = 0.2 * (-centre).exp();
            let surface = -0.35 + 0.06 * x * x + pit;
            let floor = 0.1 + 0.06 * x * x;
            let layer = (y - surface) / (floor - surface);
            let echo = match layer {
                l if l < 0.0 => 0.04,
                l if l < 0.15 => 0.75,
                l if l < 0.4 => 0.45,
                l if l < 0.6 => 0.25,
                l if l < 0.7 => 0.5,
                l if l < 0.9 => 0.2,
                l if l < 1.05 => 0.95,
                l => 0.55 * (-(l - 1.05) * 1.6).exp(),
            };
            echo * (0.6 + 0.4 * noise(x, y, frame))
        })
    };
    let pixels = (0..FRAMES).flat_map(frame).collect();
    let class = uids::OPHTHALMIC_TOMOGRAPHY_IMAGE_STORAGE;
    let mut image = format.image(class, "ORIGINAL\\PRIMARY", pixels);
    let item = |tag, elements: Elements| sequence(tag, vec![Dataset::from_element_iter(elements)]);
    let long = |tag, value: u32| DataElement::new(tag, VR::UL, PrimitiveValue::from(value));
    let shared = vec![
        item(
            tags::PIXEL_MEASURES_SEQUENCE,
            vec![
                text(tags::PIXEL_SPACING, VR::DS, "0.004\\0.012"),
                text(tags::SLICE_THICKNESS, VR::DS, "0.2"),
            ],
        ),
        item(
            tags::FRAME_ANATOMY_SEQUENCE,
            vec![
                sequence(
                    tags::ANATOMIC_REGION_SEQUENCE,
                    vec![code("81745001", "SCT", "Eye")],
                ),
                text(tags::FRAME_LATERALITY, VR::CS, eye),
            ],
        ),
        // each cut is as wide as the eye and goes down into it
        item(
            tags::PLANE_ORIENTATION_SEQUENCE,
            vec![text(
                tags::IMAGE_ORIENTATION_PATIENT,
                VR::DS,
                "1\\0\\0\\0\\1\\0",
            )],
        ),
    ];
    let moment = format!("{}{}", exam.date, exam.time);
    let cut = |i: usize| {
        let content = vec![
            text(tags::FRAME_REFERENCE_DATE_TIME, VR::DT, &moment),
            text(tags::FRAME_ACQUISITION_DATE_TIME, VR::DT, &moment),
            DataElement::new(
                tags::FRAME_ACQUISITION_DURATION,
                VR::FD,
                PrimitiveValue::from(20.0),
            ),
            text(tags::STACK_ID, VR::SH, "1"),
            long(tags::IN_STACK_POSITION_NUMBER, i as u32 + 1),
            long(tags::DIMENSION_INDEX_VALUES, i as u32 + 1),
        ];
        let height = (i as f32 - 7.5) * 0.2;
        let corner = text(
            tags::IMAGE_POSITION_PATIENT,
            VR::DS,
            &format!("-3.072\\0\\{height:.1}"),
        );
        Dataset::from_element_iter([
            item(tags::FRAME_CONTENT_SEQUENCE, content),
            item(tags::PLANE_POSITION_SEQUENCE, vec![corner]),
        ])
    };
    let dimensions = new_uid();
    let organization = || text(tags::DIMENSION_ORGANIZATION_UID, VR::UI, &dimensions);
    let device = code("392012008", "SCT", "Optical Coherence Tomography Scanner");
    image.extend([
        text(tags::NUMBER_OF_FRAMES, VR::IS, &FRAMES.to_string()),
        // all of them in one object
        short(tags::IN_CONCATENATION_NUMBER, 1),
        short(tags::IN_CONCATENATION_TOTAL_NUMBER, 1),
        long(tags::CONCATENATION_FRAME_OFFSET_NUMBER, 0),
        text(tags::FRAME_OF_REFERENCE_UID, VR::UI, &exam.frame_uid),
        DataElement::empty(tags::POSITION_REFERENCE_INDICATOR, VR::LO),
        item(tags::SHARED_FUNCTIONAL_GROUPS_SEQUENCE, shared),
        sequence(
            tags::PER_FRAME_FUNCTIONAL_GROUPS_SEQUENCE,
            (0..FRAMES).map(cut).collect(),
        ),
        item(tags::DIMENSION_ORGANIZATION_SEQUENCE, vec![organization()]),
        item(
            tags::DIMENSION_INDEX_SEQUENCE,
            vec![
                pointer(
                    tags::DIMENSION_INDEX_POINTER,
                    tags::IN_STACK_POSITION_NUMBER,
                ),
                pointer(tags::FUNCTIONAL_GROUP_POINTER, tags::FRAME_CONTENT_SEQUENCE),
                organization(),
            ],
        ),
        acquired(exam),
        DataElement::new(
            tags::ACQUISITION_DURATION,
            VR::FD,
            PrimitiveValue::from(0.32),
        ),
        text(tags::ACQUISITION_NUMBER, VR::IS, &number.to_string()),
        text(tags::IMAGE_LATERALITY, VR::CS, eye),
        sequence(
            tags::ANATOMIC_REGION_SEQUENCE,
            vec![code("81745001", "SCT", "Eye")],
        ),
        sequence(
            tags::PRIMARY_ANATOMIC_STRUCTURE_SEQUENCE,
            vec![code("5665001", "SCT", "Retina")],
        ),
        sequence(tags::ACQUISITION_DEVICE_TYPE_CODE_SEQUENCE, vec![device]),
        DataElement::empty(tags::LIGHT_PATH_FILTER_TYPE_STACK_CODE_SEQUENCE, VR::SQ),
        text(tags::DETECTOR_TYPE, VR::CS, "CCD"),
        number_element(tags::ILLUMINATION_WAVE_LENGTH, 870.0),
        number_element(tags::ILLUMINATION_POWER, 1200.0),
        number_element(tags::ILLUMINATION_BANDWIDTH, 50.0),
        number_element(tags::DEPTH_SPATIAL_RESOLUTION, 7.0),
        number_element(tags::MAXIMUM_DEPTH_DISTORTION, 0.5),
        number_element(tags::ALONG_SCAN_SPATIAL_RESOLUTION, 14.0),
        number_element(tags::MAXIMUM_ALONG_SCAN_DISTORTION, 0.5),
        number_element(tags::ACROSS_SCAN_SPATIAL_RESOLUTION, 14.0),
        number_element(tags::MAXIMUM_ACROSS_SCAN_DISTORTION, 0.5),
        DataElement::empty(tags::AXIAL_LENGTH_OF_THE_EYE, VR::FL),
        DataElement::empty(tags::HORIZONTAL_FIELD_OF_VIEW, VR::FL),
        DataElement::empty(tags::EMMETROPIC_MAGNIFICATION, VR::FL),
        DataElement::empty(tags::INTRA_OCULAR_PRESSURE, VR::FL),
        DataElement::empty(tags::PUPIL_DILATED, VR::CS),
        DataElement::empty(tags::REFRACTIVE_STATE_SEQUENCE, VR::SQ),
        DataElement::empty(tags::ACQUISITION_CONTEXT_SEQUENCE, VR::SQ),
        text(tags::PRESENTATION_LUT_SHAPE, VR::CS, "IDENTITY"),
        text(tags::LOSSY_IMAGE_COMPRESSION, VR::CS, "00"),
        // it asks whether the patient can be identified by it
        text(tags::BURNED_IN_ANNOTATION, VR::CS, "NO"),
    ]);
    image.extend(equipment());
    image
}
