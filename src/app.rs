//! The application without its window: stations, worklist, exams and log. Whatever waits for the
//! network runs on a thread of its own and reports back through a channel, read by `App::update`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::{fs, thread};

use anyhow::{Context, Result};
use dicom_core::Tag;
use dicom_dictionary_std::tags;

use crate::config::{Config, Remote};
use crate::dimse::Dataset;
use crate::mpps::scheduled_step;
use crate::scp::{Event, Listener};
use crate::scu::{self, Query};
use crate::workflow::{Exam, ImageState, StepState, check_templates, unscheduled};

const LOG_LINES: usize = 1000;
/// How many stations ask the same RIS for their worklists at a time.
const CONNECTIONS: usize = 8;

/// What can be done with an exam.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Start,
    Acquire,
    Store,
    Complete,
    Discontinue,
    /// Ask the archive to take charge of the objects.
    Commit,
    /// Everything that is left to do.
    Finish,
}

/// Study, step, accession number and patient. The worklist items themselves do not compare: a
/// sequence of undefined length is not even equal to its copy.
type Key = [String; 4];

/// An exam of the worklist.
pub struct Order {
    /// Tells it apart from the others of its station.
    pub key: Key,
    /// AE title of the station that it is for.
    pub station: String,
    pub modality: String,
    pub time: String,
    pub patient: String,
    pub patient_id: String,
    pub accession: String,
    pub description: String,
    pub item: Dataset,
}

impl Order {
    fn new(station: &str, item: Dataset) -> Self {
        let step = scheduled_step(&item);
        let date = value(&step, tags::SCHEDULED_PROCEDURE_STEP_START_DATE);
        let time = value(&step, tags::SCHEDULED_PROCEDURE_STEP_START_TIME);
        let described = value(&step, tags::SCHEDULED_PROCEDURE_STEP_DESCRIPTION);
        Order {
            key: key(&item),
            station: station.into(),
            modality: value(&step, tags::MODALITY),
            time: moment(&date, &time),
            patient: person(&value(&item, tags::PATIENT_NAME)),
            patient_id: value(&item, tags::PATIENT_ID),
            accession: value(&item, tags::ACCESSION_NUMBER),
            description: if described.is_empty() {
                value(&item, tags::REQUESTED_PROCEDURE_DESCRIPTION)
            } else {
                described
            },
            item,
        }
    }
}

/// An exam that was started, or at least prepared.
pub struct Entry {
    pub id: u64,
    pub station: String,
    pub modality: String,
    pub patient: String,
    pub description: String,
    pub started: String,
    pub step: StepState,
    pub total: usize,
    /// How many objects the archive has.
    pub stored: usize,
    /// For how many of those it has taken charge.
    pub committed: usize,
    /// What it is doing now, if anything.
    pub doing: Option<&'static str>,
    /// Why the last action failed.
    pub error: Option<String>,
    /// The archive has been asked to take charge and has not answered yet.
    pub waiting: bool,
    step_by_step: bool,
    /// The archive is one that can be asked to take charge.
    pub commitment: bool,
    /// The station has an archive.
    pub archive: bool,
    /// Systems other than test systems that the user has agreed to, as they were at that time.
    agreed: Vec<Remote>,
    /// Absent while a thread works on it.
    exam: Option<Exam>,
}

impl Entry {
    fn new(id: u64, exam: Exam, step_by_step: bool) -> Self {
        let order = Order::new(&exam.station, exam.item.clone());
        let mut entry = Entry {
            id,
            station: order.station,
            modality: exam.modality(),
            patient: order.patient,
            description: order.description,
            started: String::new(),
            step: exam.step,
            total: 0,
            stored: 0,
            committed: 0,
            doing: None,
            error: None,
            waiting: false,
            step_by_step,
            commitment: false,
            archive: false,
            agreed: Vec::new(),
            exam: None,
        };
        entry.take_back(exam);
        entry
    }

    fn take_back(&mut self, exam: Exam) {
        self.started = moment(&exam.date, &exam.time);
        self.step = exam.step;
        self.total = exam.images.len();
        self.committed = exam.count(ImageState::Committed);
        self.stored = exam.safe();
        self.exam = Some(exam);
    }

