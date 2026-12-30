//! An exam: what a modality does with one worklist item, from start to storage commitment.
//!
//! Each exam has a directory of its own, updated after every step, so it can be reopened:
//! `exam.json` (state and UIDs, no patient data), `worklist.dcm` and the images.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use anyhow::{Context, Result, bail, ensure};
use dicom_core::VR;
use dicom_dictionary_std::{tags, uids};
use dicom_object::{FileMetaTableBuilder, open_file};
use serde::{Deserialize, Serialize};

use crate::dimse::{Dataset, Operation};
use crate::print::{self, Printed};
use crate::scp::{Event, is_uid};
use crate::scu::{self, Peer, Sent};
use crate::{media, modality, mpps};

const STEP: &str = uids::MODALITY_PERFORMED_PROCEDURE_STEP;

/// The states of a performed procedure step, and one for before it exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepState {
    Scheduled,
    InProgress,
    Completed,
    Discontinued,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageState {
    Acquired,
    Stored,
    Committed,
    /// The archive did not take charge of it, for this DICOM failure reason.
    NotCommitted(u16),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Image {
    pub sop_class: String,
    pub sop_instance: String,
    pub state: ImageState,
    /// Its series, if that is not the one of the exam: a report, or a template that was replayed.
    #[serde(default)]
    pub(crate) series: Option<String>,
    /// "SIMULATED" is in its tags, but could not be burned into its pixels.
    #[serde(default)]
    pub(crate) unmarked: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Exam {
    /// AE title of the emulated station.
    pub station: String,
    pub step: StepState,
    pub images: Vec<Image>,
    pub study_uid: String,
    pub(crate) series_uid: String,
    pub(crate) step_uid: String,
    /// Frame of reference: what the positions of its slices refer to.
    #[serde(default = "new_uid")]
    pub(crate) frame_uid: String,
    /// Start of the exam, as DICOM text. Empty before the first attempt to start.
    pub date: String,
    pub time: String,
    /// A RIS may have heard of the start, so it has to hear of the end.
    pub(crate) told: bool,
    ending: Option<Ending>,
    /// Storage commitment requests without an answer.
    #[serde(default)]
    transactions: Vec<String>,
    /// How many stored objects the RIS has been told of.
    #[serde(default)]
    pub announced: usize,
    #[serde(skip)]
    dir: PathBuf,
    /// The worklist item.
    #[serde(skip, default = "Dataset::new_empty")]
    pub item: Dataset,
}

/// An end that the RIS was told of. Until it answers it may or may not have recorded it, so only
/// the same end can be tried again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Ending {
    step: StepState,
    date: String,
    time: String,
}

pub(crate) fn new_uid() -> String {
    format!("2.25.{}", uuid::Uuid::new_v4().as_u128())
}

/// The item of an exam that nobody ordered, for a patient who does not exist.
pub fn unscheduled(modality: &str) -> Dataset {
    let id = uuid::Uuid::new_v4().as_u128() % 100_000_000;
    let description = format!("Unscheduled {modality}");
    let step = Dataset::from_element_iter([
        mpps::text(tags::MODALITY, VR::CS, modality),
        mpps::text(
            tags::SCHEDULED_PROCEDURE_STEP_DESCRIPTION,
            VR::LO,
            &description,
        ),
    ]);
    Dataset::from_element_iter([
        mpps::text(tags::SPECIFIC_CHARACTER_SET, VR::CS, "ISO_IR 192"),
        mpps::text(tags::PATIENT_NAME, VR::PN, "SIMULATED^PATIENT"),
        mpps::text(tags::PATIENT_ID, VR::LO, &format!("SIM-{id:08}")),
        mpps::text(tags::PATIENT_BIRTH_DATE, VR::DA, "19700101"),
        mpps::text(tags::PATIENT_SEX, VR::CS, "O"),
        mpps::text(tags::REQUESTED_PROCEDURE_DESCRIPTION, VR::LO, &description),
        mpps::sequence(tags::SCHEDULED_PROCEDURE_STEP_SEQUENCE, vec![step]),
    ])
}

/// The date and time as DICOM text.
pub(crate) fn now() -> (String, String) {
    let now = chrono::Local::now();
    (
        now.format("%Y%m%d").to_string(),
        now.format("%H%M%S").to_string(),
    )
}

pub(crate) fn write_file(
    object: Dataset,
    sop_class: &str,
    sop_instance: &str,
    transfer_syntax: &str,
    path: &Path,
) -> Result<()> {
    let meta = FileMetaTableBuilder::new()
        .media_storage_sop_class_uid(sop_class)
        .media_storage_sop_instance_uid(sop_instance)
        .transfer_syntax(transfer_syntax);
    object.with_meta(meta)?.write_to_file(path)?;
    // before anything says that it is there; Windows wants the file open for writing
    OpenOptions::new().append(true).open(path)?.sync_all()?;
    Ok(())
}

/// Finds out whether an exam could send this DICOM file, or all those in the folder, before
/// anybody is told that the exam has started.
pub fn check_templates(path: &Path) -> Result<()> {
    modality::replay::check(path)
}

/// Replaces the file in one go, so that a crash leaves the old contents or the new ones. Only
/// this user can read it: it may have a password, or a patient of a worklist.
pub(crate) fn replace_file(path: &Path, contents: &[u8]) -> Result<()> {
    let partial = path.with_added_extension("part");
    let _ = fs::remove_file(&partial); // of a crash, perhaps with other permissions
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)] // on Windows the folder is that of the user already
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&partial)?;
    file.write_all(contents)?;
    file.sync_all()?;
    drop(file); // Windows does not rename open files
    fs::rename(&partial, path)?;
    Ok(())
}

