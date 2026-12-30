//! Outgoing services: what a modality asks of a RIS or PACS.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::net::TcpStream;
use std::path::Path;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use dicom_core::value::DataSetSequence;
use dicom_core::{DataElement, PrimitiveValue, VR};
use dicom_dictionary_std::{tags, uids};
use dicom_encoding::transfer_syntax::TransferSyntaxIndex;
use dicom_object::{FileMetaTable, open_file};
use dicom_transfer_syntax_registry::TransferSyntaxRegistry;
use dicom_ul::association::client::{ClientAssociation, ClientAssociationOptions};

use crate::dimse::{
    Connection, Dataset, Operation, UNCOMPRESSED, association_error, decode_data, encode_data,
    request, response, u16_of,
};
use crate::scp::{Event, commitment};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
/// How long to keep an association open for the result of a storage commitment request.
const REPORT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_ITEMS: usize = 10_000;
/// Longest answer to a query in all, in bytes.
const MAX_ANSWERS: usize = 16 * 1024 * 1024;
/// Presentation context IDs are the odd numbers of one byte.
const MAX_CONTEXTS: usize = 128;

/// A remote DICOM system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peer {
    pub ae_title: String,
    pub host: String,
    pub port: u16,
}

/// A SOP class with the transfer syntaxes to propose for it.
pub(crate) type Proposal = (String, Vec<String>);
pub(crate) type Client = Connection<ClientAssociation<TcpStream>, TcpStream>;

fn connect(calling: &str, peer: &Peer, proposals: &[Proposal]) -> Result<Client> {
    connect_as(calling, peer, proposals, &[])
}

/// Connects. Of the classes in `received`, which come after the others, the peer sends objects.
pub(crate) fn connect_as(
    calling: &str,
    peer: &Peer,
    proposals: &[Proposal],
    received: &[Proposal],
) -> Result<Client> {
    let count = proposals.len() + received.len();
    ensure!(
        count <= MAX_CONTEXTS,
        "{count} different kinds of file, but one association carries at most {MAX_CONTEXTS}"
    );
    let mut options = ClientAssociationOptions::new()
        .calling_ae_title(calling)
        .called_ae_title(peer.ae_title.as_str())
        .connection_timeout(CONNECT_TIMEOUT)
        .read_timeout(ANSWER_TIMEOUT)
        .write_timeout(ANSWER_TIMEOUT);
    for (sop_class, syntaxes) in proposals.iter().chain(received) {
        options = options.with_presentation_context(sop_class.clone(), syntaxes.clone());
    }
    for (sop_class, _) in received {
        options = options.with_role_selection(sop_class.clone(), false, true);
    }
    let mut association = options
        .establish((peer.host.as_str(), peer.port))
        .map_err(association_error)
        .with_context(|| {
            format!(
                "no association with {} at {}:{}",
                peer.ae_title, peer.host, peer.port
            )
        })?;
    // A message is several small writes; Nagle's algorithm would hold the later ones back.
    association.inner_stream().set_nodelay(true)?;
    Ok(Connection::new(association))
}

/// An association for one service: its connection, presentation context and transfer syntax.
pub(crate) type Link = (Client, u8, String);

/// Connects for one service. Gives the presentation context and its transfer syntax too.
pub(crate) fn connect_for(calling: &str, peer: &Peer, sop_class: &str) -> Result<Link> {
    let syntaxes = UNCOMPRESSED.map(str::to_owned).to_vec();
    let connection = connect(calling, peer, &[(sop_class.to_owned(), syntaxes)])?;
    let context = connection.association.presentation_contexts().first();
    let context = context.context("the peer does not offer this service")?;
    let (id, transfer_syntax) = (context.id, context.transfer_syntax.clone());
    Ok((connection, id, transfer_syntax))
}

/// C-ECHO: checks that the peer answers.
pub fn echo(calling: &str, peer: &Peer) -> Result<()> {
    let (mut connection, context_id, _) = connect_for(calling, peer, uids::VERIFICATION)?;
    let id = connection.next_message_id();
    let command = request(Operation::CEcho, id, uids::VERIFICATION, None);
    let answer = connection.call(context_id, &command, None)?;
    // the peer has answered, whatever happens to the goodbye
    let _ = connection.association.release();
    let status = u16_of(&answer.command, tags::STATUS)?;
    ensure!(status == 0, "the peer answered with status {status:04X}H");
    Ok(())
}

/// Which exams to ask the RIS for. `None` means any.
#[derive(Debug, Default, Clone)]
pub struct Query {
    pub station: Option<String>,
    pub modality: Option<String>,
    /// `YYYYMMDD`, or a range such as `20270101-20270131`.
    pub date: Option<String>,
    pub accession: Option<String>,
}

