//! The compressed images, as DCMTK and OpenJPEG read them. Run with
//! `cargo test -- --include-ignored`. Needs both in /usr/bin.
mod common;
use common::*;

use std::path::Path;
use std::process::Command;

use dicom_core::{DataElement, PrimitiveValue, VR};
use dicom_dictionary_std::{tags, uids};
use dicom_object::{DefaultDicomObject, open_file};
use modality_emulator::compress::Compression;
use modality_emulator::modality::KINDS;
use modality_emulator::workflow::{Exam, unscheduled};

#[derive(Clone, Copy, Debug)]
struct Shape {
    width: u16,
    height: u16,
    samples: u16,
    allocated: u16,
    bits: u16,
    signed: bool,
    frames: usize,
}

const GREY: Shape = Shape {
    width: 61,
    height: 47,
    samples: 1,
    allocated: 16,
    bits: 12,
    signed: false,
    frames: 1,
};

impl Shape {
    /// An image of this shape. Of what `sample` gives, the stored bits are used.
    fn image(self, dir: &Path, sample: impl Fn(usize) -> u32) -> DefaultDicomObject {
        let mut image = open_file(ct(dir, "2.25.1")).unwrap();
        for (tag, value) in [
            (tags::COLUMNS, self.width),
            (tags::ROWS, self.height),
            (tags::SAMPLES_PER_PIXEL, self.samples),
            (tags::BITS_ALLOCATED, self.allocated),
            (tags::BITS_STORED, self.bits),
            (tags::HIGH_BIT, self.bits - 1),
            (tags::PIXEL_REPRESENTATION, self.signed.into()),
            (tags::PLANAR_CONFIGURATION, 0),
        ] {
            image.put(DataElement::new(tag, VR::US, PrimitiveValue::from(value)));
        }
        if self.samples == 3 {
            image.put_str(tags::PHOTOMETRIC_INTERPRETATION, VR::CS, "RGB");
        } else {
            image.remove_element(tags::PLANAR_CONFIGURATION);
        }
        image.put_str(tags::NUMBER_OF_FRAMES, VR::IS, self.frames.to_string());
        let shift = 32 - self.bits;
        let stored = |i| match self.signed {
            true => ((sample(i) << shift) as i32 >> shift) as u16,
            false => (sample(i) << shift >> shift) as u16,
        };
        let samples = (0..self.count()).map(stored);
        let (vr, pixels) = if self.allocated == 16 {
            (VR::OW, PrimitiveValue::U16(samples.collect()))
        } else {
            let bytes = samples.map(|s| s as u8).collect();
            (VR::OB, PrimitiveValue::U8(bytes))
        };
        image.put(DataElement::new(tags::PIXEL_DATA, vr, pixels));
        image
    }

    fn count(self) -> usize {
        [self.width, self.height, self.samples]
            .map(usize::from)
            .iter()
            .product::<usize>()
            * self.frames
    }

    fn of(image: &DefaultDicomObject) -> Self {
        let number = |tag| image.element(tag).unwrap().to_int::<u16>().unwrap();
        let frames = image.element(tags::NUMBER_OF_FRAMES);
        Shape {
            width: number(tags::COLUMNS),
            height: number(tags::ROWS),
            samples: number(tags::SAMPLES_PER_PIXEL),
            allocated: number(tags::BITS_ALLOCATED),
            bits: number(tags::BITS_STORED),
            signed: number(tags::PIXEL_REPRESENTATION) == 1,
            frames: frames.map_or(1, |f| f.to_int().unwrap()),
        }
    }

    /// The stored bits of each sample.
    fn stored(self, bytes: &[u8]) -> Vec<u16> {
        let samples: Vec<u16> = if self.allocated == 16 {
            let (words, _) = bytes.as_chunks();
            words.iter().map(|&w| u16::from_le_bytes(w)).collect()
        } else {
            bytes.iter().map(|&b| b.into()).collect()
        };
        assert!((0..2).contains(&(samples.len() - self.count())));
        let mask = u16::MAX >> (16 - self.bits);
        let samples = samples.iter().take(self.count());
        samples.map(|sample| sample & mask).collect()
    }
}

fn run(program: &str, arguments: &[&Path]) {
    let mut command = Command::new(Path::new("/usr/bin").join(program));
    let output = command.args(arguments).output().unwrap();
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{program} {arguments:?}\n{text}");
}

