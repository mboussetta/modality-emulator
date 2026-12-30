//! Query/Retrieve against a fake archive. tests/dcmtk.rs has the exchanges with a real one.
mod common;
use common::*;

use dicom_core::{DataElement, PrimitiveValue, VR};
use dicom_dictionary_std::{tags, uids};
use dicom_object::open_file;
use modality_emulator::archive::{self, Keys, Retrieved, Selection};
use modality_emulator::dimse::{Dataset, Operation, command_field, encode_data, request, response};
use std::sync::mpsc::channel;

fn study(uid: &str) -> Selection {
    Selection {
        study: uid.into(),
        ..Selection::default()
    }
}

/// A response with the counts of remaining, completed, failed and warning sub-operations.
fn counted(command: &Dataset, status: u16, counts: [u16; 4]) -> Reply {
    let mut answer = response(command, status).unwrap();
    for (tag, count) in [
        tags::NUMBER_OF_REMAINING_SUBOPERATIONS,
        tags::NUMBER_OF_COMPLETED_SUBOPERATIONS,
        tags::NUMBER_OF_FAILED_SUBOPERATIONS,
        tags::NUMBER_OF_WARNING_SUBOPERATIONS,
    ]
    .into_iter()
    .zip(counts)
    {
        answer.put(DataElement::new(tag, VR::US, PrimitiveValue::from(count)));
    }
    (answer, None)
}

#[test]
fn what_is_known_decides_the_level_of_the_query() {
    let (sender, asked) = channel();
    let port = fake_peer(move |command, data| {
        sender.send(data.unwrap()).unwrap();
        vec![(response(command, 0).unwrap(), None)]
    });
    let archive = peer("PACS", port);
    let some = |text: &str| Some(text.to_owned());
    let of_patient = Keys {
        patient_name: some("بوستة*"),
        ..Keys::default()
    };
    let of_study = Keys {
        study: some("2.25.1"),
        ..Keys::default()
    };
    let of_series = Keys {
        series: some("2.25.2"),
        ..of_study.clone()
    };
    for (keys, level) in [
        (&of_patient, "STUDY"),
        (&of_study, "SERIES"),
        (&of_series, "IMAGE"),
    ] {
        assert!(archive::find("CT1", &archive, keys).unwrap().is_empty());
        let asked = asked.recv().unwrap();
        assert_eq!(text(&asked, tags::QUERY_RETRIEVE_LEVEL), level);
        if level == "STUDY" {
            assert_eq!(text(&asked, tags::PATIENT_NAME), "بوستة*");
            assert_eq!(text(&asked, tags::SPECIFIC_CHARACTER_SET), "ISO_IR 192");
        } else {
            assert_eq!(text(&asked, tags::STUDY_INSTANCE_UID), "2.25.1");
            assert!(asked.get(tags::SPECIFIC_CHARACTER_SET).is_none());
        }
    }
    let lost = Keys {
        series: some("2.25.2"),
        ..Keys::default()
    };
    assert!(archive::find("CT1", &archive, &lost).is_err());
}

#[test]
fn objects_come_over_the_association_that_asked_for_them() {
    let (from, to) = (dir("get-from"), dir("get-to"));
    let object = open_file(ct(&from, "2.25.5")).unwrap().into_inner();
    let data = encode_data(&object, uids::IMPLICIT_VR_LITTLE_ENDIAN).unwrap();
    let port = fake_archive(move |command| {
        let store = |uid| {
            let class = uids::CT_IMAGE_STORAGE;
            (
                request(Operation::CStore, 9, class, Some(uid)),
                Some(data.clone()),
            )
        };
        if command_field(command).unwrap() >= 0x8000 {
            return vec![]; // our answer to an object
        }
        assert_eq!(command_field(command).unwrap(), Operation::CGet as u16);
        vec![
            store("2.25.5"),
            (counted(command, 0xFF00, [1, 1, 0, 0]).0, None),
            store("../2.25.6"),
            (counted(command, 0xB000, [0, 1, 1, 0]).0, None),
        ]
    });
    let got = archive::get("CT1", &peer("PACS", port), &study("2.25.100"), &to).unwrap();
    assert_eq!((got.done, got.failed), (1, 1));
    let kept = open_file(to.join("2.25.5.dcm")).unwrap();
    assert_eq!(text(&kept, tags::PATIENT_NAME), "SIMULATED^Élodie");
    assert_eq!(std::fs::read_dir(&to).unwrap().count(), 1);
}

