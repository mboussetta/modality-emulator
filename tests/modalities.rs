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
        ("MR", &[uids::MR_IMAGE_STORAGE]),
        ("CR", &[uids::COMPUTED_RADIOGRAPHY_IMAGE_STORAGE]),
        (
            "MG",
            &[uids::DIGITAL_MAMMOGRAPHY_X_RAY_IMAGE_STORAGE_FOR_PRESENTATION],
        ),
        (
            "IO",
            &[uids::DIGITAL_INTRA_ORAL_X_RAY_IMAGE_STORAGE_FOR_PRESENTATION],
        ),
        ("PX", &[uids::DIGITAL_X_RAY_IMAGE_STORAGE_FOR_PRESENTATION]),
        ("RF", &[uids::X_RAY_RADIOFLUOROSCOPIC_IMAGE_STORAGE]),
        ("EPS", &[uids::CARDIAC_ELECTROPHYSIOLOGY_WAVEFORM_STORAGE]),
        ("NM", &[uids::NUCLEAR_MEDICINE_IMAGE_STORAGE]),
        ("PT", &[uids::POSITRON_EMISSION_TOMOGRAPHY_IMAGE_STORAGE]),
        ("ES", &[uids::VL_ENDOSCOPIC_IMAGE_STORAGE]),
        ("XC", &[uids::VL_PHOTOGRAPHIC_IMAGE_STORAGE]),
        ("OP", &[uids::OPHTHALMIC_PHOTOGRAPHY8_BIT_IMAGE_STORAGE]),
        ("OPT", &[uids::OPHTHALMIC_TOMOGRAPHY_IMAGE_STORAGE]),
        ("IVUS", &[uids::ULTRASOUND_MULTI_FRAME_IMAGE_STORAGE]),
        ("DOC", &[uids::ENCAPSULATED_PDF_STORAGE]),
        ("OT", &[uids::SECONDARY_CAPTURE_IMAGE_STORAGE]),
        // plain images for what is not a kind of its own
        ("GM", &[uids::SECONDARY_CAPTURE_IMAGE_STORAGE]),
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
        ("RF", 1, vec![30]),
        ("IVUS", 1, vec![30]),
        ("NM", 1, vec![2]),
        ("OPT", 1, vec![16]),
        ("MR", 1, vec![1]),
        ("CR", 1, vec![1]),
        ("MG", 1, vec![1]),
        ("IO", 1, vec![1]),
        ("PX", 1, vec![1]),
        ("PT", 1, vec![1]),
        ("ES", 1, vec![1]),
        ("XC", 1, vec![1]),
        ("OP", 1, vec![1]),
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
                assert_ne!(pixels[..size], pixels[size * (frames - 1)..], "{modality}");
            }
        }
    }
}

#[test]
fn slices_form_a_volume() {
    for modality in ["CT", "MR", "PT"] {
        slices_of(modality);
    }
}

