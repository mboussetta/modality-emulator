//! The window: worklist, exams, log and settings. Everything is on one screen and saved as it is
//! changed, for the fewest clicks.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use eframe::egui::text::CCursorRange;
use eframe::egui::{
    Align, Button, Checkbox, Color32, ComboBox, Context, DragValue, Grid, Id, Key, Label, Layout,
    Modal, Panel, Popup, Response, RichText, ScrollArea, TextEdit, TextStyle, Theme, Ui,
};
use eframe::{Frame, egui};

use crate::app::{Action, App, Entry, Purpose, Way};
use crate::compress::Compression;
use crate::config::{Config, Remote, Station};
use crate::modality::{KINDS, kind_of};
use crate::tls::Protection;
use crate::workflow::StepState;

pub const APP_NAME: &str = "DICOM Modality Emulator";

pub struct Window {
    pub app: App,
    step_by_step: bool,
    /// The exam that the user is busy with. Enter does its next step.
    current: Option<u64>,
    settings: Option<Settings>,
    archive: Option<Archive>,
}

/// The search in an archive while its screen is open.
struct Archive {
    text: String,
    /// The station that asks its PACS.
    station: String,
    /// The field has to get the focus.
    focus: bool,
    /// The field or a list has the keyboard, so Escape is for that.
    typing: bool,
}

/// The settings while their screen is open.
struct Settings {
    draft: Config,
    /// What they were when the screen was opened.
    before: Config,
    /// Why the draft is not saved, and the draft that this is about.
    refused: Option<(Config, String)>,
    /// The system that is being renamed, and its name until then.
    renaming: Option<(usize, String)>,
    /// The first field has to get the focus.
    focus: bool,
    /// A field or a list has the keyboard, so Escape is for that.
    typing: bool,
    /// Whether these paths of templates lead somewhere. Asked once: the disk may be a slow one of
    /// the network.
    found: BTreeMap<String, bool>,
}

impl Settings {
    fn new(config: &Config) -> Self {
        Settings {
            draft: config.clone(),
            before: config.clone(),
            refused: None,
            renaming: None,
            focus: true,
            typing: false,
            found: BTreeMap::new(),
        }
    }

    /// Lets the stations follow the new name of a system. A name that is taken or empty is not
    /// one: stations could no longer tell which system is theirs.
    fn finish_renaming(&mut self) {
        let Some((index, old)) = self.renaming.take() else {
            return;
        };
        let new = self.draft.peers[index].name.trim().to_owned();
        let taken = self.draft.peers.iter().enumerate();
        let mut taken = taken.filter(|(i, _)| *i != index);
        if new.is_empty() || taken.any(|(_, p)| p.name == new) {
            self.draft.peers[index].name = old;
            return;
        }
        for station in &mut self.draft.stations {
            for name in [&mut station.ris, &mut station.pacs] {
                if *name == old {
                    name.clone_from(&new);
                }
            }
        }
        self.draft.peers[index].name = new;
    }

    fn save(&mut self, app: &mut App) -> bool {
        self.finish_renaming();
        // pasted with spaces around it
        for peer in &mut self.draft.peers {
            peer.host = peer.host.trim().into();
            peer.ae_title = peer.ae_title.trim().into();
        }
        for station in &mut self.draft.stations {
            station.ae_title = station.ae_title.trim().into();
            // Windows copies a path with quotes around it
            station.templates = station.templates.trim_matches([' ', '"']).into();
        }
        if self.draft == app.config && !app.is_new {
            self.refused = None;
            return true;
        }
        if self.refused.as_ref().is_some_and(|(d, _)| *d == self.draft) {
            return false;
        }
        let result = app.apply(self.draft.clone());
        let refused = result.err();
        self.refused = refused.map(|error| (self.draft.clone(), format!("{error:#}")));
        self.refused.is_none()
    }
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut Frame) {
        self.show(ui);
    }

    fn on_exit(&mut self) {
        self.close();
    }
}

impl Window {
    pub fn open(ctx: &Context, dir: std::path::PathBuf) -> Result<Self> {
        // pure red is hard to read on a dark background
        ctx.style_mut_of(Theme::Dark, |style| {
            style.visuals.error_fg_color = Color32::from_rgb(255, 120, 120);
        });
        let ctx = ctx.clone();
        let app = App::open(dir, Arc::new(move || ctx.request_repaint()))?;
        Ok(Window {
            settings: app.is_new.then(|| Settings::new(&app.config)),
            app,
            step_by_step: false,
            current: None,
            archive: None,
        })
    }

