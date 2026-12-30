//! The window, by clicks and keys, against a fake RIS and PACS.
mod common;
use common::*;

use std::path::Path;
use std::time::{Duration, Instant};

use dicom_dictionary_std::tags;
use eframe::egui::{
    Context, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2,
    RawInput, Rect, Shape, TouchPhase, vec2,
};
use modality_emulator::config::Config;
use modality_emulator::dimse::Operation;
use modality_emulator::scu::Secret;
use modality_emulator::tls::{self, Protection};
use modality_emulator::ui::Window;
use modality_emulator::workflow::StepState;

struct Screen {
    ctx: Context,
    window: Window,
    /// The texts on the screen and where they are.
    texts: Vec<(String, Rect)>,
    clicks: usize,
    time: f64,
}

impl Screen {
    fn open(dir: &Path) -> Self {
        let ctx = Context::default();
        let window = Window::open(&ctx, dir.into()).unwrap();
        let mut screen = Screen {
            ctx,
            window,
            texts: Vec::new(),
            clicks: 0,
            time: 0.0,
        };
        screen.settle();
        screen
    }

    fn set_up(name: &str, config: &Config) -> Self {
        let dir = dir(name);
        config.save(&dir).unwrap();
        Self::open(&dir)
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.1;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
            time: Some(self.time),
            focused: true,
            events,
            ..Default::default()
        };
        let window = &mut self.window;
        let mut output = self.ctx.run_ui(input, |ui| window.show(ui));
        output.textures_delta.clear(); // no renderer here; egui panics if they are dropped unapplied
        self.texts.clear();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut self.texts);
        }
    }

    /// Until nothing waits for the network any more.
    fn settle(&mut self) {
        self.wait("still busy", |window| !window.app.is_busy());
    }

    fn wait(&mut self, what: &str, done: impl Fn(&Window) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            self.frame(vec![]);
            if done(&self.window) {
                break;
            }
            assert!(Instant::now() < deadline, "{what}: {:#?}", self.texts);
            std::thread::sleep(Duration::from_millis(5));
        }
        self.frame(vec![]); // sizes and focus settle
        self.frame(vec![]);
    }

    fn shows(&self, text: &str) -> bool {
        self.texts.iter().any(|(t, _)| t.contains(text))
    }

    /// Clicks the text number `nth` of those that are exactly this.
    fn click_nth(&mut self, text: &str, nth: usize) {
        let mut same = self.texts.iter().filter(|(t, _)| t == text);
        let Some((_, rect)) = same.nth(nth) else {
            panic!("no {text:?} on the screen: {:#?}", self.texts);
        };
        self.click_at(rect.center());
    }

    fn click(&mut self, text: &str) {
        self.click_nth(text, 0);
    }

    /// Clicks what a table has in this row, under this head.
    fn click_cell(&mut self, row: &str, head: &str) {
        let find = |text: &str| self.texts.iter().find(|(t, _)| t == text).unwrap().1;
        let pos = Pos2::new(find(head).left() + 8.0, find(row).center().y);
        self.click_at(pos);
    }

    fn click_at(&mut self, pos: Pos2) {
        self.clicks += 1;
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.frame(vec![]);
    }

    fn press(&mut self, key: Key) {
        self.press_with(key, Modifiers::NONE);
    }

    fn press_with(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
        self.frame(vec![]);
    }

    fn type_in(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.into())]);
    }

    /// Replaces what the field with the focus has.
    fn write(&mut self, text: &str) {
        self.press_with(Key::A, Modifiers::COMMAND);
        self.type_in(text);
    }

    /// Whether the widget with the focus has this text on it.
    fn focus_is_on(&self, text: &str) -> bool {
        let focused = self.ctx.memory(|m| m.focused());
        let Some(response) = focused.and_then(|id| self.ctx.read_response(id)) else {
            return false;
        };
        let on = |(t, rect): &(String, Rect)| t == text && response.rect.contains(rect.center());
        self.texts.iter().any(on)
    }

    fn config(&self) -> &Config {
        &self.window.app.config
    }
}

fn collect(shape: &Shape, texts: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Text(text) => {
            let rect = text.galley.rect.translate(text.pos.to_vec2());
            texts.push((text.galley.text().into(), rect));
        }
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, texts)),
        _ => {}
    }
}

