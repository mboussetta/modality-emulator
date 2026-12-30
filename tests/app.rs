//! The application without its window, against a fake RIS and PACS.
mod common;
use common::*;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dicom_dictionary_std::tags;
use modality_emulator::app::{Action, App, Purpose, Way};
use modality_emulator::config::{Config, Remote};
use modality_emulator::dimse::{Operation, response};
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
    config.peers[1].printer = true;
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

    // to print there is something else than to send there
    app.perform(id, Action::Print(0));
    assert_eq!(app.question().unwrap().2, Purpose::Print);
    app.answer(true);
    settle(&mut app);
    app.perform(id, Action::Print(0));
    assert!(app.question().is_none());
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
    let (systems, exam, purpose) = app.question().unwrap();
    assert_eq!((systems, purpose), (vec!["RIS"], Purpose::Send));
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

#[test]
fn a_ris_that_wants_to_know_hears_what_the_archive_has() {
    let (port, seen) = hospital(Hospital::default());
    let mut config = config(port);
    config.peers[0].availability = true;
    let mut app = app("app-availability", &config);
    operations(&seen);
    app.run_order(0, false);
    wait(&mut app, "not committed", |app| {
        app.exams[0].committed == 21
    });
    settle(&mut app);
    let [create, store, set, commit] = FULL;
    assert_eq!(operations(&seen), [create, store, set, create, commit]);
    assert!(app.exams[0].offers().is_empty(), "it is told once");

    app.refresh();
    settle(&mut app);
    app.run_order(0, true);
    settle(&mut app);
    for action in [Action::Acquire, Action::Store, Action::Complete] {
        app.perform(app.exams[0].id, action);
        settle(&mut app);
    }
    assert_eq!(app.exams[0].offers()[0], Action::Notify);
    operations(&seen);
    app.perform(app.exams[0].id, Action::Notify);
    settle(&mut app);
    assert_eq!(operations(&seen), [create]);
    assert_eq!(app.exams[0].offers(), [Action::Commit]);
}

/// The archive has to take charge even if the RIS has no use for the notice.
#[test]
fn a_refused_notice_is_said_and_stops_nothing() {
    let (ris, _asked) = hospital(Hospital {
        status: |field| {
            if field == Operation::NCreate as u16 {
                0x0110
            } else {
                0
            }
        },
        ..Hospital::default()
    });
    let (pacs, _stored) = hospital(Hospital::default());
    let mut config = config(ris);
    config.peers[0].mpps = false;
    config.peers[0].availability = true;
    config.peers[1].port = pacs;
    let mut app = app("app-availability-refused", &config);
    app.run_order(0, false);
    wait(&mut app, "not committed", |app| {
        app.exams.first().is_some_and(|e| e.committed == 21)
    });
    settle(&mut app);
    assert_eq!(app.exams[0].offers(), [Action::Finish]);
    let error = app.exams[0].error.as_ref().unwrap();
    assert!(error.contains("the RIS refused the availability with status 0110H"));
}

#[test]
fn an_exam_is_printed_and_exported() {
    let (port, seen) = hospital(Hospital::default());
    let mut config = config(port);
    let mut app = app("app-print", &config);
    app.run_order(0, false);
    wait(&mut app, "not committed", |app| {
        app.exams[0].committed == 21
    });
    settle(&mut app);
    let id = app.exams[0].id;
    assert_eq!(app.exams[0].extras(), [Action::Export], "no printer yet");
    config.peers.push(Remote {
        printer: true,
        port,
        ..Remote::new("PRINTER")
    });
    app.apply(config.clone()).unwrap();
    settle(&mut app);
    assert_eq!(app.exams[0].extras(), [Action::Print(0), Action::Export]);
    operations(&seen);
    app.perform(id, Action::Print(0));
    settle(&mut app);
    let exam = &app.exams[0];
    assert!(exam.error.is_none(), "{:?}", exam.error);
    assert!(operations(&seen).contains(&(Operation::NGet as u16)));
    let note = exam.note.as_ref().unwrap();
    assert_eq!(note, "20 images printed on PRINTER, 1 film");

    // one after the other in the same second, each in a folder of its own
    for _ in 0..2 {
        app.perform(id, Action::Export);
        settle(&mut app);
        assert!(app.exams[0].error.is_none(), "{:?}", app.exams[0].error);
    }
    let exports = std::fs::read_dir(app.dir().join("exports")).unwrap();
    let exports: Vec<_> = exports.map(|e| e.unwrap().path()).collect();
    assert_eq!(exports.len(), 2);
    for path in &exports {
        assert!(path.join("DICOMDIR").is_file());
        assert!(!path.display().to_string().contains("SECRET"));
    }
    assert!(app.exams[0].note.as_ref().unwrap().contains("exports"));

    config.peers[2].test_system = false;
    app.apply(config).unwrap();
    settle(&mut app);
    app.perform(id, Action::Print(0));
    let (systems, _, purpose) = app.question().unwrap();
    assert_eq!((systems, purpose), (vec!["PRINTER"], Purpose::Print));
}