    /// Keeps what was typed last.
    pub fn close(&mut self) {
        if let Some(settings) = &mut self.settings
            && settings.draft != self.app.config
        {
            settings.save(&mut self.app);
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        self.app.update();
        let leave = self.toolbar(ui);
        Panel::bottom("log")
            .resizable(true)
            .default_size(110.0)
            .show(ui, |ui| self.log(ui));
        if self.settings.is_some() {
            egui::CentralPanel::default().show(ui, |ui| self.settings(ui));
        } else if self.archive.is_some() {
            egui::CentralPanel::default().show(ui, |ui| self.archive(ui));
        } else {
            Panel::top("worklist")
                .resizable(true)
                .default_size(ui.available_height() / 2.0)
                .show(ui, |ui| self.worklist(ui));
            egui::CentralPanel::default().show(ui, |ui| self.exams(ui));
        }
        self.question(ui.ctx());
        if leave && self.archive.take().is_none() {
            match &mut self.settings {
                // the screen stays while something is wrong with it
                Some(settings) => {
                    settings.refused = None; // it may be a full disk that is not full any more
                    if settings.save(&mut self.app) {
                        self.settings = None;
                    }
                }
                None => self.settings = Some(Settings::new(&self.app.config)),
            }
        }
    }

    /// Returns whether to go to the other screen.
    fn toolbar(&mut self, ui: &mut Ui) -> bool {
        let mut leave = false;
        let mut refresh = false;
        let mut search = None;
        Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if self.settings.is_some() {
                    ui.heading("Settings");
                } else if self.archive.is_some() {
                    ui.heading("Archive");
                } else {
                    ui.heading("Worklist");
                    refresh = ui.button("Refresh").on_hover_text("F5").clicked()
                        || !self.app.is_asking() && ui.input(|i| i.key_pressed(Key::F5));
                    let mut config = self.app.config.clone();
                    if ui.checkbox(&mut config.today_only, "Today only").changed() {
                        self.change(config);
                    }
                    ui.checkbox(&mut self.step_by_step, "Step by step")
                        .on_hover_text("Start exams only, and do each of their steps yourself");
                    if self.app.is_asking() {
                        ui.spinner();
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let settings = self.settings.as_ref().map(|s| s.typing);
                    let typing = settings.or(self.archive.as_ref().map(|a| a.typing));
                    leave = if let Some(typing) = typing {
                        let asked = self.app.question().is_some(); // Escape is for that then
                        ui.button("Back to the worklist").clicked()
                            || !typing && !asked && ui.input(|i| i.key_pressed(Key::Escape))
                    } else {
                        ui.button("Settings").clicked()
                    };
                    if typing.is_none()
                        && let Some((_, station)) = self.app.archives().first()
                        && ui
                            .button("Archive")
                            .on_hover_text("Look for studies in the PACS and copy them here")
                            .clicked()
                    {
                        search = Some((*station).to_owned());
                    }
                });
            });
            if self.settings.is_none() && self.archive.is_none() {
                self.unscheduled(ui);
            }
            let refused = self.settings.as_ref().and_then(|s| s.refused.as_ref());
            if let Some((_, reason)) = refused {
                ui.colored_label(ui.visuals().error_fg_color, format!("Not saved: {reason}"));
            }
            for problem in self.app.problems() {
                ui.colored_label(ui.visuals().error_fg_color, problem);
            }
            ui.add_space(2.0);
        });
        if refresh {
            self.app.refresh();
        }
        if let Some(station) = search {
            self.app.search(&station, "");
            self.open_archive(String::new(), station);
        }
        leave
    }

    /// For a change outside of the settings screen.
    fn change(&mut self, config: Config) {
        if let Err(error) = self.app.apply(config) {
            // shown there, with the means to correct it
            let mut settings = Settings::new(&self.app.config);
            settings.refused = Some((self.app.config.clone(), format!("{error:#}")));
            self.settings = Some(settings);
        }
    }

    /// One button for each station.
    fn unscheduled(&mut self, ui: &mut Ui) {
        let mut run = None;
        ui.horizontal_wrapped(|ui| {
            ui.label("Unscheduled exam:");
            let stations = &self.app.config.stations;
            for (i, station) in stations.iter().enumerate() {
                let kind = kind_of(&station.modality);
                let alike = stations.iter().filter(|s| s.modality == station.modality);
                let text = if alike.count() > 1 {
                    format!("{} on {}", station.modality, station.ae_title)
                } else {
                    station.modality.clone()
                };
                let mut hover = format!(
                    "{} on {}: an exam that nobody has ordered, with a made-up patient",
                    kind.name, station.ae_title
                );
                let text = if station.templates.is_empty() {
                    text
                } else {
                    hover += &format!(". It sends {}", station.templates);
                    format!("{text} (files)")
                };
                if ui.button(text).on_hover_text(hover).clicked() {
                    run = Some(i);
                }
            }
        });
        if let Some(station) = run {
            self.app.run_unscheduled(station, self.step_by_step);
            self.follow_latest();
        }
    }

    fn follow_latest(&mut self) {
        self.current = self.app.exams.first().map(|e| e.id);
    }

    fn open_archive(&mut self, text: String, station: String) {
        self.archive = Some(Archive {
            text,
            station,
            focus: true,
            typing: true,
        });
    }

    fn archive(&mut self, ui: &mut Ui) {
        let Some(screen) = &mut self.archive else {
            return;
        };
        let mut search = false;
        ui.horizontal(|ui| {
            let label = ui.label("Patient ID, accession number or name (family name first):");
            let field = field(ui, &mut screen.text, 260.0, label.id)
                .on_hover_text("Empty for the studies of today");
            if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                search = true;
                screen.focus = true; // for the next one
            }
            if std::mem::take(&mut screen.focus) {
                field.request_focus();
                select_all(ui, field.id, &screen.text);
            }
            search |= ui.button("Search").clicked();
            let archives = self.app.archives();
            if archives.len() > 1 {
                let shown = archives.iter().find(|(_, s)| *s == screen.station);
                ComboBox::from_id_salt("archive")
                    .selected_text(shown.map_or("", |(name, _)| *name))
                    .show_ui(ui, |ui| {
                        for (name, station) in &archives {
                            let chosen = *station == screen.station;
                            if ui.selectable_label(chosen, *name).clicked() {
                                screen.station = (*station).into();
                                search = true;
                            }
                        }
                    });
            }
            let ctx = ui.ctx();
            screen.typing = ctx.text_edit_focused() || Popup::is_any_open(ctx);
        });
        if search {
            self.app.search(&screen.station, &screen.text);
        }
        let Some(found) = &self.app.search else {
            return;
        };
        if let Some(error) = &found.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if found.asking {
            ui.spinner();
            return;
        }
        if found.found.is_empty() {
            if found.error.is_none() {
                let today = found.text.is_empty();
                ui.label(if today {
                    "Nothing found: no study of today."
                } else {
                    "Nothing found."
                });
            }
            return;
        }
        ui.weak(format!(
            "Studies are copied to {}",
            self.app.received().display()
        ));
        let mut retrieve = None;
        let heads = [
            "",
            "Date",
            "Kind",
            "Patient",
            "Patient ID",
            "Accession",
            "Study",
            "Objects",
            "",
        ];
        let port = self.app.config.listen_port;
        table(ui, "studies", &heads, found.found.len(), |ui, i| {
            let study = &found.found[i];
            ui.push_id(&study.uid, |ui| {
                ui.add_enabled_ui(!study.busy, |ui| {
                    ui.horizontal(|ui| {
                        let get = ui.button("Get").on_hover_text(
                            "C-GET: over the connection of this program, uncompressed objects only",
                        );
                        if get.clicked() {
                            retrieve = Some((i, Way::Get));
                        }
                        let to_here = ui.button("Move").on_hover_text(format!(
                            "C-MOVE: the archive sends them to {}, port {port}. It has to know \
                             this address",
                            found.station
                        ));
                        if to_here.clicked() {
                            retrieve = Some((i, Way::Move));
                        }
                    });
                });
            });
            for value in [
                &study.date,
                &study.modality,
                &study.patient,
                &study.patient_id,
                &study.accession,
                &study.description,
                &study.objects,
            ] {
                ui.add(Label::new(value).extend());
            }
            match &study.result {
                _ if study.busy => {
                    ui.spinner();
                }
                Some(Ok(text)) => {
                    ui.add(Label::new(text).extend());
                }
                Some(Err(text)) => {
                    let text = RichText::new(text).color(ui.visuals().error_fg_color);
                    ui.add(Label::new(text).extend());
                }
                None => {}
            }
        });
        if let Some((index, way)) = retrieve {
            self.app.retrieve(index, way);
        }
    }

    fn worklist(&mut self, ui: &mut Ui) {
        ui.take_available_height(); // so that the panel keeps its size
        if self.app.worklist.is_empty() {
            self.empty_worklist(ui);
            return;
        }
        let mut run = None;
        let mut priors = None;
        let archives = self.app.config.stations.iter();
        let archives: Vec<&str> = archives
            .filter(|s| !s.pacs.is_empty())
            .map(|s| s.ae_title.as_str())
            .collect();
        let text = if self.step_by_step {
            "Start exam"
        } else {
            "Run exam"
        };
        let heads = [
            "",
            "Scheduled",
            "Station",
            "Kind",
            "Patient",
            "Patient ID",
            "Accession",
            "Exam",
        ];
        table(ui, "orders", &heads, self.app.worklist.len(), |ui, i| {
            let order = &self.app.worklist[i];
            // by its key: a click or key is for this exam, not for the one that takes its place
            ui.push_id((&order.station, &order.key), |ui| {
                ui.horizontal(|ui| {
                    if ui.button(text).clicked() {
                        run = Some(i);
                    }
                    if archives.contains(&order.station.as_str())
                        && !order.patient_id.is_empty()
                        && ui
                            .button("Priors")
                            .on_hover_text("What the PACS has of this patient")
                            .clicked()
                    {
                        priors = Some(i);
                    }
                });
            });
            let mut stations = self.app.config.stations.iter();
            let sends_files =
                stations.any(|s| s.ae_title == order.station && !s.templates.is_empty());
            let kind = format!(
                "{}{}",
                order.modality,
                if sends_files { " (files)" } else { "" }
            );
            for value in [
                &order.time,
                &order.station,
                &kind,
                &order.patient,
                &order.patient_id,
                &order.accession,
                &order.description,
            ] {
                ui.add(Label::new(value).extend());
            }
        });
        if let Some(index) = run {
            self.app.run_order(index, self.step_by_step);
            self.follow_latest();
        }
        if let Some(index) = priors {
            let order = &self.app.worklist[index];
            let (id, station) = (order.patient_id.clone(), order.station.clone());
            self.app.priors(index);
            self.open_archive(id, station);
        }
    }

    fn empty_worklist(&mut self, ui: &mut Ui) {
        let config = &self.app.config;
        let asked = config.stations.iter().filter(|s| !s.ris.is_empty());
        let titles: Vec<&str> = asked.map(|s| s.ae_title.as_str()).collect();
        if titles.is_empty() {
            ui.label("No station has a RIS to ask for its worklist. Choose one in the settings.");
        } else if self.app.is_asking() {
            ui.label("Asking for the worklist…");
        } else if self.app.unanswered.is_empty() {
            let when = if config.today_only { " today" } else { "" };
            ui.label(format!(
                "Nothing is scheduled{when} for {}.",
                titles.join(", ")
            ));
            if config.today_only && ui.button("Show all dates").clicked() {
                let mut config = config.clone();
                config.today_only = false;
                self.change(config);
            }
        }
    }

    fn exams(&mut self, ui: &mut Ui) {
        ui.heading("Exams");
        if self.app.exams.is_empty() {
            ui.label("The exams that you run appear here.");
            return;
        }
        let mut perform = None;
        let heads = [
            "Started",
            "Station",
            "Kind",
            "Patient",
            "Exam",
            "State",
            "Stored",
            "Committed",
            "",
        ];
        // a question has the keyboard for itself
        let current = self.current.filter(|_| self.app.question().is_none());
        table(ui, "exams", &heads, self.app.exams.len(), |ui, i| {
            let entry = &self.app.exams[i];
            let count = |asked: bool, count: usize| {
                if asked {
                    format!("{count} of {}", entry.total)
                } else {
                    "-".into()
                }
            };
            for value in [
                &*entry.started,
                &entry.station,
                &entry.modality,
                &entry.patient,
                &entry.description,
                state(entry),
                &count(entry.archive, entry.stored),
                &count(entry.commitment, entry.committed),
            ] {
                ui.add(Label::new(value).extend());
            }
            ui.push_id(entry.id, |ui| {
                ui.horizontal(|ui| {
                    if let Some(action) = actions(ui, entry, current == Some(entry.id)) {
                        perform = Some((entry.id, action));
                    }
                });
            });
        });
        if let Some((id, action)) = perform {
            self.current = Some(id);
            self.app.perform(id, action);
        }
    }

    fn log(&self, ui: &mut Ui) {
        let height = ui.text_style_height(&TextStyle::Body);
        let log = &self.app.log;
        ScrollArea::both()
            .auto_shrink(false)
            .stick_to_bottom(true)
            .show_rows(ui, height, log.len(), |ui, rows| {
                for line in log.range(rows) {
                    let mut text = RichText::new(format!("{}  {}", line.time, line.text));
                    if line.failed {
                        text = text.color(ui.visuals().error_fg_color);
                    }
                    ui.add(Label::new(text).extend());
                }
            });
    }

    /// Asks before anything goes to or comes from a system that may be a real one.
    fn question(&mut self, ctx: &Context) {
        let Some((names, about, purpose)) = self.app.question() else {
            return;
        };
        let mut answer = None;
        let modal = Modal::new(Id::unique("question")).show(ctx, |ui| {
            ui.set_width(380.0);
            let names = names.join(" and ");
            let (question, consequence, yes) = match purpose {
                Purpose::Send => (
                    format!("Send a simulated exam to {names}?"),
                    "The exam would be kept there among those of real patients.",
                    "Send",
                ),
                Purpose::Print => (
                    format!("Print a simulated exam on {names}?"),
                    "The film may be taken for one of a real patient.",
                    "Print",
                ),
                Purpose::Retrieve => (
                    format!("Copy this study from {names}?"),
                    "It may be of a real patient, and would be kept on this computer until \
                     somebody deletes it.",
                    "Copy",
                ),
            };
            ui.heading(question);
            ui.strong(about);
            ui.label(format!(
                "{names}: not marked as a test system in the settings. {consequence}"
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(yes).clicked() {
                    answer = Some(true);
                }
                let cancel = ui.button("Cancel");
                if ui.memory(|m| m.focused().is_none()) {
                    cancel.request_focus(); // Enter pressed once too often sends nothing
                }
                if cancel.clicked() {
                    answer = Some(false);
                }
            });
        });
        if modal.should_close() {
            answer = Some(false);
        }
        if let Some(answer) = answer {
            let before = self.app.exams.len();
            self.app.answer(answer);
            if self.app.exams.len() > before {
                self.follow_latest();
            }
        }
    }

    fn settings(&mut self, ui: &mut Ui) {
        let Some(settings) = &mut self.settings else {
            return;
        };
        ScrollArea::both().auto_shrink(false).show(ui, |ui| {
            systems(ui, settings, &mut self.app);
            ui.add_space(12.0);
            stations(ui, settings);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let label = ui.label("Port of this computer for commitment results and studies:");
                ui.add(DragValue::new(&mut settings.draft.listen_port))
                    .labelled_by(label.id);
                protection(ui, &mut settings.draft.protection, label.id);
            });
            if let Some(certificate) = self.app.certificate() {
                ui.label(format!(
                    "Certificate of this computer, for systems that have to know it: {}",
                    certificate.display()
                ));
            }
            ui.label(format!(
                "Exams, objects received and settings are in {}",
                self.app.dir().display()
            ));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let changed = settings.draft != settings.before;
                if ui
                    .add_enabled(changed, Button::new("Undo changes"))
                    .clicked()
                {
                    settings.draft = settings.before.clone();
                    settings.renaming = None;
                }
                ui.weak("Changes are saved as you make them.");
            });
        });
        let ctx = ui.ctx();
        settings.typing = ctx.text_edit_focused() || Popup::is_any_open(ctx);
        let changed = settings.draft != self.app.config || settings.refused.is_some();
        // not while a number is dragged either: every save asks the RIS for the worklist
        if changed && !ctx.text_edit_focused() && !ctx.egui_is_using_pointer() {
            settings.save(&mut self.app);
        }
    }
}

