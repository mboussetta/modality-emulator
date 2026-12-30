//! Sending somebody's DICOM files as an exam: whose they were must not come through.
mod common;
use common::*;

use std::path::{Path, PathBuf};

use dicom_core::value::{DataSetSequence, PixelFragmentSequence};
use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_dictionary_std::{tags, uids};
use dicom_object::{FileMetaTableBuilder, open_file};
use modality_emulator::dimse::Dataset;
use modality_emulator::workflow::{Exam, check_templates};

fn put(object: &mut Dataset, tag: Tag, vr: VR, value: impl Into<PrimitiveValue>) {
    object.put(DataElement::new(tag, vr, value.into()));
}

fn nested(object: &mut Dataset, tag: Tag, item: Dataset) {
    let items = DataSetSequence::from(vec![item]);
    object.put(DataElement::new(tag, VR::SQ, items));
}

const SECRET: &str = "SECRET";

/// An MR slice with a patient in every corner of it.
fn template(study: &str, series: &str, instance: &str) -> Dataset {
    let mut object = Dataset::new_empty();
    let o = &mut object;
    for (tag, vr, value) in [
        (tags::SPECIFIC_CHARACTER_SET, VR::CS, "ISO_IR 100"),
        (tags::SOP_CLASS_UID, VR::UI, uids::MR_IMAGE_STORAGE),
        (tags::SOP_INSTANCE_UID, VR::UI, instance),
        (tags::STUDY_INSTANCE_UID, VR::UI, study),
        (tags::SERIES_INSTANCE_UID, VR::UI, series),
        (tags::FRAME_OF_REFERENCE_UID, VR::UI, "1.2.3.9"),
        (tags::MODALITY, VR::CS, "MR"),
        (tags::SERIES_NUMBER, VR::IS, "7"),
        (tags::INSTANCE_NUMBER, VR::IS, "31"),
        (tags::PATIENT_NAME, VR::PN, "SECRET^PATIENT"),
        (tags::PATIENT_ID, VR::LO, "SECRET-1"),
        (tags::PATIENT_BIRTH_DATE, VR::DA, "19510203"),
        (tags::OTHER_PATIENT_NAMES, VR::PN, "SECRET^OTHER"),
        (tags::PATIENT_ADDRESS, VR::LO, "SECRET street"),
        (tags::PATIENT_AGE, VR::AS, "075Y"),
        (tags::STUDY_DATE, VR::DA, "19990101"),
        (tags::ACQUISITION_DATE_TIME, VR::DT, "19990101101112"),
        (tags::ACCESSION_NUMBER, VR::SH, SECRET),
        (tags::INSTITUTION_NAME, VR::LO, "SECRET hospital"),
        (tags::OPERATORS_NAME, VR::PN, "SECRET^OPERATOR"),
        (tags::PERFORMING_PHYSICIAN_NAME, VR::PN, "SECRET^DOCTOR"),
        (tags::STUDY_DESCRIPTION, VR::LO, "SECRET disease"),
        (tags::IMAGE_COMMENTS, VR::LT, "SECRET comment"),
        (tags::DEVICE_SERIAL_NUMBER, VR::LO, "SECRET-9"),
        (tags::STATION_NAME, VR::SH, SECRET),
        (tags::PROTOCOL_NAME, VR::LO, "SECRET protocol"),
        (tags::SCANNING_SEQUENCE, VR::CS, "GR"),
        (tags::REPETITION_TIME, VR::DS, "500"),
        (tags::PHOTOMETRIC_INTERPRETATION, VR::CS, "MONOCHROME2"),
        (Tag(0x0029, 0x0010), VR::LO, "SECRET CREATOR"),
        (Tag(0x0029, 0x1010), VR::OB, SECRET),
        (Tag(0x6000, 0x4000), VR::LT, "SECRET overlay"),
        (Tag(0x4000, 0x4000), VR::LT, SECRET),
        (tags::PERFORMED_STATION_NAME, VR::SH, SECRET),
        (tags::CLINICAL_TRIAL_SUBJECT_ID, VR::LO, SECRET),
        (tags::RETRIEVE_URL, VR::UR, "https://SECRET.example"),
    ] {
        put(o, tag, vr, value);
    }
    for (tag, value) in [
        (tags::SAMPLES_PER_PIXEL, 1_u16),
        (tags::ROWS, 128),
        (tags::COLUMNS, 128),
        (tags::BITS_ALLOCATED, 16),
        (tags::BITS_STORED, 12),
        (tags::HIGH_BIT, 11),
        (tags::PIXEL_REPRESENTATION, 0),
    ] {
        put(o, tag, VR::US, value);
    }
    let pixels: Vec<u16> = vec![1000; 128 * 128];
    put(
        o,
        tags::PIXEL_DATA,
        VR::OW,
        PrimitiveValue::U16(pixels.into()),
    );
    // the same within sequences
    let mut region = Dataset::new_empty();
    put(&mut region, tags::CODE_VALUE, VR::SH, "12738006");
    put(&mut region, tags::CODING_SCHEME_DESIGNATOR, VR::SH, "SCT");
    put(&mut region, tags::CODE_MEANING, VR::LO, "Brain");
    nested(o, tags::ANATOMIC_REGION_SEQUENCE, region);
    let mut other = Dataset::new_empty();
    put(
        &mut other,
        tags::REFERENCED_SOP_CLASS_UID,
        VR::UI,
        uids::MR_IMAGE_STORAGE,
    );
    put(
        &mut other,
        tags::REFERENCED_SOP_INSTANCE_UID,
        VR::UI,
        "1.2.3.4.1",
    );
    put(&mut other, tags::PERSON_NAME, VR::PN, "SECRET^NESTED");
    put(&mut other, tags::TEXT_VALUE, VR::UT, "SECRET text");
    put(&mut other, tags::DATE, VR::DA, "19990101");
    put(&mut other, Tag(0x0029, 0x1010), VR::LO, SECRET);
    nested(o, tags::REFERENCED_IMAGE_SEQUENCE, other);
    let mut request = Dataset::new_empty();
    put(&mut request, tags::REQUESTED_PROCEDURE_ID, VR::SH, SECRET);
    nested(o, tags::REQUEST_ATTRIBUTES_SEQUENCE, request);
    object
}

