//! What an archive has of earlier, and copying it to this computer.

use anyhow::Result;
use dicom_dictionary_std::tags;

use super::{App, Pending, Reporter, Update, moment, objects, person, value};
use crate::archive::{self, Keys, Retrieved, Selection};
use crate::dimse::Dataset;
use crate::scp::is_uid;
use crate::scu::Peer;
use crate::workflow;

/// An accession number cannot be longer.
const MAX_ACCESSION: usize = 16;

/// How to copy a study to this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// C-GET: over the connection that asks for it.
    Get,
    /// C-MOVE: the archive connects to this computer, which it has to know.
    Move,
}

pub struct Study {
    pub uid: String,
    pub date: String,
    pub modality: String,
    pub patient: String,
    pub patient_id: String,
    pub accession: String,
    pub description: String,
    /// How many it has, if the archive says so.
    pub objects: String,
    /// It is being copied.
    pub busy: bool,
    /// What came of copying it.
    pub result: Option<Result<String, String>>,
}

impl Study {
    /// `None` without a usable UID: asking for that could mean everything there is.
    fn new(answer: &Dataset) -> Option<Self> {
        let text = |tag| value(answer, tag);
        let uid = text(tags::STUDY_INSTANCE_UID);
        is_uid(&uid).then(|| Study {
            uid,
            date: moment(&text(tags::STUDY_DATE), &text(tags::STUDY_TIME)),
            modality: text(tags::MODALITIES_IN_STUDY).replace('\\', ", "),
            patient: person(&text(tags::PATIENT_NAME)),
            patient_id: text(tags::PATIENT_ID),
            accession: text(tags::ACCESSION_NUMBER),
            description: text(tags::STUDY_DESCRIPTION),
            objects: text(tags::NUMBER_OF_STUDY_RELATED_INSTANCES),
            busy: false,
            result: None,
        })
    }
}

/// The last search in an archive.
pub struct Search {
    /// The station that asks, by its AE title. The archive is its PACS.
    pub station: String,
    pub text: String,
    /// The latest first.
    pub found: Vec<Study>,
    pub asking: bool,
    pub error: Option<String>,
}

