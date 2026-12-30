//! The application without its window, against a fake RIS and PACS.
mod common;
use common::*;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dicom_dictionary_std::tags;
use modality_emulator::app::{Action, App};
use modality_emulator::config::{Config, Remote};
use modality_emulator::dimse::Operation;
use modality_emulator::workflow::StepState;

fn open(dir: &Path) -> App {
    App::open(dir.into(), Arc::new(|| ())).unwrap()
}

/// An application that has been set up before.
fn app(name: &str, config: &Config) -> App {
    let dir = dir(name);
    config.save(&dir).unwrap();
    let mut app = open(&dir);
    settle(&mut app);
    app
}

fn wait(app: &mut App, what: &str, done: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.update();
        if done(app) {
            return;
        }
        let log: Vec<_> = app.log.iter().map(|l| &l.text).collect();
        assert!(Instant::now() < deadline, "{what}: {log:#?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn settle(app: &mut App) {
    wait(app, "still busy", |app| !app.is_busy());
}

fn log(app: &App) -> String {
    let lines: Vec<_> = app.log.iter().map(|l| l.text.as_str()).collect();
    lines.join("\n")
}

#[test]
fn the_first_launch_asks_nobody_and_wants_to_be_set_up() {
    let mut app = open(&dir("app-first"));
    settle(&mut app);
    assert!(app.is_new && app.worklist.is_empty() && app.problems().is_empty());
}

#[test]
fn the_worklist_is_there_after_launch_and_one_call_runs_a_full_exam() {
    let (port, seen) = hospital(Hospital::default());
    let mut app = app("app-full", &config(port));
    assert_eq!(app.worklist.len(), 1, "{}", log(&app));
    let order = &app.worklist[0];
    assert_eq!(
        (order.station.as_str(), order.patient.as_str()),
        ("CT1", "SECRET NAME")
    );
    assert_eq!(operations(&seen), [Operation::CFind as u16]);

    app.run_order(0, false);
    assert!(app.worklist.is_empty(), "it cannot be started twice");
    wait(&mut app, "not committed", |app| {
        app.exams[0].committed == 21
    });
    settle(&mut app);
    assert_eq!(operations(&seen), FULL);
    let exam = &app.exams[0];
    assert_eq!(
        (exam.step, exam.stored, exam.total),
        (StepState::Completed, 21, 21)
    );
    assert!(exam.offers().is_empty() && exam.error.is_none());
}

#[test]
fn an_unscheduled_exam_needs_no_ris() {
    let (port, seen) = hospital(Hospital::default());
    let mut app = app("app-unscheduled", &config(port));
    operations(&seen);
    app.run_unscheduled(1, false);
    wait(&mut app, "not committed", |app| app.exams[0].committed == 2);
    assert_eq!(app.exams[0].modality, "ECG");
    assert_eq!(
        operations(&seen),
        [Operation::CStore as u16, Operation::NAction as u16]
    );
}

#[test]
fn step_by_step_offers_what_can_be_done_next() {
    let (port, _seen) = hospital(Hospital::default());
    let mut app = app("app-steps", &config(port));
    app.run_order(0, true);
    settle(&mut app);
    for (offered, chosen) in [
        (&[Action::Acquire, Action::Discontinue][..], Action::Acquire),
        (
            &[
                Action::Store,
                Action::Acquire,
                Action::Complete,
                Action::Discontinue,
            ],
            Action::Store,
        ),
        (
            &[
                Action::Complete,
                Action::Acquire,
                Action::Discontinue,
                Action::Commit,
            ],
            Action::Complete,
        ),
        (&[Action::Commit], Action::Commit),
    ] {
        let mut offers = app.exams[0].offers();
        assert_eq!(offers.first(), Some(&chosen), "the next step comes first");
        let mut offered = offered.to_vec();
        offers.sort();
        offered.sort();
        assert_eq!(offers, offered);
        app.perform(app.exams[0].id, chosen);
        settle(&mut app);
        assert!(app.exams[0].error.is_none(), "{:?}", app.exams[0].error);
    }
    wait(&mut app, "not committed", |app| {
        app.exams[0].committed == 21
    });
}

#[test]
fn an_exam_can_be_discontinued() {
    let (port, seen) = hospital(Hospital::default());
    let mut app = app("app-discontinue", &config(port));
    app.run_order(0, true);
    settle(&mut app);
    operations(&seen);
    app.perform(app.exams[0].id, Action::Discontinue);
    settle(&mut app);
    assert_eq!(app.exams[0].step, StepState::Discontinued);
    assert_eq!(operations(&seen), [Operation::NSet as u16]);
    assert!(app.exams[0].offers().is_empty());
}

/// The RIS has to hear of the end even if the archive fails, and what is missing can be sent later.
#[test]
fn a_failed_exam_says_why_and_can_be_finished() {
    static FAILING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
    use std::sync::atomic::Ordering::SeqCst;
    let (port, seen) = hospital(Hospital {
        status: |field| {
            let store = field == Operation::CStore as u16;
            if store && FAILING.load(SeqCst) {
                0xA700
            } else {
                0
            }
        },
        ..Hospital::default()
    });
    let mut app = app("app-failed", &config(port));
    operations(&seen);
    app.run_order(0, false);
    settle(&mut app);
    let exam = &app.exams[0];
    assert_eq!((exam.step, exam.stored), (StepState::Completed, 0));
    assert!(exam.error.as_ref().unwrap().contains("A700"));
    assert_eq!(exam.offers()[0], Action::Finish);
    assert_eq!(operations(&seen), FULL[..3]);
    FAILING.store(false, SeqCst);
    app.perform(app.exams[0].id, Action::Finish);
    wait(&mut app, "not committed", |app| {
        app.exams[0].committed == 21
    });
    assert!(app.exams[0].error.is_none());
}

#[test]
fn objects_that_the_archive_lost_are_sent_again() {
    let (port, _seen) = hospital(Hospital {
        lose_last: true,
        ..Hospital::default()
    });
    let mut app = app("app-lost", &config(port));
    app.run_order(0, false);
    wait(&mut app, "no answer", |app| app.exams[0].committed == 20);
    settle(&mut app);
    let exam = &app.exams[0];
    assert!(
        exam.error.as_ref().unwrap().contains("0112"),
        "{:?}",
        exam.error
    );
    assert_eq!(exam.offers()[0], Action::Finish);
}

#[test]
fn other_than_test_systems_are_sent_to_only_after_a_confirmation() {
    let (port, seen) = hospital(Hospital::default());
    let mut config = config(port);
    config.peers[1].test_system = false;
    let mut app = app("app-confirm", &config);
    operations(&seen);

    app.run_order(0, false);
    settle(&mut app);
    assert_eq!(app.question().unwrap().0, ["PACS"]);
    assert!(app.exams.is_empty() && operations(&seen).is_empty());
    app.answer(false);
    assert!(app.question().is_none() && app.exams.is_empty());
    assert_eq!(app.worklist.len(), 1);

    // step by step: the RIS is a test system, so the question comes with the first storage only
    app.run_order(0, true);
    settle(&mut app);
    let id = app.exams[0].id;
    app.perform(id, Action::Acquire);
    settle(&mut app);
    assert!(app.question().is_none());
    app.perform(id, Action::Store);
    assert!(app.question().is_some());
    app.answer(true);
    settle(&mut app);
    assert_eq!(app.exams[0].stored, 21);
    app.perform(id, Action::Finish);
    assert!(app.question().is_none(), "asked once for each exam");
    settle(&mut app);

    // unless it is another system by now
    let mut changed = config.clone();
    changed.peers[1].ae_title = "OTHER".into();
    app.apply(changed).unwrap();
    app.run_unscheduled(1, false);
    assert!(app.question().is_some());
}

#[test]
fn exams_are_there_again_after_a_restart() {
    let (port, _seen) = hospital(Hospital::default());
    let config = config(port);
    let mut first = app("app-restart", &config);
    first.run_order(0, true);
    settle(&mut first);
    drop(first);
    let mut app = open(&Path::new(env!("CARGO_TARGET_TMPDIR")).join("app-restart"));
    settle(&mut app);
    assert_eq!(app.exams.len(), 1);
    assert_eq!(app.exams[0].step, StepState::InProgress);
    assert_eq!(app.exams[0].patient, "SECRET NAME");
    app.perform(app.exams[0].id, Action::Finish);
    wait(&mut app, "not committed", |app| {
        app.exams[0].committed == 21
    });
}

/// Screens show patients, the log does not.
#[test]
fn the_log_has_uids_and_statuses_but_no_patient_data() {
    let (port, _seen) = hospital(Hospital {
        status: |field| {
            if field == Operation::NSet as u16 {
                0x0110
            } else {
                0
            }
        },
        ..Hospital::default()
    });
    let mut app = app("app-log", &config(port));
    let study = text(&app.worklist[0].item, tags::STUDY_INSTANCE_UID);
    app.run_order(0, false);
    settle(&mut app);
    let log = log(&app);
    assert!(log.contains(&study) && log.contains("0110"), "{log}");
    for secret in ["SECRET", "SIM-0001", "19800101", "ACC1"] {
        assert!(!log.contains(secret), "{secret}: {log}");
    }
}

#[test]
fn a_ris_that_does_not_answer_is_a_problem_said_once() {
    let mut config = config(1);
    config.stations[1].ris = "RIS".into();
    let mut app = app("app-no-ris", &config);
    assert_eq!(app.problems().len(), 1, "{:?}", app.problems());
    // and goes away with the cause
    let (port, _seen) = hospital(Hospital::default());
    config.peers[0].port = port;
    app.apply(config).unwrap();
    settle(&mut app);
    assert!(app.problems().is_empty() && !app.worklist.is_empty());
}

#[test]
fn wrong_settings_change_nothing() {
    let (port, _seen) = hospital(Hospital::default());
    let good = config(port);
    let mut app = app("app-wrong", &good);
    let mut wrong = good.clone();
    wrong.stations[0].ae_title.clear();
    app.apply(wrong).unwrap_err();
    assert_eq!(app.config, good);
}

#[test]
fn a_port_in_use_is_a_problem_but_not_the_end() {
    let (port, _seen) = hospital(Hospital::default());
    let taken = std::net::TcpListener::bind(("0.0.0.0", 0)).unwrap();
    let mut config = config(port);
    config.listen_port = taken.local_addr().unwrap().port();
    let app = app("app-port", &config);
    assert_eq!(app.problems().len(), 1);
    assert_eq!(app.worklist.len(), 1);
}

#[test]
fn a_peer_can_be_tried_out_before_it_is_saved() {
    let (port, _seen) = hospital(Hospital::default());
    let mut app = app("app-echo", &config(port));
    let mut remote = Remote::new("NEW");
    remote.port = port;
    app.echo(&remote);
    settle(&mut app);
    assert!(matches!(app.tried(&remote), Some(Some(Ok(())))));
    remote.port = 1;
    assert!(app.tried(&remote).is_none(), "that was another address");
    app.echo(&remote);
    settle(&mut app);
    assert!(matches!(app.tried(&remote), Some(Some(Err(_)))));
}

#[test]
fn the_ris_hears_of_the_exam_and_the_archive_gets_the_objects() {
    let (ris, asked) = hospital(Hospital::default());
    let (pacs, stored) = hospital(Hospital::default());
    let mut config = config(ris);
    config.peers[1].port = pacs;
    let mut app = app("app-two", &config);
    app.run_order(0, false);
    wait(&mut app, "not committed", |app| {
        app.exams[0].committed == 21
    });
    let [create, store, set, action] = FULL;
    assert_eq!(operations(&asked), [Operation::CFind as u16, create, set]);
    assert_eq!(operations(&stored), [store, action]);
}

#[test]
fn a_service_that_is_switched_off_is_not_used() {
    let (port, seen) = hospital(Hospital::default());
    let mut config = config(port);
    config.peers[0].mpps = false;
    config.peers[1].commitment = false;
    let mut app = app("app-off", &config);
    operations(&seen);
    app.run_order(0, false);
    settle(&mut app);
    assert_eq!(operations(&seen), [Operation::CStore as u16]);
    assert_eq!(app.exams[0].step, StepState::Completed);
    assert!(app.exams[0].offers().is_empty());
}

#[test]
fn a_ris_that_may_be_real_is_asked_about_too() {
    let (port, seen) = hospital(Hospital::default());
    let mut config = config(port);
    config.peers[0].test_system = false;
    let mut app = app("app-real-ris", &config);
    operations(&seen);
    app.run_order(0, true);
    let (systems, exam) = app.question().unwrap();
    assert_eq!(systems, ["RIS"]);
    assert_eq!(exam, "SECRET NAME, Thorax");
    settle(&mut app);
    assert!(operations(&seen).is_empty());
}

#[test]
fn what_the_archive_has_not_answered_is_not_committed() {
    let (port, _seen) = hospital(Hospital {
        silent: true,
        ..Hospital::default()
    });
    let mut app = app("app-silent", &config(port));
    app.run_order(0, false);
    settle(&mut app);
    let exam = &app.exams[0];
    assert!(exam.waiting && exam.committed == 0 && exam.stored == 21);
    assert_eq!(exam.offers(), [Action::Commit]);
}

#[test]
fn a_late_worklist_does_not_bring_back_an_exam_that_was_started() {
    let (port, _seen) = hospital(Hospital::default());
    let mut app = app("app-late", &config(port));
    app.refresh();
    app.run_order(0, false);
    settle(&mut app);
    assert!(app.worklist.is_empty());
    // the RIS has the last word when it is asked again
    app.refresh();
    settle(&mut app);
    assert_eq!(app.worklist.len(), 1);
}

#[test]
fn an_exam_that_the_ris_knows_of_does_not_end_without_it() {
    let (port, seen) = hospital(Hospital::default());
    let config = config(port);
    let mut app = app("app-untold", &config);
    app.run_order(0, true);
    settle(&mut app);
    let mut without = config.clone();
    without.peers[0].mpps = false;
    app.apply(without).unwrap();
    app.perform(app.exams[0].id, Action::Discontinue);
    settle(&mut app);
    assert_eq!(app.exams[0].step, StepState::InProgress);
    assert!(app.exams[0].error.is_some());
    app.apply(config).unwrap();
    operations(&seen);
    app.perform(app.exams[0].id, Action::Discontinue);
    settle(&mut app);
    assert_eq!(app.exams[0].step, StepState::Discontinued);
}

#[test]
fn a_station_makes_reports_unless_told_not_to() {
    let (port, _seen) = hospital(Hospital::default());
    let mut config = config(port);
    config.stations[1].reports = false;
    let mut app = app("app-no-report", &config);
    app.run_unscheduled(1, false);
    wait(&mut app, "not committed", |app| app.exams[0].committed == 1);
    assert_eq!(app.exams[0].total, 1);
}

#[test]
fn a_station_with_templates_sends_those() {
    let (port, seen) = hospital(Hospital::default());
    let mut config = config(port);
    let templates = dir("app-templates-in");
    for i in 1..=3 {
        ct(&templates, &format!("2.25.{i}"));
    }
    config.stations[0].templates = templates.display().to_string();
    let mut app = app("app-templates", &config);
    app.run_order(0, false);
    wait(&mut app, "not committed", |app| app.exams[0].committed == 3);
    settle(&mut app);
    operations(&seen);

    // a folder that is gone stops the exam before the RIS hears of it
    config.stations[0].templates = "/gone".into();
    app.apply(config.clone()).unwrap();
    app.run_unscheduled(0, false);
    settle(&mut app);
    assert_eq!(app.exams[0].step, StepState::Scheduled);
    let error = app.exams[0].error.as_ref().unwrap();
    assert!(
        error.contains("not started: cannot read the templates"),
        "{error}"
    );
    config.stations[0].templates = templates.display().to_string();
    app.apply(config).unwrap();
    app.perform(app.exams[0].id, Action::Finish);
    wait(&mut app, "not committed", |app| app.exams[0].committed == 3);

    // before they go to a system that may be a real one, they are named
    let mut config = app.config.clone();
    config.peers[1].test_system = false;
    app.apply(config).unwrap();
    app.run_unscheduled(0, false);
    assert!(app.question().unwrap().1.contains("your files"));
}

/// A hospital has more devices than its RIS wants connections at a time.
#[test]
fn every_station_gets_its_worklist() {
    let (port, _seen) = hospital(Hospital::default());
    let mut config = config(port);
    config.stations = Config::default().stations;
    config.stations[7].ae_title = "CT1".into();
    let app = app("app-many", &config);
    assert!(app.problems().is_empty(), "{:?}", app.problems());
    let answers = app
        .log
        .iter()
        .filter(|l| l.text.contains("in the worklist"));
    assert_eq!(answers.count(), config.stations.len());
    assert_eq!(app.worklist.len(), 1);
}