fn write(object: Dataset, path: &Path, syntax: &str) {
    let meta = FileMetaTableBuilder::new().transfer_syntax(syntax);
    object.with_meta(meta).unwrap().write_to_file(path).unwrap();
}

fn started(name: &str) -> (PathBuf, Exam) {
    let root = dir(name);
    let item = worklist_item("ISO_IR 192", "A^بوستة");
    let mut exam = Exam::create(&root.join("exams"), "ST1", item).unwrap();
    exam.start(None).unwrap();
    std::fs::create_dir(root.join("in")).unwrap();
    (root.join("in"), exam)
}

const EXPLICIT: &str = uids::EXPLICIT_VR_LITTLE_ENDIAN;

#[test]
fn nothing_is_left_of_the_patient_of_the_template() {
    for syntax in [EXPLICIT, uids::IMPLICIT_VR_LITTLE_ENDIAN] {
        let (input, mut exam) = started("replay-secret");
        write(
            template("1.2.3", "1.2.3.4", "1.2.3.4.1"),
            &input.join("a"),
            syntax,
        );
        exam.replay(&input.join("a")).unwrap();
        assert_eq!(exam.images.len(), 1);
        let bytes = std::fs::read(exam.image_path(0)).unwrap();
        for secret in [
            "SECRET", "19510203", "19990101", "075Y", "1.2.3.4", "1.2.3.9",
        ] {
            let found = bytes.windows(secret.len()).any(|w| w == secret.as_bytes());
            assert!(!found, "{secret} is in the file");
        }
        let object = open_file(exam.image_path(0)).unwrap();
        // whose it is now
        assert_eq!(
            object.get(tags::PATIENT_NAME).unwrap().to_str().unwrap(),
            "A^بوستة"
        );
        for (tag, value) in [
            (tags::PATIENT_ID, "SIM-0001"),
            (tags::ACCESSION_NUMBER, "ACC1"),
            (tags::STUDY_INSTANCE_UID, "2.25.777"),
            (tags::SPECIFIC_CHARACTER_SET, "ISO_IR 192"),
            (tags::MANUFACTURER, "SIMULATED"),
            (tags::IMAGE_COMMENTS, "SIMULATED"),
            // and what it still is
            (tags::SOP_CLASS_UID, uids::MR_IMAGE_STORAGE),
            (tags::MODALITY, "MR"),
            (tags::SERIES_NUMBER, "7"),
            (tags::INSTANCE_NUMBER, "31"),
            (tags::SCANNING_SEQUENCE, "GR"),
            (tags::REPETITION_TIME, "500"),
        ] {
            assert_eq!(text(&object, tag), value, "{tag}");
        }
        let region = item(&object, tags::ANATOMIC_REGION_SEQUENCE);
        assert_eq!(text(&region, tags::CODE_MEANING), "Brain");
        // a reference to itself still is one
        let other = item(&object, tags::REFERENCED_IMAGE_SEQUENCE);
        let own = text(&object, tags::SOP_INSTANCE_UID);
        assert_eq!(text(&other, tags::REFERENCED_SOP_INSTANCE_UID), own);
        assert_eq!(own, exam.images[0].sop_instance);
        let request = item(&object, tags::REQUEST_ATTRIBUTES_SEQUENCE);
        assert_eq!(text(&request, tags::REQUESTED_PROCEDURE_ID), "RP1");
    }
}

