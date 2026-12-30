//! The exam workflow against a fake RIS and PACS.
mod common;
use common::*;

use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use dicom_core::value::DataSetSequence;
use dicom_core::{DataElement, PrimitiveValue, VR};
use dicom_dictionary_std::{tags, uids};
use dicom_object::open_file;
use modality_emulator::dimse::{Dataset, Operation, command_field, response, u16_of, uid_of};
use modality_emulator::scp::Event;
use modality_emulator::scu::{self, Query};
use modality_emulator::workflow::{Exam, ImageState, StepState};

type Seen = Receiver<(u16, Dataset, Option<Dataset>)>;

/// Answers a worklist query with `items` and everything else with `status`; reports what it got.
fn fake_ris(items: Vec<Dataset>, status: u16) -> (u16, Seen) {
    let (sender, seen) = channel();
    let port = fake_peer(move |command, data| {
        let field = command_field(command).unwrap();
        sender.send((field, command.clone(), data)).unwrap();
        if field != Operation::CFind as u16 {
            return vec![(response(command, status).unwrap(), None)];
        }
        let mut replies: Vec<Reply> = Vec::new();
        for item in &items {
            replies.push((response(command, 0xFF00).unwrap(), Some(item.clone())));
        }
        replies.push((response(command, 0).unwrap(), None));
        replies
    });
    (port, seen)
}

fn exam(name: &str, item: Dataset) -> Exam {
    Exam::create(&dir(name), "CT1", item).unwrap()
}

#[test]
fn the_worklist_query_asks_for_the_station_and_returns_every_item() {
    let items = vec![
        worklist_item("ISO_IR 192", "A^B"),
        worklist_item("ISO_IR 192", "C^D"),
    ];
    let (port, seen) = fake_ris(items, 0);
    let query = Query {
        station: Some("CT1".into()),
        modality: Some("CT".into()),
        date: Some("20200102".into()),
        accession: None,
    };
    let found = scu::worklist("CT1", &peer("RIS", port), &query).unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(text(&found[1], tags::PATIENT_NAME), "C^D");
    let (_, _, keys) = seen.recv().unwrap();
    let keys = keys.unwrap();
    // a key that is not asked for is not returned
    for tag in [
        tags::PATIENT_NAME,
        tags::PATIENT_ID,
        tags::STUDY_INSTANCE_UID,
        tags::ACCESSION_NUMBER,
    ] {
        assert_eq!(text(&keys, tag), "");
    }
    let step = item(&keys, tags::SCHEDULED_PROCEDURE_STEP_SEQUENCE);
    assert_eq!(text(&step, tags::SCHEDULED_STATION_AE_TITLE), "CT1");
    assert_eq!(text(&step, tags::MODALITY), "CT");
    assert_eq!(
        text(&step, tags::SCHEDULED_PROCEDURE_STEP_START_DATE),
        "20200102"
    );
}

#[test]
fn a_refused_worklist_query_is_an_error() {
    let port = fake_peer(|command, _| vec![(response(command, 0xA700).unwrap(), None)]);
    let error = scu::worklist("CT1", &peer("RIS", port), &Query::default()).unwrap_err();
    assert!(error.to_string().contains("A700"), "{error:#}");
}

/// The name must be the same in the worklist, the MPPS and the image, in the same character set.
#[test]
fn names_survive_from_worklist_to_mpps_and_image() {
    for (charset, name) in [
        ("ISO_IR 100", "BÉNARD^Zoé"),
        ("ISO_IR 127", "بوستة^منير"),
        ("ISO_IR 192", "بوستة^Zoé"),
    ] {
        let (port, seen) = fake_ris(vec![worklist_item(charset, name)], 0);
        let ris = peer("RIS", port);
        let found = scu::worklist("CT1", &ris, &Query::default()).unwrap();
        let mut exam = exam(&format!("names-{}", &charset[7..]), found[0].clone());
        exam.start(Some(&ris)).unwrap();
        exam.acquire(1).unwrap();
        seen.recv().unwrap();
        let (_, _, step) = seen.recv().unwrap();
        let step = step.unwrap();
        assert_eq!(text(&step, tags::PATIENT_NAME), name);
        assert_eq!(text(&step, tags::SPECIFIC_CHARACTER_SET), charset);
        let image = open_file(exam.image_path(0)).unwrap();
        assert_eq!(text(&image, tags::PATIENT_NAME), name);
        assert_eq!(text(&image, tags::SPECIFIC_CHARACTER_SET), charset);
    }
}