impl Exam {
    /// Prepares an exam for a worklist item, in a new directory under `root`.
    pub fn create(root: &Path, station: &str, item: Dataset) -> Result<Self> {
        let scheduled = item
            .get(tags::STUDY_INSTANCE_UID)
            .and_then(|e| e.to_str().ok());
        let scheduled = scheduled.map(|uid| uid.trim_end_matches(['\0', ' ']).to_owned());
        let study_uid = scheduled
            .filter(|uid| !uid.is_empty())
            .unwrap_or_else(new_uid);
        ensure!(
            is_uid(&study_uid),
            "the RIS sent a study instance UID that is not a UID"
        );
        let step_uid = new_uid();
        let exam = Exam {
            station: station.into(),
            step: StepState::Scheduled,
            images: Vec::new(),
            study_uid,
            series_uid: new_uid(),
            dir: root.join(&step_uid),
            step_uid,
            frame_uid: new_uid(),
            date: String::new(),
            time: String::new(),
            told: false,
            ending: None,
            transactions: Vec::new(),
            announced: 0,
            item,
        };
        fs::create_dir_all(&exam.dir)
            .with_context(|| format!("cannot create {}", exam.dir.display()))?;
        write_file(
            exam.item.clone(),
            uids::MODALITY_WORKLIST_INFORMATION_MODEL_FIND,
            &exam.step_uid,
            uids::EXPLICIT_VR_LITTLE_ENDIAN,
            &exam.dir.join("worklist.dcm"),
        )?;
        exam.save()?;
        Ok(exam)
    }

    /// Reopens an exam from its directory.
    pub fn open(dir: &Path) -> Result<Self> {
        let state = fs::read(dir.join("exam.json"))
            .with_context(|| format!("no exam in {}", dir.display()))?;
        let mut exam: Exam = serde_json::from_slice(&state).context("unreadable exam.json")?;
        exam.item = open_file(dir.join("worklist.dcm"))?.into_inner();
        exam.dir = dir.into();
        Ok(exam)
    }

    fn save(&self) -> Result<()> {
        replace_file(
            &self.dir.join("exam.json"),
            &serde_json::to_vec_pretty(self)?,
        )
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn image_path(&self, index: usize) -> PathBuf {
        self.file(&self.images[index])
    }

    pub(crate) fn file(&self, image: &Image) -> PathBuf {
        self.dir.join(format!("{}.dcm", image.sop_instance))
    }

    /// The images in the series of the exam itself: neither reports nor templates.
    pub(crate) fn own_images(&self) -> impl Iterator<Item = &Image> {
        self.images.iter().filter(|i| i.series.is_none())
    }

    /// Every series with its objects. There is one even if there are no objects.
    pub(crate) fn series(&self) -> Vec<(&str, Vec<&Image>)> {
        let mut series: Vec<(&str, Vec<&Image>)> = Vec::new();
        for image in &self.images {
            let uid = image.series.as_ref().unwrap_or(&self.series_uid);
            match series.iter_mut().find(|s| s.0 == uid) {
                Some((_, images)) => images.push(image),
                None => series.push((uid, vec![image])),
            }
        }
        if series.is_empty() {
            series.push((&self.series_uid, Vec::new()));
        }
        series
    }

    pub fn modality(&self) -> String {
        let step = mpps::scheduled_step(&self.item);
        let modality = step.get(tags::MODALITY).and_then(|e| e.to_str().ok());
        let modality = modality.map(|m| m.trim().to_owned());
        modality
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| "OT".into())
    }