    /// What the user can do now, the most likely first.
    pub fn offers(&self) -> Vec<Action> {
        let Some(exam) = &self.exam else {
            return Vec::new();
        };
        let mut offers = Vec::new();
        let running = self.step == StepState::InProgress;
        let ending = exam.unfinished_end();
        let to_store = self.archive && self.stored < self.total;
        let to_commit = self.commitment && self.committed < self.stored;
        let mut offer = |action, possible: bool| {
            if possible {
                offers.push(action);
            }
        };
        if self.step_by_step {
            let next = running && ending.is_none();
            offer(Action::Start, self.step == StepState::Scheduled);
            offer(Action::Acquire, next && self.total == 0);
            offer(Action::Store, to_store);
            offer(
                Action::Complete,
                running && self.total > 0 && ending != Some(StepState::Discontinued),
            );
            offer(Action::Commit, to_commit);
            offer(Action::Acquire, next && self.total > 0);
        } else {
            let ended = !running && self.step != StepState::Scheduled;
            offer(
                Action::Finish,
                !ended || to_store || to_commit && !self.waiting,
            );
            offer(
                Action::Commit,
                ended && !to_store && to_commit && self.waiting,
            );
        }
        offer(
            Action::Discontinue,
            running && ending != Some(StepState::Completed),
        );
        offers
    }
}

pub struct Line {
    pub time: String,
    pub text: String,
    pub failed: bool,
}

/// What a thread has to say.
enum Update {
    Worklist {
        round: u64,
        station: String,
        found: Result<Vec<Dataset>>,
    },
    Reopened(Vec<Exam>),
    Doing(u64, &'static str),
    Done {
        id: u64,
        exam: Box<Exam>,
        error: Option<String>,
        waiting: bool,
    },
    Echo(Remote, Result<(), String>),
    Listener(Event),
    Log {
        text: String,
        failed: bool,
    },
}

/// How threads report: a message, and a call to wake up whoever has to read it.
#[derive(Clone)]
struct Reporter {
    sender: Sender<Update>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Reporter {
    fn send(&self, update: Update) {
        // the application may be gone
        let _ = self.sender.send(update);
        (self.wake)();
    }

    fn log(&self, text: String, failed: bool) {
        self.send(Update::Log { text, failed });
    }
}

/// What the settings say about the exams of a station: the systems they go to, and what is in them.
#[derive(Clone)]
struct Route {
    ris: Option<Remote>,
    archive: Option<Remote>,
    reports: bool,
    templates: Option<PathBuf>,
}

/// What waits for the user to agree to a system that is not a test system.
enum Pending {
    New {
        station: String,
        item: Dataset,
        step_by_step: bool,
    },
    Perform(u64, Action),
}

struct Question {
    peers: Vec<Remote>,
    /// Whose exam it is, and which one.
    about: String,
    pending: Pending,
}

pub struct App {
    pub config: Config,
    /// Nothing has been set up yet.
    pub is_new: bool,
    pub worklist: Vec<Order>,
    /// The latest first.
    pub exams: Vec<Entry>,
    pub log: VecDeque<Line>,
    /// Why there is no worklist, by station.
    pub unanswered: BTreeMap<String, String>,
    /// The results of trying out peers, by address. `None` while it lasts.
    echoes: BTreeMap<String, Option<Result<(), String>>>,
    dir: PathBuf,
    reporter: Reporter,
    updates: Receiver<Update>,
    events: Sender<Event>,
    listener: Option<Listener>,
    /// Why there are no settings, no listener or no new exam.
    failures: BTreeMap<&'static str, String>,
    /// Exams started since the worklist was asked for, by station. A late answer still has them.
    begun: Vec<(String, Key)>,
    question: Option<Question>,
    /// Commitment results for an exam that a thread works on, or that is not loaded yet.
    results: Vec<Event>,
    /// Grows with every worklist query, to tell late answers.
    round: u64,
    /// The same, for the threads.
    latest_round: Arc<AtomicU64>,
    /// How many worklist answers of this round are missing.
    asking: usize,
    jobs: usize,
    /// The exams of earlier are not read yet.
    loading: bool,
    next_id: u64,
}

impl App {
    /// `dir` has the settings and exams. `wake` is called when there is something to `update`.
    pub fn open(dir: PathBuf, wake: Arc<dyn Fn() + Send + Sync>) -> Result<Self> {
        fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
        let (sender, updates) = channel();
        let reporter = Reporter { sender, wake };
        let (events, received) = channel();
        let forward = reporter.clone();
        thread::spawn(move || {
            for event in received {
                forward.send(Update::Listener(event));
            }
        });
        let mut failures = BTreeMap::new();
        let config = Config::load(&dir).unwrap_or_else(|error| {
            failures.insert("settings", format!("{error:#}"));
            None
        });
        let mut app = App {
            is_new: config.is_none(),
            config: config.unwrap_or_default(),
            worklist: Vec::new(),
            exams: Vec::new(),
            log: VecDeque::new(),
            unanswered: BTreeMap::new(),
            echoes: BTreeMap::new(),
            dir,
            reporter,
            updates,
            events,
            listener: None,
            failures,
            begun: Vec::new(),
            question: None,
            results: Vec::new(),
            round: 0,
            latest_round: Arc::default(),
            asking: 0,
            jobs: 0,
            loading: true,
            next_id: 0,
        };
        // listed now, for exams that are made from here on are known already
        let earlier = fs::read_dir(app.dir.join("exams")).into_iter().flatten();
        let earlier: Vec<PathBuf> = earlier.flatten().map(|entry| entry.path()).collect();
        app.spawn(move |reporter| {
            let exams = reopen(&earlier, reporter);
            reporter.send(Update::Reopened(exams));
        });
        if !app.is_new {
            app.listen();
            app.refresh();
        }
        Ok(app)
    }

