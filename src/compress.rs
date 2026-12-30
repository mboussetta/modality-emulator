//! Lossless compression of images on their way to an archive.
//!
//! RLE and JPEG Lossless are written here; JPEG-LS and JPEG 2000 by libraries.

use std::fmt;

use anyhow::{Result, bail, ensure};
use dicom_core::value::PixelFragmentSequence;
use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_dictionary_std::{tags, uids};
use serde::{Deserialize, Serialize};

use crate::dimse::Dataset;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Compression {
    Rle,
    JpegLossless,
    JpegLs,
    #[serde(rename = "jpeg-2000")]
    Jpeg2000,
}

impl fmt::Display for Compression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Compression::Rle => "RLE",
            Compression::JpegLossless => "JPEG Lossless",
            Compression::JpegLs => "JPEG-LS",
            Compression::Jpeg2000 => "JPEG 2000",
        })
    }
}

/// The layout of the pixels of an image.
struct Layout {
    width: usize,
    height: usize,
    /// 1 for grey, 3 for colour.
    samples: usize,
    /// Bytes per sample.
    bytes: usize,
    bits: u32,
    signed: bool,
    frames: usize,
}

impl Compression {
    pub const ALL: [Compression; 4] = [
        Compression::Rle,
        Compression::JpegLossless,
        Compression::JpegLs,
        Compression::Jpeg2000,
    ];

    /// The transfer syntax.
    pub fn uid(self) -> &'static str {
        match self {
            Compression::Rle => uids::RLE_LOSSLESS,
            Compression::JpegLossless => uids::JPEG_LOSSLESS_SV1,
            Compression::JpegLs => uids::JPEGLS_LOSSLESS,
            Compression::Jpeg2000 => uids::JPEG2000_LOSSLESS,
        }
    }

    /// Compresses the pixels of an uncompressed image. It keeps its UID, as it keeps its values.
    pub fn compress(self, image: &mut Dataset) -> Result<()> {
        let Some(layout) = Layout::of(image) else {
            bail!("only images in grey or RGB of 8 or 16 bits can be compressed");
        };
        let samples = layout.read(image)?;
        let size = layout.width * layout.height * layout.samples;
        let frame = |frame: &[u16]| {
            let mut data = match self {
                Compression::Rle => rle(&layout, frame),
                Compression::JpegLossless => jpeg_lossless(&layout, frame),
                Compression::JpegLs => jpeg_ls(&layout, frame)?,
                Compression::Jpeg2000 => jpeg_2000(&layout, frame)?,
            };
            if data.len() % 2 == 1 {
                data.push(0);
            }
            Ok(data)
        };
        let frames: Result<Vec<Vec<u8>>> = samples.chunks_exact(size).map(frame).collect();
        if self == Compression::Jpeg2000 && layout.samples == 3 {
            image.put(DataElement::new(
                tags::PHOTOMETRIC_INTERPRETATION,
                VR::CS,
                PrimitiveValue::from("YBR_RCT"),
            ));
        }
        let pixels = PixelFragmentSequence::new_fragments(frames?);
        image.put(DataElement::new(tags::PIXEL_DATA, VR::OB, pixels));
        Ok(())
    }
}

/// Whether an object with these elements is an image that can be compressed. Needs no pixels.
pub(crate) fn applies(object: &Dataset) -> bool {
    Layout::of(object).is_some()
}

impl Layout {
    fn of(image: &Dataset) -> Option<Self> {
        let number = |tag: Tag| image.get(tag)?.to_int::<usize>().ok();
        let photometric = image.get(tags::PHOTOMETRIC_INTERPRETATION)?;
        let photometric = photometric.to_str().ok()?;
        let layout = Layout {
            width: number(tags::COLUMNS)?,
            height: number(tags::ROWS)?,
            samples: number(tags::SAMPLES_PER_PIXEL)?,
            bytes: number(tags::BITS_ALLOCATED)? / 8,
            bits: number(tags::BITS_STORED)? as u32,
            signed: number(tags::PIXEL_REPRESENTATION)? == 1,
            frames: number(tags::NUMBER_OF_FRAMES).unwrap_or(1),
        };
        let allocated = number(tags::BITS_ALLOCATED)?;
        let known = match layout.samples {
            1 => photometric.trim() != "RGB",
            3 => {
                let by_pixel = number(tags::PLANAR_CONFIGURATION).unwrap_or(0) == 0;
                photometric.trim() == "RGB" && by_pixel && !layout.signed
            }
            _ => false,
        };
        let fits = matches!(allocated, 8 | 16)
            && (2..=allocated as u32).contains(&layout.bits)
            && number(tags::HIGH_BIT)? + 1 == layout.bits as usize;
        let sizes = [layout.width, layout.height, layout.frames];
        (known && fits && !sizes.contains(&0)).then_some(layout)
    }

