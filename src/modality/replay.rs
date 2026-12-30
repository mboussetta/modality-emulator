//! Somebody's DICOM files, sent as the images of an exam. Whatever may say whose they were is
//! replaced or left out; what cannot be cleaned is refused.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, ensure};
use dicom_core::header::Header;
use dicom_core::value::{DataSetSequence, PixelFragmentSequence, Value};
use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_dictionary_std::{tags, uids};
use dicom_object::{OpenFileOptions, ReadError, open_file};

use super::common;
use super::image::Format;
use crate::dimse::Dataset;
use crate::mpps::{SIMULATED, text};
use crate::workflow::{Exam, Image, ImageState, new_uid, write_file};

const STORAGE: &str = "1.2.840.10008.5.1.4.1.1.";
/// Coding schemes that everybody uses, so that their codes and meanings say nothing about anybody.
const SCHEMES: [&str; 11] = [
    "DCM", "SCT", "SRT", "SNM3", "LN", "UCUM", "MDC", "RADLEX", "FMA", "UMLS", "SCPECG",
];
/// What a report may say of the patient: name, ID, birth date, sex, age, height and weight.
const OF_THE_PATIENT: [&str; 14] = [
    "121029", "121030", "121031", "121032", "121033", "8302-2", "3137-7", "50373000", "29463-7",
    "3141-9", "27113001", "8277-6", "39156-5", "60621009",
];
const NATIVE: [&str; 2] = [
    uids::EXPLICIT_VR_LITTLE_ENDIAN,
    uids::IMPLICIT_VR_LITTLE_ENDIAN,
];
/// Not compressed pixels either, but of no use in what this program sends.
const OTHER_NATIVE: [&str; 2] = [
    "1.2.840.10008.1.2.2", // big endian, retired
    uids::DEFLATED_EXPLICIT_VR_LITTLE_ENDIAN,
];

/// The new UID for each one of the templates, so that what belonged together still does.
type Uids = HashMap<String, String>;

/// Finds out whether `read` would refuse, without the pixels, which are most of a file.
pub(crate) fn check(path: &Path) -> Result<()> {
    let options = || OpenFileOptions::new().read_until(tags::PIXEL_DATA);
    let objects = each(path, |file| {
        let file = options().open_file(file).map_err(without_path)?;
        let syntax = file.meta().transfer_syntax().to_owned();
        Ok(is_object(&file, &syntax)?.then_some(()))
    });
    objects.map_err(|(error, _)| error).map(|_| ())
}

/// Writes the objects made from the DICOM file, or from all those in the folder, into the
/// directory of the exam. All of them or none.
pub(crate) fn read(exam: &Exam, path: &Path) -> Result<Vec<Image>> {
    let (mut uids, mut seen) = (Uids::new(), HashSet::new());
    let images = each(path, |file| replay(exam, file, &mut uids, &mut seen));
    images.map_err(|(error, made)| {
        for image in &made {
            let _ = fs::remove_file(exam.file(image)); // the error matters more
        }
        error
    })
}

/// What `make` makes of each of the DICOM files, or the error and what was made before it.
/// The errors do not name the file: exports have names of patients in their paths.
fn each<T>(
    path: &Path,
    mut make: impl FnMut(&Path) -> Result<Option<T>>,
) -> Result<Vec<T>, (anyhow::Error, Vec<T>)> {
    let (mut files, mut made) = (Vec::new(), Vec::new());
    if let Err(error) = find(path, &mut files) {
        return Err((error.context("cannot read the templates"), made));
    }
    files.sort();
    for (i, file) in files.iter().enumerate() {
        match make(file) {
            Ok(one) => made.extend(one),
            Err(error) => {
                let (number, count) = (i + 1, files.len());
                let which = format!("cannot use file {number} of {count} of the templates");
                return Err((error.context(which), made));
            }
        }
    }
    if made.is_empty() {
        return Err((anyhow!("there are no DICOM objects in the templates"), made));
    }
    Ok(made)
}