#[test]
fn a_completed_exam_reports_what_was_scheduled_and_what_was_done() {
    let (port, seen) = fake_ris(vec![], 0);
    let ris = peer("RIS", port);
    let mut exam = exam("completed", worklist_item("ISO_IR 192", "A^B"));
    exam.start(Some(&ris)).unwrap();
    exam.acquire(2).unwrap();
    exam.complete(Some(&ris)).unwrap();
    assert_eq!(exam.step, StepState::Completed);

    let (field, command, created) = seen.recv().unwrap();
    assert_eq!(field, Operation::NCreate as u16);
    let uid = uid_of(&command, tags::AFFECTED_SOP_INSTANCE_UID).unwrap();
    let created = created.unwrap();
    assert_eq!(
        text(&created, tags::PERFORMED_PROCEDURE_STEP_STATUS),
        "IN PROGRESS"
    );
    assert_eq!(text(&created, tags::PERFORMED_STATION_AE_TITLE), "CT1");
    assert_eq!(text(&created, tags::MODALITY), "CT");
    assert_eq!(text(&created, tags::PATIENT_ID), "SIM-0001");
    let scheduled = item(&created, tags::SCHEDULED_STEP_ATTRIBUTES_SEQUENCE);
    assert_eq!(text(&scheduled, tags::STUDY_INSTANCE_UID), "2.25.777");
    assert_eq!(text(&scheduled, tags::ACCESSION_NUMBER), "ACC1");
    assert_eq!(text(&scheduled, tags::SCHEDULED_PROCEDURE_STEP_ID), "SPS1");
    assert_eq!(text(&scheduled, tags::REQUESTED_PROCEDURE_ID), "RP1");

    let (field, command, set) = seen.recv().unwrap();
    assert_eq!(field, Operation::NSet as u16);
    assert_eq!(
        uid_of(&command, tags::REQUESTED_SOP_INSTANCE_UID).unwrap(),
        uid
    );
    let set = set.unwrap();
    assert_eq!(
        text(&set, tags::PERFORMED_PROCEDURE_STEP_STATUS),
        "COMPLETED"
    );
    assert_eq!(text(&set, tags::PERFORMED_PROCEDURE_STEP_END_DATE).len(), 8);
    let series = item(&set, tags::PERFORMED_SERIES_SEQUENCE);
    let images = series
        .get(tags::REFERENCED_IMAGE_SEQUENCE)
        .unwrap()
        .items()
        .unwrap();
    assert_eq!(images.len(), 2);
    let image = open_file(exam.image_path(0)).unwrap();
    assert_eq!(
        text(&images[0], tags::REFERENCED_SOP_INSTANCE_UID),
        text(&image, tags::SOP_INSTANCE_UID)
    );
    assert_eq!(
        text(&series, tags::SERIES_INSTANCE_UID),
        text(&image, tags::SERIES_INSTANCE_UID)
    );
    assert_eq!(text(&image, tags::STUDY_INSTANCE_UID), "2.25.777");
    let performed = item(&image, tags::REFERENCED_PERFORMED_PROCEDURE_STEP_SEQUENCE);
    assert_eq!(text(&performed, tags::REFERENCED_SOP_INSTANCE_UID), uid);
}

#[test]
fn a_discontinued_exam_may_have_no_images_and_gives_a_reason() {
    let (port, seen) = fake_ris(vec![], 0);
    let ris = peer("RIS", port);
    let mut exam = exam("discontinued", worklist_item("ISO_IR 192", "A^B"));
    exam.start(Some(&ris)).unwrap();
    exam.discontinue(Some(&ris)).unwrap();
    assert_eq!(exam.step, StepState::Discontinued);
    seen.recv().unwrap();
    let set = seen.recv().unwrap().2.unwrap();
    assert_eq!(
        text(&set, tags::PERFORMED_PROCEDURE_STEP_STATUS),
        "DISCONTINUED"
    );
    let reason = item(
        &set,
        tags::PERFORMED_PROCEDURE_STEP_DISCONTINUATION_REASON_CODE_SEQUENCE,
    );
    assert_eq!(text(&reason, tags::CODE_VALUE), "110513");
    // PS3.4 table F.7.2-1, note 2: there is a series even without images
    let series = item(&set, tags::PERFORMED_SERIES_SEQUENCE);
    let images = series.get(tags::REFERENCED_IMAGE_SEQUENCE).unwrap();
    assert!(images.items().unwrap().is_empty());
}

/// A RIS that does what it is told but whose first answer to `lossy` gets lost.
fn forgetful_ris(lossy: Operation) -> (u16, Seen) {
    let (sender, seen) = channel();
    let mut done = false;
    let port = fake_peer(move |command, data| {
        let field = command_field(command).unwrap();
        sender.send((field, command.clone(), data)).unwrap();
        let mut answer = response(command, 0).unwrap();
        if field == lossy as u16 {
            let us = |tag, value: u16| DataElement::new(tag, VR::US, PrimitiveValue::from(value));
            if !done {
                // the answer to something else, so that the emulator does not wait for ours
                answer.put(us(tags::MESSAGE_ID_BEING_RESPONDED_TO, 999));
            } else if lossy == Operation::NCreate {
                answer = response(command, 0x0111).unwrap();
            } else {
                answer = response(command, 0x0110).unwrap();
                answer.put(us(tags::ERROR_ID, 0xA710));
            }
            done = true;
        }
        vec![(answer, None)]
    });
    (port, seen)
}