impl Query {
    /// The identifier: what must match, and empty elements for what should be returned.
    fn keys(&self) -> Dataset {
        let key = |tag, vr, value: &Option<String>| {
            DataElement::new(
                tag,
                vr,
                PrimitiveValue::from(value.as_deref().unwrap_or("")),
            )
        };
        let step = Dataset::from_element_iter(
            [
                key(tags::MODALITY, VR::CS, &self.modality),
                key(tags::SCHEDULED_STATION_AE_TITLE, VR::AE, &self.station),
                key(
                    tags::SCHEDULED_PROCEDURE_STEP_START_DATE,
                    VR::DA,
                    &self.date,
                ),
            ]
            .into_iter()
            .chain(
                [
                    (tags::SCHEDULED_PROCEDURE_STEP_START_TIME, VR::TM),
                    (tags::SCHEDULED_PERFORMING_PHYSICIAN_NAME, VR::PN),
                    (tags::SCHEDULED_PROCEDURE_STEP_DESCRIPTION, VR::LO),
                    (tags::SCHEDULED_PROTOCOL_CODE_SEQUENCE, VR::SQ),
                    (tags::SCHEDULED_PROCEDURE_STEP_ID, VR::SH),
                    (tags::SCHEDULED_STATION_NAME, VR::SH),
                    (tags::SCHEDULED_PROCEDURE_STEP_LOCATION, VR::SH),
                ]
                .map(|(tag, vr)| DataElement::empty(tag, vr)),
            ),
        );
        let mut keys = Dataset::from_element_iter(
            [
                (tags::REFERRING_PHYSICIAN_NAME, VR::PN),
                (tags::REFERENCED_STUDY_SEQUENCE, VR::SQ),
                (tags::REFERENCED_PATIENT_SEQUENCE, VR::SQ),
                (tags::PATIENT_NAME, VR::PN),
                (tags::PATIENT_ID, VR::LO),
                (tags::ISSUER_OF_PATIENT_ID, VR::LO),
                (tags::PATIENT_BIRTH_DATE, VR::DA),
                (tags::PATIENT_SEX, VR::CS),
                (tags::PATIENT_SIZE, VR::DS),
                (tags::PATIENT_WEIGHT, VR::DS),
                (tags::MEDICAL_ALERTS, VR::LO),
                (tags::ALLERGIES, VR::LO),
                (tags::PREGNANCY_STATUS, VR::US),
                (tags::STUDY_INSTANCE_UID, VR::UI),
                (tags::REQUESTING_PHYSICIAN, VR::PN),
                (tags::REQUESTED_PROCEDURE_DESCRIPTION, VR::LO),
                (tags::REQUESTED_PROCEDURE_CODE_SEQUENCE, VR::SQ),
                (tags::REQUESTED_PROCEDURE_ID, VR::SH),
                (tags::REQUESTED_PROCEDURE_PRIORITY, VR::SH),
            ]
            .map(|(tag, vr)| DataElement::empty(tag, vr)),
        );
        keys.put(key(tags::ACCESSION_NUMBER, VR::SH, &self.accession));
        keys.put(DataElement::new(
            tags::SCHEDULED_PROCEDURE_STEP_SEQUENCE,
            VR::SQ,
            DataSetSequence::from(vec![step]),
        ));
        keys
    }
}

/// Modality Worklist: the scheduled exams that match.
pub fn worklist(calling: &str, peer: &Peer, query: &Query) -> Result<Vec<Dataset>> {
    let class = uids::MODALITY_WORKLIST_INFORMATION_MODEL_FIND;
    find(calling, peer, class, &query.keys())
}

/// C-FIND: everything that matches the keys.
pub(crate) fn find(
    calling: &str,
    peer: &Peer,
    class: &str,
    keys: &Dataset,
) -> Result<Vec<Dataset>> {
    let (mut connection, context_id, syntax) = connect_for(calling, peer, class)?;
    let command = request(Operation::CFind, connection.next_message_id(), class, None);
    let keys = encode_data(keys, &syntax)?;
    connection.send(context_id, &command, Some(&keys))?;
    let (mut items, mut size) = (Vec::new(), 0);
    loop {
        let answer = connection.answer_to(&command)?;
        match u16_of(&answer.command, tags::STATUS)? {
            0xFF00 | 0xFF01 => {
                ensure!(items.len() < MAX_ITEMS, "more than {MAX_ITEMS} match");
                let data = answer.data.context("the peer sent an empty match")?;
                size += data.len();
                ensure!(size <= MAX_ANSWERS, "the answer is too large");
                items.push(decode_data(&data, &syntax)?);
            }
            0 => break,
            status => bail!("the query failed with status {status:04X}H"),
        }
    }
    let _ = connection.association.release();
    Ok(items)
}

