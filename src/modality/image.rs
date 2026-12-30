//! Images, each with "SIMULATED" burned in.

use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_dictionary_std::{tags, uids};

use super::{Elements, code};
use crate::mpps::{SIMULATED, sequence, text};
use crate::workflow::Exam;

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
/// The width of the mark in dots, with a margin of one dot around it.
const MARK_WIDTH: usize = LETTERS.len() * 6 + 1;
const MARK_HEIGHT: usize = 9;
const CINE_FRAMES: usize = 30;

/// The size of an image and the bits of a pixel.
#[derive(Clone, Copy)]
struct Format {
    width: usize,
    height: usize,
    bits: u16,
}

impl Format {
    fn white(self) -> u16 {
        (1 << self.bits) - 1
    }

    /// The mark at this pixel: a dot of a letter, the black box around them, or nothing.
    fn mark(self, x: usize, y: usize) -> Option<bool> {
        let scale = self.width / 64;
        let left = (self.width - MARK_WIDTH * scale) / 2;
        let top = self.height * 7 / 10;
        let column = x.checked_sub(left)? / scale;
        let row = y.checked_sub(top)? / scale;
        if column >= MARK_WIDTH || row >= MARK_HEIGHT {
            return None;
        }
        let (Some(column), Some(row)) = (column.checked_sub(1), row.checked_sub(1)) else {
            return Some(false);
        };
        let letter = LETTERS.get(column / 6).and_then(|letter| letter.get(row));
        let dot = |dots: &u8| column % 6 < 5 && dots >> (4 - column % 6) & 1 == 1;
        Some(letter.is_some_and(dot))
    }

    /// One frame. `shade` is given points where the shorter side runs from -1 to 1 and the centre
    /// is 0, and answers from 0 for black to 1 for white.
    fn draw(self, shade: impl Fn(f32, f32) -> f32) -> Vec<u16> {
        let unit = self.width.min(self.height) as f32 / 2.0;
        let pixel = |i: usize| {
            let (x, y) = (i % self.width, i / self.width);
            match self.mark(x, y) {
                Some(true) => self.white(),
                Some(false) => 0,
                None => {
                    let at = |p: usize, size: usize| (p as f32 - size as f32 / 2.0) / unit;
                    let value = shade(at(x, self.width), at(y, self.height));
                    (value.clamp(0.0, 1.0) * f32::from(self.white())) as u16
                }
            }
        };
        (0..self.width * self.height).map(pixel).collect()
    }

    /// The elements of a greyscale image with these pixels, of one frame or more.
    fn image(self, sop_class: &str, image_type: &str, pixels: Vec<u16>) -> Elements {
        let (allocated, vr, value) = if self.bits > 8 {
            (16, VR::OW, PrimitiveValue::U16(pixels.into()))
        } else {
            let bytes = pixels.into_iter().map(|p| p as u8).collect();
            (8, VR::OB, PrimitiveValue::U8(bytes))
        };
        vec![
            text(tags::SOP_CLASS_UID, VR::UI, sop_class),
            text(tags::IMAGE_TYPE, VR::CS, image_type),
            text(tags::IMAGE_COMMENTS, VR::LT, SIMULATED),
            short(tags::SAMPLES_PER_PIXEL, 1),
            text(tags::PHOTOMETRIC_INTERPRETATION, VR::CS, "MONOCHROME2"),
            short(tags::ROWS, self.height as u16),
            short(tags::COLUMNS, self.width as u16),
            short(tags::BITS_ALLOCATED, allocated),
            short(tags::BITS_STORED, self.bits),
            short(tags::HIGH_BIT, self.bits - 1),
            short(tags::PIXEL_REPRESENTATION, 0),
            DataElement::new(tags::PIXEL_DATA, vr, value),
        ]
    }
}

fn short(tag: Tag, value: u16) -> DataElement<crate::dimse::Dataset> {
    DataElement::new(tag, VR::US, PrimitiveValue::from(value))
}

/// Below 1 inside the ellipse with this centre and these radii.
fn ellipse(x: f32, y: f32, centre: (f32, f32), radii: (f32, f32)) -> f32 {
    ((x - centre.0) / radii.0).powi(2) + ((y - centre.1) / radii.1).powi(2)
}

/// Noise from 0 to 1, always the same for the same place.
fn noise(x: f32, y: f32, seed: usize) -> f32 {
    let place = (x * 4096.0) as i32 as u32;
    let mut hash = place.wrapping_mul(0x9E37_79B1) ^ (y * 4096.0) as i32 as u32;
    hash = (hash ^ seed as u32).wrapping_mul(0x85EB_CA6B);
    hash = (hash ^ hash >> 13).wrapping_mul(0xC2B2_AE35);
    (hash >> 16) as f32 / 65535.0
}