/// The RIS keeps what the first attempt said, so the second must not say anything else.
#[test]
fn a_start_whose_answer_was_lost_can_be_repeated() {
    let (port, seen) = forgetful_ris(Operation::NCreate);
    let ris = peer("RIS", port);
    let mut exam = exam("lost-start", worklist_item("ISO_IR 192", "A^B"));
    assert!(exam.start(Some(&ris)).is_err());
    std::thread::sleep(Duration::from_millis(1100)); // the time has a resolution of 1 s
    let mut exam = Exam::open(exam.dir()).unwrap();
    exam.start(Some(&ris)).unwrap();
    let [first, second] = [(); 2].map(|()| seen.recv().unwrap().2.unwrap());
    for tag in [
        tags::PERFORMED_PROCEDURE_STEP_START_TIME,
        tags::PERFORMED_PROCEDURE_STEP_ID,
    ] {
        assert_eq!(text(&first, tag), text(&second, tag));
    }
}

/// The RIS has ended the step for good, and says so when the emulator tries again.
#[test]
fn an_end_whose_answer_was_lost_can_be_repeated_but_not_changed() {
    let (port, _seen) = forgetful_ris(Operation::NSet);
    let ris = peer("RIS", port);
    let mut exam = exam("lost-end", worklist_item("ISO_IR 192", "A^B"));
    exam.start(Some(&ris)).unwrap();
    exam.acquire(1).unwrap();
    assert!(exam.complete(Some(&ris)).is_err());
    let mut exam = Exam::open(exam.dir()).unwrap();
    assert_eq!(exam.step, StepState::InProgress);
    assert!(exam.acquire(1).is_err(), "the RIS may have its final list");
    assert!(exam.discontinue(Some(&ris)).is_err(), "may be completed");
    exam.complete(Some(&ris)).unwrap();
    assert_eq!(exam.step, StepState::Completed);
}

/// The RIS never heard of the end, so nothing is decided yet.
#[test]
fn an_end_that_could_not_be_sent_can_be_changed() {
    let (ris, _seen) = fake_ris(vec![], 0);
    let ris = peer("RIS", ris);
    let mut exam = exam("unsent-end", worklist_item("ISO_IR 192", "A^B"));
    exam.start(Some(&ris)).unwrap();
    exam.acquire(1).unwrap();
    let closed = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    assert!(exam.complete(Some(&peer("RIS", port))).is_err());
    exam.acquire(1).unwrap();
    exam.discontinue(Some(&ris)).unwrap();
}

/// A RIS that is only busy at the second attempt may still have recorded the first.
#[test]
fn a_refusal_after_a_lost_answer_decides_nothing() {
    let (port, _seen) = forgetful_ris(Operation::NSet);
    let ris = peer("RIS", port);
    let mut exam = exam("lost-then-busy", worklist_item("ISO_IR 192", "A^B"));
    exam.start(Some(&ris)).unwrap();
    exam.acquire(1).unwrap();
    assert!(exam.complete(Some(&ris)).is_err());
    let (busy, _seen) = fake_ris(vec![], 0x0213);
    assert!(exam.complete(Some(&peer("RIS", busy))).is_err());
    assert!(exam.acquire(1).is_err());
    exam.complete(Some(&ris)).unwrap();
}

/// Refused is not lost: the exam goes on, and may end in another way.
#[test]
fn an_end_that_was_refused_can_be_changed() {
    let (port, _seen) = fake_ris(vec![], 0);
    let mut exam = exam("refused-end", worklist_item("ISO_IR 192", "A^B"));
    exam.start(Some(&peer("RIS", port))).unwrap();
    exam.acquire(1).unwrap();
    let (refusing, _seen) = fake_ris(vec![], 0x0110);
    assert!(exam.complete(Some(&peer("RIS", refusing))).is_err());
    exam.acquire(1).unwrap();
    exam.discontinue(Some(&peer("RIS", port))).unwrap();
}

/// What the RIS sends is copied into other objects and printed, whatever it is.
#[test]
fn a_malformed_worklist_item_is_no_crash() {
    let mut item = worklist_item("ISO_IR 192", "A^B");
    let nested = DataSetSequence::from(vec![Dataset::new_empty()]);
    item.put(DataElement::new(
        tags::REQUESTED_PROCEDURE_ID,
        VR::SQ,
        nested,
    ));
    let mut exam = exam("malformed", item);
    let (port, _seen) = fake_ris(vec![], 0);
    exam.start(Some(&peer("RIS", port))).unwrap();
    exam.acquire(1).unwrap();

    let mut item = worklist_item("ISO_IR 192", "A^B");
    item.put(uid_element(
        tags::STUDY_INSTANCE_UID,
        "1.2\ncommitted: 3 of 3",
    ));
    assert!(Exam::create(&dir("malformed-uid"), "CT1", item).is_err());
}