    /// The samples of all frames, each with only its stored bits.
    fn read(&self, image: &Dataset) -> Result<Vec<u16>> {
        let count = [self.width, self.height, self.samples, self.frames]
            .into_iter()
            .try_fold(1_usize, usize::checked_mul);
        let pixels = image.element(tags::PIXEL_DATA)?.to_bytes()?;
        let size = count.and_then(|count| count.checked_mul(self.bytes));
        let Some(pixels) = size.and_then(|size| pixels.get(..size)) else {
            bail!("the image has fewer pixels than it says");
        };
        let samples: Vec<u16> = if self.bytes == 1 {
            pixels.iter().map(|&byte| byte.into()).collect()
        } else {
            let (words, _) = pixels.as_chunks();
            words.iter().map(|&word| u16::from_le_bytes(word)).collect()
        };
        let mask = u16::MAX >> (16 - self.bits);
        let unused = u16::MAX >> (16 - 8 * self.bytes) & !mask;
        // An old overlay may be there, and the codecs would lose it.
        ensure!(
            samples.iter().all(|&sample| {
                let negative = self.signed && sample & unused == unused;
                sample & unused == 0 || negative && sample >> (self.bits - 1) & 1 == 1
            }),
            "it has data outside of the stored bits, which compression would lose"
        );
        Ok(samples.into_iter().map(|sample| sample & mask).collect())
    }

    /// The value of a sample of a signed image.
    fn extend(&self, sample: u16) -> u16 {
        let shift = 16 - self.bits;
        (((sample << shift) as i16) >> shift) as u16
    }
}

fn jpeg_ls(layout: &Layout, frame: &[u16]) -> Result<Vec<u8>> {
    let mut options = jpegls::EncodeOptions::default();
    // DCMTK cannot read an image whose precision needs fewer bytes than it has for each sample.
    options.precision = Some(layout.bits.max(if layout.bytes == 1 { 8 } else { 9 }) as u8);
    options.interleave_mode = match layout.samples {
        1 => jpegls::InterleaveMode::Planar,
        _ => jpegls::InterleaveMode::Line,
    };
    let mut data = Vec::new();
    jpegls::encode_from(
        frame,
        layout.width as u32,
        layout.height as u32,
        layout.samples as u8,
        layout.width * layout.samples,
        jpegls::InterleaveMode::Sample,
        &options,
        &mut data,
    )?;
    Ok(data)
}

fn jpeg_2000(layout: &Layout, frame: &[u16]) -> Result<Vec<u8>> {
    let (width, height) = (layout.width as u32, layout.height as u32);
    let mut options = jpeg2k::Jpeg2kOptions::default();
    options.precision = layout.bits as u8;
    options.signed = layout.signed;
    options.multi_component_transform = layout.samples == 3;
    let mut data = Vec::new();
    if layout.samples == 3 {
        jpeg2k::encode_rgb(frame.as_chunks().0, width, height, &options, &mut data)?;
    } else if layout.signed {
        let values: Vec<u16> = frame.iter().map(|&s| layout.extend(s)).collect();
        jpeg2k::encode(&values, width, height, &options, &mut data)?;
    } else {
        jpeg2k::encode(frame, width, height, &options, &mut data)?;
    }
    Ok(data)
}

/// DICOM PS3.5 annex G: one segment for each byte of each sample, the high byte first.
fn rle(layout: &Layout, frame: &[u16]) -> Vec<u8> {
    let count = layout.samples * layout.bytes;
    let mut data = vec![0; 64];
    data[..4].copy_from_slice(&(count as u32).to_le_bytes());
    for segment in 0..count {
        let start = data.len() as u32;
        data[4 + 4 * segment..][..4].copy_from_slice(&start.to_le_bytes());
        let (sample, byte) = (segment / layout.bytes, segment % layout.bytes);
        let shift = 8 * (layout.bytes - 1 - byte);
        for row in frame.chunks_exact(layout.width * layout.samples) {
            // the bits outside of the stored ones are the sign of a signed image
            let value = |s: &u16| if layout.signed { layout.extend(*s) } else { *s };
            let samples = row.iter().skip(sample).step_by(layout.samples);
            let bytes: Vec<u8> = samples.map(|s| (value(s) >> shift) as u8).collect();
            pack_bits(&bytes, &mut data);
        }
        if data.len() % 2 == 1 {
            data.push(0);
        }
    }
    data
}