/// What tells the frames of a cine apart in time.
fn cine(frame_milliseconds: &str) -> Elements {
    vec![
        text(tags::NUMBER_OF_FRAMES, VR::IS, &CINE_FRAMES.to_string()),
        text(tags::FRAME_TIME, VR::DS, frame_milliseconds),
        DataElement::new(
            tags::FRAME_INCREMENT_POINTER,
            VR::AT,
            PrimitiveValue::from(tags::FRAME_TIME),
        ),
    ]
}

/// A shaded disc that shrinks from one image to the next.
pub(super) fn secondary_capture(_: &Exam, number: usize) -> Elements {
    let format = Format {
        width: 512,
        height: 512,
        bits: 8,
    };
    let radius = 0.9 - (number % 10) as f32 * 0.06;
    let pixels = format.draw(|x, y| match x.hypot(y) {
        d if d < radius => 0.63 - d / radius * 0.47,
        _ => 0.0,
    });
    let class = uids::SECONDARY_CAPTURE_IMAGE_STORAGE;
    let mut image = format.image(class, "DERIVED\\SECONDARY", pixels);
    image.extend([
        text(tags::CONVERSION_TYPE, VR::CS, "SYN"),
        DataElement::empty(tags::PATIENT_ORIENTATION, VR::CS),
        DataElement::empty(tags::LATERALITY, VR::CS),
    ]);
    image
}