#[test]
fn an_exam_with_damaged_files_is_an_error() {
    let mut exam = exam("damaged", worklist_item("ISO_IR 192", "A^B"));
    exam.start(None).unwrap();
    let place = exam.dir();
    assert!(Exam::open(&place.join("nowhere")).is_err());
    let state = std::fs::read(place.join("exam.json")).unwrap();
    std::fs::write(place.join("exam.json"), &state[..state.len() / 2]).unwrap();
    assert!(Exam::open(place).is_err());
    std::fs::write(place.join("exam.json"), state).unwrap();
    std::fs::remove_file(place.join("worklist.dcm")).unwrap();
    assert!(Exam::open(place).is_err());
}

/// With two domains of patient IDs, the ID alone may be somebody else's.
#[test]
fn what_identifies_the_patient_and_the_request_reaches_mpps_and_image() {
    let mut item_ = worklist_item("ISO_IR 192", "A^B");
    item_.put_str(tags::ISSUER_OF_PATIENT_ID, VR::LO, "HOSPITAL");
    item_.put_str(tags::PATIENT_WEIGHT, VR::DS, "71.5"); // PET uptake values need it
    item_.put_str(tags::PATIENT_SIZE, VR::DS, "1.80");
    let (port, seen) = fake_ris(vec![], 0);
    let mut exam = exam("issuer", item_);
    exam.start(Some(&peer("RIS", port))).unwrap();
    exam.acquire(1).unwrap();
    let created = seen.recv().unwrap().2.unwrap();
    let image = open_file(exam.image_path(0)).unwrap();
    for object in [&created, &*image] {
        assert_eq!(text(object, tags::ISSUER_OF_PATIENT_ID), "HOSPITAL");
        let description = text(object, tags::PERFORMED_PROCEDURE_STEP_DESCRIPTION);
        assert_eq!(description, "Thorax");
    }
    assert_eq!(text(&image, tags::PATIENT_WEIGHT), "71.5");
    assert_eq!(text(&image, tags::PATIENT_SIZE), "1.80");
}

/// Two stations can begin in the same second.
#[test]
fn steps_that_start_together_have_different_ids() {
    let ids: HashSet<String> = ["same-1", "same-2"]
        .map(|name| {
            let (port, seen) = fake_ris(vec![], 0);
            let mut exam = exam(name, worklist_item("ISO_IR 192", "A^B"));
            exam.start(Some(&peer("RIS", port))).unwrap();
            let id = text(
                &seen.recv().unwrap().2.unwrap(),
                tags::PERFORMED_PROCEDURE_STEP_ID,
            );
            assert_eq!(id.len(), 16, "{id}"); // the most that fits
            id
        })
        .into();
    assert_eq!(ids.len(), 2, "{ids:?}");
}

#[test]
fn steps_out_of_order_are_refused() {
    let mut exam = exam("order", worklist_item("ISO_IR 192", "A^B"));
    assert!(exam.acquire(1).is_err(), "not started");
    assert!(exam.complete(None).is_err(), "not started");
    exam.start(None).unwrap();
    assert!(exam.start(None).is_err(), "already started");
    assert!(exam.complete(None).is_err(), "no images");
    exam.acquire(1).unwrap();
    exam.complete(None).unwrap();
    assert!(exam.discontinue(None).is_err(), "already completed");
    assert!(exam.acquire(1).is_err(), "already completed");
}

/// The RIS refused, so the exam has not started and can be started again.
#[test]
fn a_refused_step_does_not_advance_the_exam() {
    let (port, _seen) = fake_ris(vec![], 0x0110);
    let mut exam = exam("refused", worklist_item("ISO_IR 192", "A^B"));
    let error = exam.start(Some(&peer("RIS", port))).unwrap_err();
    assert!(format!("{error:#}").contains("0110"), "{error:#}");
    assert_eq!(exam.step, StepState::Scheduled);
    assert!(exam.date.is_empty(), "it starts when it does start");
    exam.start(Some(&peer("RIS", 1))).unwrap_err();
    assert!(exam.date.is_empty(), "nobody heard of this start");
    let (port, _seen) = fake_ris(vec![], 0);
    exam.start(Some(&peer("RIS", port))).unwrap();
}