/// Runs of 2 to 128 equal bytes as (1 - length, byte), others as (length - 1, bytes).
fn pack_bits(mut bytes: &[u8], data: &mut Vec<u8>) {
    while let Some(first) = bytes.first() {
        let run = bytes.iter().take(128).take_while(|b| *b == first).count();
        let length = if run > 1 {
            data.extend([(1 - run as i32) as u8, *first]);
            run
        } else {
            // up to where three equal bytes make a run worth its own two bytes
            let repeat = bytes.windows(3).position(|w| w[0] == w[1] && w[1] == w[2]);
            let length = repeat.unwrap_or(bytes.len()).min(128);
            data.push((length - 1) as u8);
            data.extend(&bytes[..length]);
            length
        };
        bytes = &bytes[length..];
    }
}

/// ITU-T T.81 annex H with predictor 1: each sample as its difference from the one on its left.
fn jpeg_lossless(layout: &Layout, frame: &[u16]) -> Vec<u8> {
    let (n, line) = (layout.samples, layout.width * layout.samples);
    let difference = |i: usize| {
        let predicted = match i {
            _ if i < n => 1 << (layout.bits - 1),
            _ if i % line < n => frame[i - line],
            _ => frame[i - n],
        };
        frame[i].wrapping_sub(predicted) as i16
    };
    // the number of bits that a difference needs
    let category = |difference: i16| 16 - difference.unsigned_abs().leading_zeros();

    let mut counts = [0_usize; 17];
    for i in 0..frame.len() {
        counts[category(difference(i)) as usize] += 1;
    }
    let mut ranked: Vec<u8> = (0..17).collect();
    ranked.sort_by_key(|&category| std::cmp::Reverse(counts[category as usize]));
    // The most frequent three get codes of 2 bits, and the others one of each length up to 16.
    // Not the shortest possible, but close, and always valid.
    let mut lengths = [1_u8; 16];
    (lengths[0], lengths[1]) = (0, 3);
    let mut codes = [(0_u64, 0_u32); 17];
    let (mut code, mut next) = (0, ranked.iter());
    for (length, &count) in (1..).zip(&lengths) {
        code <<= 1;
        for &category in next.by_ref().take(count.into()) {
            codes[category as usize] = (code, length);
            code += 1;
        }
    }

    let mut data = vec![0xFF, 0xD8];
    let mut segment = |marker: u8, content: &[u8]| {
        data.extend([0xFF, marker]);
        data.extend((content.len() as u16 + 2).to_be_bytes());
        data.extend(content);
    };
    if n == 3 {
        // says that the colours are RGB
        segment(0xEE, b"Adobe\0\x64\0\0\0\0\0");
    }
    let [height, width] = [layout.height, layout.width].map(|v| (v as u16).to_be_bytes());
    let mut start = vec![layout.bits as u8];
    start.extend(height.into_iter().chain(width).chain([n as u8]));
    let mut scan = vec![n as u8];
    for component in 1..=n as u8 {
        start.extend([component, 0x11, 0]);
        scan.extend([component, 0]);
    }
    scan.extend([1, 0, 0]); // the predictor
    segment(0xC3, &start);
    segment(0xC4, &[&[0], &lengths[..], &ranked].concat());
    segment(0xDA, &scan);

    let (mut bits, mut waiting) = (0_u64, 0);
    let mut write = |value: u64, length: u32| {
        bits = bits << length | value;
        waiting += length;
        while waiting >= 8 {
            waiting -= 8;
            let byte = (bits >> waiting) as u8;
            data.push(byte);
            if byte == 0xFF {
                data.push(0);
            }
        }
    };
    for i in 0..frame.len() {
        let difference = difference(i);
        let category = category(difference);
        let (code, length) = codes[category as usize];
        write(code, length);
        // the largest difference has a category of its own, with nothing to add
        if category < 16 {
            let value = i64::from(difference) - i64::from(difference < 0);
            write(value as u64 & ((1 << category) - 1), category);
        }
    }
    write(0x7F, 7); // fills the last byte with ones; what is left over is not written
    data.extend([0xFF, 0xD9]);
    data
}