    /// How many objects an exam of this modality has, unless told otherwise.
    pub fn usual_count(&self) -> usize {
        modality::kind_of(&self.modality()).usual
    }

    /// Performed Procedure Step ID, of at most 16 characters: the start, and four digits of a
    /// random UID, because two stations can start in the same second.
    pub(crate) fn step_id(&self) -> String {
        let day = self.date.get(2..).unwrap_or_default();
        let random = self.series_uid.len().saturating_sub(4);
        let random = self.series_uid.get(random..).unwrap_or_default();
        format!("{day}{}{random}", self.time)
    }

    fn expect(&self, state: StepState) -> Result<()> {
        ensure!(
            self.step == state,
            "the exam is {:?}, not {state:?}",
            self.step
        );
        Ok(())
    }

    /// Starts the exam and tells the RIS, if there is one that wants to know.
    pub fn start(&mut self, ris: Option<&Peer>) -> Result<()> {
        self.expect(StepState::Scheduled)?;
        // first: if there is no connection, the RIS has not heard anything
        let link = ris.map(|ris| scu::connect_for_steps(&self.station, ris));
        let link = link.transpose()?;
        // kept for the next attempt: the RIS may have recorded this one although its answer is lost
        let again = !self.date.is_empty();
        if !again {
            (self.date, self.time) = now();
        }
        self.told |= link.is_some();
        self.save()?;
        if let Some(link) = link {
            let data = mpps::in_progress(self);
            let verdict = scu::tell(link, Operation::NCreate, STEP, &self.step_uid, &data)?;
            // 0111H: the RIS has it from an earlier attempt, for the UID is ours alone
            if !verdict.is_success() && verdict.status != 0x0111 {
                if !again {
                    self.date.clear();
                    self.time.clear();
                    self.told = false;
                    self.save()?;
                }
                bail!(
                    "the RIS refused the start with status {:04X}H",
                    verdict.status
                );
            }
        }
        self.step = StepState::InProgress;
        self.save()
    }

    fn expect_acquiring(&self) -> Result<()> {
        self.expect(StepState::InProgress)?;
        self.expect_ending(None)
    }

    /// Makes images, waveforms or documents, whatever the modality makes.
    pub fn acquire(&mut self, count: usize) -> Result<()> {
        self.expect_acquiring()?;
        let result = (0..count).try_for_each(|_| {
            let sop_instance = new_uid();
            let number = self.own_images().count() + 1;
            let object = modality::object(self, number, &sop_instance);
            self.add(object, sop_instance, None)
        });
        self.save()?; // also the images made before a failure
        result
    }

    /// Makes the report on the images, if this modality has one and the images are not in one yet.
    pub fn report(&mut self) -> Result<()> {
        self.expect_acquiring()?;
        if let Some(make) = self.due_report() {
            let (series, sop_instance) = (new_uid(), new_uid());
            let object = modality::report(self, make, &series, &sop_instance);
            self.add(object, sop_instance, Some(series))?;
        }
        self.save()
    }

    fn due_report(&self) -> Option<modality::Report> {
        let unreported = self.images.last().is_some_and(|i| i.series.is_none());
        let report = modality::kind_of(&self.modality()).report;
        report.filter(|_| unreported)
    }

    fn add(&mut self, object: Dataset, sop_instance: String, series: Option<String>) -> Result<()> {
        let sop_class = object.element(tags::SOP_CLASS_UID)?.to_str()?.into_owned();
        let image = Image {
            sop_class,
            sop_instance,
            state: ImageState::Acquired,
            series,
            unmarked: false,
        };
        write_file(
            object,
            &image.sop_class,
            &image.sop_instance,
            uids::EXPLICIT_VR_LITTLE_ENDIAN,
            &self.file(&image),
        )?;
        self.images.push(image);
        Ok(())
    }