#[test]
fn the_pixels_say_simulated() {
    let (input, mut exam) = started("replay-mark");
    write(
        template("1.2.3", "1.2.3.4", "1.2.3.4.1"),
        &input.join("a"),
        EXPLICIT,
    );
    exam.replay(&input).unwrap();
    let object = open_file(exam.image_path(0)).unwrap();
    let pixels = object.get(tags::PIXEL_DATA).unwrap();
    let pixels = pixels.to_multi_int::<u16>().unwrap();
    let count = |value| pixels.iter().filter(|p| **p == value).count();
    assert_eq!(pixels.len(), 128 * 128);
    // letters two dots wide in a black box, and nothing else touched
    let (white, black) = (count(4095), count(0));
    assert!(white > 400 && black > white, "{white} {black}");
    assert_eq!(white + black, 110 * 18);
    assert_eq!(count(1000), 128 * 128 - 110 * 18);
}

#[test]
fn a_folder_keeps_its_series_and_what_is_not_dicom_is_passed_over() {
    let (input, mut exam) = started("replay-folder");
    std::fs::create_dir(input.join("deeper")).unwrap();
    for (path, series, instance) in [
        ("b", "1.2.3.4", "1.2.3.4.2"),
        ("a", "1.2.3.4", "1.2.3.4.1"),
        ("deeper/c", "1.2.3.5", "1.2.3.5.1"),
    ] {
        write(
            template("1.2.3", series, instance),
            &input.join(path),
            EXPLICIT,
        );
    }
    std::fs::write(input.join("readme.txt"), "not DICOM").unwrap();
    exam.replay(&input).unwrap();
    let read = |i| open_file(exam.image_path(i)).unwrap();
    let objects: Vec<_> = (0..exam.images.len()).map(read).collect();
    assert_eq!(objects.len(), 3);
    let series = |i: usize| text(&objects[i], tags::SERIES_INSTANCE_UID);
    assert!(series(0) == series(1) && series(0) != series(2));
    let frame = |i: usize| text(&objects[i], tags::FRAME_OF_REFERENCE_UID);
    assert_eq!(frame(0), frame(2), "one frame of reference stays one");
    assert!(
        exam.is_acquired(true),
        "no report on somebody else's images"
    );
    exam.complete(None).unwrap();

    // sent once more, they are other objects
    let (_, mut again) = started("replay-folder-again");
    again.replay(&input).unwrap();
    assert!(again.images[0].sop_instance != exam.images[0].sop_instance);
}