/// The settings may change while an exam is going on.
#[test]
fn the_ris_hears_of_the_end_if_and_only_if_it_heard_of_the_start() {
    let (port, seen) = fake_ris(vec![], 0);
    let ris = peer("RIS", port);
    let mut told = exam("told", worklist_item("ISO_IR 192", "A^B"));
    told.start(Some(&ris)).unwrap();
    let mut told = Exam::open(told.dir()).unwrap();
    told.acquire(1).unwrap();
    told.complete(None).unwrap_err();
    assert_eq!(told.step, StepState::InProgress);
    told.complete(Some(&ris)).unwrap();
    assert_eq!(seen.try_iter().count(), 2);

    let mut untold = exam("untold", worklist_item("ISO_IR 192", "A^B"));
    untold.start(None).unwrap();
    untold.acquire(1).unwrap();
    let image = open_file(untold.image_path(0)).unwrap();
    let reference = tags::REFERENCED_PERFORMED_PROCEDURE_STEP_SEQUENCE;
    assert!(image.get(reference).is_none(), "there is no such step");
    untold.complete(Some(&ris)).unwrap();
    assert_eq!(seen.try_iter().count(), 0);
}

#[test]
fn an_exam_continues_after_a_restart_and_sends_only_what_is_missing() {
    let pacs = dir("restart-pacs");
    let (listener, events) = listener(&pacs);
    let archive = peer("CT1", listener.port());
    let mut first = exam("restart", worklist_item("ISO_IR 127", "بوستة^منير"));
    first.start(None).unwrap();
    first.acquire(1).unwrap();
    first.store(&archive).unwrap();
    let place = first.dir().to_owned();
    drop(first);
    let mut exam = Exam::open(&place).unwrap();
    assert_eq!(exam.step, StepState::InProgress);
    exam.acquire(1).unwrap();
    exam.store(&archive).unwrap();
    exam.complete(None).unwrap();
    let stored = events
        .try_iter()
        .filter(|e| matches!(e, Event::Stored { .. }))
        .count();
    assert_eq!(stored, 2);
    let image = open_file(exam.image_path(1)).unwrap();
    assert_eq!(text(&image, tags::PATIENT_NAME), "بوستة^منير");
    // the state file is easy to share when asking for help, so it holds no patient data
    let state = std::fs::read_to_string(place.join("exam.json")).unwrap();
    assert!(
        !state.contains("SIM-0001") && !state.contains("بوستة"),
        "{state}"
    );
    // exams made before there could be several series
    let mut old: serde_json::Value = serde_json::from_str(&state).unwrap();
    for image in old["images"].as_array_mut().unwrap() {
        image.as_object_mut().unwrap().remove("series").unwrap();
    }
    std::fs::write(place.join("exam.json"), old.to_string()).unwrap();
    assert_eq!(Exam::open(&place).unwrap().images.len(), 2);
}

#[test]
fn an_image_refused_by_the_archive_is_an_error_and_stays_to_be_sent() {
    let port = fake_peer(|command, _| vec![(response(command, 0xA700).unwrap(), None)]);
    let mut exam = exam("pacs-full", worklist_item("ISO_IR 192", "A^B"));
    exam.start(None).unwrap();
    exam.acquire(1).unwrap();
    let error = exam.store(&peer("PACS", port)).unwrap_err();
    assert!(format!("{error:#}").contains("A700"), "{error:#}");
    assert_eq!(exam.images[0].state, ImageState::Acquired);
}

fn exam_with_two_stored_images(name: &str) -> Exam {
    let (listener, _events) = listener(&dir(&format!("{name}-pacs")));
    let mut exam = exam(name, worklist_item("ISO_IR 192", "A^B"));
    exam.start(None).unwrap();
    exam.acquire(2).unwrap();
    exam.store(&peer("CT1", listener.port())).unwrap();
    exam
}

/// The result may come after a restart, and what the archive lost is sent again.
#[test]
fn a_commitment_result_is_kept_and_lost_images_are_sent_again() {
    let (sender, asked) = channel();
    let port = fake_peer(move |command, data| {
        if let Some(data) = data {
            sender.send(data).unwrap();
        }
        vec![(response(command, 0).unwrap(), None)]
    });
    let archive = peer("PACS", port);
    let mut exam = exam_with_two_stored_images("commit-restart");
    exam.complete(None).unwrap();
    let (events, _received) = channel();
    exam.request_commitment(&archive, &events).unwrap();
    let transaction = text(&asked.recv().unwrap(), tags::TRANSACTION_UID);
    let [safe, lost] = [0, 1].map(|i| exam.images[i].sop_instance.clone());
    let event = Event::Commitment {
        from: "PACS".into(),
        transaction,
        // a report that contradicts itself does not make an image safe
        committed: vec![safe, lost.clone()],
        failed: vec![(lost.clone(), 0x0112)],
    };
    let mut exam = Exam::open(exam.dir()).unwrap();
    assert!(exam.record(&event).unwrap());
    let mut exam = Exam::open(exam.dir()).unwrap();
    assert_eq!(exam.step, StepState::Completed);
    assert_eq!(exam.images[0].state, ImageState::Committed);
    assert_eq!(exam.images[1].state, ImageState::NotCommitted(0x0112));
    exam.store(&archive).unwrap();
    let sent = asked.try_iter().collect::<Vec<_>>();
    assert_eq!(sent.len(), 1, "only the lost image");
    assert_eq!(text(&sent[0], tags::SOP_INSTANCE_UID), lost);
    assert_eq!(exam.images[1].state, ImageState::Stored);
}