#[test]
fn one_click_runs_a_full_exam_of_the_worklist() {
    let (port, seen) = hospital(Hospital::default());
    let mut screen = Screen::set_up("ui-full", &config(port));
    assert!(screen.shows("SECRET NAME") && screen.shows("ACC1"));
    operations(&seen);

    screen.click("Run exam");
    screen.wait("not committed", |w| w.app.exams[0].committed == 21);
    assert_eq!(screen.clicks, 1);
    assert_eq!(operations(&seen), FULL);
    assert!(screen.shows("Completed") && screen.shows("21 of 21"));
    assert!(!screen.shows("Run exam"), "it cannot be run twice");
}

#[test]
fn one_click_runs_an_unscheduled_exam() {
    let (port, _seen) = hospital(Hospital::default());
    let mut screen = Screen::set_up("ui-unscheduled", &config(port));
    screen.click("ECG");
    screen.wait("not committed", |w| w.app.exams[0].committed == 2);
    assert!(screen.shows("SIMULATED PATIENT"));
}

#[test]
fn step_by_step_an_exam_goes_on_with_the_enter_key() {
    let (port, _seen) = hospital(Hospital::default());
    let mut screen = Screen::set_up("ui-steps", &config(port));
    screen.click("Step by step");
    screen.click("Start exam");
    screen.settle();
    assert!(screen.shows("In progress") && screen.shows("Discontinue"));
    for _ in ["acquire", "store", "complete", "commit"] {
        screen.press(Key::Enter);
        screen.settle();
    }
    screen.wait("not committed", |w| w.app.exams[0].committed == 21);
    assert_eq!(screen.clicks, 2);
    assert_eq!(screen.window.app.exams[0].step, StepState::Completed);
}

#[test]
fn an_exam_is_discontinued_with_one_click() {
    let (port, _seen) = hospital(Hospital::default());
    let mut screen = Screen::set_up("ui-discontinue", &config(port));
    screen.click("Step by step");
    screen.click("Start exam");
    screen.settle();
    screen.click("Discontinue");
    screen.settle();
    assert_eq!(screen.window.app.exams[0].step, StepState::Discontinued);
}

#[test]
fn a_system_that_may_be_real_gets_an_exam_only_after_a_yes() {
    let (port, seen) = hospital(Hospital::default());
    let mut config = config(port);
    config.peers[1].test_system = false;
    let mut screen = Screen::set_up("ui-question", &config);
    operations(&seen);

    for refuse in [Key::Escape, Key::Enter] {
        screen.click("Run exam");
        assert!(screen.shows("Send a simulated exam to PACS?"));
        screen.press(refuse);
        assert!(!screen.shows("Send a simulated exam"), "{refuse:?}");
    }
    screen.settle();
    assert!(screen.window.app.exams.is_empty() && operations(&seen).is_empty());

    screen.click("Run exam");
    screen.click("Send");
    screen.wait("not committed", |w| w.app.exams[0].committed == 21);
}

#[test]
fn an_empty_worklist_says_so_and_offers_the_other_days() {
    let (port, seen) = hospital(Hospital::default());
    let mut config = config(port);
    config.today_only = true;
    let mut screen = Screen::set_up("ui-empty", &config);
    assert!(screen.shows("Nothing is scheduled today for CT1."));
    operations(&seen);
    screen.click("Show all dates");
    screen.settle();
    assert_eq!(operations(&seen), [Operation::CFind as u16]);
    assert!(!screen.config().today_only);
    assert!(screen.shows("SECRET NAME"));

    screen.press(Key::F5);
    screen.settle();
    assert_eq!(operations(&seen), [Operation::CFind as u16]);
}

#[test]
fn a_ris_that_does_not_answer_is_said_on_the_screen() {
    let mut screen = Screen::set_up("ui-silent", &config(1));
    screen.settle();
    assert!(screen.shows("no worklist"));
    assert!(!screen.shows("Nothing is scheduled"));
}

#[test]
fn the_first_launch_starts_with_the_host_of_the_ris() {
    let (port, _seen) = hospital(Hospital::default());
    let dir = dir("ui-first");
    let mut screen = Screen::open(&dir);
    assert!(screen.shows("Settings") && screen.shows("Test system"));
    screen.type_in(" localhost "); // in place of the host that is there
    screen.press(Key::Tab); // the port
    screen.write(&port.to_string());
    screen.press(Key::Enter);
    screen.settle();
    assert_eq!(screen.config().peers[0].host, "localhost");
    assert_eq!(screen.config().peers[0].port, port);
    screen.click("Back to the worklist");
    screen.settle();
    assert_eq!(screen.clicks, 1);
    assert!(screen.shows("Nothing is scheduled today for SIM_CT"));
    assert_eq!(&Config::load(&dir).unwrap().unwrap(), screen.config());
}