fn without_path(error: ReadError) -> anyhow::Error {
    anyhow!("{}", anyhow::Error::from(error).root_cause())
}

/// The DICOM files in a folder and the folders within it, or the file itself.
fn find(path: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    if !path.is_dir() {
        let mut start = Vec::new();
        File::open(path)?.take(132).read_to_end(&mut start)?;
        if start.get(128..) == Some(b"DICM") {
            files.push(path.into());
        }
        return Ok(());
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        // a link to a folder may lead back here, and what is neither may never end
        if entry.file_type()?.is_dir() || entry.path().is_file() {
            find(&entry.path(), files)?;
        }
    }
    Ok(())
}

/// The text of an element, or nothing if there is none.
fn value(object: &Dataset, tag: Tag) -> String {
    let value = object.get(tag).and_then(|e| e.to_str().ok());
    let value = value.map(|v| v.trim_matches([' ', '\0']).to_owned());
    value.unwrap_or_default()
}

/// Whether this is an object to send, and not the index of a disc. An error if it cannot be
/// cleaned.
fn is_object(template: &Dataset, syntax: &str) -> Result<bool> {
    if template.get(tags::DIRECTORY_RECORD_SEQUENCE).is_some() {
        return Ok(false);
    }
    let sop_class = value(template, tags::SOP_CLASS_UID);
    let kind = sop_class.strip_prefix(STORAGE);
    let kind = kind.context("it is not an object that a modality sends")?;
    // none can be searched for the name of the patient
    ensure!(
        !kind.starts_with("104.") && !kind.starts_with("9.4.") && kind != "66",
        "a document, a voice or raw data may name the patient"
    );
    for tag in [
        tags::BURNED_IN_ANNOTATION,
        tags::RECOGNIZABLE_VISUAL_FEATURES,
        tags::SPECIMEN_LABEL_IN_IMAGE,
    ] {
        ensure!(
            value(template, tag) != "YES",
            "its pixels show who the patient is"
        );
    }
    ensure!(
        !OTHER_NATIVE.contains(&syntax),
        "the transfer syntax {syntax} is not supported"
    );
    Ok(true)
}

/// `None` if there is nothing to send, or an object that was there already.
fn replay(
    exam: &Exam,
    path: &Path,
    uids: &mut Uids,
    seen: &mut HashSet<String>,
) -> Result<Option<Image>> {
    let file = open_file(path).map_err(without_path)?;
    let syntax = file.meta().transfer_syntax().to_owned();
    let template = file.into_inner();
    if !is_object(&template, &syntax)? {
        return Ok(None);
    }
    let pixels = template.get(tags::PIXEL_DATA);
    let compressed = pixels.is_some_and(|p| p.fragments().is_some());
    ensure!(
        !(NATIVE.contains(&syntax.as_str()) && compressed),
        "its pixels are compressed and its header says that they are not"
    );
    let value = |tag| value(&template, tag);

    let original = value(tags::SOP_INSTANCE_UID);
    if !original.is_empty() && !seen.insert(original.clone()) {
        return Ok(None);
    }
    // another template may have referred to it
    let sop_instance = uids.remove(&original).unwrap_or_else(new_uid);
    if !original.is_empty() {
        uids.insert(original, sop_instance.clone());
    }
    uids.insert(value(tags::STUDY_INSTANCE_UID), exam.study_uid.clone());
    let series = value(tags::SERIES_INSTANCE_UID);
    let series = uids.entry(series).or_insert_with(new_uid).clone();

    let mut object = clean(&template, exam, uids);
    let marked = mark(&mut object).is_some();
    for element in common(exam, 1, &sop_instance) {
        // these say what the template is
        let own = [tags::MODALITY, tags::SERIES_NUMBER, tags::INSTANCE_NUMBER];
        if !own.contains(&element.tag()) || value(element.tag()).is_empty() {
            object.put(element);
        }
    }
    object.put(text(tags::SERIES_INSTANCE_UID, VR::UI, &series));
    let is_image = object.get(tags::ROWS).is_some();
    if is_image {
        object.put(text(tags::IMAGE_COMMENTS, VR::LT, SIMULATED));
    }
    let image = Image {
        sop_class: value(tags::SOP_CLASS_UID),
        sop_instance,
        state: ImageState::Acquired,
        series: Some(series),
        unmarked: is_image && !marked,
    };
    let syntax = if compressed { &syntax } else { NATIVE[0] };
    let path = exam.file(&image);
    let written = write_file(object, &image.sop_class, &image.sop_instance, syntax, &path);
    if let Err(error) = written {
        let _ = fs::remove_file(path);
        return Err(error);
    }
    Ok(Some(image))
}