/// An archive may take longer than the user's patience: both requests count, in any order.
#[test]
fn a_slow_answer_to_an_earlier_commitment_request_still_counts() {
    let (sender, asked) = channel();
    let port = fake_peer(move |command, data| {
        sender.send(data.unwrap()).unwrap();
        vec![(response(command, 0).unwrap(), None)]
    });
    let mut exam = exam_with_two_stored_images("commit-twice");
    let (events, _received) = channel();
    let archive = peer("PACS", port);
    exam.request_commitment(&archive, &events).unwrap();
    exam.request_commitment(&archive, &events).unwrap();
    let transaction = || text(&asked.recv().unwrap(), tags::TRANSACTION_UID);
    let (first, second) = (transaction(), transaction());
    let uids: Vec<String> = exam.images.iter().map(|i| i.sop_instance.clone()).collect();
    let answer = |transaction: &String, safe: &[String], lost: &[String]| Event::Commitment {
        from: "PACS".into(),
        transaction: transaction.clone(),
        committed: safe.to_vec(),
        failed: lost.iter().map(|uid| (uid.clone(), 0x0112)).collect(),
    };
    assert!(exam.record(&answer(&second, &uids, &[])).unwrap());
    // it was asked before the archive had them, and does not take back what came later
    assert!(exam.record(&answer(&first, &[], &uids)).unwrap());
    assert_eq!(exam.count(ImageState::Committed), 2);
    assert!(
        !exam.record(&answer(&first, &uids, &[])).unwrap(),
        "used up"
    );
}

/// `early`: the report overtakes the answer to the request, which PS3.7 allows.
fn commitment_on_the_same_association(name: &str, early: bool) {
    let (sender, seen) = channel();
    let port = fake_peer(move |command, data| {
        let field = command_field(command).unwrap();
        sender.send(command.clone()).unwrap();
        if field != Operation::NAction as u16 {
            return vec![];
        }
        let mut replies = vec![
            (response(command, 0).unwrap(), None),
            report(&data.unwrap(), true),
        ];
        if early {
            replies.reverse();
        }
        replies
    });
    let mut exam = exam_with_two_stored_images(name);
    let (events, received) = channel();
    exam.request_commitment(&peer("PACS", port), &events)
        .unwrap();
    let event = next(&received);
    assert!(exam.record(&event).unwrap());
    assert_eq!(exam.images[0].state, ImageState::Committed);
    assert_eq!(exam.images[1].state, ImageState::NotCommitted(0x0112));
    let action = seen.recv().unwrap();
    assert_eq!(u16_of(&action, tags::ACTION_TYPE_ID).unwrap(), 1);
    // our answer to the report
    let answer = seen.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(command_field(&answer).unwrap(), 0x8100);
    assert_eq!(u16_of(&answer, tags::STATUS).unwrap(), 0);
    assert_eq!(u16_of(&answer, tags::EVENT_TYPE_ID).unwrap(), 2);
}

#[test]
fn commitment_is_reported_on_the_same_association() {
    commitment_on_the_same_association("commit-same", false);
}

#[test]
fn commitment_may_be_reported_before_the_answer() {
    commitment_on_the_same_association("commit-early", true);
}

/// The archive calls back, as the provider of the service: it asks for that role.
#[test]
fn commitment_is_reported_on_a_new_association() {
    use dicom_ul::association::Association;
    use dicom_ul::association::client::ClientAssociationOptions;
    use modality_emulator::dimse::{Connection, encode_data};
    let (sender, asked) = channel();
    let port = fake_peer(move |command, data| {
        sender.send(data.unwrap()).unwrap();
        vec![(response(command, 0).unwrap(), None)]
    });
    let mut exam = exam_with_two_stored_images("commit-new");
    let (listener, received) = listener(&dir("commit-new-listener"));
    let (events, _same) = channel();
    exam.request_commitment(&peer("PACS", port), &events)
        .unwrap();

    let class = uids::STORAGE_COMMITMENT_PUSH_MODEL;
    let association = ClientAssociationOptions::new()
        .calling_ae_title("PACS")
        .called_ae_title("CT1")
        .with_abstract_syntax(class)
        .with_role_selection(class, false, true)
        .establish(("127.0.0.1", listener.port()))
        .unwrap();
    assert!(
        association.requestor_roles_for(class).scp,
        "the role was not accepted"
    );
    let syntax = association.presentation_contexts()[0]
        .transfer_syntax
        .clone();
    let mut connection = Connection::new(association);
    let (command, data) = report(&asked.recv().unwrap(), true);
    let data = encode_data(&data.unwrap(), &syntax).unwrap();
    let answer = connection.call(1, &command, Some(&data)).unwrap();
    assert_eq!(u16_of(&answer.command, tags::STATUS).unwrap(), 0);

    assert!(exam.record(&next(&received)).unwrap());
    assert_eq!(exam.images[0].state, ImageState::Committed);
    assert_eq!(exam.images[1].state, ImageState::NotCommitted(0x0112));
}