/// A table that draws only the rows in view: a worklist can have thousands.
fn table(
    ui: &mut Ui,
    name: &str,
    heads: &[&str],
    count: usize,
    mut row: impl FnMut(&mut Ui, usize),
) {
    let padding = 2.0 * ui.spacing().button_padding.y;
    let button = ui.text_style_height(&TextStyle::Button) + padding;
    let height = button.max(ui.spacing().interact_size.y);
    let area = ScrollArea::both().id_salt(name).auto_shrink(false);
    area.show_rows(ui, height, count + 1, |ui, rows| {
        Grid::new(name)
            .striped(true)
            .min_row_height(height)
            .start_row(rows.start)
            .show(ui, |ui| {
                for i in rows {
                    if i == 0 {
                        for head in heads {
                            ui.strong(*head);
                        }
                    } else {
                        row(ui, i - 1);
                    }
                    ui.end_row();
                }
            });
    });
}

fn state(entry: &Entry) -> &'static str {
    match (entry.doing, entry.step) {
        (Some(doing), _) => doing,
        (_, StepState::Completed) if entry.archive && entry.stored < entry.total => {
            "Completed, not stored"
        }
        (_, StepState::Scheduled) => "Not started",
        (_, StepState::InProgress) => "In progress",
        (_, StepState::Completed) if entry.waiting => "Completed, waiting for the PACS",
        (_, StepState::Completed) => "Completed",
        (_, StepState::Discontinued) => "Discontinued",
    }
}