/// Whether nothing of an element can be kept.
fn is_dropped(tag: Tag, vr: VR) -> bool {
    match tag.group() {
        // private; patient, trial, place, request, visit, storage media with its thumbnails
        group if group % 2 == 1 => return true,
        0x0010 | 0x0012 | 0x0016 | 0x0032 | 0x0038 | 0x0088 => return true,
        // curves, overlays, signatures and what was changed before, padding
        0x5000..0x5100 | 0x6000..0x6100 | 0x0400 | 0x4FFE | 0xFFFA.. => return true,
        _ => {}
    }
    match vr {
        VR::UN | VR::UR | VR::AS => return true,
        VR::OB => {
            let known = [tags::PIXEL_DATA, tags::ICC_PROFILE, tags::WAVEFORM_DATA];
            return !known.contains(&tag);
        }
        _ => {}
    }
    // the length of a group is no longer true
    tag.element() == 0
        || [
            tags::SPECIFIC_CHARACTER_SET,
            tags::TIMEZONE_OFFSET_FROM_UTC,
            Tag(0x0020, 0x3401), // of the device that changed it, retired
            tags::REFERENCED_STUDY_SEQUENCE,
            tags::REFERENCED_PERFORMED_PROCEDURE_STEP_SEQUENCE,
            tags::REFERENCED_PATIENT_SEQUENCE,
            tags::REQUEST_ATTRIBUTES_SEQUENCE,
            // where the frames were before `without_notes`; the pixels have a table of their own
            tags::EXTENDED_OFFSET_TABLE,
            tags::EXTENDED_OFFSET_TABLE_LENGTHS,
            tags::ENCAPSULATED_PIXEL_DATA_VALUE_TOTAL_LENGTH,
        ]
        .contains(&tag)
}

/// What is left of a data set, or an item of one, once nobody can tell whose it was.
fn clean(template: &Dataset, exam: &Exam, uids: &mut Uids) -> Dataset {
    let scheme = template.get(tags::CODING_SCHEME_DESIGNATOR);
    let scheme = scheme.and_then(|s| s.to_str().ok());
    let is_code = scheme.is_some_and(|s| SCHEMES.contains(&s.trim()));
    let mut object = Dataset::new_empty();
    for element in template {
        let (tag, vr) = (element.tag(), element.vr());
        if is_dropped(tag, vr) {
            continue;
        }
        let new = match element.value() {
            Value::Sequence(items) => {
                let items = items.items().iter().filter(|item| !is_of_the_patient(item));
                let items: Vec<_> = items.map(|item| clean(item, exam, uids)).collect();
                // may be absent, but not empty
                if items.is_empty() && tag == tags::CONTENT_SEQUENCE {
                    continue;
                }
                Value::from(DataSetSequence::from(items))
            }
            Value::Primitive(value) => match clean_value(tag, vr, value, is_code, exam, uids) {
                Some(value) => value.into(),
                None => continue,
            },
            Value::PixelSequence(pixels) => without_notes(pixels).into(),
        };
        object.put(DataElement::new(tag, vr, new));
    }
    object
}

/// Some programs make their own UIDs by adding a date or the like to one of the standard.
fn is_of_the_standard(uid: &str) -> bool {
    let number = uid.strip_prefix("1.2.840.10008.");
    number.is_some_and(|n| n.split('.').all(|part| part.len() <= 4))
}