#[test]
fn compressed_pixels_are_sent_as_they_are() {
    let (input, mut exam) = started("replay-compressed");
    let mut object = template("1.2.3", "1.2.3.4", "1.2.3.4.1");
    let fragment = vec![1_u8, 2, 3, 4];
    object.put(DataElement::new(
        tags::PIXEL_DATA,
        VR::OB,
        PixelFragmentSequence::new(vec![], vec![fragment.clone()]),
    ));
    write(object, &input.join("a"), uids::JPEG_LOSSLESS_SV1);
    exam.replay(&input).unwrap();
    let object = open_file(exam.image_path(0)).unwrap();
    assert_eq!(object.meta().transfer_syntax(), uids::JPEG_LOSSLESS_SV1);
    let pixels = object.get(tags::PIXEL_DATA).unwrap();
    assert_eq!(pixels.fragments().unwrap(), [fragment]);
    assert_eq!(text(&object, tags::IMAGE_COMMENTS), "SIMULATED");
    // its pixels do not say so, and a film has no tags
    assert_eq!((exam.unmarked(), exam.printable().count()), (1, 0));
    assert!(exam.print(&peer("NOBODY", 1)).is_err());
}

#[test]
fn a_plan_among_the_images_is_not_printed() {
    let (input, mut exam) = started("replay-plan");
    let image = template("1.2.3", "1.2.3.4", "1.2.3.4.1");
    write(image, &input.join("a"), EXPLICIT);
    let mut plan = template("1.2.3", "1.2.3.5", "1.2.3.5.1");
    put(
        &mut plan,
        tags::SOP_CLASS_UID,
        VR::UI,
        uids::RT_STRUCTURE_SET_STORAGE,
    );
    for tag in [tags::PIXEL_DATA, tags::ROWS, tags::COLUMNS] {
        plan.remove_element(tag);
    }
    write(plan, &input.join("b"), EXPLICIT);
    exam.replay(&input).unwrap();
    assert_eq!((exam.images.len(), exam.printable().count()), (2, 1));
}

/// One that cannot be cleaned stops all of them, before anything of it is sent.
#[test]
fn what_may_show_the_patient_is_refused() {
    let change = |tag, vr, value: &str| {
        let mut object = template("1.2.3", "1.2.3.4", "1.2.3.4.2");
        put(&mut object, tag, vr, value);
        object
    };
    for (what, object) in [
        (
            "burned in",
            change(tags::BURNED_IN_ANNOTATION, VR::CS, "YES"),
        ),
        (
            "features",
            change(tags::RECOGNIZABLE_VISUAL_FEATURES, VR::CS, "YES"),
        ),
        (
            "a document",
            change(tags::SOP_CLASS_UID, VR::UI, uids::ENCAPSULATED_PDF_STORAGE),
        ),
        (
            "raw data",
            change(tags::SOP_CLASS_UID, VR::UI, uids::RAW_DATA_STORAGE),
        ),
        (
            "no storage class",
            change(tags::SOP_CLASS_UID, VR::UI, uids::VERIFICATION),
        ),
        (
            "the label of a slide",
            change(tags::SPECIMEN_LABEL_IN_IMAGE, VR::CS, "YES"),
        ),
        (
            "a voice",
            change(
                tags::SOP_CLASS_UID,
                VR::UI,
                uids::BASIC_VOICE_AUDIO_WAVEFORM_STORAGE,
            ),
        ),
    ] {
        let (input, mut exam) = started("replay-refused");
        write(
            template("1.2.3", "1.2.3.4", "1.2.3.4.1"),
            &input.join("a"),
            EXPLICIT,
        );
        write(object, &input.join("b"), EXPLICIT);
        let before = std::fs::read_dir(exam.dir()).unwrap().count();
        let error = exam.replay(&input).unwrap_err();
        // paths of exports have names of patients in them, and errors go into the log
        let error = format!("{error:#}");
        assert!(error.contains("file 2 of 2"), "{what}: {error}");
        assert!(!error.contains("replay-refused"), "{what}: {error}");
        // found out before the RIS hears of the exam
        let checked = check_templates(&input).unwrap_err();
        assert_eq!(format!("{checked:#}"), error, "{what}");
        assert!(exam.images.is_empty(), "{what}");
        let after = std::fs::read_dir(exam.dir()).unwrap().count();
        assert_eq!(before, after, "{what}: a file is left");
    }
}