#[test]
fn the_result_of_another_transaction_is_not_ours() {
    let mut exam = exam_with_two_stored_images("commit-other");
    let event = Event::Commitment {
        from: "PACS".into(),
        transaction: "1.2.3".into(),
        committed: vec![exam.images[0].sop_instance.clone()],
        failed: vec![],
    };
    assert!(!exam.record(&event).unwrap());
    assert_eq!(exam.images[0].state, ImageState::Stored);
}

/// Runs the command-line program. Its output must never hold patient data.
fn cli(args: &[&str]) -> (i32, String) {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_modality-emulator-cli"))
        .args(args)
        .output()
        .unwrap();
    let printed = [output.stdout, output.stderr].concat();
    let printed = String::from_utf8(printed).unwrap();
    for secret in ["SECRET", "SIM-0001", "19800101"] {
        assert!(!printed.contains(secret), "{printed}");
    }
    (output.status.code().unwrap(), printed)
}

/// Runs an exam with two images against one peer that is both RIS and PACS.
fn cli_exam(port: u16, more: &[&str]) -> (i32, String) {
    let peer = format!("RIS@127.0.0.1:{port}");
    let dir = dir(&format!("cli-{port}"));
    let args = ["exam", "--station", "CT1", "--images", "2", "--dir"];
    let peers = ["--worklist", &peer, "--mpps", &peer, "--store", &peer];
    let more = more.iter().map(|&a| if a == "PEER" { &peer } else { a });
    let args = args.into_iter().chain([dir.to_str().unwrap()]);
    cli(&args.chain(peers).chain(more).collect::<Vec<_>>())
}

fn secret_item() -> Dataset {
    worklist_item("ISO_IR 192", "SECRET^NAME")
}

#[test]
fn the_command_line_program_runs_an_exam() {
    let (port, seen) = fake_ris(vec![secret_item()], 0);
    let (code, printed) = cli_exam(port, &[]);
    assert_eq!(code, 0, "{printed}");
    assert!(printed.contains("stored: 3 of 3\nexam: completed"));
    let asked = || seen.try_iter().map(|(field, ..)| field).collect::<Vec<_>>();
    // find, start, two images and their dose report, end
    assert_eq!(asked(), [0x0020, 0x0140, 0x0001, 0x0001, 0x0001, 0x0120]);

    let (code, printed) = cli_exam(port, &["--no-reports"]);
    assert_eq!(code, 0, "{printed}");
    assert!(printed.contains("stored: 2 of 2"), "{printed}");
    asked();

    let (code, printed) = cli_exam(port, &["--discontinue"]);
    assert_eq!(code, 0, "{printed}");
    assert!(printed.contains("exam: discontinued"));

    let (refusing, _seen) = fake_ris(vec![secret_item()], 0x0110);
    assert_eq!(cli_exam(refusing, &[]).0, 1);
    let (empty, _seen) = fake_ris(vec![], 0);
    assert_eq!(cli_exam(empty, &[]).0, 1);
    assert_eq!(cli_exam(port, &["--no-such-option"]).0, 2);
}

#[test]
fn the_command_line_program_sends_templates_that_it_can_clean() {
    let templates = dir("cli-templates");
    ct(&templates, "2.25.77");
    let (port, seen) = fake_ris(vec![secret_item()], 0);
    let peer = format!("RIS@127.0.0.1:{port}");
    let exams = dir("cli-template-exams");
    let run = |template: &Path| {
        let (template, exams) = (template.to_str().unwrap(), exams.to_str().unwrap());
        let start = ["exam", "--station", "CT1", "--dir", exams, "--template"];
        let peers = ["--worklist", &peer, "--mpps", &peer, "--store", &peer];
        cli(&start
            .into_iter()
            .chain([template])
            .chain(peers)
            .collect::<Vec<_>>())
    };
    let (code, printed) = run(&templates);
    assert_eq!(code, 0, "{printed}");
    assert!(printed.contains("stored: 1 of 1"), "{printed}");
    seen.try_iter().count();

    // found out before the RIS is told of a start
    let (code, printed) = run(&dir("cli-templates-none"));
    assert_eq!(code, 1, "{printed}");
    assert_eq!(seen.try_iter().count(), 0);
}