    /// Takes the DICOM file, or all those in the folder, as what this exam made, with its patient
    /// in place of theirs and with new UIDs.
    pub fn replay(&mut self, path: &Path) -> Result<()> {
        self.expect_acquiring()?;
        let images = modality::replay::read(self, path)?;
        self.images.extend(images);
        self.save()
    }

    /// How many of its images are sent without "SIMULATED" in their pixels.
    pub fn unmarked(&self) -> usize {
        self.images.iter().filter(|i| i.unmarked).count()
    }

    /// Makes what is missing of what an exam of this modality has, or all of it once more if
    /// nothing is. With templates, those.
    pub fn acquire_usual(&mut self, reports: bool, templates: Option<&Path>) -> Result<()> {
        if let Some(path) = templates {
            return self.replay(path);
        }
        let usual = self.usual_count();
        let missing = match usual.saturating_sub(self.own_images().count()) {
            0 if self.is_acquired(reports) => usual,
            missing => missing,
        };
        self.acquire(missing)?;
        if reports {
            self.report()?;
        }
        Ok(())
    }

    /// Whether the exam has all that is usual, or templates in place of it.
    pub fn is_acquired(&self, reports: bool) -> bool {
        let replayed = self.images.first().is_some_and(|i| i.series.is_some());
        let enough = self.own_images().count() >= self.usual_count();
        replayed || enough && !(reports && self.due_report().is_some())
    }

    /// Sends the images that the archive does not have yet, or did not take charge of.
    /// Gives what became of each, if the archive has them all then.
    pub fn store(&mut self, archive: &Peer) -> Result<Vec<Sent>> {
        let waiting: Vec<usize> = (0..self.images.len())
            .filter(|&i| {
                let state = self.images[i].state;
                matches!(state, ImageState::Acquired | ImageState::NotCommitted(_))
            })
            .collect();
        let files: Vec<PathBuf> = waiting.iter().map(|&i| self.image_path(i)).collect();
        let results = scu::store(&self.station, archive, &files)?;
        let (mut failure, mut stored) = (None, Vec::new());
        for (&index, result) in waiting.iter().zip(results) {
            match result {
                Ok(sent) if scu::is_stored(sent.status) => {
                    self.images[index].state = ImageState::Stored;
                    stored.push(sent);
                }
                Ok(Sent { status, .. }) => {
                    failure = Some(anyhow::anyhow!(
                        "the archive refused it with status {status:04X}H"
                    ));
                }
                // the first cause says more than the ones it leads to
                Err(error) => failure = failure.or(Some(error)),
            }
        }
        self.save()?;
        let missing = waiting.len() - stored.len();
        match failure {
            Some(error) => {
                Err(error.context(format!("not stored: {missing} of {}", waiting.len())))
            }
            None => Ok(stored),
        }
    }

    pub fn complete(&mut self, ris: Option<&Peer>) -> Result<()> {
        ensure!(
            !self.images.is_empty(),
            "an exam without images cannot be completed"
        );
        self.end(ris, StepState::Completed)
    }

    pub fn discontinue(&mut self, ris: Option<&Peer>) -> Result<()> {
        self.end(ris, StepState::Discontinued)
    }

    fn end(&mut self, ris: Option<&Peer>, state: StepState) -> Result<()> {
        self.expect(StepState::InProgress)?;
        self.expect_ending(Some(state))?;
        ensure!(
            ris.is_some() || !self.told,
            "the RIS knows of the start, so it has to hear of the end: turn MPPS on again"
        );
        let ris = ris.filter(|_| self.told);
        // first: if there is no connection, the RIS has not heard anything
        let link = ris.map(|ris| scu::connect_for_steps(&self.station, ris));
        let link = link.transpose()?;
        let again = self.ending.is_some();
        if !again {
            let (date, time) = now();
            let step = state;
            self.ending = Some(Ending { step, date, time });
            self.save()?;
        }
        if let (Some(link), Some(ending)) = (link, &self.ending) {
            let completed = state == StepState::Completed;
            let data = mpps::ended(self, completed, &ending.date, &ending.time);
            let verdict = scu::tell(link, Operation::NSet, STEP, &self.step_uid, &data)?;
            // "may no longer be updated": the RIS has recorded the earlier attempt
            let known = again && (verdict.status, verdict.error_id) == (0x0110, 0xA710);
            if !verdict.is_success() && !known {
                if !again {
                    self.ending = None;
                    self.save()?;
                }
                bail!(
                    "the RIS refused the end with status {:04X}H",
                    verdict.status
                );
            }
        }
        self.step = state;
        self.save()
    }

