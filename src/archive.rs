//! Query/Retrieve (DICOM PS3.4, annex C): what an archive has, and getting it back.
// ponytail: the Study Root model only. Every archive has it; add the Patient Root for one that
// does not.

use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use dicom_core::{DataElement, PrimitiveValue, VR};
use dicom_dictionary_std::{tags, uids};

use crate::dimse::{
    Dataset, Operation, RESPONSE, UNCOMPRESSED, command_field, encode_data, request, response,
    u16_of,
};
use crate::mpps::text;
use crate::scp::{Event, is_uid, keep, usual_storage_classes};
use crate::scu::{self, Peer, Proposal, connect_as, connect_for};

/// How long an archive may be silent while it sends objects elsewhere.
const MOVE_TIMEOUT: Duration = Duration::from_secs(300);
const PENDING: [u16; 2] = [0xFF00, 0xFF01];
/// More than any study has. One that goes on for longer would never end.
const MAX_MESSAGES: usize = 200_000;
const TRY_MOVE: &str = "C-MOVE may bring what is missing";

/// What to look for. `None` means any. The answers are studies, or the series of the study that is
/// given, or the objects of the series that is given.
#[derive(Debug, Default, Clone)]
pub struct Keys {
    /// `*` stands for any text and `?` for any character.
    pub patient_name: Option<String>,
    pub patient_id: Option<String>,
    pub accession: Option<String>,
    /// `YYYYMMDD`, or a range such as `20270101-20270131`.
    pub date: Option<String>,
    pub modality: Option<String>,
    pub study: Option<String>,
    pub series: Option<String>,
}

/// C-FIND: the studies, series or objects that match.
pub fn find(calling: &str, archive: &Peer, keys: &Keys) -> Result<Vec<Dataset>> {
    let key = |tag, vr, value: &Option<String>| text(tag, vr, value.as_deref().unwrap_or(""));
    let empty = |tag, vr| DataElement::empty(tag, vr);
    let level = |level| text(tags::QUERY_RETRIEVE_LEVEL, VR::CS, level);
    expect_uids([&keys.study, &keys.series, &None])?;
    let study = key(tags::STUDY_INSTANCE_UID, VR::UI, &keys.study);
    let elements = match (&keys.study, &keys.series) {
        (None, Some(_)) => bail!("a series can only be found within its study"),
        (None, None) => {
            let given = [
                &keys.patient_name,
                &keys.patient_id,
                &keys.accession,
                &keys.date,
                &keys.modality,
            ];
            ensure!(
                given.into_iter().flatten().any(|key| !key.is_empty()),
                "nothing to look for: this would list the whole archive"
            );
            vec![
                text(tags::SPECIFIC_CHARACTER_SET, VR::CS, "ISO_IR 192"),
                level("STUDY"),
                study,
                key(tags::STUDY_DATE, VR::DA, &keys.date),
                empty(tags::STUDY_TIME, VR::TM),
                key(tags::ACCESSION_NUMBER, VR::SH, &keys.accession),
                key(tags::MODALITIES_IN_STUDY, VR::CS, &keys.modality),
                empty(tags::STUDY_DESCRIPTION, VR::LO),
                key(tags::PATIENT_NAME, VR::PN, &keys.patient_name),
                key(tags::PATIENT_ID, VR::LO, &keys.patient_id),
                empty(tags::STUDY_ID, VR::SH),
                empty(tags::NUMBER_OF_STUDY_RELATED_SERIES, VR::IS),
                empty(tags::NUMBER_OF_STUDY_RELATED_INSTANCES, VR::IS),
            ]
        }
        (Some(_), None) => vec![
            level("SERIES"),
            study,
            key(tags::MODALITY, VR::CS, &keys.modality),
            empty(tags::SERIES_INSTANCE_UID, VR::UI),
            empty(tags::SERIES_NUMBER, VR::IS),
            empty(tags::SERIES_DESCRIPTION, VR::LO),
            empty(tags::NUMBER_OF_SERIES_RELATED_INSTANCES, VR::IS),
        ],
        (Some(_), Some(_)) => vec![
            level("IMAGE"),
            study,
            key(tags::SERIES_INSTANCE_UID, VR::UI, &keys.series),
            empty(tags::SOP_CLASS_UID, VR::UI),
            empty(tags::SOP_INSTANCE_UID, VR::UI),
            empty(tags::INSTANCE_NUMBER, VR::IS),
        ],
    };
    let class = uids::STUDY_ROOT_QUERY_RETRIEVE_INFORMATION_MODEL_FIND;
    scu::find(
        calling,
        archive,
        class,
        &Dataset::from_element_iter(elements),
    )
}