/// The next step of an exam first, then what else can be done with it, and what came of the last
/// action.
fn actions(ui: &mut Ui, entry: &Entry, follow: bool) -> Option<Action> {
    if entry.doing.is_some() {
        ui.spinner();
    }
    let mut chosen = None;
    for (i, action) in entry.offers().into_iter().enumerate() {
        let text = match action {
            Action::Start => "Start",
            Action::Acquire if entry.total > 0 => "Acquire more",
            Action::Acquire => "Acquire",
            Action::Store => "Store",
            Action::Complete => "Complete",
            Action::Discontinue => "Discontinue",
            Action::Notify => "Tell the RIS",
            Action::Commit => "Ask for commitment",
            Action::Finish => "Finish",
            Action::Print(_) | Action::Export => continue, // not steps
        };
        let button = if action == Action::Discontinue {
            ui.add_space(16.0); // it cannot be undone
            ui.button(text)
        } else {
            // asking for commitment again is for when no answer comes
            let next = i == 0 && !(action == Action::Commit && entry.waiting);
            let button = ui.add(Button::new(text).selected(next));
            if next && follow && ui.memory(|m| m.focused().is_none()) {
                button.request_focus();
            }
            button
        };
        if button.clicked() {
            chosen = Some(action);
        }
    }
    // never the default of the Enter key: film costs money
    for action in entry.extras() {
        let (text, hover) = match action {
            Action::Print(index) if entry.printers.len() > 1 => (
                format!("Print on {}", entry.printers[index]),
                "Print the images",
            ),
            Action::Print(_) => ("Print".into(), "Print the images"),
            _ => (
                "Export".into(),
                "Write the objects and a DICOMDIR to a folder, as on a CD for the patient",
            ),
        };
        if ui.button(text).on_hover_text(hover).clicked() {
            chosen = Some(action);
        }
    }
    if let Some(note) = &entry.note {
        ui.label(note);
    }
    if let Some(error) = &entry.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    chosen
}