#[test]
fn a_connection_is_tested_with_one_click() {
    let (port, _seen) = hospital(Hospital::default());
    let mut config = config(port);
    config.peers[1].port = 1;
    let mut screen = Screen::set_up("ui-test", &config);
    screen.click("Settings");
    screen.click_nth("Test", 0);
    screen.settle();
    assert!(screen.shows("RIS answers."));
    screen.click_nth("Test", 1);
    screen.settle();
    let pacs = &screen.config().peers[1];
    assert!(matches!(screen.window.app.tried(pacs), Some(Some(Err(_)))));

    // the answer was about another address
    screen.click(&port.to_string());
    screen.write("1");
    screen.press(Key::Enter);
    assert!(!screen.shows("RIS answers."));
}

#[test]
fn stations_follow_a_system_that_gets_another_name() {
    let (port, _seen) = hospital(Hospital::default());
    let mut screen = Screen::set_up("ui-rename", &config(port));
    screen.click("Settings");
    // over the name of the other one, letter by letter
    screen.click("RIS");
    screen.write("PACS");
    screen.write("PACS OF THE HOSPITAL");
    screen.press(Key::Enter);
    assert_eq!(screen.config().peers[0].name, "PACS OF THE HOSPITAL");
    assert_eq!(screen.config().stations[0].ris, "PACS OF THE HOSPITAL");
    assert_eq!(screen.config().stations[0].pacs, "PACS");

    // a name that is taken is not accepted
    screen.click("PACS OF THE HOSPITAL");
    screen.write("PACS");
    screen.press(Key::Enter);
    assert_eq!(screen.config().peers[0].name, "PACS OF THE HOSPITAL");
}

#[test]
fn a_mistake_is_not_saved_and_can_be_undone() {
    let (port, _seen) = hospital(Hospital::default());
    let config = config(port);
    let mut screen = Screen::set_up("ui-mistake", &config);
    screen.click("Settings");
    screen.click("CT1");
    screen.write("ÉCHO");
    screen.press(Key::Enter);
    assert!(screen.shows("Not saved") && screen.config() == &config);
    screen.click("Back to the worklist");
    assert!(screen.shows("Not saved"), "nothing is lost without a word");
    screen.click("Undo changes");
    assert!(!screen.shows("Not saved"));
    screen.click("Back to the worklist");
    screen.settle();
    assert!(screen.shows("Run exam"));
}

#[test]
fn stations_and_systems_are_added_and_removed_with_one_click() {
    let (port, _seen) = hospital(Hospital::default());
    let mut screen = Screen::set_up("ui-add", &config(port));
    screen.click("Settings");
    let wide = |(text, rect): &(String, Rect)| text == "Host" && rect.min.x > 100.0;
    assert!(screen.texts.iter().any(wide), "room for the names");
    screen.click("XA");
    screen.click_nth("XA", 1); // the first is the kind of the new station
    let added = &screen.config().stations[2..];
    assert_eq!(added[0].ae_title, "SIM_XA");
    assert_eq!(added[1].ae_title, "SIM_XA2");
    assert_eq!(added[1].pacs, "PACS");
    screen.click("Add a system");
    assert_eq!(screen.config().peers[2].name, "SYSTEM");
    // the RIS, and with it the choice of the stations
    screen.click_nth("Remove", 0);
    assert_eq!(screen.config().peers.len(), 2);
    assert_eq!(screen.config().stations[0].ris, "");
    screen.settle();
}