#[test]
fn a_folder_without_dicom_files_is_an_error() {
    let (input, mut exam) = started("replay-empty");
    std::fs::write(input.join("x"), "not DICOM").unwrap();
    assert!(check_templates(&input).is_err());
    assert!(check_templates(&input.join("gone")).is_err());
    assert!(exam.replay(&input).is_err());
    assert!(exam.replay(&input.join("x")).is_err());
    assert!(exam.replay(&input.join("gone")).is_err());
    assert!(!exam.is_acquired(false));
}

/// Sizes that are not true, or too small for the mark, must not end the program.
#[test]
fn odd_pixels_do_no_harm() {
    for (rows, columns) in [(0_u16, 0_u16), (8, 8), (65535, 65535), (128, 1)] {
        let (input, mut exam) = started("replay-odd");
        let mut object = template("1.2.3", "1.2.3.4", "1.2.3.4.1");
        put(&mut object, tags::ROWS, VR::US, rows);
        put(&mut object, tags::COLUMNS, VR::US, columns);
        put(&mut object, tags::HIGH_BIT, VR::US, 60000_u16);
        write(object, &input.join("a"), EXPLICIT);
        exam.replay(&input).unwrap();
        assert_eq!((exam.images.len(), exam.unmarked()), (1, 1));
    }
}

/// An image of 128 by 128 with these samples, every one of them the same.
fn grey(photometric: &str, samples: u16, planar: u16, frames: usize, wide: bool) -> Dataset {
    let mut object = template("1.2.3", "1.2.3.4", "1.2.3.4.1");
    let o = &mut object;
    let bits = if wide { 16_u16 } else { 8 };
    put(o, tags::PHOTOMETRIC_INTERPRETATION, VR::CS, photometric);
    put(o, tags::SAMPLES_PER_PIXEL, VR::US, samples);
    put(o, tags::PLANAR_CONFIGURATION, VR::US, planar);
    put(o, tags::NUMBER_OF_FRAMES, VR::IS, frames.to_string());
    put(o, tags::BITS_ALLOCATED, VR::US, bits);
    put(o, tags::BITS_STORED, VR::US, bits);
    put(o, tags::HIGH_BIT, VR::US, bits - 1);
    put(o, tags::PIXEL_REPRESENTATION, VR::US, u16::from(wide));
    let count = 128 * 128 * usize::from(samples) * frames;
    let (vr, pixels) = if wide {
        (VR::OW, PrimitiveValue::U16(vec![100; count].into()))
    } else {
        (VR::OB, PrimitiveValue::U8(vec![100; count].into()))
    };
    put(o, tags::PIXEL_DATA, vr, pixels);
    object
}