/// Whether an item of a report says something about the patient, and not about the images.
fn is_of_the_patient(item: &Dataset) -> bool {
    let name = item.get(tags::CONCEPT_NAME_CODE_SEQUENCE);
    let name = name.and_then(|name| name.items()?.first());
    name.is_some_and(|name| OF_THE_PATIENT.contains(&value(name, tags::CODE_VALUE).as_str()))
}

/// Compressed pixels without the comments, EXIF and so on that JPEG files have in front of them.
fn without_notes(pixels: &PixelFragmentSequence<Vec<u8>>) -> PixelFragmentSequence<Vec<u8>> {
    let (mut old, mut new) = (0u64, 0u64);
    let mut moved = HashMap::new();
    let fragments = pixels.fragments().iter().map(|fragment| {
        let mut clean = strip(fragment)
            .filter(|clean| clean.len() < fragment.len())
            .unwrap_or_else(|| fragment.clone());
        clean.resize(clean.len().next_multiple_of(2), 0);
        moved.insert(old, new);
        // each has a tag and a length in front
        old += 8 + fragment.len().next_multiple_of(2) as u64;
        new += 8 + clean.len() as u64;
        clean
    });
    let fragments: Vec<_> = fragments.collect();
    // where the frames begin; it may be empty, and is better so than wrong
    let offsets = pixels.offset_table().iter();
    let offsets: Option<Vec<_>> = offsets
        .map(|at| u32::try_from(*moved.get(&u64::from(*at))?).ok())
        .collect();
    PixelFragmentSequence::new(offsets.unwrap_or_default(), fragments)
}

/// `None` if this is not the start of a JPEG, JPEG-LS or JPEG 2000 image.
fn strip(image: &[u8]) -> Option<Vec<u8>> {
    let (start, mut rest) = image.split_at_checked(2)?;
    if !matches!(start, [0xFF, 0xD8 | 0x4F]) {
        return None;
    }
    let mut clean = start.to_vec();
    loop {
        match *rest {
            [0xFF, 0xFF, ..] => rest = &rest[1..], // padding
            // the first scan or tile: from here on it is the image itself
            [0xFF, 0xDA | 0x90, ..] => {
                clean.extend(rest);
                return Some(clean);
            }
            [0xFF, marker, high, low, ..] => {
                let length = usize::from(u16::from_be_bytes([high, low]));
                let (segment, after) = rest.split_at_checked(2 + length)?;
                // comments and what applications add, but for JFIF and for how colours are coded
                if !matches!(marker, 0xFE | 0x64 | 0xE1..=0xE7 | 0xE9..=0xED | 0xEF) {
                    clean.extend(segment);
                }
                rest = after;
            }
            _ => return None,
        }
    }
}

fn clean_value(
    tag: Tag,
    vr: VR,
    value: &PrimitiveValue,
    is_code: bool,
    exam: &Exam,
    uids: &mut Uids,
) -> Option<PrimitiveValue> {
    let words = value.to_str();
    if words.trim_matches([' ', '\0', '\\']).is_empty() {
        return Some(value.clone());
    }
    let new = match vr {
        VR::DA => exam.date.clone(),
        VR::TM => exam.time.clone(),
        VR::DT => format!("{}{}", exam.date, exam.time),
        VR::UI => {
            let uid = |uid: &str| match uid.trim_matches([' ', '\0']) {
                known if is_of_the_standard(known) => known.to_owned(),
                other => uids.entry(other.to_owned()).or_insert_with(new_uid).clone(),
            };
            words.split('\\').map(uid).collect::<Vec<_>>().join("\\")
        }
        VR::LO | VR::SH | VR::ST | VR::LT | VR::UT | VR::UC | VR::AE | VR::PN => {
            let of_code = [
                tags::CODE_VALUE,
                tags::CODING_SCHEME_DESIGNATOR,
                tags::CODING_SCHEME_VERSION,
                tags::CODE_MEANING,
                tags::LONG_CODE_VALUE,
            ];
            let is_unit = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
            let kept = match tag {
                tags::RESCALE_TYPE => words.trim().chars().all(is_unit),
                // these tell the parts of an image apart
                tags::STACK_ID | tags::OPTICAL_PATH_IDENTIFIER => {
                    let number = words.trim();
                    number.len() <= 4 && number.bytes().all(|b| b.is_ascii_digit())
                }
                _ => is_code && of_code.contains(&tag) && words.is_ascii(),
            };
            if kept {
                return Some(value.clone());
            }
            SIMULATED.into()
        }
        VR::CS if tag == tags::CONTENT_LABEL => SIMULATED.into(),
        VR::CS | VR::DS | VR::IS if !words.is_ascii() => return None,
        _ => return Some(value.clone()),
    };
    Some(PrimitiveValue::from(new))
}