    /// Runs a job on a thread. Its last message must be one that ends a job in `update`.
    // ponytail: a job that panics counts as running until the application is started again
    fn spawn(&mut self, job: impl FnOnce(&Reporter) + Send + 'static) {
        self.jobs += 1;
        let reporter = self.reporter.clone();
        thread::spawn(move || job(&reporter));
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn is_busy(&self) -> bool {
        self.jobs > 0
    }

    /// The worklist is not complete yet.
    pub fn is_asking(&self) -> bool {
        self.asking > 0
    }

    /// What does not work now, each said once.
    pub fn problems(&self) -> Vec<&str> {
        let unanswered: BTreeSet<&str> = self.unanswered.values().map(String::as_str).collect();
        let failures = self.failures.values().map(String::as_str);
        failures.chain(unanswered).collect()
    }

    fn write_log(&mut self, text: String, failed: bool) {
        if self.log.len() == LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back(Line {
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
            text,
            failed,
        });
    }

    /// Takes over new settings, unless they are wrong.
    pub fn apply(&mut self, config: Config) -> Result<()> {
        config.check()?;
        config.save(&self.dir)?;
        self.failures.remove("settings");
        let ae_titles = |config: &Config| -> Vec<String> {
            config.stations.iter().map(|s| s.ae_title.clone()).collect()
        };
        let listens = self.listener.is_some()
            && self.config.listen_port == config.listen_port
            && ae_titles(&self.config) == ae_titles(&config);
        self.config = config;
        self.is_new = false;
        if !listens {
            self.listen();
        }
        self.route_exams();
        // it may be of stations or a RIS that are gone
        self.worklist.clear();
        self.unanswered.clear();
        self.refresh();
        Ok(())
    }

    fn listen(&mut self) {
        self.listener = None; // first, for the port may be the same
        let stations = self.config.stations.iter().map(|s| s.ae_title.clone());
        let port = self.config.listen_port;
        let started = Listener::start(
            ("0.0.0.0", port),
            stations.collect(),
            self.dir.join("received"),
            self.events.clone(),
        );
        self.failures.remove("listener");
        match started {
            Ok(listener) => {
                self.listener = Some(listener);
                self.write_log(format!("listening on port {port}"), false);
            }
            Err(error) => {
                let text = format!("cannot receive on port {port}: {error:#}");
                self.write_log(text.clone(), true);
                self.failures.insert("listener", text);
            }
        }
    }

    /// Asks for the worklist of every station, each under its own AE title.
    pub fn refresh(&mut self) {
        self.round += 1;
        self.asking = 0;
        self.begun.clear();
        let today = chrono::Local::now().format("%Y%m%d").to_string();
        let mut queues: BTreeMap<String, Vec<_>> = BTreeMap::new();
        for station in self.config.stations.clone() {
            let Some(ris) = self.config.peer(&station.ris).map(Remote::peer) else {
                continue;
            };
            let query = Query {
                station: Some(station.ae_title.clone()),
                modality: Some(station.modality),
                date: self.config.today_only.then(|| today.clone()),
                accession: None,
            };
            let queue = queues.entry(station.ris).or_default();
            queue.push((station.ae_title, ris, query));
        }
        let round = self.round;
        self.latest_round.store(round, Ordering::Relaxed);
        for queue in queues.into_values() {
            self.asking += queue.len();
            self.jobs += queue.len();
            let threads = queue.len().min(CONNECTIONS);
            let queue = Arc::new(Mutex::new(queue.into_iter()));
            for _ in 0..threads {
                let (queue, reporter) = (queue.clone(), self.reporter.clone());
                let latest = self.latest_round.clone();
                let next = move || queue.lock().ok()?.next();
                thread::spawn(move || {
                    while let Some((station, ris, query)) = next() {
                        // nobody waits for the rest once it was asked for again
                        let found = if latest.load(Ordering::Relaxed) == round {
                            scu::worklist(&station, &ris, &query)
                        } else {
                            Ok(Vec::new())
                        };
                        reporter.send(Update::Worklist {
                            round,
                            station,
                            found,
                        });
                    }
                });
            }
        }
    }

    /// Takes in what the threads have reported.
    pub fn update(&mut self) {
        while let Ok(update) = self.updates.try_recv() {
            match update {
                Update::Worklist {
                    round,
                    station,
                    found,
                } => {
                    self.jobs -= 1;
                    if round == self.round {
                        self.asking -= 1;
                        self.take_worklist(station, found);
                    }
                }
                Update::Reopened(exams) => {
                    self.jobs -= 1;
                    self.loading = false;
                    for exam in exams {
                        self.next_id += 1;
                        self.exams.push(Entry::new(self.next_id, exam, false));
                    }
                    self.route_exams();
                    self.retry_results();
                }
                Update::Doing(id, what) => {
                    if let Some(entry) = self.exams.iter_mut().find(|e| e.id == id) {
                        entry.doing = Some(what);
                    }
                }
                Update::Done {
                    id,
                    exam,
                    error,
                    waiting,
                } => {
                    self.jobs -= 1;
                    if let Some(entry) = self.exams.iter_mut().find(|e| e.id == id) {
                        entry.take_back(*exam);
                        entry.doing = None;
                        entry.error = error;
                        entry.waiting = waiting;
                    }
                    self.retry_results();
                }
                Update::Echo(remote, result) => {
                    self.jobs -= 1;
                    let name = &remote.name;
                    let (text, failed) = match &result {
                        Ok(()) => (format!("{name} answers"), false),
                        Err(error) => (format!("{name}: {error}"), true),
                    };
                    self.write_log(text, failed);
                    self.echoes.insert(address(&remote), Some(result));
                }
                Update::Listener(event) => self.take_event(event),
                Update::Log { text, failed } => self.write_log(text, failed),
            }
        }
    }

    fn take_worklist(&mut self, station: String, found: Result<Vec<Dataset>>) {
        self.unanswered.remove(&station);
        self.worklist.retain(|order| order.station != station);
        match found {
            Ok(items) => {
                self.write_log(format!("{station}: {} in the worklist", items.len()), false);
                let begun = |order: &Order| {
                    let mut begun = self.begun.iter();
                    begun.any(|(station, key)| (station, key) == (&order.station, &order.key))
                };
                let orders = items.into_iter().map(|item| Order::new(&station, item));
                self.worklist.extend(orders.filter(|order| !begun(order)));
                self.worklist
                    .sort_by(|a, b| (&a.time, &a.patient).cmp(&(&b.time, &b.patient)));
            }
            Err(error) => {
                let error = format!("{error:#}");
                self.write_log(format!("{station}: no worklist: {error}"), true);
                let mut stations = self.config.stations.iter();
                let ris = stations.find(|s| s.ae_title == station).map(|s| &*s.ris);
                let error = format!("no worklist from {}: {error}", ris.unwrap_or_default());
                self.unanswered.insert(station, error);
            }
        }
    }

    fn take_event(&mut self, event: Event) {
        match &event {
            Event::Echo { from } => self.write_log(format!("{from} tested the connection"), false),
            Event::Stored {
                from, sop_instance, ..
            } => self.write_log(format!("received {sop_instance} from {from}"), false),
            Event::Failed { from, error } => {
                let from = from.as_deref().unwrap_or("somebody");
                self.write_log(format!("connection from {from}: {error}"), true);
            }
            Event::Commitment { .. } => {
                // whoever sends that many has not been asked for them
                if self.results.len() == 100 {
                    self.results.remove(0);
                }
                self.results.push(event);
                self.retry_results();
            }
        }
    }

    /// Gives storage commitment results to their exams. Those that no exam knows wait while one is
    /// with a thread.
    fn retry_results(&mut self) {
        for event in std::mem::take(&mut self.results) {
            let mut taken = false;
            for entry in &mut self.exams {
                let Some(mut exam) = entry.exam.take() else {
                    continue;
                };
                let recorded = exam.record(&event);
                entry.take_back(exam);
                if matches!(recorded, Ok(false)) {
                    continue;
                }
                taken = true;
                entry.waiting = false;
                let missing = entry.total - entry.committed;
                let (text, failed) = match (recorded, &event) {
                    (Err(error), _) => (format!("cannot save the exam: {error:#}"), true),
                    (_, Event::Commitment { failed, .. }) if !failed.is_empty() => {
                        let reason = failed[0].1;
                        (
                            format!(
                                "the archive did not take charge of {missing} of {} objects, \
                                 reason {reason:04X}H",
                                entry.total
                            ),
                            true,
                        )
                    }
                    _ => (
                        format!("{} of {} committed", entry.committed, objects(entry.total)),
                        entry.committed < entry.stored,
                    ),
                };
                entry.error = failed.then(|| text.clone());
                let text = format!(
                    "{}: {text}",
                    entry.exam.as_ref().map(name_of).unwrap_or_default()
                );
                self.write_log(text, failed);
                break;
            }
            if !taken && (self.loading || self.exams.iter().any(|e| e.exam.is_none())) {
                self.results.push(event);
            } else if !taken {
                let text =
                    "a storage commitment result for a request that is unknown or was answered";
                self.write_log(text.into(), false);
            }
        }
    }

    fn route(&self, station: &str) -> Option<Route> {
        let mut stations = self.config.stations.iter();
        let station = stations.find(|s| s.ae_title == station)?;
        Some(Route {
            ris: self.config.peer(&station.ris).filter(|p| p.mpps).cloned(),
            archive: self.config.peer(&station.pacs).cloned(),
            reports: station.reports,
            templates: Some(PathBuf::from(&station.templates))
                .filter(|path| !path.as_os_str().is_empty()),
        })
    }

    /// Tells the exams what their archive can do.
    fn route_exams(&mut self) {
        for i in 0..self.exams.len() {
            let archive = self.route(&self.exams[i].station).and_then(|r| r.archive);
            self.exams[i].archive = archive.is_some();
            self.exams[i].commitment = archive.is_some_and(|a| a.commitment);
        }
    }

    /// One exam of the worklist: all of it, or only its start.
    pub fn run_order(&mut self, index: usize, step_by_step: bool) {
        let order = &self.worklist[index];
        let pending = Pending::New {
            station: order.station.clone(),
            item: order.item.clone(),
            step_by_step,
        };
        self.request(pending);
    }

    /// An exam that nobody has ordered, at the station with this index.
    pub fn run_unscheduled(&mut self, station: usize, step_by_step: bool) {
        let station = &self.config.stations[station];
        let pending = Pending::New {
            station: station.ae_title.clone(),
            item: unscheduled(&station.modality),
            step_by_step,
        };
        self.request(pending);
    }

    pub fn perform(&mut self, id: u64, action: Action) {
        self.request(Pending::Perform(id, action));
    }

    /// Goes ahead, or asks first if this sends to anything but test systems.
    fn request(&mut self, pending: Pending) {
        let nobody = Vec::new();
        let (station, action, ended, agreed) = match &pending {
            Pending::New {
                station,
                step_by_step,
                ..
            } => {
                let action = if *step_by_step {
                    Action::Start
                } else {
                    Action::Finish
                };
                (station, action, false, &nobody)
            }
            Pending::Perform(id, action) => {
                let Some(entry) = self.exams.iter().find(|e| e.id == *id) else {
                    return;
                };
                let running = matches!(entry.step, StepState::Scheduled | StepState::InProgress);
                (&entry.station, *action, !running, &entry.agreed)
            }
        };
        let route = self.route(station);
        let sends_files = route.as_ref().is_some_and(|r| r.templates.is_some());
        let (ris, archive) = route.map_or((None, None), |r| (r.ris, r.archive));
        let ris = ris.filter(|_| match action {
            Action::Start | Action::Complete | Action::Discontinue => true,
            Action::Finish => !ended,
            Action::Acquire | Action::Store | Action::Commit => false,
        });
        let archive =
            archive.filter(|_| matches!(action, Action::Store | Action::Commit | Action::Finish));
        let mut peers: Vec<Remote> = ris.into_iter().chain(archive).collect();
        peers.dedup();
        peers.retain(|peer| !peer.test_system && !agreed.contains(peer));
        if peers.is_empty() {
            self.go_ahead(pending, peers);
        } else {
            let mut about = match &pending {
                Pending::New { station, item, .. } => {
                    let order = Order::new(station, item.clone());
                    format!("{}, {}", order.patient, order.description)
                }
                Pending::Perform(id, _) => {
                    let entry = self.exams.iter().find(|e| e.id == *id);
                    let about = |e: &Entry| format!("{}, {}", e.patient, e.description);
                    entry.map(about).unwrap_or_default()
                }
            };
            if sends_files {
                about += ". It has your files in place of simulated images, with all that is \
                          written in their pixels";
            }
            self.question = Some(Question {
                peers,
                about,
                pending,
            });
        }
    }

    /// The names of the systems that the user has to agree to before anything is sent to them, and
    /// the exam that this is about.
    pub fn question(&self) -> Option<(Vec<&str>, &str)> {
        let question = self.question.as_ref()?;
        let names = question.peers.iter().map(|p| p.name.as_str());
        Some((names.collect(), &question.about))
    }

    pub fn answer(&mut self, agreed: bool) {
        if let Some(question) = self.question.take()
            && agreed
        {
            self.go_ahead(question.pending, question.peers);
        }
    }

    fn go_ahead(&mut self, pending: Pending, agreed: Vec<Remote>) {
        let (id, action) = match pending {
            Pending::Perform(id, action) => (id, action),
            Pending::New {
                station,
                item,
                step_by_step,
            } => {
                self.failures.remove("exam");
                let key = key(&item);
                let exam = match Exam::create(&self.dir.join("exams"), &station, item) {
                    Ok(exam) => exam,
                    Err(error) => {
                        let text = format!("cannot prepare an exam: {error:#}");
                        self.write_log(text.clone(), true);
                        self.failures.insert("exam", text);
                        return;
                    }
                };
                // not to be started twice
                self.worklist
                    .retain(|o| (&o.station, &o.key) != (&station, &key));
                self.begun.push((station, key));
                self.next_id += 1;
                self.exams
                    .insert(0, Entry::new(self.next_id, exam, step_by_step));
                self.route_exams();
                let action = if step_by_step {
                    Action::Start
                } else {
                    Action::Finish
                };
                (self.next_id, action)
            }
        };
        let Some(index) = self.exams.iter().position(|e| e.id == id) else {
            return;
        };
        self.exams[index].agreed.extend(agreed);
        let Some(route) = self.route(&self.exams[index].station) else {
            let entry = &mut self.exams[index];
            entry.error = Some(format!("the station {} is not set up", entry.station));
            return;
        };
        let entry = &mut self.exams[index];
        let Some(mut exam) = entry.exam.take() else {
            return; // a thread has it
        };
        entry.doing = Some("Working");
        entry.error = None;
        let mut waiting = entry.waiting;
        let events = self.events.clone();
        self.spawn(move |reporter| {
            let steps = Steps {
                id,
                route: &route,
                events: &events,
                reporter,
            };
            let result = steps.carry_out(&mut exam, action, &mut waiting);
            let error = result.err().map(|error| format!("{error:#}"));
            if let Some(error) = &error {
                reporter.log(format!("{}: {error}", name_of(&exam)), true);
            }
            reporter.send(Update::Done {
                id,
                exam: Box::new(exam),
                error,
                waiting,
            });
        });
    }

    /// Checks that a peer answers. It need not be saved yet.
    pub fn echo(&mut self, remote: &Remote) {
        let station = self.config.stations.first();
        let calling = station.map_or("MODALITY".into(), |s| s.ae_title.clone());
        let remote = remote.clone();
        self.echoes.insert(address(&remote), None);
        self.spawn(move |reporter| {
            let result = scu::echo(&calling, &remote.peer()).map_err(|error| format!("{error:#}"));
            reporter.send(Update::Echo(remote, result));
        });
    }

    /// What came of trying out a peer as it is now: nothing yet, still trying, or the result.
    pub fn tried(&self, remote: &Remote) -> Option<&Option<Result<(), String>>> {
        self.echoes.get(&address(remote))
    }
}

fn address(remote: &Remote) -> String {
    format!("{}@{}:{}", remote.ae_title, remote.host, remote.port)
}

fn objects(count: usize) -> String {
    format!("{count} object{}", if count == 1 { "" } else { "s" })
}

/// How the log calls an exam. Not by its patient.
fn name_of(exam: &Exam) -> String {
    format!("{}, study {}", exam.station, exam.study_uid)
}

/// The work of a thread on one exam.
struct Steps<'a> {
    id: u64,
    route: &'a Route,
    events: &'a Sender<Event>,
    reporter: &'a Reporter,
}

impl Steps<'_> {
    fn carry_out(&self, exam: &mut Exam, action: Action, waiting: &mut bool) -> Result<()> {
        if action != Action::Finish {
            return self.step(exam, action, waiting);
        }
        let archive = self.route.archive.as_ref();
        if exam.step == StepState::Scheduled {
            self.step(exam, Action::Start, waiting)?;
        }
        let running = exam.step == StepState::InProgress;
        let acquired = exam.is_acquired(self.route.reports);
        if running && !acquired && exam.unfinished_end().is_none() {
            self.step(exam, Action::Acquire, waiting)?;
        }
        let mut stored = Ok(());
        if archive.is_some() && exam.safe() < exam.images.len() {
            stored = self.step(exam, Action::Store, waiting);
        }
        // the RIS has to hear of the end of the exam even if the objects cannot be stored
        if running {
            let end = match exam.unfinished_end() {
                Some(StepState::Discontinued) => Action::Discontinue,
                _ => Action::Complete,
            };
            self.step(exam, end, waiting)?;
        }
        stored?;
        if archive.is_some_and(|a| a.commitment) && exam.count(ImageState::Stored) > 0 {
            self.step(exam, Action::Commit, waiting)?;
        }
        Ok(())
    }