/// The queries for what somebody types: it may be a patient ID, an accession number or a name.
fn queries(text: &str) -> Vec<Keys> {
    let some = |text: &str| Some(text.to_owned());
    if text.is_empty() {
        let (today, _) = workflow::now();
        return vec![Keys {
            date: Some(today),
            ..Keys::default()
        }];
    }
    let mut queries = vec![Keys {
        patient_id: some(text),
        ..Keys::default()
    }];
    if text.len() <= MAX_ACCESSION {
        queries.push(Keys {
            accession: some(text),
            ..Keys::default()
        });
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let name = words.join("*");
    queries.push(Keys {
        patient_name: Some(format!("{}*", name.trim_end_matches('*'))),
        ..Keys::default()
    });
    queries
}

/// Every study that one of the queries finds, once, and the first error.
fn look_up(station: &str, archive: &Peer, queries: &[Keys]) -> (Vec<Study>, Option<String>) {
    let mut found: Vec<Study> = Vec::new();
    let mut error = None;
    for keys in queries {
        match archive::find(station, archive, keys) {
            Ok(answers) => {
                for study in answers.iter().filter_map(Study::new) {
                    if found.iter().all(|s| s.uid != study.uid) {
                        found.push(study);
                    }
                }
            }
            Err(e) => {
                error.get_or_insert(format!("{e:#}"));
            }
        }
    }
    found.sort_by(|a, b| b.date.cmp(&a.date));
    (found, error)
}

/// What came of it, in words.
fn outcome(way: Way, retrieved: Result<Retrieved>) -> Result<String, String> {
    let how = match way {
        Way::Get => "received",
        // which is what it says: the log has what arrived
        Way::Move => "sent here by the archive",
    };
    let retrieved = retrieved.map_err(|error| super::in_words(&error))?;
    let done = format!("{} {how}", objects(retrieved.done));
    if retrieved.failed == 0 {
        return Ok(done);
    }
    let reason = retrieved.reason.map(|r| format!(": {r}"));
    Err(format!(
        "{done}, {} failed{}",
        retrieved.failed,
        reason.unwrap_or_default()
    ))
}

impl App {
    /// The archives of the stations, each with the first station that has it.
    pub fn archives(&self) -> Vec<(&str, &str)> {
        let mut archives: Vec<(&str, &str)> = Vec::new();
        for station in &self.config.stations {
            let known = archives.iter().any(|(name, _)| *name == station.pacs);
            if !known && self.config.peer(&station.pacs).is_some() {
                archives.push((&station.pacs, &station.ae_title));
            }
        }
        archives
    }

    /// Looks in the PACS of a station for a patient ID, an accession number or a name. For the
    /// studies of today if there is no text.
    pub fn search(&mut self, station: &str, text: &str) {
        let text = text.trim();
        self.look_for(station, text, queries(text));
    }

    /// The studies that the PACS has of the patient of this exam of the worklist.
    pub fn priors(&mut self, order: usize) {
        let order = &self.worklist[order];
        let (station, id) = (order.station.clone(), order.patient_id.clone());
        let query = Keys {
            patient_id: Some(id.clone()),
            ..Keys::default()
        };
        self.look_for(&station, &id, vec![query]);
    }

    fn look_for(&mut self, station: &str, text: &str, queries: Vec<Keys>) {
        let Some(archive) = self.route(station).and_then(|r| r.archive) else {
            return; // not offered
        };
        self.search_round += 1;
        self.search = Some(Search {
            station: station.into(),
            text: text.into(),
            found: Vec::new(),
            asking: true,
            error: None,
        });
        let (round, station) = (self.search_round, station.to_owned());
        let peer = self.peer(&archive);
        self.spawn(move |reporter| {
            let (found, error) = look_up(&station, &peer, &queries);
            // not what was looked for: that is about a patient
            let text = match &error {
                Some(error) => format!("{station}: search on {}: {error}", archive.name),
                None => format!("{station}: {} found on {}", studies(&found), archive.name),
            };
            reporter.log(text, error.is_some());
            reporter.send(Update::Found {
                round,
                found,
                error,
            });
        });
    }

    pub(super) fn take_found(&mut self, round: u64, mut found: Vec<Study>, error: Option<String>) {
        for study in &mut found {
            study.busy = self.copying.contains(&study.uid); // since an earlier search
        }
        if let Some(search) = &mut self.search
            && round == self.search_round
        {
            search.asking = false;
            search.found = found;
            search.error = error;
        }
    }

    /// Copies a study that was found to this computer.
    pub fn retrieve(&mut self, index: usize, way: Way) {
        let Some(search) = &self.search else {
            return;
        };
        let study = &search.found[index];
        let pending = Pending::Retrieve {
            station: search.station.clone(),
            study: study.uid.clone(),
            about: format!("{}, {}", study.patient, study.description),
            way,
        };
        self.request(pending);
    }

    pub(super) fn fetch(&mut self, station: String, study: String, way: Way) {
        let Some(archive) = self.route(&station).and_then(|r| r.archive) else {
            return;
        };
        let deaf = self.failures.get("listener").cloned();
        if let (Way::Move, Some(reason)) = (way, deaf) {
            self.take_retrieved(&study, Err(reason));
            return;
        }
        let (name, archive) = (archive.name.clone(), self.peer(&archive));
        self.copying.push(study.clone());
        if let Some(found) = self.study(&study) {
            found.busy = true;
            found.result = None;
        }
        let dir = self.received();
        self.spawn(move |reporter: &Reporter| {
            let what = Selection {
                study: study.clone(),
                ..Selection::default()
            };
            let retrieved = match way {
                Way::Get => archive::get(&station, &archive, &what, &dir),
                Way::Move => archive::move_to(&station, &archive, &what, &station),
            };
            let result = outcome(way, retrieved);
            let (text, failed) = match &result {
                Ok(text) => (text, false),
                Err(text) => (text, true),
            };
            reporter.log(
                format!("{station}, study {study} from {name}: {text}"),
                failed,
            );
            reporter.send(Update::Retrieved { study, result });
        });
    }

    fn study(&mut self, uid: &str) -> Option<&mut Study> {
        let found = &mut self.search.as_mut()?.found;
        found.iter_mut().find(|s| s.uid == uid)
    }

    pub(super) fn take_retrieved(&mut self, study: &str, result: Result<String, String>) {
        self.copying.retain(|uid| uid != study);
        if let Some(study) = self.study(study) {
            study.busy = false;
            study.result = Some(result);
        }
    }
}

fn studies(found: &[Study]) -> String {
    match found.len() {
        1 => "1 study".into(),
        count => format!("{count} studies"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Else it could be copied twice at once.
    #[test]
    fn a_study_that_is_being_copied_stays_so_in_the_next_search() {
        let dir = std::env::temp_dir().join(format!("modemu-search-{}", std::process::id()));
        let mut app = App::open(dir.clone(), std::sync::Arc::new(|| {})).unwrap();
        let found = || {
            let uid = crate::mpps::text(tags::STUDY_INSTANCE_UID, dicom_core::VR::UI, "2.25.1");
            vec![Study::new(&Dataset::from_element_iter([uid])).unwrap()]
        };
        let is_busy = |app: &App| app.search.as_ref().unwrap().found[0].busy;
        app.copying.push("2.25.1".into());
        app.search = Some(Search {
            station: String::new(),
            text: String::new(),
            found: Vec::new(),
            asking: true,
            error: None,
        });
        app.take_found(app.search_round, found(), None);
        assert!(is_busy(&app));
        app.take_retrieved("2.25.1", Ok(String::new()));
        assert!(!is_busy(&app));
        app.take_found(app.search_round, found(), None);
        assert!(!is_busy(&app));
        let _ = std::fs::remove_dir_all(dir);
    }
}
