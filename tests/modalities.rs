//! What each kind of station makes.
mod common;
use common::*;

use std::sync::mpsc::channel;

use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_dictionary_std::{tags, uids};
use dicom_object::open_file;
use modality_emulator::dimse::{Dataset, Operation, command_field, response};
use modality_emulator::modality::KINDS;
use modality_emulator::workflow::{Exam, unscheduled};

/// The worklist item for a modality other than CT.
fn scheduled(modality: &str) -> Dataset {
    let mut item = worklist_item("ISO_IR 192", "A^B");
    let mut step = common::item(&item, tags::SCHEDULED_PROCEDURE_STEP_SEQUENCE);
    step.put(DataElement::new(
        tags::MODALITY,
        VR::CS,
        PrimitiveValue::from(modality),
    ));
    let steps = dicom_core::value::DataSetSequence::from(vec![step]);
    item.put(DataElement::new(
        tags::SCHEDULED_PROCEDURE_STEP_SEQUENCE,
        VR::SQ,
        steps,
    ));
    item
}

/// The objects of an exam of this modality, read back from their files.
fn objects(test: &str, modality: &str, count: usize) -> Vec<Dataset> {
    let root = dir(&format!("{test}-{modality}"));
    let mut exam = Exam::create(&root, "ST1", scheduled(modality)).unwrap();
    exam.start(None).unwrap();
    exam.acquire(count).unwrap();
    let files = (0..count).map(|i| open_file(exam.image_path(i)).unwrap());
    files
        .zip(&exam.images)
        .map(|(file, image)| {
            assert_eq!(file.meta().media_storage_sop_class_uid(), image.sop_class);
            file.into_inner()
        })
        .collect()
}

fn number(object: &Dataset, tag: Tag) -> usize {
    text(object, tag).trim().parse().unwrap()
}

fn numbers(object: &Dataset, tag: Tag) -> Vec<f64> {
    object.get(tag).unwrap().to_multi_float64().unwrap()
}

#[test]
fn each_modality_makes_its_own_kind_of_object() {
    for (modality, classes) in [
        ("CT", &[uids::CT_IMAGE_STORAGE][..]),
        ("DX", &[uids::DIGITAL_X_RAY_IMAGE_STORAGE_FOR_PRESENTATION]),
        (
            "US",
            &[
                uids::ULTRASOUND_IMAGE_STORAGE,
                uids::ULTRASOUND_MULTI_FRAME_IMAGE_STORAGE,
            ],
        ),
        ("XA", &[uids::X_RAY_ANGIOGRAPHIC_IMAGE_STORAGE]),
        ("ECG", &[uids::TWELVE_LEAD_ECG_WAVEFORM_STORAGE]),
        ("HD", &[uids::HEMODYNAMIC_WAVEFORM_STORAGE]),
        ("OT", &[uids::SECONDARY_CAPTURE_IMAGE_STORAGE]),
    ] {
        let objects = objects("class", modality, classes.len());
        for (object, class) in objects.iter().zip(classes) {
            assert_eq!(text(object, tags::SOP_CLASS_UID), *class);
            assert_eq!(text(object, tags::MODALITY), modality);
            // the worklist reaches every kind
            assert_eq!(text(object, tags::PATIENT_ID), "SIM-0001");
            assert_eq!(text(object, tags::ACCESSION_NUMBER), "ACC1");
            assert_eq!(text(object, tags::STUDY_INSTANCE_UID), "2.25.777");
            // and every kind says what it is
            assert_eq!(text(object, tags::MANUFACTURER), "SIMULATED");
            assert_eq!(text(object, tags::SERIES_DESCRIPTION), "SIMULATED");
        }
    }
}

#[test]
fn pixel_data_has_the_size_that_the_image_says() {
    for (modality, count, frames) in [
        ("CT", 1, vec![1]),
        ("DX", 1, vec![1]),
        ("US", 2, vec![1, 30]),
        ("XA", 1, vec![30]),
        ("OT", 1, vec![1]),
    ] {
        for (object, frames) in objects("size", modality, count).iter().zip(frames) {
            let found = object.get(tags::NUMBER_OF_FRAMES);
            let found = found.map_or(1, |n| n.to_int::<usize>().unwrap());
            assert_eq!(found, frames, "{modality}");
            let size = number(object, tags::ROWS)
                * number(object, tags::COLUMNS)
                * number(object, tags::SAMPLES_PER_PIXEL)
                * number(object, tags::BITS_ALLOCATED)
                / 8;
            let pixels = object.get(tags::PIXEL_DATA).unwrap().to_bytes().unwrap();
            assert_eq!(pixels.len(), size * frames, "{modality}");
            if frames > 1 {
                assert_ne!(pixels[..size], pixels[size * 10..size * 11], "{modality}");
            }
        }
    }
}