/// What to retrieve: a study, or one of its series, or one object of that.
#[derive(Debug, Default, Clone)]
pub struct Selection {
    pub study: String,
    pub series: Option<String>,
    pub image: Option<String>,
}

/// An archive may take anything else, such as nothing or a star, for everything that it has.
fn expect_uids(uids: [&Option<String>; 3]) -> Result<()> {
    for uid in uids.into_iter().flatten() {
        ensure!(is_uid(uid), "{uid:?} is not a UID");
    }
    Ok(())
}

impl Selection {
    fn keys(&self) -> Result<Dataset> {
        expect_uids([&Some(self.study.clone()), &self.series, &self.image])?;
        let level = match (&self.series, &self.image) {
            (None, None) => "STUDY",
            (Some(_), None) => "SERIES",
            (Some(_), Some(_)) => "IMAGE",
            (None, Some(_)) => bail!("an object can only be retrieved within its series"),
        };
        let mut keys = Dataset::from_element_iter([
            text(tags::QUERY_RETRIEVE_LEVEL, VR::CS, level),
            text(tags::STUDY_INSTANCE_UID, VR::UI, &self.study),
        ]);
        for (tag, uid) in [
            (tags::SERIES_INSTANCE_UID, &self.series),
            (tags::SOP_INSTANCE_UID, &self.image),
        ] {
            if let Some(uid) = uid {
                keys.put(text(tag, VR::UI, uid));
            }
        }
        Ok(keys)
    }
}

/// What came of a retrieval, in objects.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Retrieved {
    pub done: usize,
    pub failed: usize,
    /// Why this computer refused an object, or what else to try.
    pub reason: Option<String>,
}

impl Retrieved {
    /// Takes over the counts of an answer, if it has them.
    fn count(&mut self, answer: &Dataset) {
        let count = |tag| u16_of(answer, tag).ok().map(usize::from);
        let done = count(tags::NUMBER_OF_COMPLETED_SUBOPERATIONS);
        if let Some(done) = done {
            let warnings = count(tags::NUMBER_OF_WARNING_SUBOPERATIONS);
            self.done = done + warnings.unwrap_or(0);
        }
        if let Some(failed) = count(tags::NUMBER_OF_FAILED_SUBOPERATIONS) {
            self.failed = failed;
        }
    }
}

/// Whether this was the last answer. `to` is where the objects go, if not over the connection that
/// asks for them.
fn is_last(answer: &Dataset, to: Option<&str>) -> Result<bool> {
    match (u16_of(answer, tags::STATUS)?, to) {
        (status, _) if PENDING.contains(&status) => Ok(false),
        // B000H: complete, but not every object could be sent
        (0 | 0xB000, _) => Ok(true),
        (0xA801, Some(to)) => bail!(
            "the archive does not know {to}: add it there, with the address and port of this \
             computer"
        ),
        (0xA702, Some(to)) => bail!(
            "the archive could not send to {to} (status A702H): check the address and port it has \
             for this station"
        ),
        (status, _) => bail!("the retrieval failed with status {status:04X}H"),
    }
}