/// What another program finds in the file.
fn decoded(compression: Compression, file: &Path, shape: Shape) -> Vec<u16> {
    let plain = file.with_extension("plain");
    let program = match compression {
        Compression::Rle => "dcmdrle",
        Compression::JpegLossless => "dcmdjpeg",
        Compression::JpegLs => "dcmdjpls",
        Compression::Jpeg2000 => return decoded_jpeg_2000(file, shape),
    };
    run(program, &[file, &plain]);
    let object = open_file(&plain).unwrap();
    let planar = object.element(tags::PLANAR_CONFIGURATION);
    assert!(planar.map_or(0, |p| p.to_int::<u16>().unwrap()) == 0);
    let photometric = object.element(tags::PHOTOMETRIC_INTERPRETATION).unwrap();
    assert_eq!(photometric.to_str().unwrap() == "RGB", shape.samples == 3);
    let pixels = object.element(tags::PIXEL_DATA).unwrap();
    // DCMTK may write samples of 8 bits as bytes that had 16 bits allocated
    let found = Shape::of(&object);
    assert_eq!((found.bits, found.signed), (shape.bits, shape.signed));
    found.stored(&pixels.to_bytes().unwrap())
}

/// DCMTK does not read JPEG 2000. OpenJPEG gives each colour as a plane of its own.
fn decoded_jpeg_2000(file: &Path, shape: Shape) -> Vec<u16> {
    let object = open_file(file).unwrap();
    let pixels = object.element(tags::PIXEL_DATA).unwrap();
    let fragments = pixels.fragments().unwrap();
    assert_eq!(fragments.len(), shape.frames);
    let one = Shape {
        frames: 1,
        allocated: if shape.bits > 8 { 16 } else { 8 }, // as OpenJPEG writes it
        ..shape
    };
    let frame = |fragment: &Vec<u8>| {
        let (code, raw) = (file.with_extension("j2k"), file.with_extension("rawl"));
        std::fs::write(&code, fragment).unwrap();
        let (i, o) = (Path::new("-i"), Path::new("-o"));
        run("opj_decompress", &[i, &code, o, &raw]);
        let planes = one.stored(&std::fs::read(&raw).unwrap());
        let pixels = planes.len() / usize::from(shape.samples);
        let sample = |i: usize| {
            planes[i % usize::from(shape.samples) * pixels + i / usize::from(shape.samples)]
        };
        (0..planes.len()).map(sample).collect::<Vec<u16>>()
    };
    fragments.iter().flat_map(frame).collect()
}

/// Compresses it in every way. Gives how large the pixels are then.
fn check(dir: &Path, name: &str, image: &DefaultDicomObject) -> [usize; 4] {
    let shape = Shape::of(image);
    let pixels = image.element(tags::PIXEL_DATA).unwrap();
    let expected = shape.stored(&pixels.to_bytes().unwrap());
    Compression::ALL.map(|compression| {
        let mut object = image.clone();
        compression.compress(&mut object).unwrap();
        let meta = object.meta_mut();
        meta.transfer_syntax = compression.uid().into();
        meta.update_information_group_length();
        let file = dir.join(format!("{name}-{compression}.dcm").replace(' ', "-"));
        object.write_to_file(&file).unwrap();
        let found = decoded(compression, &file, shape);
        let wrong = expected.iter().zip(&found).position(|(a, b)| a != b);
        assert_eq!(wrong, None, "{name} as {compression}: {shape:?}");
        assert_eq!(expected.len(), found.len());
        let pixels = object.element(tags::PIXEL_DATA).unwrap();
        let fragments = pixels.fragments().unwrap();
        assert!(fragments.iter().all(|f| f.len() % 2 == 0));
        fragments.iter().map(Vec::len).sum()
    })
}

/// The same numbers every time, without any order.
fn random(i: usize) -> u32 {
    let hash = (i as u32 ^ 0x5bd1).wrapping_mul(0x9E37_79B1);
    (hash ^ hash >> 15).wrapping_mul(0x85EB_CA6B) >> 7
}