fn heads<const N: usize>(ui: &mut Ui, heads: [&str; N]) -> [Id; N] {
    let ids = heads.map(|head| ui.strong(head).id);
    ui.end_row();
    ids
}

fn field(ui: &mut Ui, value: &mut String, width: f32, label: Id) -> Response {
    any_field(ui, value, width, label, false)
}

fn any_field(ui: &mut Ui, value: &mut String, width: f32, label: Id, secret: bool) -> Response {
    let height = ui.spacing().interact_size.y;
    // a grid ignores the desired width
    let edit = TextEdit::singleline(value).password(secret);
    let response = ui.add_sized([width, height], edit);
    if response.gained_focus() && !ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
        select_all(ui, response.id, value); // reached with the keyboard
    }
    response.labelled_by(label)
}

/// Typing then replaces what the field has.
fn select_all(ui: &Ui, field: Id, value: &str) {
    if let Some(mut state) = TextEdit::load_state(ui.ctx(), field) {
        let all = CCursorRange::select_all_str(value);
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), field);
    }
}

fn systems(ui: &mut Ui, settings: &mut Settings, app: &mut App) {
    ui.heading("Systems");
    let mut remove = None;
    Grid::new("systems").show(ui, |ui| {
        let heads = heads(
            ui,
            [
                "Name",
                "Host",
                "Port",
                "AE title",
                "TLS",
                "User",
                "Password",
                "Compression",
                "MPPS",
                "Notify",
                "Commit",
                "Printer",
                "Test system",
                "",
            ],
        );
        for i in 0..settings.draft.peers.len() {
            let peer = &mut settings.draft.peers[i];
            let name = peer.name.clone();
            let response = field(ui, &mut peer.name, 90.0, heads[0]);
            let host = field(ui, &mut peer.host, 130.0, heads[1]);
            if i == 0 && settings.focus {
                settings.focus = false;
                host.request_focus();
                select_all(ui, host.id, &peer.host);
            }
            ui.add(DragValue::new(&mut peer.port)).labelled_by(heads[2]);
            field(ui, &mut peer.ae_title, 110.0, heads[3]);
            let tls = ui.add(Checkbox::without_text(&mut peer.tls));
            let tls = tls.labelled_by(heads[4]);
            if tls
                .on_hover_text(
                    "Encrypt the connections to it. Its port for TLS is often another one.",
                )
                .changed()
                && peer.tls
            {
                app.echo(peer); // for its certificate, which has to be trusted once
            }
            field(ui, &mut peer.user, 70.0, heads[5])
                .on_hover_text("Name this user to it. Leave it empty if it does not ask for one.");
            any_field(ui, &mut peer.password.0, 70.0, heads[6], true)
                .on_hover_text("Kept as plain text in the settings, which only you can read");
            compression(ui, i, &mut peer.compression, heads[7]);
            for (value, head, hover) in [
                (
                    &mut peer.mpps,
                    heads[8],
                    "RIS: tell it when exams start and end",
                ),
                (
                    &mut peer.availability,
                    heads[9],
                    "RIS: tell it which objects the PACS has",
                ),
                (
                    &mut peer.commitment,
                    heads[10],
                    "PACS: ask it to take charge of the objects",
                ),
                (&mut peer.printer, heads[11], "It prints images"),
                (
                    &mut peer.test_system,
                    heads[12],
                    "Anything else needs a yes before something is sent to it",
                ),
            ] {
                let value = ui.add(Checkbox::without_text(value));
                value.labelled_by(head).on_hover_text(hover);
            }
            ui.horizontal(|ui| {
                if ui.button("Test").clicked() {
                    app.echo(peer);
                }
                if ui.button("Remove").clicked() {
                    remove = Some(i);
                }
            });
            ui.end_row();
            if response.gained_focus() {
                settings.finish_renaming(); // of the row that had the focus until now
                settings.renaming = Some((i, name));
            }
            if response.lost_focus() && settings.renaming.as_ref().is_some_and(|r| r.0 == i) {
                settings.finish_renaming();
            }
        }
    });
    for peer in &settings.draft.peers {
        if !peer.user.is_empty() && !peer.tls {
            let text = format!(
                "{}: without TLS, anybody on the network can read the user and the password",
                peer.name
            );
            ui.colored_label(ui.visuals().warn_fg_color, text);
        }
        let mut stations = settings.draft.stations.iter();
        let calls_back = peer.commitment && stations.any(|s| s.pacs == peer.name);
        if peer.tls && calls_back && settings.draft.protection == Protection::None {
            ui.label(format!(
                "{}: if it calls back over TLS, encrypt the port of this computer too, below",
                peer.name
            ));
        }
        tried(ui, peer, app);
    }
    if let Some(index) = remove {
        settings.finish_renaming();
        let gone = settings.draft.peers.remove(index).name;
        for station in &mut settings.draft.stations {
            for name in [&mut station.ris, &mut station.pacs] {
                if *name == gone {
                    name.clear();
                }
            }
        }
    }
    if ui.button("Add a system").clicked() {
        settings.finish_renaming();
        let taken = |name: &str| settings.draft.peer(name).is_some();
        let name = free_name("SYSTEM", taken);
        settings.draft.peers.push(Remote::new(&name));
    }
}