#[test]
fn reports_and_templates_are_set_where_the_station_is() {
    let (port, _seen) = hospital(Hospital::default());
    let mut config = config(port);
    let templates = dir("ui-templates-in");
    ct(&templates, "2.25.5");
    config.stations[1].modality = "MR".into();
    let mut screen = Screen::set_up("ui-templates", &config);
    screen.click("Settings");
    let of = |screen: &Screen, text: &str| {
        let mut all = screen.texts.iter().filter(|(t, _)| t == text);
        all.next().unwrap_or_else(|| panic!("no {text:?}")).1
    };
    let row = of(&screen, "CT1").center().y;
    let report = Pos2::new(of(&screen, "Report").min.x + 8.0, row);
    let template = of(&screen, "Send this file or folder instead").min.x + 20.0;
    screen.clicks = 0;
    screen.click_at(report);
    assert!(!screen.config().stations[0].reports);
    assert_eq!(screen.clicks, 1);
    screen.click_at(Pos2::new(template, row));
    screen.type_in("/gone");
    screen.press(Key::Enter);
    assert!(screen.shows("It does not exist."));
    // as Windows copies a path
    screen.click("/gone");
    screen.write(&format!("\"{}\" ", templates.display()));
    screen.press(Key::Enter);
    assert!(!screen.shows("It does not exist."));
    let saved = &screen.config().stations[0].templates;
    assert_eq!(saved, templates.to_str().unwrap());
    screen.click("Back to the worklist");
    screen.settle();
    // on the button and in the worklist: it is not the usual image that will be sent
    let marked = |(text, _): &&(String, Rect)| text == "CT (files)";
    assert_eq!(screen.texts.iter().filter(marked).count(), 2);
    screen.click("Settings");
    // a kind without a report has no box for it
    let mr = of(&screen, "MR").center().y;
    screen.click_at(Pos2::new(report.x, mr));
    assert!(screen.config().stations[1].reports);
}

#[test]
fn stations_of_one_kind_are_told_apart() {
    let (port, _seen) = hospital(Hospital::default());
    let mut config = config(port);
    for (station, kind) in config.stations.iter_mut().zip(["CT", "MG"]) {
        station.modality = kind.into();
    }
    let mut more = config.stations[0].clone();
    more.ae_title = "CT9".into();
    let screen = Screen::set_up("ui-kinds-one", &config);
    assert!(screen.shows("MG") && !screen.shows("CT on CT1"));
    config.stations.push(more);
    let screen = Screen::set_up("ui-kinds-two", &config);
    assert!(screen.shows("CT on CT1") && screen.shows("CT on CT9") && screen.shows("MG"));
}

#[test]
fn what_was_typed_last_is_kept_when_the_window_is_closed() {
    let (port, _seen) = hospital(Hospital::default());
    let mut screen = Screen::set_up("ui-close", &config(port));
    screen.click("Settings");
    screen.write("127.0.0.2"); // the field still has the focus
    screen.window.close();
    assert_eq!(screen.config().peers[0].host, "127.0.0.2");
}

#[test]
fn a_name_in_arabic_is_shown() {
    let (port, _seen) = hospital(Hospital {
        items: vec![worklist_item("ISO_IR 192", "=بوستة^منير")],
        ..Hospital::default()
    });
    let screen = Screen::set_up("ui-arabic", &config(port));
    assert!(screen.shows("بوستة منير"));
}

#[test]
fn two_systems_are_renamed_one_after_the_other() {
    let (port, _seen) = hospital(Hospital::default());
    let mut screen = Screen::set_up("ui-rename-two", &config(port));
    screen.click("Settings");
    screen.click("RIS");
    screen.write("FIRST");
    screen.click("PACS"); // straight into the next field
    screen.write("SECOND");
    screen.press(Key::Enter);
    let station = &screen.config().stations[0];
    assert_eq!((&*station.ris, &*station.pacs), ("FIRST", "SECOND"));
}

#[test]
fn escape_ends_typing_first_and_the_settings_next() {
    let (port, _seen) = hospital(Hospital::default());
    let mut screen = Screen::set_up("ui-escape", &config(port));
    screen.click("Settings"); // the first field has the focus
    screen.press(Key::Escape);
    assert!(screen.shows("Test system"));
    screen.press(Key::Escape);
    assert!(!screen.shows("Test system"));
}

#[test]
fn a_port_is_saved_once_when_it_is_dragged() {
    let (port, _seen) = hospital(Hospital::default());
    let config = config(port);
    let mut screen = Screen::set_up("ui-drag", &config);
    screen.click("Settings");
    screen.press(Key::Escape); // out of the first field
    let shown = config.listen_port.to_string();
    let (_, rect) = screen.texts.iter().find(|(t, _)| *t == shown).unwrap();
    let from = rect.center();
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    screen.frame(vec![Event::PointerMoved(from)]);
    screen.frame(vec![button(from, true)]);
    for step in 1..20 {
        screen.frame(vec![Event::PointerMoved(from + vec2(step as f32, 0.0))]);
        assert_eq!(screen.config(), &config);
    }
    let to = from + vec2(20.0, 0.0);
    screen.frame(vec![button(to, false)]);
    screen.frame(vec![]);
    screen.settle();
    assert!(screen.config().listen_port > config.listen_port);
}