/// Burns "SIMULATED" into pixels that are not compressed, if they are as many as the image says.
/// `None` if it did not.
fn mark(object: &mut Dataset) -> Option<()> {
    let number = |tag| object.get(tag)?.to_int::<u32>().ok();
    let size = |tag| number(tag).map(|n| n as usize);
    let (bits, high) = (number(tags::BITS_STORED)?, number(tags::HIGH_BIT)?);
    let allocated = number(tags::BITS_ALLOCATED)?;
    let shift = (high + 1).checked_sub(bits)?;
    if !matches!(allocated, 8 | 16) || bits == 0 || high >= allocated {
        return None;
    }
    let format = Format {
        width: size(tags::COLUMNS)?,
        height: size(tags::ROWS)?,
        bits: bits as u16,
        samples: size(tags::SAMPLES_PER_PIXEL)?,
    };
    let area = format.width.checked_mul(format.height)?;
    let samples = area.checked_mul(format.samples)?;
    let frames = size(tags::NUMBER_OF_FRAMES).unwrap_or(1);
    let count = samples.checked_mul(frames)?;
    let (low, top) = match number(tags::PIXEL_REPRESENTATION) {
        Some(1) => (-1_i32 << (bits - 1), (1 << (bits - 1)) - 1),
        _ => (0, (1 << bits) - 1),
    };
    let photometric = object.get(tags::PHOTOMETRIC_INTERPRETATION)?.to_str();
    // brightness is only the first of its samples
    let is_ybr = photometric.ok()?.trim() == "YBR_FULL";
    let planar = number(tags::PLANAR_CONFIGURATION) == Some(1);

    let bytes = object.get(tags::PIXEL_DATA)?.to_bytes().ok()?;
    let mut pixels: Vec<u16> = if allocated == 16 {
        let pairs = bytes.as_chunks().0.iter();
        pairs.map(|&pair| u16::from_le_bytes(pair)).collect()
    } else {
        bytes.iter().map(|&byte| byte.into()).collect()
    };
    if count == 0 || pixels.len() < count || format.scale() == 0 {
        return None;
    }
    // the bits that are not in use may hold an overlay, with the name of the patient
    for pixel in &mut pixels {
        *pixel = if low < 0 {
            let unused = 15 - high;
            ((*pixel << unused) as i16 >> (unused + shift) << shift) as u16
        } else {
            *pixel & (top << shift) as u16
        };
    }
    for frame in pixels[..count].chunks_exact_mut(samples) {
        for pixel in 0..area {
            let Some(dot) = format.mark(pixel % format.width, pixel / format.width) else {
                continue;
            };
            for sample in 0..format.samples {
                let value = match dot {
                    _ if is_ybr && sample > 0 => 1 << (bits - 1),
                    true => top,
                    false => low,
                };
                let at = if planar {
                    sample * area + pixel
                } else {
                    pixel * format.samples + sample
                };
                frame[at] = (value << shift) as u16;
            }
        }
    }
    let (vr, value) = if allocated == 16 {
        (VR::OW, PrimitiveValue::U16(pixels.into()))
    } else {
        let bytes = pixels.into_iter().map(|p| p as u8).collect();
        (VR::OB, PrimitiveValue::U8(bytes))
    };
    object.put(DataElement::new(tags::PIXEL_DATA, vr, value));
    Some(())
}
