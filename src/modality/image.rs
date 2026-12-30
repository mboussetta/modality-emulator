//! Images, each with "SIMULATED" burned in.

use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_dictionary_std::{tags, uids};

use super::Elements;
use crate::mpps::{SIMULATED, text};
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
pub(super) const CINE_FRAMES: usize = 30;

/// The size of an image, and the samples of a pixel and their bits.
#[derive(Clone, Copy)]
pub(super) struct Format {
    pub width: usize,
    pub height: usize,
    pub bits: u16,
    /// 1 for grey, 3 for colour.
    pub samples: usize,
}

pub(super) const fn grey(width: usize, height: usize, bits: u16) -> Format {
    Format {
        width,
        height,
        bits,
        samples: 1,
    }
}

pub(super) const fn colour(width: usize, height: usize) -> Format {
    Format {
        width,
        height,
        bits: 8,
        samples: 3,
    }
}

impl Format {
    fn white(self) -> u16 {
        ((1_u32 << self.bits) - 1) as u16
    }

    /// The size of a dot of the mark in pixels, or 0 if the mark does not fit.
    pub fn scale(self) -> usize {
        (self.width / 64).min(self.height / 30)
    }

    /// The mark at this pixel: a dot of a letter, the black box around them, or nothing.
    pub fn mark(self, x: usize, y: usize) -> Option<bool> {
        let scale = self.scale();
        let left = self.width.checked_sub(MARK_WIDTH * scale)? / 2;
        let top = self.height * 7 / 10;
        let column = x.checked_sub(left)?.checked_div(scale)?;
        let row = y.checked_sub(top)?.checked_div(scale)?;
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
    /// is 0, and answers with the samples there, from 0 for black to 1 for white.
    pub fn paint<const SAMPLES: usize>(
        self,
        shade: impl Fn(f32, f32) -> [f32; SAMPLES],
    ) -> Vec<u16> {
        debug_assert_eq!(SAMPLES, self.samples);
        let unit = self.width.min(self.height) as f32 / 2.0;
        let pixel = |i: usize| {
            let (x, y) = (i % self.width, i / self.width);
            match self.mark(x, y) {
                Some(true) => [self.white(); SAMPLES],
                Some(false) => [0; SAMPLES],
                None => {
                    let at = |p: usize, size: usize| (p as f32 - size as f32 / 2.0) / unit;
                    let value = shade(at(x, self.width), at(y, self.height));
                    value.map(|v| (v.clamp(0.0, 1.0) * f32::from(self.white())) as u16)
                }
            }
        };
        (0..self.width * self.height).flat_map(pixel).collect()
    }

    /// One frame of an image with one sample per pixel.
    pub fn draw(self, shade: impl Fn(f32, f32) -> f32) -> Vec<u16> {
        self.paint(|x, y| [shade(x, y)])
    }

    /// The elements of an image with these pixels, of one frame or more.
    pub fn image(self, sop_class: &str, image_type: &str, pixels: Vec<u16>) -> Elements {
        let (allocated, vr, value) = if self.bits > 8 {
            (16, VR::OW, PrimitiveValue::U16(pixels.into()))
        } else {
            let bytes = pixels.into_iter().map(|p| p as u8).collect();
            (8, VR::OB, PrimitiveValue::U8(bytes))
        };
        let photometric = if self.samples == 3 {
            "RGB"
        } else {
            "MONOCHROME2"
        };
        let mut image = vec![
            text(tags::SOP_CLASS_UID, VR::UI, sop_class),
            text(tags::IMAGE_TYPE, VR::CS, image_type),
            text(tags::IMAGE_COMMENTS, VR::LT, SIMULATED),
            short(tags::SAMPLES_PER_PIXEL, self.samples as u16),
            text(tags::PHOTOMETRIC_INTERPRETATION, VR::CS, photometric),
            short(tags::ROWS, self.height as u16),
            short(tags::COLUMNS, self.width as u16),
            short(tags::BITS_ALLOCATED, allocated),
            short(tags::BITS_STORED, self.bits),
            short(tags::HIGH_BIT, self.bits - 1),
            short(tags::PIXEL_REPRESENTATION, 0),
            DataElement::new(tags::PIXEL_DATA, vr, value),
        ];
        if self.samples > 1 {
            image.push(short(tags::PLANAR_CONFIGURATION, 0));
        }
        image
    }
}

pub(super) fn short(tag: Tag, value: u16) -> DataElement<crate::dimse::Dataset> {
    DataElement::new(tag, VR::US, PrimitiveValue::from(value))
}

/// Below 1 inside the ellipse with this centre and these radii.
pub(super) fn ellipse(x: f32, y: f32, centre: (f32, f32), radii: (f32, f32)) -> f32 {
    ((x - centre.0) / radii.0).powi(2) + ((y - centre.1) / radii.1).powi(2)
}

/// Noise from 0 to 1, always the same for the same place.
pub(super) fn noise(x: f32, y: f32, seed: usize) -> f32 {
    let place = (x * 4096.0) as i32 as u32;
    let mut hash = place.wrapping_mul(0x9E37_79B1) ^ (y * 4096.0) as i32 as u32;
    hash = (hash ^ seed as u32).wrapping_mul(0x85EB_CA6B);
    hash = (hash ^ hash >> 13).wrapping_mul(0xC2B2_AE35);
    (hash >> 16) as f32 / 65535.0
}

/// What tells the frames of a cine apart in time.
pub(super) fn cine(frame_milliseconds: &str) -> Elements {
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

/// The value for each frame of an attribute that lists them.
pub(super) fn shorts(tag: Tag, values: &[u16]) -> DataElement<crate::dimse::Dataset> {
    DataElement::new(tag, VR::US, PrimitiveValue::U16(values.into()))
}

/// A shaded disc that shrinks from one image to the next.
pub(super) fn secondary_capture(_: &Exam, number: usize) -> Elements {
    let format = grey(512, 512, 8);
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
        let kinds = crate::modality::KINDS.iter();
        let mut images = 0;
        for (kind, number) in kinds.flat_map(|kind| [(kind, 1), (kind, 2)]) {
            let image = crate::dimse::Dataset::from_element_iter((kind.make)(&exam, number));
            if image.get(tags::PIXEL_DATA).is_none() {
                continue; // a waveform or a document; those have it in their texts
            }
            images += 1;
            let number = |tag| image.get(tag).unwrap().to_int::<usize>().unwrap();
            let format = Format {
                width: number(tags::COLUMNS),
                height: number(tags::ROWS),
                bits: number(tags::BITS_STORED) as u16,
                samples: number(tags::SAMPLES_PER_PIXEL),
            };
            let pixels = image.get(tags::PIXEL_DATA).unwrap();
            let pixels = pixels.to_multi_int::<u16>().unwrap();
            for frame in pixels.chunks_exact(format.width * format.height * format.samples) {
                let mut dots = [0; 2];
                for (i, pixel) in frame.chunks_exact(format.samples).enumerate() {
                    if let Some(dot) = format.mark(i % format.width, i / format.width) {
                        let expected = if dot { format.white() } else { 0 };
                        assert!(pixel.iter().all(|&sample| sample == expected));
                        dots[usize::from(dot)] += 1;
                    }
                }
                // letters as large as the image allows, each with all of its dots
                let scale = format.scale();
                let expected: u32 = LETTERS.iter().flatten().map(|row| row.count_ones()).sum();
                assert_eq!(dots[1], expected as usize * scale * scale);
                assert!(MARK_WIDTH * scale * 100 / format.width >= 80);
            }
        }
        assert_eq!(images, 2 * 18, "two of each kind that makes images");
    }
}