#[test]
fn a_change_that_was_saved_can_be_undone() {
    let (port, _seen) = hospital(Hospital::default());
    let config = config(port);
    let mut screen = Screen::set_up("ui-undo", &config);
    screen.click("Settings");
    screen.click_nth("Remove", 0);
    assert_ne!(screen.config(), &config);
    screen.click("Undo changes");
    let dir = screen.window.app.dir().to_owned();
    assert_eq!(Config::load(&dir).unwrap().unwrap(), config);
}

#[test]
fn step_by_step_the_question_starts_on_cancel_too() {
    let (port, seen) = hospital(Hospital::default());
    let mut config = config(port);
    config.peers[1].test_system = false;
    let mut screen = Screen::set_up("ui-question-steps", &config);
    screen.click("Step by step");
    screen.click("Start exam");
    screen.settle();
    screen.press(Key::Enter); // acquire
    screen.settle();
    operations(&seen);
    screen.press(Key::Enter); // store
    assert!(screen.shows("Send a simulated exam to PACS?") && screen.shows("SECRET NAME, Thorax"));
    screen.press(Key::Enter);
    screen.settle();
    assert!(!screen.shows("Send a simulated exam"));
    assert!(operations(&seen).is_empty());
}

#[test]
fn holding_enter_runs_one_exam() {
    let mut second = worklist_item("ISO_IR 192", "OTHER^NAME");
    second.put(uid_element(tags::STUDY_INSTANCE_UID, "2.25.778"));
    let (port, _seen) = hospital(Hospital {
        items: vec![worklist_item("ISO_IR 192", "SECRET^NAME"), second],
        ..Hospital::default()
    });
    let mut screen = Screen::set_up("ui-hold", &config(port));
    while screen.window.app.exams.is_empty() {
        screen.press(Key::Tab);
        // the buttons before it are not for running exams of the worklist
        if screen.focus_is_on("Run exam") {
            screen.press(Key::Enter);
        }
    }
    for _ in 0..5 {
        screen.press(Key::Enter);
    }
    screen.settle();
    assert_eq!(screen.window.app.exams.len(), 1);
}

#[test]
fn the_end_of_a_long_worklist_can_be_reached() {
    let items = (1000..1400).map(|n| {
        let mut item = worklist_item("ISO_IR 192", &format!("PATIENT^{n}"));
        item.put(uid_element(tags::STUDY_INSTANCE_UID, &format!("2.25.{n}")));
        item
    });
    let (port, _seen) = hospital(Hospital {
        items: items.collect(),
        ..Hospital::default()
    });
    let mut screen = Screen::set_up("ui-long", &config(port));
    assert!(screen.shows("PATIENT 1000") && !screen.shows("PATIENT 1399"));
    let (_, rect) = screen.texts.iter().find(|(t, _)| t == "Run exam").unwrap();
    screen.frame(vec![Event::PointerMoved(rect.center())]);
    for _ in 0..40 {
        screen.frame(vec![Event::MouseWheel {
            unit: MouseWheelUnit::Page,
            delta: vec2(0.0, -10.0),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        }]);
    }
    assert!(screen.shows("PATIENT 1399"));
    let (_, last) = screen
        .texts
        .iter()
        .find(|(t, _)| t == "PATIENT 1399")
        .unwrap();
    let (_, exams) = screen.texts.iter().find(|(t, _)| t == "Exams").unwrap();
    assert!(last.max.y <= exams.min.y, "it is not hidden");
}

#[test]
fn earlier_studies_of_the_patient_are_two_clicks_away() {
    let (port, _seen) = hospital(Hospital::default());
    let mut screen = Screen::set_up("ui-priors", &config(port));
    screen.click("Priors");
    screen.settle();
    assert!(screen.shows("Archive") && screen.shows("OLD2") && !screen.shows("OLD3"));
    screen.click("Get");
    screen.settle();
    assert!(screen.shows("1 object received"));
    assert_eq!(screen.clicks, 2);
    screen.press(Key::Escape); // out of the field
    screen.press(Key::Escape);
    assert!(screen.shows("Run exam"));
}