#[test]
fn a_move_names_where_to_and_says_why_it_fails() {
    let (sender, asked) = channel();
    let port = fake_peer(move |command, data| {
        let to = text(command, tags::MOVE_DESTINATION);
        let status = if to == "CT3" { 0xA702 } else { 0xA801 };
        let known = to == "CT1";
        sender.send((to, data.unwrap())).unwrap();
        if known {
            vec![
                counted(command, 0xFF00, [2, 1, 0, 0]),
                counted(command, 0, [0, 2, 0, 1]),
            ]
        } else {
            vec![(response(command, status).unwrap(), None)]
        }
    });
    let archive = peer("PACS", port);
    let one = Selection {
        study: "2.25.1".into(),
        series: Some("2.25.2".into()),
        image: Some("2.25.3".into()),
    };
    let moved = archive::move_to("CT1", &archive, &one, "CT1").unwrap();
    assert_eq!((moved.done, moved.failed), (3, 0));
    let (_, keys) = asked.recv().unwrap();
    assert_eq!(text(&keys, tags::QUERY_RETRIEVE_LEVEL), "IMAGE");
    assert_eq!(text(&keys, tags::SOP_INSTANCE_UID), "2.25.3");
    let error = archive::move_to("CT1", &archive, &one, "CT2").unwrap_err();
    assert!(error.to_string().contains("does not know CT2"), "{error}");
    // it knows the station, but not where it really is: the usual slip in setting one up
    let error = archive::move_to("CT1", &archive, &one, "CT3").unwrap_err();
    assert!(
        error.to_string().contains("could not send to CT3"),
        "{error}"
    );
}

/// One object comes, and then this answer, or none because the archive hangs up.
fn get_one(name: &'static str, end: Option<(u16, [u16; 4])>) -> anyhow::Result<Retrieved> {
    let object = open_file(ct(&dir(name), "2.25.1")).unwrap().into_inner();
    let data = encode_data(&object, uids::IMPLICIT_VR_LITTLE_ENDIAN).unwrap();
    let port = fake_archive(move |command| {
        if command_field(command).unwrap() >= 0x8000 {
            assert!(end.is_some(), "this archive hangs up, as the test wants");
            return vec![];
        }
        let store = request(Operation::CStore, 9, uids::CT_IMAGE_STORAGE, Some("2.25.1"));
        let mut replies = vec![(store, Some(data.clone()))];
        if let Some((status, counts)) = end {
            replies.push((counted(command, status, counts).0, None));
        }
        replies
    });
    let to = dir(name).join("to");
    archive::get("CT1", &peer("PACS", port), &study("2.25.100"), &to)
}

#[test]
fn a_get_that_goes_wrong_says_what_came_and_what_else_to_try() {
    let got = get_one("get-some", Some((0xB000, [0, 1, 4, 0]))).unwrap();
    assert_eq!((got.done, got.failed), (1, 4));
    assert!(got.reason.unwrap().contains("C-MOVE"));

    let error = get_one("get-refused", Some((0xA702, [0, 1, 4, 0]))).unwrap_err();
    let error = format!("{error:#}");
    assert!(
        error.contains("1 received") && error.contains("C-MOVE"),
        "{error}"
    );
    // it needs no address of ours
    assert!(!error.contains("address"), "{error}");

    let error = format!("{:#}", get_one("get-lost", None).unwrap_err());
    assert!(error.contains("1 received"), "{error}");
}

/// Without a usable UID or key, an archive may take it for everything it has.
#[test]
fn nothing_is_asked_for_that_could_mean_everything() {
    let (port, seen) = hospital(Hospital::default());
    let archive = peer("PACS", port);
    for bad in ["", "*", "1.2*"] {
        let some = Some(bad.to_owned());
        let series = Selection {
            series: some.clone(),
            ..study("2.25.1")
        };
        let image = Selection {
            series: Some("2.25.2".into()),
            image: some.clone(),
            ..study("2.25.1")
        };
        for what in [study(bad), series, image] {
            assert!(archive::get("CT1", &archive, &what, &dir("get-bad")).is_err());
            assert!(archive::move_to("CT1", &archive, &what, "CT1").is_err());
        }
        let of_study = Keys {
            study: some,
            ..Keys::default()
        };
        assert!(archive::find("CT1", &archive, &of_study).is_err());
    }
    let nobody = Keys {
        patient_id: Some(String::new()),
        ..Keys::default()
    };
    assert!(archive::find("CT1", &archive, &nobody).is_err());
    assert!(operations(&seen).is_empty());
}