#[test]
fn the_archive_is_searched_by_what_the_user_has() {
    let (port, _seen) = hospital(Hospital::default());
    let mut app = app("app-search", &config(port));
    let uids = |app: &App| -> Vec<String> {
        let search = app.search.as_ref().unwrap();
        assert!(!search.asking && search.error.is_none());
        search.found.iter().map(|s| s.uid.clone()).collect()
    };
    for (text, expected) in [
        ("SIM-0001", &["2.25.902", "2.25.901"][..]), // the latest first
        ("OLD3", &["2.25.903"]),
        (" SECRET NAME ", &["2.25.902", "2.25.903", "2.25.901"]),
        ("NOBODY", &[]),
        ("", &[]), // the studies of today
    ] {
        app.search("CT1", text);
        settle(&mut app);
        assert_eq!(uids(&app), expected, "{text}");
    }
    app.priors(0);
    settle(&mut app);
    assert_eq!(uids(&app), ["2.25.902", "2.25.901"]);
    let study = &app.search.as_ref().unwrap().found[0];
    assert_eq!(study.patient, "SECRET NAME");
    assert_eq!(study.date, "2019-03-04 09:15");
    assert_eq!((&*study.modality, &*study.objects), ("CT, SR", "1"));
    let log = log(&app);
    for secret in ["SECRET", "SIM-0001", "OLD1"] {
        assert!(!log.contains(secret), "{secret}: {log}");
    }
}

#[test]
fn a_study_is_retrieved_both_ways() {
    let (port, _seen) = hospital(Hospital::default());
    let mut config = config(port);
    let mut app = app("app-retrieve", &config);
    let result = |app: &App| app.search.as_ref().unwrap().found[0].result.clone();
    app.priors(0);
    settle(&mut app);
    app.retrieve(0, Way::Get);
    settle(&mut app);
    assert_eq!(result(&app), Some(Ok("1 object received".into())));
    assert!(app.dir().join("received/2.25.5.dcm").is_file());
    app.retrieve(0, Way::Move);
    settle(&mut app);
    assert_eq!(
        result(&app),
        Some(Ok("1 object sent here by the archive".into()))
    );

    // it may be of a real patient
    config.peers[1].test_system = false;
    app.apply(config).unwrap();
    settle(&mut app);
    app.priors(0);
    settle(&mut app);
    app.retrieve(0, Way::Get);
    let (systems, _, purpose) = app.question().unwrap();
    assert_eq!((systems, purpose), (vec!["PACS"], Purpose::Retrieve));
    app.answer(false);
    assert!(!app.is_busy() && result(&app).is_none());
    app.retrieve(0, Way::Get);
    app.answer(true);
    settle(&mut app);
    assert_eq!(result(&app), Some(Ok("1 object received".into())));
}

#[test]
fn an_archive_that_does_not_answer_is_said_where_it_was_asked() {
    let mut app = app("app-search-silent", &config(1));
    app.search("ECG1", "SIM-0001");
    settle(&mut app);
    let search = app.search.as_ref().unwrap();
    assert!(search.found.is_empty() && search.error.is_some());
}

/// The archive would send it to a port where nobody listens.
#[test]
fn nothing_is_moved_here_without_a_listener() {
    let (port, seen) = hospital(Hospital::default());
    let taken = std::net::TcpListener::bind(("0.0.0.0", 0)).unwrap();
    let mut config = config(port);
    config.listen_port = taken.local_addr().unwrap().port();
    let mut app = app("app-move-port", &config);
    app.priors(0);
    settle(&mut app);
    operations(&seen);
    app.retrieve(0, Way::Move);
    settle(&mut app);
    let result = app.search.as_ref().unwrap().found[0].result.clone();
    assert!(result.unwrap().unwrap_err().contains("cannot receive"));
    assert!(operations(&seen).is_empty());
}

/// The studies of one patient must not show up under the search for another.
#[test]
fn a_late_answer_does_not_replace_that_of_a_newer_search() {
    let (port, _seen) = hospital(Hospital::default());
    let slow = fake_peer(|command, _| {
        std::thread::sleep(Duration::from_millis(300));
        let late = study("2.25.999", "20190102", "SIM-0009", "LATE");
        vec![
            (response(command, 0xFF00).unwrap(), Some(late)),
            (response(command, 0).unwrap(), None),
        ]
    });
    let mut config = config(port);
    config.peers.push(Remote {
        port: slow,
        ..Remote::new("SLOW")
    });
    config.stations[1].pacs = "SLOW".into();
    let mut app = app("app-search-late", &config);
    app.search("ECG1", "SIM-0009");
    app.search("CT1", "OLD3");
    settle(&mut app);
    let search = app.search.as_ref().unwrap();
    assert_eq!((search.found.len(), &*search.found[0].uid), (1, "2.25.903"));
}

#[test]
fn a_study_without_a_usable_uid_is_not_offered() {
    let (port, _seen) = hospital(Hospital {
        studies: vec![
            study("", "20190102", "SIM-0001", "OLD1"),
            study("*", "20190102", "SIM-0001", "OLD2"),
        ],
        ..Hospital::default()
    });
    let mut app = app("app-search-uid", &config(port));
    app.search("CT1", "SIM-0001");
    settle(&mut app);
    assert!(app.search.as_ref().unwrap().found.is_empty());
}