#[test]
fn every_frame_of_every_layout_says_simulated() {
    let box_ = 110 * 18;
    for (photometric, samples, planar, frames, wide, dark) in [
        ("MONOCHROME2", 1_u16, 0, 1, false, 0_u16),
        ("MONOCHROME2", 1, 0, 3, true, 0x8000),
        ("RGB", 3, 0, 2, false, 0),
        ("RGB", 3, 1, 2, false, 0),
        ("YBR_FULL", 3, 0, 1, false, 0),
        ("YBR_FULL", 3, 1, 2, false, 0),
    ] {
        let what = format!("{photometric}, planar {planar}");
        let (input, mut exam) = started("replay-layouts");
        let object = grey(photometric, samples, planar, frames, wide);
        write(object, &input.join("a"), EXPLICIT);
        exam.replay(&input).unwrap();
        assert_eq!(exam.unmarked(), 0, "{what}");
        let object = open_file(exam.image_path(0)).unwrap();
        let pixels = object.get(tags::PIXEL_DATA).unwrap();
        let pixels: Vec<u16> = pixels.to_multi_int().unwrap();
        let samples = usize::from(samples);
        for frame in pixels.chunks_exact(128 * 128 * samples) {
            // the first sample of each pixel says how bright it is
            let (size, step) = if planar == 1 {
                (128 * 128, 1)
            } else {
                (frame.len(), samples)
            };
            let first = || frame[..size].iter().step_by(step);
            let untouched = first().filter(|p| **p == 100).count();
            assert_eq!(untouched, 128 * 128 - box_, "{what}");
            assert!(first().filter(|p| **p == dark).count() > box_ / 2, "{what}");
        }
    }
    // two pixels share their colours: the program cannot draw in that, and says so
    let (input, mut exam) = started("replay-422");
    let object = grey("YBR_FULL_422", 3, 0, 1, false);
    let mut half = object.clone();
    put(
        &mut half,
        tags::PIXEL_DATA,
        VR::OB,
        PrimitiveValue::U8(vec![100; 128 * 128 * 2].into()),
    );
    write(half, &input.join("a"), EXPLICIT);
    exam.replay(&input).unwrap();
    assert_eq!(exam.unmarked(), 1);
}

#[test]
fn an_overlay_within_the_pixels_is_wiped() {
    let (input, mut exam) = started("replay-overlay");
    let mut object = template("1.2.3", "1.2.3.4", "1.2.3.4.1");
    let pixels = PrimitiveValue::U16(vec![0x1000 | 1000; 128 * 128].into());
    put(&mut object, tags::PIXEL_DATA, VR::OW, pixels);
    write(object, &input.join("a"), EXPLICIT);
    exam.replay(&input).unwrap();
    let object = open_file(exam.image_path(0)).unwrap();
    let pixels: Vec<u16> = object
        .get(tags::PIXEL_DATA)
        .unwrap()
        .to_multi_int()
        .unwrap();
    assert!(pixels.contains(&1000) && pixels.iter().all(|p| *p < 4096));
}

/// Whichever of the two comes first in the folder.
#[test]
fn references_between_templates_still_lead_somewhere() {
    let (input, mut exam) = started("replay-references");
    for (path, own, other) in [
        ("a", "1.2.3.4.1", "1.2.3.4.2"),
        ("b", "1.2.3.4.2", "1.2.3.4.1"),
    ] {
        let mut object = template("1.2.3", "1.2.3.4", own);
        let mut reference = Dataset::new_empty();
        put(
            &mut reference,
            tags::REFERENCED_SOP_INSTANCE_UID,
            VR::UI,
            other,
        );
        nested(&mut object, tags::REFERENCED_IMAGE_SEQUENCE, reference);
        write(object, &input.join(path), EXPLICIT);
    }
    exam.replay(&input).unwrap();
    let read = |i| open_file(exam.image_path(i)).unwrap();
    for (from, to) in [(0, 1), (1, 0)] {
        let reference = item(&read(from), tags::REFERENCED_IMAGE_SEQUENCE);
        let uid = text(&reference, tags::REFERENCED_SOP_INSTANCE_UID);
        assert_eq!(uid, exam.images[to].sop_instance);
    }
}

#[test]
fn copies_and_the_index_of_a_disc_are_passed_over() {
    let (input, mut exam) = started("replay-copies");
    let mut index = template("1.2.3", "1.2.3.4", "1.2.3.4.9");
    nested(
        &mut index,
        tags::DIRECTORY_RECORD_SEQUENCE,
        Dataset::new_empty(),
    );
    write(index, &input.join("DICOMDIR"), EXPLICIT);
    for path in ["a", "copy of a"] {
        let object = template("1.2.3", "1.2.3.4", "1.2.3.4.1");
        write(object, &input.join(path), EXPLICIT);
    }
    exam.replay(&input).unwrap();
    assert_eq!(exam.images.len(), 1);
}