#[test]
fn ct_slices_form_a_volume() {
    let slices = objects("volume", "CT", 3);
    let position = |i: usize| numbers(&slices[i], tags::IMAGE_POSITION_PATIENT);
    let step = position(1)[2] - position(0)[2];
    assert_eq!(step, numbers(&slices[0], tags::SLICE_THICKNESS)[0]);
    assert_eq!(position(2)[2] - position(1)[2], step);
    assert_eq!(position(0)[..2], position(2)[..2]);
    let frame = |i: usize| text(&slices[i], tags::FRAME_OF_REFERENCE_UID);
    assert!(frame(0).starts_with("2.25.") && frame(0) == frame(2));
    // Hounsfield units: air around the patient is -1000 or so
    let first = slices[0].get(tags::PIXEL_DATA).unwrap();
    let first = first.to_multi_int::<u16>().unwrap()[0];
    let air = f64::from(first) * numbers(&slices[0], tags::RESCALE_SLOPE)[0]
        + numbers(&slices[0], tags::RESCALE_INTERCEPT)[0];
    assert!((-1024.0..-950.0).contains(&air), "{air}");
}

/// The samples of a waveform by channel, and its only multiplex group.
fn channels(object: &Dataset) -> (Vec<Vec<i16>>, Dataset) {
    let group = item(object, tags::WAVEFORM_SEQUENCE);
    let count = number(&group, tags::NUMBER_OF_WAVEFORM_CHANNELS);
    let samples = group.get(tags::WAVEFORM_DATA).unwrap();
    let samples = samples.to_bytes().unwrap();
    let samples: Vec<i16> = samples
        .as_chunks()
        .0
        .iter()
        .map(|&pair| i16::from_le_bytes(pair))
        .collect();
    assert_eq!(
        samples.len(),
        count * number(&group, tags::NUMBER_OF_WAVEFORM_SAMPLES)
    );
    let channel = |c| samples.iter().skip(c).step_by(count).copied().collect();
    ((0..count).map(channel).collect(), group)
}

fn channel_definitions(group: &Dataset) -> Vec<Dataset> {
    let definitions = group.get(tags::CHANNEL_DEFINITION_SEQUENCE).unwrap();
    definitions.items().unwrap().to_vec()
}

#[test]
fn an_ecg_has_twelve_leads_that_agree() {
    let ecg = objects("leads", "ECG", 1).remove(0);
    let (leads, group) = channels(&ecg);
    let codes: Vec<String> = channel_definitions(&group)
        .iter()
        .map(|c| text(&item(c, tags::CHANNEL_SOURCE_SEQUENCE), tags::CODE_VALUE))
        .collect();
    // DICOM PS3.16, CID 3001: I, II, III, aVR, aVL, aVF, V1 to V6
    let expected = [
        "2:1", "2:2", "2:61", "2:62", "2:63", "2:64", "2:3", "2:4", "2:5", "2:6", "2:7", "2:8",
    ];
    assert_eq!(codes, expected);
    let seconds = leads[0].len() as f64 / numbers(&group, tags::SAMPLING_FREQUENCY)[0];
    assert_eq!(seconds, 10.0);
    #[allow(clippy::needless_range_loop)] // all leads at one time, not one lead over time
    // Einthoven: I + III = II, and the augmented leads add up to nothing
    for time in 0..leads[0].len() {
        let lead = |i: usize| i32::from(leads[i][time]);
        assert!((lead(0) + lead(2) - lead(1)).abs() <= 2);
        assert!((lead(3) + lead(4) + lead(5)).abs() <= 3);
    }
    assert!(leads.iter().all(|l| l.iter().any(|&v| v.abs() > 100)));
}