/// The answer to what a system was told. An error instead means that there is no answer,
/// so the peer may have done what it was told.
pub(crate) struct Verdict {
    pub status: u16,
    /// Says more about some failures; 0 if there is none.
    pub error_id: u16,
}

impl Verdict {
    pub fn is_success(&self) -> bool {
        // the last two come with a remark about an attribute
        matches!(self.status, 0 | 0x0107 | 0x0116)
    }
}

pub(crate) fn connect_for_steps(calling: &str, peer: &Peer) -> Result<Link> {
    connect_for(calling, peer, uids::MODALITY_PERFORMED_PROCEDURE_STEP)
}

/// Sends one N-CREATE or N-SET.
pub(crate) fn tell(
    (mut connection, context_id, syntax): Link,
    operation: Operation,
    class: &str,
    sop_instance: &str,
    data: &Dataset,
) -> Result<Verdict> {
    let id = connection.next_message_id();
    let command = request(operation, id, class, Some(sop_instance));
    let answer = connection.call(context_id, &command, Some(&encode_data(data, &syntax)?))?;
    let _ = connection.association.release();
    Ok(Verdict {
        status: u16_of(&answer.command, tags::STATUS)?,
        error_id: u16_of(&answer.command, tags::ERROR_ID).unwrap_or(0),
    })
}

/// Asks the archive to take charge of objects, given as SOP class and instance UIDs. The result
/// comes later: through `events` if the archive uses this association, or else through the
/// listener, if the archive makes a new one.
pub(crate) fn request_commitment(
    calling: &str,
    peer: &Peer,
    transaction: &str,
    objects: &[(&str, &str)],
    events: &Sender<Event>,
) -> Result<()> {
    let class = uids::STORAGE_COMMITMENT_PUSH_MODEL;
    let (mut connection, context_id, syntax) = connect_for(calling, peer, class)?;
    let mut command = request(
        Operation::NAction,
        connection.next_message_id(),
        class,
        Some(uids::STORAGE_COMMITMENT_PUSH_MODEL_INSTANCE),
    );
    command.put(DataElement::new(
        tags::ACTION_TYPE_ID,
        VR::US,
        PrimitiveValue::from(1_u16),
    ));
    let uid = |tag, value: &str| DataElement::new(tag, VR::UI, PrimitiveValue::from(value));
    let objects: Vec<Dataset> = objects.iter().map(|o| reference(o.0, o.1)).collect();
    let data = Dataset::from_element_iter([
        uid(tags::TRANSACTION_UID, transaction),
        DataElement::new(
            tags::REFERENCED_SOP_SEQUENCE,
            VR::SQ,
            DataSetSequence::from(objects),
        ),
    ]);
    let answer = connection.call(context_id, &command, Some(&encode_data(&data, &syntax)?))?;
    let status = u16_of(&answer.command, tags::STATUS)?;
    ensure!(
        status == 0,
        "the peer refused the storage commitment request with status {status:04X}H"
    );
    // Not longer: some archives wait for the release before they call back.
    connection
        .association
        .inner_stream()
        .set_read_timeout(Some(REPORT_TIMEOUT))?;
    let (events, from) = (events.clone(), peer.ae_title.clone());
    thread::spawn(move || {
        if let Ok(Some(report)) = connection.receive() {
            let (status, event) = commitment(&report, Some(&syntax), &from);
            if let Ok(answer) = response(&report.command, status) {
                let _ = connection.send(report.context_id, &answer, None);
            }
            // after the answer: whoever waits for this result may exit on it
            let _ = events.send(event);
        }
        let _ = connection.association.release();
    });
    Ok(())
}

/// A reference to an object, as an item of the sequences that list objects.
pub(crate) fn reference(sop_class: &str, sop_instance: &str) -> Dataset {
    let uid = |tag, value: &str| DataElement::new(tag, VR::UI, PrimitiveValue::from(value));
    Dataset::from_element_iter([
        uid(tags::REFERENCED_SOP_CLASS_UID, sop_class),
        uid(tags::REFERENCED_SOP_INSTANCE_UID, sop_instance),
    ])
}

/// What has to be known about a file before connecting.
struct Header {
    sop_class: String,
    sop_instance: String,
    transfer_syntax: String,
    /// Where the data set starts.
    offset: u64,
}