fn slices_of(modality: &str) {
    let slices = objects("volume", modality, 3);
    let position = |i: usize| numbers(&slices[i], tags::IMAGE_POSITION_PATIENT);
    let step = position(1)[2] - position(0)[2];
    assert_eq!(step, numbers(&slices[0], tags::SLICE_THICKNESS)[0]);
    assert_eq!(position(2)[2] - position(1)[2], step);
    assert_eq!(position(0)[..2], position(2)[..2]);
    let frame = |i: usize| text(&slices[i], tags::FRAME_OF_REFERENCE_UID);
    assert!(frame(0).starts_with("2.25.") && frame(0) == frame(2));
    if modality != "CT" {
        return;
    }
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
    for modality in ["ECG", "HD", "EPS"] {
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

/// An exam with all that is usual, and what is in its files. Kept for `tests/dciodvfy.sh`.
fn usual(test: &str, modality: &str) -> (Exam, Vec<Dataset>) {
    let root = dir(&format!("{test}-{modality}"));
    let mut exam = Exam::create(&root, "ST1", scheduled(modality)).unwrap();
    exam.start(None).unwrap();
    exam.acquire_usual(true, None).unwrap();
    assert!(exam.is_acquired(true));
    let read = |i| open_file(exam.image_path(i)).unwrap().into_inner();
    let made = (0..exam.images.len()).map(read).collect();
    (exam, made)
}

#[test]
fn a_usual_exam_of_every_kind_can_be_made() {
    let codes: Vec<_> = KINDS.iter().map(|kind| kind.code).collect();
    assert_eq!(codes.len(), 22, "{codes:?}");
    for kind in &KINDS {
        let (exam, made) = usual("usual", kind.code);
        exam.export(&exam.dir().join("disc")).unwrap(); // tests/dciodvfy.sh checks this too
        let mut uids: Vec<_> = made
            .iter()
            .map(|o| text(o, tags::SOP_INSTANCE_UID))
            .collect();
        uids.sort();
        uids.dedup();
        let reports =
            usize::from(["CT", "DX", "MG", "RF", "XA", "US", "ECG", "OPT"].contains(&kind.code));
        assert_eq!(uids.len(), kind.usual + reports, "{}", kind.code);
    }
}

#[test]
fn a_report_has_a_series_of_its_own_in_the_same_study() {
    for (modality, class, series) in [
        ("CT", uids::X_RAY_RADIATION_DOSE_SR_STORAGE, "SR"),
        ("MG", uids::X_RAY_RADIATION_DOSE_SR_STORAGE, "SR"),
        ("US", uids::COMPREHENSIVE_SR_STORAGE, "SR"),
        ("ECG", uids::ENCAPSULATED_PDF_STORAGE, "DOC"),
    ] {
        let (_, made) = usual("report", modality);
        let (report, images) = made.split_last().unwrap();
        assert_eq!(text(report, tags::SOP_CLASS_UID), class);
        assert_eq!(text(report, tags::MODALITY), series);
        assert_eq!(text(report, tags::SERIES_NUMBER), "2");
        assert_eq!(text(report, tags::INSTANCE_NUMBER), "1");
        assert_eq!(text(report, tags::MANUFACTURER), "SIMULATED");
        for tag in [tags::STUDY_INSTANCE_UID, tags::PATIENT_ID] {
            assert_eq!(text(report, tag), text(&images[0], tag));
        }
        for image in images {
            assert_eq!(text(image, tags::SERIES_NUMBER), "1");
            let uid = |object| text(object, tags::SERIES_INSTANCE_UID);
            assert_eq!(uid(image), uid(&images[0]));
            assert_ne!(uid(image), uid(report));
        }
    }
}

/// Everything in the tree of a structured report.
fn contents(node: &Dataset) -> Vec<Dataset> {
    let children = node.get(tags::CONTENT_SEQUENCE).and_then(|e| e.items());
    let children = children.into_iter().flatten().flat_map(contents);
    std::iter::once(node.clone()).chain(children).collect()
}

/// The numbers in a report that have this code.
fn measured(report: &Dataset, code: &str) -> Vec<f64> {
    let named = |node: &Dataset| {
        node.get(tags::MEASURED_VALUE_SEQUENCE).is_some()
            && text(
                &item(node, tags::CONCEPT_NAME_CODE_SEQUENCE),
                tags::CODE_VALUE,
            ) == code
    };
    let value = |node: &Dataset| {
        numbers(
            &item(node, tags::MEASURED_VALUE_SEQUENCE),
            tags::NUMERIC_VALUE,
        )[0]
    };
    contents(report)
        .iter()
        .filter(|n| named(n))
        .map(value)
        .collect()
}

/// One that is not split has these values, which dciodvfy is excused for refusing.
#[test]
fn a_tomography_is_the_only_part_of_its_concatenation() {
    let (_, made) = usual("concatenation", "OPT");
    for (tag, value) in [
        (tags::IN_CONCATENATION_NUMBER, "1"),
        (tags::IN_CONCATENATION_TOTAL_NUMBER, "1"),
        (tags::CONCATENATION_FRAME_OFFSET_NUMBER, "0"),
    ] {
        assert_eq!(text(&made[0], tag), value);
    }
}

#[test]
fn a_dose_report_adds_up_and_belongs_to_its_images() {
    for (modality, total, single, events) in [
        ("CT", "113813", "113838", 1),
        ("XA", "113722", "122130", 1),
        ("DX", "113722", "122130", 1),
        ("RF", "113722", "122130", 1),
    ] {
        let (_, made) = usual("dose", modality);
        let (report, images) = made.split_last().unwrap();
        let parts = measured(report, single);
        assert_eq!(parts.len(), events, "{modality}");
        let sum: f64 = parts.iter().sum();
        assert!(sum > 0.0 && (measured(report, total)[0] - sum).abs() < 1e-9);
        // the images name the same irradiation
        let event = text(&images[0], tags::IRRADIATION_EVENT_UID);
        let has = |node: &Dataset| {
            node.get(tags::UID)
                .is_some_and(|u| u.to_str().unwrap() == event)
        };
        assert!(contents(report).iter().any(has), "{modality}");
    }
    // what is only watched is fluoroscopy, what is recorded is acquisition
    for (modality, fluoroscopy) in [("RF", true), ("XA", false)] {
        let (_, made) = usual("dose-split", modality);
        let report = made.last().unwrap();
        let total = measured(report, "113722");
        let of = |is: bool| if is { total.clone() } else { vec![0.0] };
        assert_eq!(measured(report, "113727"), of(!fluoroscopy), "{modality}");
        let watched = measured(report, "113726");
        let expected = if fluoroscopy { total.clone() } else { vec![] };
        assert_eq!(watched, expected, "{modality}");
    }
    // three runs, three irradiations
    let mut exam = Exam::create(&dir("dose-runs"), "ST1", scheduled("XA")).unwrap();
    exam.start(None).unwrap();
    exam.acquire(3).unwrap();
    exam.report().unwrap();
    let report = open_file(exam.image_path(3)).unwrap();
    let (runs, total) = (measured(&report, "122130"), measured(&report, "113722"));
    assert_eq!(runs.len(), 3);
    assert!((runs.iter().sum::<f64>() - total[0]).abs() < 1e-9);
    // every view of a mammography is an irradiation of its own; each breast has its total
    let (_, made) = usual("dose", "MG");
    let (report, images) = made.split_last().unwrap();
    assert_eq!(measured(report, "111631").len(), 4);
    let breasts = measured(report, "111637");
    let sum: f64 = measured(report, "111631").iter().sum();
    assert_eq!(breasts.len(), 2);
    let sides: Vec<_> = contents(report)
        .iter()
        .filter(|node| {
            node.get(tags::CONCEPT_NAME_CODE_SEQUENCE).is_some()
                && text(
                    &item(node, tags::CONCEPT_NAME_CODE_SEQUENCE),
                    tags::CODE_MEANING,
                ) == "Laterality"
        })
        .map(|node| text(&item(node, tags::CONCEPT_CODE_SEQUENCE), tags::CODE_MEANING))
        .collect();
    // the totals and the events have different value sets
    assert_eq!(
        sides,
        [
            "Right breast",
            "Left breast",
            "Right",
            "Left",
            "Right",
            "Left"
        ]
    );
    assert!((breasts[0] + breasts[1] - sum).abs() < 1e-9);
    let mut events: Vec<_> = images
        .iter()
        .map(|i| text(i, tags::IRRADIATION_EVENT_UID))
        .collect();
    events.dedup();
    assert_eq!(events.len(), 4);
}

#[test]
fn an_echo_report_has_plausible_measurements() {
    let (_, made) = usual("echo", "US");
    let report = made.last().unwrap();
    let ejection = measured(report, "18043-0")[0];
    let (diastole, systole) = (
        measured(report, "18026-5")[0],
        measured(report, "18148-7")[0],
    );
    assert!((ejection - (diastole - systole) / diastole * 100.0).abs() < 1.0);
    assert!((50.0..75.0).contains(&ejection));
}

#[test]
fn a_mammography_has_both_views_of_both_breasts() {
    let views = objects("views", "MG", 4);
    let view = |image: &Dataset| {
        let view = item(image, tags::VIEW_CODE_SEQUENCE);
        (
            text(image, tags::IMAGE_LATERALITY),
            text(&view, tags::CODE_MEANING),
        )
    };
    let mut views: Vec<_> = views.iter().map(view).collect();
    views.sort();
    views.dedup();
    assert_eq!(views.len(), 4, "{views:?}");
}

/// The text that `pdftotext` or a person finds, as this program writes it.
#[test]
fn a_pdf_says_simulated_and_not_whose_it_is() {
    for modality in ["DOC", "ECG"] {
        let (_, made) = usual("pdf", modality);
        let object = made.last().unwrap();
        assert_eq!(
            text(object, tags::MIME_TYPE_OF_ENCAPSULATED_DOCUMENT),
            "application/pdf"
        );
        let pdf = object.get(tags::ENCAPSULATED_DOCUMENT).unwrap();
        let pdf = pdf.to_bytes().unwrap();
        let length = object.get(tags::ENCAPSULATED_DOCUMENT_LENGTH).unwrap();
        let pdf = &pdf[..length.to_int::<usize>().unwrap()];
        assert!(pdf.starts_with(b"%PDF-1.4") && pdf.ends_with(b"%%EOF\n"));
        let pdf = String::from_utf8_lossy(pdf);
        assert!(pdf.contains("SIMULATED") && pdf.contains("ST1"));
        assert!(!pdf.contains("SIM-0001") && !pdf.contains("ACC1"));
        // where the table of the objects is, and where each of them is
        let start: usize = pdf.lines().rev().nth(1).unwrap().parse().unwrap();
        assert!(pdf[start..].starts_with("xref"));
        for (i, entry) in pdf[start..]
            .lines()
            .skip(3)
            .take_while(|l| l.ends_with(" n "))
            .enumerate()
        {
            let at: usize = entry[..10].parse().unwrap();
            assert!(pdf[at..].starts_with(&format!("{} 0 obj", i + 1)));
        }
    }
}

#[test]
fn what_is_missing_of_an_exam_is_made_and_then_all_of_it_again() {
    let mut exam = Exam::create(&dir("missing"), "ST1", scheduled("CT")).unwrap();
    exam.start(None).unwrap();
    exam.acquire(3).unwrap();
    assert!(!exam.is_acquired(false));
    exam.acquire_usual(false, None).unwrap();
    assert_eq!(exam.images.len(), 20);
    assert!(exam.is_acquired(false) && !exam.is_acquired(true));
    exam.acquire_usual(true, None).unwrap();
    assert_eq!(exam.images.len(), 21, "only the report was missing");
    assert!(exam.is_acquired(true));
    exam.acquire_usual(true, None).unwrap();
    assert_eq!(exam.images.len(), 42);
    // the slices go on where they ended
    let last = open_file(exam.image_path(40)).unwrap();
    assert_eq!(text(&last, tags::INSTANCE_NUMBER), "40");
    let report = open_file(exam.image_path(41)).unwrap();
    assert_eq!(text(&report, tags::SERIES_NUMBER), "3");
}

#[test]
fn mpps_lists_each_series_apart() {
    let (sender, seen) = channel();
    let port = fake_peer(move |command, data| {
        if command_field(command).unwrap() == Operation::NSet as u16 {
            sender.send(data.unwrap()).unwrap();
        }
        vec![(response(command, 0).unwrap(), None)]
    });
    let ris = peer("RIS", port);
    let mut exam = Exam::create(&dir("mpps-series"), "ST1", scheduled("CT")).unwrap();
    exam.start(Some(&ris)).unwrap();
    exam.acquire_usual(true, None).unwrap();
    exam.complete(Some(&ris)).unwrap();
    let ended = seen.recv().unwrap();
    let series = ended.get(tags::PERFORMED_SERIES_SEQUENCE).unwrap();
    let series = series.items().unwrap();
    let counts: Vec<_> = series
        .iter()
        .map(|s| {
            let count = |tag| s.get(tag).unwrap().items().unwrap().len();
            (
                count(tags::REFERENCED_IMAGE_SEQUENCE),
                count(tags::REFERENCED_NON_IMAGE_COMPOSITE_SOP_INSTANCE_SEQUENCE),
            )
        })
        .collect();
    assert_eq!(counts, [(20, 0), (0, 1)]);
    for (series, image) in series.iter().zip([0, 20]) {
        let image = open_file(exam.image_path(image)).unwrap();
        assert_eq!(
            text(series, tags::SERIES_INSTANCE_UID),
            text(&image, tags::SERIES_INSTANCE_UID)
        );
    }
}