/// What came of testing the connection.
fn tried(ui: &mut Ui, peer: &Remote, app: &mut App) {
    let Some(result) = app.tried(peer).cloned() else {
        return;
    };
    let name = &peer.name;
    match result {
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("Testing {name}"));
            });
        }
        Some(Ok(())) => {
            let how = if peer.tls { ", encrypted" } else { "" };
            ui.label(format!("{name} answers{how}."));
        }
        Some(Err(error)) => {
            ui.colored_label(ui.visuals().error_fg_color, format!("{name}: {error}"));
            if app.is_stranger(peer) {
                ui.horizontal(|ui| {
                    if ui.button(format!("Trust {name}")).clicked() {
                        app.trust(peer);
                    }
                    ui.label("if this SHA-256 is that of its certificate");
                });
            }
        }
    }
}

fn protection(ui: &mut Ui, value: &mut Protection, label: Id) {
    let shown = |value| match value {
        Protection::None => "Not encrypted",
        Protection::Tls => "TLS",
        Protection::KnownOnly => "TLS, from trusted systems only",
    };
    ComboBox::from_id_salt("protection")
        .selected_text(shown(*value))
        .show_ui(ui, |ui| {
            for option in [Protection::None, Protection::Tls, Protection::KnownOnly] {
                ui.selectable_value(value, option, shown(option));
            }
        })
        .response
        .labelled_by(label);
}