fn read_header(path: &Path) -> Result<Header> {
    let mut file = BufReader::new(File::open(path)?);
    file.seek(SeekFrom::Start(128))?;
    let meta = FileMetaTable::from_reader(&mut file).context("not a DICOM file")?;
    Ok(Header {
        sop_class: meta.media_storage_sop_class_uid().to_owned(),
        sop_instance: meta.media_storage_sop_instance_uid().to_owned(),
        transfer_syntax: meta.transfer_syntax().to_owned(),
        offset: file.stream_position()?,
    })
}

/// Uncompressed files can be converted, so propose the file's own syntax first, then the others.
/// Compressed files go as they are or not at all.
fn proposal(header: &Header) -> Proposal {
    let own = header.transfer_syntax.as_str();
    let mut syntaxes = vec![own.to_owned()];
    if matches!(
        own,
        uids::EXPLICIT_VR_LITTLE_ENDIAN | uids::IMPLICIT_VR_LITTLE_ENDIAN
    ) {
        for other in [
            uids::EXPLICIT_VR_LITTLE_ENDIAN,
            uids::IMPLICIT_VR_LITTLE_ENDIAN,
        ] {
            if other != own {
                syntaxes.push(other.to_owned());
            }
        }
    }
    (header.sop_class.clone(), syntaxes)
}

/// The data set in the agreed transfer syntax: the file's own bytes when possible.
fn read_data_set(path: &Path, header: &Header, transfer_syntax: &str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    if transfer_syntax == header.transfer_syntax {
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(header.offset))?;
        file.read_to_end(&mut bytes)?;
    } else {
        let syntax = TransferSyntaxRegistry
            .get(transfer_syntax)
            .with_context(|| format!("unknown transfer syntax {transfer_syntax}"))?;
        open_file(path)?.write_dataset_with_ts(&mut bytes, syntax)?;
    }
    Ok(bytes)
}

/// The data set to send for a file, or why the peer cannot take it.
fn prepare(connection: &Client, path: &Path, header: &Header, context_id: u8) -> Result<Vec<u8>> {
    let (_, offered) = proposal(header);
    let context = connection
        .association
        .presentation_contexts()
        .iter()
        .find(|c| c.id == context_id && offered.contains(&c.transfer_syntax))
        .with_context(|| {
            format!(
                "the peer does not accept SOP class {} in transfer syntax {}",
                header.sop_class, header.transfer_syntax
            )
        })?;
    read_data_set(path, header, &context.transfer_syntax)
}

/// C-STORE: sends files over one association. Gives the DIMSE status of each file, or why it was
/// not sent, in the order of `files`. Fails as a whole only when there is no association.
pub fn store<P: AsRef<Path>>(calling: &str, peer: &Peer, files: &[P]) -> Result<Vec<Result<u16>>> {
    let headers: Vec<Result<Header>> = files.iter().map(|f| read_header(f.as_ref())).collect();
    let mut proposals: Vec<Proposal> = Vec::new();
    for proposal in headers.iter().flatten().map(proposal) {
        if !proposals.contains(&proposal) {
            proposals.push(proposal);
        }
    }
    if proposals.is_empty() {
        return Ok(headers.into_iter().map(|h| h.map(|_| 0)).collect());
    }
    let mut connection = Some(connect(calling, peer, &proposals)?);
    let mut results = Vec::with_capacity(files.len());
    for (path, header) in files.iter().zip(headers) {
        let send = || -> Result<u16> {
            let header = header?;
            let open = connection
                .as_mut()
                .context("not sent: the association was lost at an earlier file")?;
            let index = proposals.iter().position(|p| *p == proposal(&header));
            let index = index.context("this kind of file was not proposed")?;
            let context_id = (2 * index + 1) as u8; // as numbered by ClientAssociationOptions
            let data = prepare(open, path.as_ref(), &header, context_id)?;
            let command = request(
                Operation::CStore,
                open.next_message_id(),
                &header.sop_class,
                Some(&header.sop_instance),
            );
            match open.call(context_id, &command, Some(&data)) {
                Ok(answer) => u16_of(&answer.command, tags::STATUS),
                Err(error) => {
                    // A late answer would be taken for that of a later file, so stop here.
                    if let Some(lost) = connection.take() {
                        let _ = lost.association.abort();
                    }
                    Err(error)
                }
            }
        };
        results.push(send());
    }
    if let Some(connection) = connection {
        // every file has its own answer already, whatever happens to the goodbye
        let _ = connection.association.release();
    }
    Ok(results)
}

/// Whether a C-STORE status means that the peer has the object, perhaps with a warning.
pub fn is_stored(status: u16) -> bool {
    status == 0 || status >> 12 == 0xB
}