#[test]
fn hemodynamics_has_an_ecg_and_plausible_pressures() {
    let hd = objects("pressures", "HD", 1).remove(0);
    let (samples, group) = channels(&hd);
    let definitions = channel_definitions(&group);
    let range = |c: usize| {
        let unit = numbers(&definitions[c], tags::CHANNEL_SENSITIVITY)[0];
        let (low, high) = (samples[c].iter().min(), samples[c].iter().max());
        (
            f64::from(*low.unwrap()) * unit,
            f64::from(*high.unwrap()) * unit,
        )
    };
    let code = |c: usize| {
        text(
            &item(&definitions[c], tags::CHANNEL_SOURCE_SEQUENCE),
            tags::CODE_VALUE,
        )
    };
    assert_eq!(
        [code(0), code(1), code(2)],
        ["2:2", "128444004", "128438003"]
    );
    let (diastole, systole) = range(1);
    assert!((70.0..90.0).contains(&diastole) && (110.0..130.0).contains(&systole));
    let (end_diastole, peak) = range(2);
    assert!((0.0..15.0).contains(&end_diastole) && (peak - systole).abs() < 10.0);
    // DICOM allows at most 400 Hz here
    assert!(numbers(&group, tags::SAMPLING_FREQUENCY)[0] <= 400.0);
}

#[test]
fn waveforms_are_marked_as_simulated_too() {
    for modality in ["ECG", "HD"] {
        let object = objects("mark", modality, 1).remove(0);
        let note = item(&object, tags::WAVEFORM_ANNOTATION_SEQUENCE);
        assert_eq!(text(&note, tags::UNFORMATTED_TEXT_VALUE), "SIMULATED");
        for channel in channel_definitions(&channels(&object).1) {
            assert_eq!(text(&channel, tags::CHANNEL_STATUS), "TEST DATA");
        }
    }
}

/// MPPS keeps images and other objects apart.
#[test]
fn mpps_lists_waveforms_apart_from_images() {
    for (modality, images, others) in [("ECG", 0, 2), ("US", 2, 0)] {
        let (sender, seen) = channel();
        let port = fake_peer(move |command, data| {
            if command_field(command).unwrap() == Operation::NSet as u16 {
                sender.send(data.unwrap()).unwrap();
            }
            vec![(response(command, 0).unwrap(), None)]
        });
        let ris = peer("RIS", port);
        let root = dir(&format!("mpps-{modality}"));
        let mut exam = Exam::create(&root, "ST1", scheduled(modality)).unwrap();
        exam.start(Some(&ris)).unwrap();
        exam.acquire(2).unwrap();
        exam.complete(Some(&ris)).unwrap();
        let series = item(&seen.recv().unwrap(), tags::PERFORMED_SERIES_SEQUENCE);
        let count = |tag| series.get(tag).unwrap().items().unwrap().len();
        assert_eq!(count(tags::REFERENCED_IMAGE_SEQUENCE), images);
        assert_eq!(
            count(tags::REFERENCED_NON_IMAGE_COMPOSITE_SOP_INSTANCE_SEQUENCE),
            others
        );
    }
}

#[test]
fn an_unscheduled_exam_has_a_synthetic_patient_and_no_order() {
    let item = unscheduled("CT");
    assert_ne!(
        text(&item, tags::PATIENT_ID),
        text(&unscheduled("CT"), tags::PATIENT_ID)
    );
    let mut exam = Exam::create(&dir("unscheduled"), "ST1", item).unwrap();
    exam.start(None).unwrap();
    exam.acquire(1).unwrap();
    let image = open_file(exam.image_path(0)).unwrap();
    assert!(text(&image, tags::PATIENT_NAME).starts_with("SIMULATED^"));
    assert_eq!(text(&image, tags::MODALITY), "CT");
    assert_eq!(text(&image, tags::ACCESSION_NUMBER), "");
    assert!(image.get(tags::REQUEST_ATTRIBUTES_SEQUENCE).is_none());
}

#[test]
fn a_usual_exam_of_every_kind_can_be_made() {
    for kind in &KINDS {
        let made = objects("usual", kind.code, kind.usual);
        let mut uids: Vec<_> = made
            .iter()
            .map(|o| text(o, tags::SOP_INSTANCE_UID))
            .collect();
        uids.dedup();
        assert_eq!(uids.len(), kind.usual);
    }
}