    fn step(&self, exam: &mut Exam, action: Action, waiting: &mut bool) -> Result<()> {
        let doing = match action {
            Action::Start => "Starting",
            Action::Acquire => "Acquiring",
            Action::Store => "Storing",
            Action::Complete => "Completing",
            Action::Discontinue => "Discontinuing",
            Action::Commit => "Requesting commitment",
            Action::Finish => "Finishing",
        };
        self.reporter.send(Update::Doing(self.id, doing));
        let ris = self.route.ris.as_ref().map(Remote::peer);
        let archive = self
            .route
            .archive
            .as_ref()
            .context("the station has no PACS");
        let done = match action {
            Action::Start => {
                if let Some(path) = &self.route.templates {
                    // now, for the RIS has not heard of the exam yet
                    check_templates(path).context("not started")?;
                }
                exam.start(ris.as_ref()).context("not started")?;
                "started".into()
            }
            Action::Acquire => {
                let before = exam.images.len();
                exam.acquire_usual(self.route.reports, self.route.templates.as_deref())?;
                let made = objects(exam.images.len() - before);
                match exam.unmarked() {
                    0 => format!("{made} made"),
                    count => format!("{made} made, {count} without SIMULATED in the pixels"),
                }
            }
            Action::Store => {
                let archive = archive?;
                let safe = exam.safe();
                exam.store(&archive.peer())?;
                let sent = exam.safe() - safe;
                format!("{} stored on {}", objects(sent), archive.name)
            }
            Action::Complete => {
                exam.complete(ris.as_ref()).context("not completed")?;
                "completed".into()
            }
            Action::Discontinue => {
                exam.discontinue(ris.as_ref()).context("not discontinued")?;
                "discontinued".into()
            }
            Action::Commit => {
                let archive = archive?;
                *waiting = false;
                exam.request_commitment(&archive.peer(), self.events)
                    .context("commitment not requested")?;
                *waiting = true;
                format!("commitment requested from {}", archive.name)
            }
            Action::Finish => return Ok(()), // not a step
        };
        self.reporter
            .log(format!("{}: {done}", name_of(exam)), false);
        Ok(())
    }
}

/// Reads the exams of earlier, the latest first.
// ponytail: reads every exam ever made; keep an index if somebody has thousands
fn reopen(dirs: &[PathBuf], reporter: &Reporter) -> Vec<Exam> {
    let dirs = dirs.iter().filter(|dir| dir.is_dir());
    let mut exams: Vec<Exam> = dirs
        .filter_map(|dir| match Exam::open(dir) {
            Ok(exam) => Some(exam),
            Err(error) => {
                reporter.log(format!("cannot reopen an exam: {error:#}"), true);
                None
            }
        })
        .collect();
    exams.sort_by(|a, b| (&b.date, &b.time).cmp(&(&a.date, &a.time)));
    exams
}

/// The text of an element, on one line. Empty if there is none.
fn value(object: &Dataset, tag: Tag) -> String {
    let text = object.get(tag).and_then(|e| e.to_str().ok());
    let text = text.unwrap_or_default();
    text.trim_matches(['\0', ' '])
        .replace(char::is_control, " ")
}

fn key(item: &Dataset) -> Key {
    [
        value(item, tags::STUDY_INSTANCE_UID),
        value(&scheduled_step(item), tags::SCHEDULED_PROCEDURE_STEP_ID),
        value(item, tags::ACCESSION_NUMBER),
        value(item, tags::PATIENT_ID),
    ]
}

/// A person name for people: the first way of writing it that is there, without its separators.
fn person(name: &str) -> String {
    let mut groups = name.split('=');
    let group = groups.find(|g| !g.trim_matches(['^', ' ']).is_empty());
    let parts = group.unwrap_or_default().split(['^', ' ']);
    parts
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// DICOM date and time for people, as far as they are what they should be.
fn moment(date: &str, time: &str) -> String {
    let date = match (date.get(..4), date.get(4..6), date.get(6..8)) {
        (Some(year), Some(month), Some(day)) => format!("{year}-{month}-{day}"),
        _ => date.into(),
    };
    let time = match (time.get(..2), time.get(2..4)) {
        (Some(hour), Some(minute)) => format!("{hour}:{minute}"),
        _ => time.into(),
    };
    format!("{date} {time}").trim().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_times_are_shown_for_people() {
        assert_eq!(person("BÉNARD^Zoé^^Dr"), "BÉNARD Zoé Dr");
        assert_eq!(person("=بوستة^منير"), "بوستة منير");
        assert_eq!(person("^^="), "");
        assert_eq!(moment("20270102", "083015.5"), "2027-01-02 08:30");
        assert_eq!(moment("", ""), "");
        assert_eq!(moment("é", "8"), "é 8");
    }
}