#[test]
fn the_archive_is_searched_with_one_click_and_the_enter_key() {
    let (port, _seen) = hospital(Hospital::default());
    let mut screen = Screen::set_up("ui-search", &config(port));
    screen.click("Archive");
    screen.settle();
    assert!(screen.shows("Nothing found: no study of today."));
    screen.type_in("OLD3"); // the field has the focus
    screen.press(Key::Enter);
    screen.settle();
    assert_eq!(screen.clicks, 1);
    assert!(screen.shows("OLD3") && screen.shows("SECRET NAME") && !screen.shows("OLD2"));
    // and the next one, in place of that
    screen.write("NOBODY");
    screen.press(Key::Enter);
    screen.settle();
    assert!(screen.shows("Nothing found."));
}

#[test]
fn a_study_of_a_real_archive_is_copied_only_after_a_yes() {
    let (port, seen) = hospital(Hospital::default());
    let mut config = config(port);
    config.peers[1].test_system = false;
    let mut screen = Screen::set_up("ui-retrieve-question", &config);
    screen.click("Priors");
    screen.settle();
    operations(&seen);
    screen.click("Get");
    assert!(screen.shows("Copy this study from PACS?"));
    screen.press(Key::Enter); // the button with the focus is Cancel
    screen.settle();
    assert!(operations(&seen).is_empty());
    screen.click("Get");
    screen.click("Copy");
    screen.settle();
    assert!(screen.shows("1 object received"));
}

#[test]
fn an_exam_is_printed_and_exported_with_one_click_each() {
    let (port, _seen) = hospital(Hospital::default());
    let mut config = config(port);
    config.peers[1].printer = true;
    let mut screen = Screen::set_up("ui-print", &config);
    screen.click("Run exam");
    screen.wait("not committed", |w| w.app.exams[0].committed == 21);
    screen.settle();
    screen.clicks = 0;
    screen.click("Print");
    screen.settle();
    assert!(screen.shows("20 images printed on PACS, 1 film"));
    screen.click("Export");
    screen.settle();
    assert!(screen.shows("exports"));
    assert_eq!(screen.clicks, 2);
}

/// Enter goes on with the exam. It must not use up film.
#[test]
fn enter_neither_prints_nor_exports() {
    let (port, _seen) = hospital(Hospital::default());
    let mut config = config(port);
    config.peers[1].printer = true;
    let mut screen = Screen::set_up("ui-enter", &config);
    screen.click("Step by step");
    screen.click("Start exam");
    screen.settle();
    for _ in 0..8 {
        screen.press(Key::Enter);
        screen.settle();
    }
    let exam = &screen.window.app.exams[0];
    assert!(exam.step == StepState::Completed && exam.note.is_none());
}

/// Two clicks: the box, which also asks for the certificate, and the button that accepts it.
#[test]
fn an_encrypted_connection_takes_two_clicks() {
    let there = dir("ui-tls-there");
    let (port, _seen) = hospital(Hospital {
        tls: tls::listener(Protection::Tls, &there).unwrap(),
        ..Hospital::default()
    });
    let mut screen = Screen::set_up("ui-tls", &config(port));
    screen.click("Settings");
    let clicks = screen.clicks;
    screen.click_cell("RIS", "TLS");
    screen.settle();
    assert!(screen.shows("SHA-256"));
    screen.click("Trust RIS");
    screen.settle();
    assert_eq!(screen.clicks - clicks, 2);
    assert!(screen.shows("RIS answers, encrypted."));
    assert!(!screen.shows("Trust RIS"));
    assert!(screen.config().peers[0].tls);
    assert!(screen.shows("Certificate of this computer"));

    assert!(!screen.shows("calls back over TLS"));
    screen.click_cell("PACS", "TLS");
    screen.settle();
    assert!(screen.shows("PACS: if it calls back over TLS"));
}

#[test]
fn a_password_is_not_shown_and_its_way_in_the_clear_is_warned_of() {
    let (port, _seen) = hospital(Hospital::default());
    let mut config = config(port);
    config.peers[1].user = "somebody".into();
    config.peers[1].password = Secret("S3CRET".into());
    let mut screen = Screen::set_up("ui-password", &config);
    screen.click("Settings");
    assert!(screen.shows("somebody") && !screen.shows("S3CRET"));
    assert!(screen.shows("PACS: without TLS"));
    assert!(!screen.shows("RIS: without TLS"));
}