/// One slice of a chest: 5 mm thick, from the feet up, 20 different ones.
pub(super) fn ct(exam: &Exam, number: usize) -> Elements {
    let format = Format {
        width: 512,
        height: 512,
        bits: 12,
    };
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
    let position = (number as i32 - 1) * 5;
    let mut image = format.image(uids::CT_IMAGE_STORAGE, "ORIGINAL\\PRIMARY\\AXIAL", pixels);
    image.extend([
        text(tags::BODY_PART_EXAMINED, VR::CS, "CHEST"),
        text(tags::KVP, VR::DS, "120"),
        text(tags::PATIENT_POSITION, VR::CS, "HFS"),
        text(tags::ACQUISITION_NUMBER, VR::IS, "1"),
        text(tags::FRAME_OF_REFERENCE_UID, VR::UI, &exam.frame_uid),
        DataElement::empty(tags::POSITION_REFERENCE_INDICATOR, VR::LO),
        text(tags::SLICE_THICKNESS, VR::DS, "5"),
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
    image
}

/// A chest from the front, for presentation.
pub(super) fn dx(_: &Exam, _: usize) -> Elements {
    let format = Format {
        width: 1024,
        height: 1280,
        bits: 12,
    };
    let pixels = format.draw(|x, y| {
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
    });
    let class = uids::DIGITAL_X_RAY_IMAGE_STORAGE_FOR_PRESENTATION;
    let mut image = format.image(class, "ORIGINAL\\PRIMARY\\", pixels);
    image.extend([
        text(tags::PRESENTATION_INTENT_TYPE, VR::CS, "FOR PRESENTATION"),
        text(tags::BODY_PART_EXAMINED, VR::CS, "CHEST"),
        text(tags::VIEW_POSITION, VR::CS, "PA"),
        sequence(
            tags::VIEW_CODE_SEQUENCE,
            vec![code("272479007", "SCT", "postero-anterior")],
        ),
        text(tags::POSITIONER_TYPE, VR::CS, "COLUMN"),
        text(tags::IMAGE_LATERALITY, VR::CS, "U"),
        text(tags::PATIENT_ORIENTATION, VR::CS, "L\\F"),
        sequence(
            tags::ANATOMIC_REGION_SEQUENCE,
            vec![code("816094009", "SCT", "Chest")],
        ),
        DataElement::empty(tags::KVP, VR::DS),
        text(tags::DETECTOR_TYPE, VR::CS, "DIRECT"),
        text(tags::IMAGER_PIXEL_SPACING, VR::DS, "0.3\\0.3"),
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
    image
}

/// A beating heart chamber: a still image, then a cine of one beat, and so on in turn.
pub(super) fn us(_: &Exam, number: usize) -> Elements {
    let format = Format {
        width: 640,
        height: 480,
        bits: 8,
    };
    let frame = |frame: usize| {
        let beat = (std::f32::consts::PI * frame as f32 / CINE_FRAMES as f32).sin();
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
    let long = |tag, value: u32| DataElement::new(tag, VR::UL, PrimitiveValue::from(value));
    let double = |tag, value: f64| DataElement::new(tag, VR::FD, PrimitiveValue::from(value));
    // what lets a viewer measure on the image: 0.4 mm per pixel
    let region = crate::dimse::Dataset::from_element_iter([
        short(tags::REGION_SPATIAL_FORMAT, 1),
        short(tags::REGION_DATA_TYPE, 1),
        long(tags::REGION_FLAGS, 0),
        long(tags::REGION_LOCATION_MIN_X0, 0),
        long(tags::REGION_LOCATION_MIN_Y0, 0),
        long(tags::REGION_LOCATION_MAX_X1, format.width as u32 - 1),
        long(tags::REGION_LOCATION_MAX_Y1, format.height as u32 - 1),
        short(tags::PHYSICAL_UNITS_X_DIRECTION, 3), // centimetres
        short(tags::PHYSICAL_UNITS_Y_DIRECTION, 3),
        double(tags::PHYSICAL_DELTA_X, 0.04),
        double(tags::PHYSICAL_DELTA_Y, 0.04),
    ]);
    image.extend([
        sequence(tags::SEQUENCE_OF_ULTRASOUND_REGIONS, vec![region]),
        text(tags::BODY_PART_EXAMINED, VR::CS, "HEART"),
        DataElement::empty(tags::PATIENT_ORIENTATION, VR::CS),
    ]);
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
    let format = Format {
        width: 512,
        height: 512,
        bits: 8,
    };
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
        text(tags::KVP, VR::DS, "80"),
        text(tags::X_RAY_TUBE_CURRENT, VR::IS, "500"),
        text(tags::EXPOSURE_TIME, VR::IS, "240"),
        text(tags::RADIATION_SETTING, VR::CS, "GR"),
        text(tags::CONTRAST_BOLUS_AGENT, VR::LO, SIMULATED),
        text(tags::PIXEL_INTENSITY_RELATIONSHIP, VR::CS, "DISP"),
        text(tags::IMAGER_PIXEL_SPACING, VR::DS, "0.3\\0.3"),
        text(tags::POSITIONER_MOTION, VR::CS, "STATIC"),
        text(tags::POSITIONER_PRIMARY_ANGLE, VR::DS, "0"),
        text(tags::POSITIONER_SECONDARY_ANGLE, VR::DS, "0"),
        DataElement::empty(tags::PATIENT_ORIENTATION, VR::CS),
    ]);
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::unscheduled;

    /// Whoever opens any frame of any image must see what it is.
    #[test]
    fn every_frame_of_every_image_says_simulated() {
        let root = std::env::temp_dir().join(format!("mark-{}", std::process::id()));
        let exam = Exam::create(&root, "ST1", unscheduled("CT")).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        let mut makers = vec![secondary_capture as fn(&Exam, usize) -> Elements];
        makers.extend(crate::modality::KINDS.iter().map(|kind| kind.make));
        let mut images = 0;
        for (make, number) in makers.iter().flat_map(|m| [(m, 1), (m, 2)]) {
            let image = crate::dimse::Dataset::from_element_iter(make(&exam, number));
            if image.get(tags::PIXEL_DATA).is_none() {
                continue; // a waveform; those have it in their texts
            }
            images += 1;
            let number = |tag| image.get(tag).unwrap().to_int::<usize>().unwrap();
            let format = Format {
                width: number(tags::COLUMNS),
                height: number(tags::ROWS),
                bits: number(tags::BITS_STORED) as u16,
            };
            let pixels = image.get(tags::PIXEL_DATA).unwrap();
            let pixels = pixels.to_multi_int::<u16>().unwrap();
            for frame in pixels.chunks_exact(format.width * format.height) {
                let mut dots = [0; 2];
                for (i, &pixel) in frame.iter().enumerate() {
                    if let Some(dot) = format.mark(i % format.width, i / format.width) {
                        assert_eq!(pixel, if dot { format.white() } else { 0 });
                        dots[usize::from(dot)] += 1;
                    }
                }
                // letters as large as the image allows, each with all of its dots
                let scale = format.width / 64;
                let expected: u32 = LETTERS.iter().flatten().map(|row| row.count_ones()).sum();
                assert_eq!(dots[1], expected as usize * scale * scale);
                assert!(MARK_WIDTH * scale * 100 / format.width > 80);
            }
        }
        assert!(images >= 10, "{images}");
    }
}