/// C-GET: retrieves objects over the association that asks for them, into `dir`.
// ponytail: uncompressed only, because one association has no room for more. An archive that does
// not decompress what it has can still send it with C-MOVE.
pub fn get(calling: &str, archive: &Peer, what: &Selection, dir: &Path) -> Result<Retrieved> {
    let keys = what.keys()?;
    fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let class = uids::STUDY_ROOT_QUERY_RETRIEVE_INFORMATION_MODEL_GET;
    let proposal = |class: String| -> Proposal { (class, UNCOMPRESSED.map(Into::into).into()) };
    let objects: Vec<Proposal> = usual_storage_classes().map(proposal).collect();
    let mut connection = connect_as(calling, archive, &[proposal(class.into())], &objects)?;
    let contexts = connection.association.presentation_contexts().to_vec();
    let own = contexts.iter().find(|c| c.abstract_syntax == class);
    let own = own.context("the peer does not offer this service")?;
    let command = request(Operation::CGet, connection.next_message_id(), class, None);
    let keys = encode_data(&keys, &own.transfer_syntax)?;
    connection.send(own.id, &command, Some(&keys))?;
    let mut found = Retrieved::default();
    let (mut kept, mut refused) = (0, 0);
    for messages in 0.. {
        ensure!(messages < MAX_MESSAGES, "the archive sends without end");
        let message = connection.receive();
        let message = message.with_context(|| format!("{kept} received"))?;
        let message = message.context("the archive ended the retrieval before it was complete")?;
        let field = command_field(&message.command)?;
        if field == Operation::CStore as u16 {
            let context = contexts.iter().find(|c| c.id == message.context_id);
            let (status, event) = keep(&message, context, &archive.ae_title, dir);
            if let Event::Failed { error, .. } = event {
                refused += 1;
                found.reason.get_or_insert(error);
            } else {
                kept += 1;
            }
            let answer = response(&message.command, status)?;
            connection.send(message.context_id, &answer, None)?;
            continue;
        }
        ensure!(
            field == Operation::CGet as u16 | RESPONSE,
            "the archive sent something else than the objects"
        );
        found.count(&message.command);
        let is_last = is_last(&message.command, None);
        if is_last.with_context(|| {
            let hint = found.reason.as_deref().unwrap_or(TRY_MOVE);
            format!("{kept} received, {hint}")
        })? {
            break;
        }
    }
    let _ = connection.association.release();
    found.done = kept; // which this computer knows best
    found.failed = found.failed.max(refused);
    if found.failed > 0 {
        found.reason.get_or_insert(TRY_MOVE.into());
    }
    something(found)
}

/// C-MOVE: has the archive send objects to the system with this AE title, which it must know.
pub fn move_to(
    calling: &str,
    archive: &Peer,
    what: &Selection,
    destination: &str,
) -> Result<Retrieved> {
    let keys = what.keys()?;
    let class = uids::STUDY_ROOT_QUERY_RETRIEVE_INFORMATION_MODEL_MOVE;
    let (mut connection, context_id, syntax) = connect_for(calling, archive, class)?;
    let socket = connection.association.inner_stream();
    socket.set_read_timeout(Some(MOVE_TIMEOUT))?;
    let mut command = request(Operation::CMove, connection.next_message_id(), class, None);
    command.put(DataElement::new(
        tags::MOVE_DESTINATION,
        VR::AE,
        PrimitiveValue::from(destination),
    ));
    connection.send(context_id, &command, Some(&encode_data(&keys, &syntax)?))?;
    let mut found = Retrieved::default();
    for answers in 0.. {
        ensure!(answers < MAX_MESSAGES, "the archive answers without end");
        let answer = connection.answer_to(&command)?.command;
        found.count(&answer);
        if is_last(&answer, Some(destination))? {
            break;
        }
    }
    let _ = connection.association.release();
    something(found)
}

fn something(found: Retrieved) -> Result<Retrieved> {
    ensure!(
        found.done + found.failed > 0,
        "the archive has nothing to send for this"
    );
    Ok(found)
}