/// A coded item of a report.
fn concept(relation: Tag, code: &str, scheme: &str, meaning: &str) -> Dataset {
    let mut name = Dataset::new_empty();
    put(&mut name, tags::CODE_VALUE, VR::SH, code);
    put(&mut name, tags::CODING_SCHEME_DESIGNATOR, VR::SH, scheme);
    put(&mut name, tags::CODE_MEANING, VR::LO, meaning);
    let mut item = Dataset::new_empty();
    nested(&mut item, relation, name);
    item
}

#[test]
fn what_else_tells_of_the_patient_does_not_come_through() {
    let (input, mut exam) = started("replay-details");
    let mut object = template("1.2.3", "1.2.3.4", "1.2.3.4.1");
    let o = &mut object;
    let named =
        |code, scheme, meaning| concept(tags::CONCEPT_NAME_CODE_SEQUENCE, code, scheme, meaning);
    let mut weight = named("29463-7", "LN", "Patient Weight");
    let mut value = Dataset::new_empty();
    put(&mut value, tags::NUMERIC_VALUE, VR::DS, "187.5");
    nested(&mut weight, tags::MEASURED_VALUE_SEQUENCE, value);
    let mut words = named("121071", "DCM", "Finding");
    put(&mut words, tags::TEXT_VALUE, VR::UT, "SECRET finding");
    let mut length = named("29436-3", "LN", "Left Ventricle Internal Dimension");
    let mut value = Dataset::new_empty();
    put(&mut value, tags::NUMERIC_VALUE, VR::DS, "47.25");
    nested(&mut length, tags::MEASURED_VALUE_SEQUENCE, value);
    let content = DataSetSequence::from(vec![weight, words, length]);
    o.put(DataElement::new(tags::CONTENT_SEQUENCE, VR::SQ, content));
    put(o, tags::GPS_LATITUDE, VR::DS, "33.5731");
    put(o, tags::GPS_LATITUDE_REF, VR::CS, "N");
    put(o, tags::CONTENT_LABEL, VR::CS, "DR_SECRET");
    put(o, Tag(0x0020, 0x3401), VR::CS, "SECRET_7");
    // made by adding to a number of the standard, which is no number of the standard
    let uid = "1.2.840.10008.5.1.4.1.1.4.19990101.1011";
    put(o, tags::SYNCHRONIZATION_FRAME_OF_REFERENCE_UID, VR::UI, uid);
    // what tells the parts of the image apart, and the leads of an ECG
    put(o, tags::STACK_ID, VR::SH, "2");
    let lead = concept(
        tags::CHANNEL_SOURCE_SEQUENCE,
        "5.6.3-9-2",
        "SCPECG",
        "Lead II",
    );
    nested(o, tags::CHANNEL_DEFINITION_SEQUENCE, lead);
    write(object, &input.join("a"), EXPLICIT);
    exam.replay(&input).unwrap();
    let object = open_file(exam.image_path(0)).unwrap();
    let dump = format!("{:?}", *object);
    for gone in ["187.5", "SECRET", "33.5731", uid] {
        assert!(!dump.contains(gone), "{gone} came through");
    }
    assert!(object.get(tags::GPS_LATITUDE_REF).is_none());
    assert_eq!(text(&object, tags::CONTENT_LABEL), "SIMULATED");
    assert_eq!(text(&object, tags::STACK_ID), "2");
    for kept in ["47.25", "Lead II"] {
        assert!(dump.contains(kept), "{kept} is lost");
    }
}