    /// An end that the RIS may have recorded already, so that it is the only one left to try.
    pub fn unfinished_end(&self) -> Option<StepState> {
        let ending = self.ending.as_ref().map(|ending| ending.step);
        ending.filter(|_| self.step == StepState::InProgress)
    }

    /// Fails if the RIS may have recorded an end other than `state`.
    fn expect_ending(&self, state: Option<StepState>) -> Result<()> {
        match &self.ending {
            Some(ending) if Some(ending.step) != state => bail!(
                "the RIS may already have the exam as {:?}: only that can be tried again",
                ending.step
            ),
            _ => Ok(()),
        }
    }

    /// Asks the archive to take charge of the stored images. The answer is an event, either in
    /// `events` or from the listener; pass both to `record`.
    pub fn request_commitment(&mut self, archive: &Peer, events: &Sender<Event>) -> Result<()> {
        let objects: Vec<(&str, &str)> = self
            .images
            .iter()
            .filter(|i| !matches!(i.state, ImageState::Acquired | ImageState::Committed))
            .map(|i| (i.sop_class.as_str(), i.sop_instance.as_str()))
            .collect();
        ensure!(!objects.is_empty(), "there are no stored images to commit");
        // saved first: the answer may come before the request returns
        let transaction = new_uid();
        self.transactions.push(transaction.clone());
        self.save()?;
        scu::request_commitment(&self.station, archive, &transaction, &objects, events)
    }

    /// Takes over the result of a commitment request. `false` if the event is about something else.
    pub fn record(&mut self, event: &Event) -> Result<bool> {
        let Event::Commitment {
            transaction,
            committed,
            failed,
            ..
        } = event
        else {
            return Ok(false);
        };
        let Some(request) = self.transactions.iter().position(|t| t == transaction) else {
            return Ok(false);
        };
        self.transactions.remove(request);
        for image in &mut self.images {
            // a slow answer to an earlier request does not take back a later one
            if image.state == ImageState::Committed {
                continue;
            }
            if let Some((_, reason)) = failed.iter().find(|f| f.0 == image.sop_instance) {
                image.state = ImageState::NotCommitted(*reason);
            } else if committed.contains(&image.sop_instance) {
                image.state = ImageState::Committed;
            }
        }
        self.save()?;
        Ok(true)
    }

    /// Instance Availability Notification: tells the RIS which objects the archive can give to
    /// whoever asks for them.
    pub fn announce(&mut self, ris: &Peer, archive: &Peer) -> Result<()> {
        let count = self.safe();
        ensure!(count > 0, "the archive has no objects to tell the RIS of");
        let class = uids::INSTANCE_AVAILABILITY_NOTIFICATION;
        let data = mpps::availability(self, &archive.ae_title);
        let link = scu::connect_for(&self.station, ris, class)?;
        let verdict = scu::tell(link, Operation::NCreate, class, &new_uid(), &data)?;
        ensure!(
            verdict.is_success(),
            "the RIS refused the availability with status {:04X}H",
            verdict.status
        );
        self.announced = count;
        self.save()
    }

    /// Prints the images: the first frame of each, and only of those that say "SIMULATED".
    pub fn print(&self, printer: &Peer) -> Result<Printed> {
        let images = self.printable().map(|i| self.file(i));
        print::print(&self.station, printer, &images.collect::<Vec<_>>())
    }

    pub fn printable(&self) -> impl Iterator<Item = &Image> {
        let images = self.images.iter();
        images.filter(|i| modality::is_image(&i.sop_class) && !i.unmarked)
    }

    /// Writes the objects and their DICOMDIR in a new folder, to copy onto a CD or USB stick.
    pub fn export(&self, to: &Path) -> Result<()> {
        media::write(self, to)
    }

    /// How many objects the archive has.
    pub fn safe(&self) -> usize {
        self.count(ImageState::Stored) + self.count(ImageState::Committed)
    }

    pub fn count(&self, state: ImageState) -> usize {
        self.images.iter().filter(|i| i.state == state).count()
    }
}