/// A PACS that fails must not leave the order in progress at the RIS.
#[test]
fn the_command_line_program_ends_the_exam_when_storage_fails() {
    let (sender, seen) = channel();
    let port = fake_peer(move |command, _| {
        let field = command_field(command).unwrap();
        sender.send(field).unwrap();
        match field {
            0x0020 => vec![
                (response(command, 0xFF00).unwrap(), Some(secret_item())),
                (response(command, 0).unwrap(), None),
            ],
            0x0001 => vec![(response(command, 0xA700).unwrap(), None)],
            _ => vec![(response(command, 0).unwrap(), None)],
        }
    });
    let (code, printed) = cli_exam(port, &[]);
    assert_eq!(code, 1, "{printed}");
    assert!(printed.contains("A700"), "{printed}");
    assert_eq!(seen.try_iter().last(), Some(0x0120));
}

/// Images that the archive did not commit to are a failure, and so is its silence.
#[test]
fn the_command_line_program_fails_unless_every_image_is_committed() {
    let (sender, seen) = channel();
    let pacs = |reports: bool, sender: std::sync::mpsc::Sender<u16>| {
        fake_peer(move |command, data| {
            let field = command_field(command).unwrap();
            sender.send(field).unwrap();
            let done = (
                response(command, 0).unwrap_or_else(|_| Dataset::new_empty()),
                None,
            );
            match field {
                0x0020 => vec![
                    (response(command, 0xFF00).unwrap(), Some(secret_item())),
                    done,
                ],
                0x0130 if reports => vec![done, report(&data.unwrap(), true)],
                0x8100 => vec![], // the answer to our report
                _ => vec![done],
            }
        })
    };
    let (code, printed) = cli_exam(pacs(true, sender.clone()), &["--commit", "PEER"]);
    assert_eq!(code, 1, "{printed}");
    assert!(printed.contains("committed: 2 of 3"), "{printed}");
    assert!(printed.contains("0112H"), "{printed}");
    // the program answers the report before it exits
    let next = || {
        seen.recv_timeout(Duration::from_secs(10))
            .expect("no answer")
    };
    while next() != 0x8100 {}

    let silent = pacs(false, sender);
    let (code, printed) = cli_exam(silent, &["--commit", "PEER", "--timeout", "1"]);
    assert_eq!(code, 1, "{printed}");
    assert!(printed.contains("within 1 s"), "{printed}");
}

#[test]
fn the_command_line_program_lists_the_worklist_and_stores_files() {
    let mut item = secret_item();
    item.put_str(tags::ACCESSION_NUMBER, VR::SH, "ACC\t1\n");
    let (port, _seen) = fake_ris(vec![item], 0);
    let ris = format!("RIS@127.0.0.1:{port}");
    let (code, printed) = cli(&["worklist", &ris]);
    assert_eq!(code, 0, "{printed}");
    let line = printed.lines().nth(1).unwrap();
    assert_eq!(line, "20200102\t0830\tCT\tACC?1?\tSPS1\t2.25.777");

    let (listener, _events) = listener(&dir("cli-store-pacs"));
    let pacs = format!("CT1@127.0.0.1:{}", listener.port());
    let file = ct(&dir("cli-store"), "2.25.1");
    let file = file.to_str().unwrap();
    assert_eq!(cli(&["store", &pacs, file]).0, 0);
    assert_eq!(cli(&["store", &pacs, file, "no-such-file"]).0, 1);
}

/// The RIS must not look for objects that the archive does not have.
#[test]
fn the_ris_is_told_only_of_what_was_stored() {
    let (sender, told) = channel();
    let ris = fake_peer(move |command, data| {
        sender.send(data.unwrap()).unwrap();
        vec![(response(command, 0).unwrap(), None)]
    });
    let mut exam = Exam::create(&dir("exam-told"), "CT1", worklist_item("ISO_IR 192", "A^B"));
    let exam = exam.as_mut().unwrap();
    exam.start(None).unwrap();
    exam.acquire(3).unwrap();
    exam.images[0].state = ImageState::Stored;
    exam.images[2].state = ImageState::Committed;
    exam.announce(&peer("RIS", ris), &peer("PACS", 1)).unwrap();
    let told = told.recv().unwrap();
    let series = item(&told, tags::REFERENCED_SERIES_SEQUENCE);
    let objects = series.get(tags::REFERENCED_SOP_SEQUENCE).unwrap();
    let uids = objects.items().unwrap().iter();
    let uids: Vec<String> = uids
        .map(|o| text(o, tags::REFERENCED_SOP_INSTANCE_UID))
        .collect();
    let stored = [0, 2].map(|i: usize| exam.images[i].sop_instance.clone());
    assert_eq!(uids, stored);
}