fn compression(ui: &mut Ui, row: usize, value: &mut Option<Compression>, label: Id) {
    let shown = |value: Option<Compression>| value.map_or("None".into(), |c| c.to_string());
    let all = Compression::ALL.map(Some);
    ComboBox::from_id_salt(("compression", row))
        .selected_text(shown(*value))
        .show_ui(ui, |ui| {
            for option in std::iter::once(None).chain(all) {
                ui.selectable_value(value, option, shown(option));
            }
        })
        .response
        .labelled_by(label)
        .on_hover_text("PACS: send it images compressed like this, without loss, if it accepts it");
}

fn stations(ui: &mut Ui, settings: &mut Settings) {
    let Settings { draft, found, .. } = settings;
    ui.heading("Stations");
    let mut remove = None;
    let names: Vec<String> = draft.peers.iter().map(|p| p.name.clone()).collect();
    Grid::new("stations").show(ui, |ui| {
        let heads = heads(
            ui,
            [
                "Kind",
                "AE title",
                "RIS",
                "PACS",
                "Report",
                "Send this file or folder instead",
                "",
            ],
        );
        for (i, station) in draft.stations.iter_mut().enumerate() {
            let kinds = KINDS.map(|kind| kind.code.to_owned());
            choice(ui, ("kind", i), &mut station.modality, &kinds, heads[0]);
            field(ui, &mut station.ae_title, 130.0, heads[1]);
            let mut systems = names.clone();
            systems.push(String::new());
            choice(ui, ("ris", i), &mut station.ris, &systems, heads[2]);
            choice(ui, ("pacs", i), &mut station.pacs, &systems, heads[3]);
            if kind_of(&station.modality).report.is_some() {
                ui.add(Checkbox::without_text(&mut station.reports))
                    .on_hover_text("Make a report after the images")
                    .labelled_by(heads[4]);
            } else {
                ui.label("");
            }
            let templates = field(ui, &mut station.templates, 230.0, heads[5]).on_hover_text(
                "Path of a DICOM file, or of a folder with them. They are sent in place of \
                 made-up images, with the patient and the UIDs of the exam. What is written in \
                 the pixels stays: look at them first. Compressed ones do not get the mark \
                 SIMULATED.",
            );
            ui.horizontal(|ui| {
                if ui.button("Remove").clicked() {
                    remove = Some(i);
                }
                let path = station.templates.trim_matches([' ', '"']);
                let mut exists = || {
                    *found
                        .entry(path.into())
                        .or_insert_with(|| Path::new(path).exists())
                };
                if !path.is_empty() && !templates.has_focus() && !exists() {
                    ui.colored_label(ui.visuals().error_fg_color, "It does not exist.");
                }
            });
            ui.end_row();
        }
    });
    if let Some(index) = remove {
        draft.stations.remove(index);
    }
    ui.horizontal_wrapped(|ui| {
        ui.label("Add a station:");
        for kind in &KINDS {
            if ui.button(kind.code).on_hover_text(kind.name).clicked() {
                let taken = |title: &str| draft.stations.iter().any(|s| s.ae_title == title);
                let ae_title = free_name(&format!("SIM_{}", kind.code), taken);
                // most hospitals have one of each
                let last = draft.stations.last();
                let first = || names.first().cloned().unwrap_or_default();
                draft.stations.push(Station {
                    modality: kind.code.into(),
                    ae_title,
                    ris: last.map_or_else(first, |s| s.ris.clone()),
                    pacs: last.map_or_else(first, |s| s.pacs.clone()),
                    reports: true,
                    templates: String::new(),
                });
            }
        }
    });
}

fn choice(ui: &mut Ui, id: (&str, usize), value: &mut String, options: &[String], label: Id) {
    let shown = |option: &str| if option.is_empty() { "None" } else { option }.to_owned();
    ComboBox::from_id_salt(id)
        .selected_text(shown(value))
        .show_ui(ui, |ui| {
            for option in options {
                ui.selectable_value(value, option.clone(), shown(option));
            }
        })
        .response
        .labelled_by(label);
}

/// The name itself, or followed by the first number that makes it free.
fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let numbered = (2..).map(|n| format!("{name}{n}"));
    let mut names = std::iter::once(name.to_owned()).chain(numbered);
    names
        .find(|name| !taken(name))
        .expect("there is no last number")
}