/// Not valid, but each is an image of its own.
#[test]
fn templates_without_a_uid_do_not_replace_each_other() {
    let (input, mut exam) = started("replay-no-uid");
    for path in ["a", "b"] {
        let mut object = template("1.2.3", "1.2.3.4", "1.2.3.4.1");
        object.remove_element(tags::SOP_INSTANCE_UID);
        let meta = FileMetaTableBuilder::new()
            .transfer_syntax(EXPLICIT)
            .media_storage_sop_instance_uid("1.2.3.4.1");
        let file = object.with_meta(meta).unwrap();
        file.write_to_file(input.join(path)).unwrap();
    }
    exam.replay(&input).unwrap();
    assert_eq!(exam.images.len(), 2);
    assert_ne!(exam.images[0].sop_instance, exam.images[1].sop_instance);
}

#[test]
fn a_part_of_a_report_that_was_only_on_the_patient_leaves_no_empty_one() {
    let (input, mut exam) = started("replay-characteristics");
    let name = tags::CONCEPT_NAME_CODE_SEQUENCE;
    let mut part = concept(name, "121118", "DCM", "Patient Characteristics");
    let age = concept(name, "121033", "DCM", "Subject Age");
    nested(&mut part, tags::CONTENT_SEQUENCE, age);
    let mut object = template("1.2.3", "1.2.3.4", "1.2.3.4.1");
    nested(&mut object, tags::CONTENT_SEQUENCE, part);
    write(object, &input.join("a"), EXPLICIT);
    exam.replay(&input).unwrap();
    let object = open_file(exam.image_path(0)).unwrap();
    let part = item(&object, tags::CONTENT_SEQUENCE);
    assert!(part.get(tags::CONTENT_SEQUENCE).is_none());
}

#[test]
fn notes_within_compressed_pixels_are_taken_out() {
    // start, JFIF, EXIF, a comment, a table, start of scan with its data, end
    let jpeg =
        b"\xFF\xD8\xFF\xE0\0\x04JF\xFF\xE1\0\x08SECRET\xFF\xFE\0\x09SECRET!\xFF\xDB\0\x03\x01\
        \xFF\xDA\0\x02\x05\xFF\0\xFE\xFF\xD9";
    let clean = b"\xFF\xD8\xFF\xE0\0\x04JF\xFF\xDB\0\x03\x01\xFF\xDA\0\x02\x05\xFF\0\xFE\xFF\xD9";
    let (input, mut exam) = started("replay-notes");
    let mut object = template("1.2.3", "1.2.3.4", "1.2.3.4.1");
    let frames = vec![jpeg.to_vec(), jpeg.to_vec()];
    let offsets = vec![0, 8 + jpeg.len() as u32];
    object.put(DataElement::new(
        tags::PIXEL_DATA,
        VR::OB,
        PixelFragmentSequence::new(offsets, frames),
    ));
    let extended = PrimitiveValue::U64(vec![0, 8 + jpeg.len() as u64].into());
    put(&mut object, tags::EXTENDED_OFFSET_TABLE, VR::OV, extended);
    write(object, &input.join("a"), uids::JPEG_BASELINE8_BIT);
    exam.replay(&input).unwrap();
    assert_eq!(exam.unmarked(), 1);
    let object = open_file(exam.image_path(0)).unwrap();
    let pixels = object.get(tags::PIXEL_DATA).unwrap();
    for fragment in pixels.fragments().unwrap() {
        assert_eq!(fragment[..clean.len()], clean[..]);
        assert!(fragment.len() - clean.len() < 2);
    }
    // the second frame begins where the table says
    let second = 8 + pixels.fragments().unwrap()[0].len() as u32;
    assert_eq!(pixels.offset_table().unwrap(), [0, second]);
    assert!(object.get(tags::EXTENDED_OFFSET_TABLE).is_none());
}

#[test]
fn a_template_is_sent_in_place_of_what_the_kind_makes() {
    let (input, mut exam) = started("replay-usual");
    write(
        template("1.2.3", "1.2.3.4", "1.2.3.4.1"),
        &input.join("a"),
        EXPLICIT,
    );
    exam.acquire_usual(true, Some(&input)).unwrap();
    assert_eq!(exam.images.len(), 1);
    assert!(exam.is_acquired(true));
}