#[test]
#[ignore = "needs DCMTK and OpenJPEG"]
fn others_read_every_shape_as_it_was() {
    let dir = dir("compress-shapes");
    let colour = Shape {
        samples: 3,
        allocated: 8,
        bits: 8,
        ..GREY
    };
    let byte = Shape {
        allocated: 8,
        bits: 8,
        ..GREY
    };
    let shapes = [
        ("grey", GREY),
        ("byte", byte),
        ("few", Shape { bits: 6, ..byte }),
        ("half", Shape { bits: 8, ..GREY }),
        (
            "signed5",
            Shape {
                bits: 5,
                signed: true,
                ..GREY
            },
        ),
        ("word", Shape { bits: 16, ..GREY }),
        (
            "signed",
            Shape {
                bits: 16,
                signed: true,
                ..GREY
            },
        ),
        (
            "signed12",
            Shape {
                signed: true,
                ..GREY
            },
        ),
        ("colour", colour),
        ("frames", Shape { frames: 3, ..GREY }),
        (
            "colours",
            Shape {
                frames: 3,
                ..colour
            },
        ),
        (
            "pixel",
            Shape {
                width: 1,
                height: 1,
                ..GREY
            },
        ),
        ("column", Shape { width: 1, ..colour }),
        (
            "row",
            Shape {
                height: 1,
                width: 300,
                ..GREY
            },
        ),
    ];
    for (name, shape) in shapes {
        for (pattern, sample) in [
            ("random", random as fn(usize) -> u32),
            ("flat", |_| 0),
            ("smooth", |i| (i / 7) as u32),
            // the largest steps there are
            ("steps", |i| {
                if i % 5 < 2 {
                    0x8000_0000 >> 1
                } else {
                    u32::MAX >> 1
                }
            }),
            ("lines", |i| if i / 61 % 2 == 0 { 0 } else { u32::MAX }),
            ("extremes", |i| if i % 2 == 0 { 0x8000 } else { 0 }),
        ] {
            let image = shape.image(&dir, sample);
            check(&dir, &format!("{name}-{pattern}"), &image);
        }
    }
}

#[test]
#[ignore = "needs DCMTK and OpenJPEG"]
fn others_read_the_images_of_every_modality_as_they_were() {
    let root = dir("compress-kinds");
    let checked: Vec<bool> = std::thread::scope(|scope| {
        let root = &root;
        let kinds = KINDS.iter().map(|kind| {
            scope.spawn(move || {
                let mut exam = Exam::create(root, "ST1", unscheduled(kind.code)).unwrap();
                exam.start(None).unwrap();
                exam.acquire(1).unwrap();
                let image = open_file(exam.image_path(0)).unwrap();
                let Ok(pixels) = image.element(tags::PIXEL_DATA) else {
                    let mut other = image.clone();
                    assert!(Compression::Rle.compress(&mut other).is_err());
                    return false;
                };
                let raw = pixels.to_bytes().unwrap().len();
                let sizes = check(root, kind.code, &image);
                for (size, compression) in sizes.iter().zip(Compression::ALL) {
                    assert!(*size < raw, "{} as {compression}: {size}", kind.code);
                }
                true
            })
        });
        let kinds: Vec<_> = kinds.collect();
        kinds.into_iter().map(|k| k.join().unwrap()).collect()
    });
    assert_eq!(checked.iter().filter(|image| **image).count(), 18);
    std::fs::remove_dir_all(root).unwrap(); // hundreds of megabytes
}

#[test]
fn what_would_be_lost_is_not_compressed() {
    let dir = dir("compress-not");
    let image = GREY.image(&dir, random);
    let refused = |change: &dyn Fn(&mut DefaultDicomObject)| {
        let mut image = image.clone();
        change(&mut image);
        let before = image.clone();
        for compression in Compression::ALL {
            let error = compression.compress(&mut image).unwrap_err();
            assert!(!error.to_string().is_empty());
            assert_eq!(*image, *before);
        }
    };
    let number = |tag, value: u16| DataElement::new(tag, VR::US, PrimitiveValue::from(value));
    refused(&|image| {
        // an overlay in the bits that are not stored
        let mut pixels = image
            .element(tags::PIXEL_DATA)
            .unwrap()
            .to_multi_int::<u16>()
            .unwrap();
        pixels[7] |= 0x8000;
        let pixels = PrimitiveValue::U16(pixels.into());
        image.put(DataElement::new(tags::PIXEL_DATA, VR::OW, pixels));
    });
    refused(&|image| {
        image.put(number(tags::ROWS, 48)); // more than there are
    });
    refused(&|image| {
        image.put(number(tags::HIGH_BIT, 15));
    });
    refused(&|image| {
        image.put(number(tags::BITS_ALLOCATED, 32));
    });
    refused(&|image| {
        image.put(number(tags::SAMPLES_PER_PIXEL, 3));
        image.put_str(tags::PHOTOMETRIC_INTERPRETATION, VR::CS, "YBR_FULL");
    });
    refused(&|image| {
        image.remove_element(tags::PIXEL_DATA);
    });
}

#[test]
fn the_names_are_those_of_the_settings() {
    for (compression, name) in
        Compression::ALL
            .iter()
            .zip(["rle", "jpeg-lossless", "jpeg-ls", "jpeg-2000"])
    {
        assert_eq!(serde_json::to_value(compression).unwrap(), name);
    }
    assert_eq!(Compression::Jpeg2000.uid(), uids::JPEG2000_LOSSLESS);
}
