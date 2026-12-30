//! DIMSE messages (DICOM PS3.7): building commands, and moving messages over an association.

use std::collections::VecDeque;
use std::io::{self, Cursor, Read, Write};
use std::marker::PhantomData;
use std::net::TcpStream;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_dictionary_std::{tags, uids};
use dicom_encoding::transfer_syntax::{TransferSyntax, TransferSyntaxIndex};
use dicom_object::InMemDicomObject;
use dicom_parser::dataset::LazyDataToken;
use dicom_parser::dataset::lazy_read::LazyDataSetReader;
use dicom_transfer_syntax_registry::TransferSyntaxRegistry;
use dicom_transfer_syntax_registry::entries::IMPLICIT_VR_LITTLE_ENDIAN;
use dicom_ul::Pdu;
use dicom_ul::association::{CloseSocket, SyncAssociation};
use dicom_ul::pdu::{PDataValue, PDataValueType, PresentationContextNegotiated};
use rustls::StreamOwned;

pub type Dataset = InMemDicomObject;

/// Value of (0000,0800) Command Data Set Type for a message without a data set.
pub const NO_DATA_SET: u16 = 0x0101;
const HAS_DATA_SET: u16 = 0x0001;
/// Set in the command field of every response.
pub const RESPONSE: u16 = 0x8000;

/// Bytes around the data in a P-DATA PDU, counted in the peer's maximum length.
const PDV_HEADER: u32 = 6;
/// Requests to keep for later while waiting for an answer.
const MAX_EARLY: usize = 16;
const MAX_FRAGMENT: usize = 128 * 1024;
/// Largest data set to decode. Small items take up to a hundred times more memory than bytes.
const MAX_DATA: usize = 4 * 1024 * 1024;
/// No data set in use nests nearly this far.
const MAX_DEPTH: usize = 32;
/// The transfer syntaxes for data sets that are not images.
pub const UNCOMPRESSED: [&str; 2] = [
    uids::EXPLICIT_VR_LITTLE_ENDIAN,
    uids::IMPLICIT_VR_LITTLE_ENDIAN,
];
const MAX_COMMAND: usize = 64 * 1024;
/// Keeps a faulty or hostile peer from filling the memory.
// ponytail: objects are received in memory. Write them to disk as they come if larger ones matter.
const MAX_DATA_SET: usize = 512 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Operation {
    CStore = 0x0001,
    CGet = 0x0010,
    CFind = 0x0020,
    CMove = 0x0021,
    CEcho = 0x0030,
    NEventReport = 0x0100,
    NGet = 0x0110,
    NSet = 0x0120,
    NAction = 0x0130,
    NCreate = 0x0140,
    NDelete = 0x0150,
}

impl Operation {
    pub const ALL: [Operation; 11] = [
        Operation::CStore,
        Operation::CGet,
        Operation::CFind,
        Operation::CMove,
        Operation::CEcho,
        Operation::NEventReport,
        Operation::NGet,
        Operation::NSet,
        Operation::NAction,
        Operation::NCreate,
        Operation::NDelete,
    ];

    /// The operation of a request. `None` for responses, C-CANCEL and unknown commands.
    pub fn from_field(field: u16) -> Option<Self> {
        Self::ALL.into_iter().find(|op| *op as u16 == field)
    }
}

/// A received or outgoing message. The data set stays encoded in the transfer syntax of its
/// presentation context.
#[derive(Debug)]
pub struct Message {
    pub context_id: u8,
    pub command: Dataset,
    pub data: Option<Vec<u8>>,
}

fn us(tag: Tag, value: u16) -> DataElement<Dataset> {
    DataElement::new(tag, VR::US, PrimitiveValue::from(value))
}

fn ui(tag: Tag, value: &str) -> DataElement<Dataset> {
    DataElement::new(tag, VR::UI, PrimitiveValue::from(value))
}

/// Builds a request. Fields that only some operations have (such as Move Destination or
/// Action Type ID) are for the caller to add.
pub fn request(
    op: Operation,
    message_id: u16,
    sop_class: &str,
    sop_instance: Option<&str>,
) -> Dataset {
    use Operation::*;
    let (class_tag, instance_tag) = match op {
        NGet | NSet | NAction | NDelete => (
            tags::REQUESTED_SOP_CLASS_UID,
            tags::REQUESTED_SOP_INSTANCE_UID,
        ),
        CStore | CGet | CFind | CMove | CEcho | NEventReport | NCreate => (
            tags::AFFECTED_SOP_CLASS_UID,
            tags::AFFECTED_SOP_INSTANCE_UID,
        ),
    };
    let mut command = Dataset::new_empty();
    command.put(ui(class_tag, sop_class));
    command.put(us(tags::COMMAND_FIELD, op as u16));
    command.put(us(tags::MESSAGE_ID, message_id));
    if let Some(uid) = sop_instance {
        command.put(ui(instance_tag, uid));
    }
    if matches!(op, CStore | CFind | CGet | CMove) {
        command.put(us(tags::PRIORITY, 0)); // medium
    }
    command
}

/// Builds the response to a request, with the same operation, message ID and UIDs.
pub fn response(request: &Dataset, status: u16) -> Result<Dataset> {
    let mut command = Dataset::new_empty();
    for (from, to) in [
        (tags::REQUESTED_SOP_CLASS_UID, tags::AFFECTED_SOP_CLASS_UID),
        (tags::AFFECTED_SOP_CLASS_UID, tags::AFFECTED_SOP_CLASS_UID),
        (
            tags::REQUESTED_SOP_INSTANCE_UID,
            tags::AFFECTED_SOP_INSTANCE_UID,
        ),
        (
            tags::AFFECTED_SOP_INSTANCE_UID,
            tags::AFFECTED_SOP_INSTANCE_UID,
        ),
    ] {
        if let Ok(uid) = uid_of(request, from) {
            command.put(ui(to, &uid));
        }
    }
    command.put(us(tags::COMMAND_FIELD, command_field(request)? | RESPONSE));
    command.put(us(
        tags::MESSAGE_ID_BEING_RESPONDED_TO,
        u16_of(request, tags::MESSAGE_ID)?,
    ));
    command.put(us(tags::STATUS, status));
    for tag in [tags::EVENT_TYPE_ID, tags::ACTION_TYPE_ID] {
        if let Ok(id) = u16_of(request, tag) {
            command.put(us(tag, id));
        }
    }
    Ok(command)
}

pub fn u16_of(command: &Dataset, tag: Tag) -> Result<u16> {
    let element = command
        .get(tag)
        .with_context(|| format!("the command has no element {tag}"))?;
    element
        .to_int()
        .with_context(|| format!("command element {tag} is not a number"))
}

pub fn uid_of(command: &Dataset, tag: Tag) -> Result<String> {
    let element = command
        .get(tag)
        .with_context(|| format!("the command has no element {tag}"))?;
    let uid = element
        .to_str()
        .with_context(|| format!("command element {tag} is not a UID"))?;
    Ok(uid.trim_end_matches(['\0', ' ']).to_owned())
}

pub fn command_field(command: &Dataset) -> Result<u16> {
    u16_of(command, tags::COMMAND_FIELD)
}

/// Commands always use Implicit VR Little Endian, whatever the presentation context says.
fn encode_command(command: &Dataset, has_data: bool) -> Result<Vec<u8>> {
    let kind = if has_data { HAS_DATA_SET } else { NO_DATA_SET };
    let mut command = command.clone();
    command.put(us(tags::COMMAND_DATA_SET_TYPE, kind));
    // this constructor computes the group length
    let command = Dataset::command_from_element_iter(command);
    let mut bytes = Vec::new();
    command.write_dataset_with_ts(&mut bytes, &IMPLICIT_VR_LITTLE_ENDIAN.erased())?;
    Ok(bytes)
}

/// Commands are flat lists of short elements. The parser would allow any nesting and reserve any
/// length that a peer claims, either of which can end the process, so check both first.
fn decode_command(bytes: &[u8]) -> Result<Dataset> {
    let mut rest = bytes;
    while !rest.is_empty() {
        let header = rest.first_chunk::<8>().context("truncated command")?;
        let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        ensure!(
            header[..2] == [0, 0] && length <= rest.len() - 8,
            "malformed command"
        );
        rest = &rest[8 + length..];
    }
    let syntax = &IMPLICIT_VR_LITTLE_ENDIAN.erased();
    check_structure(bytes, syntax)?;
    Dataset::read_dataset_with_ts(bytes, syntax).context("unreadable command")
}

/// Why there is no association, without repeating what the peer sent, as the library's text does.
pub(crate) fn association_error(error: dicom_ul::association::Error) -> anyhow::Error {
    use dicom_ul::association::Error;
    use dicom_ul::pdu::ReadError;
    match error {
        Error::UnexpectedPdu { .. }
        | Error::UnknownPdu { .. }
        | Error::ReceivePdu {
            source: ReadError::InvalidPduVariable { .. },
            ..
        } => {
            anyhow!("the peer broke the association protocol")
        }
        Error::TlsNotSupported => anyhow!("the peer uses TLS: turn TLS on here too"),
        error => anyhow!(error).context("no association"),
    }
}

/// Encodes a data set that travels with a command.
pub fn encode_data(data: &Dataset, transfer_syntax: &str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    data.write_dataset_with_ts(&mut bytes, uncompressed(transfer_syntax)?)?;
    Ok(bytes)
}

/// Decodes a data set that came with a command. Not meant for images, which are kept as they are.
pub fn decode_data(bytes: &[u8], transfer_syntax: &str) -> Result<Dataset> {
    let syntax = uncompressed(transfer_syntax)?;
    ensure!(bytes.len() <= MAX_DATA, "the data set is too large");
    check_structure(bytes, syntax)?;
    let data = Dataset::read_dataset_with_ts(bytes, syntax).context("unreadable data set")?;
    // ponytail: the library reads only the first of several character sets. Decode the escape
    // sequences here if a RIS uses them; most send ISO_IR 192.
    let sets = data.get(tags::SPECIFIC_CHARACTER_SET);
    let several = sets.is_some_and(|sets| sets.value().multiplicity() > 1);
    ensure!(
        !several || !bytes.contains(&0x1B),
        "the text switches between character sets, which is not supported"
    );
    Ok(data)
}

fn uncompressed(transfer_syntax: &str) -> Result<&'static TransferSyntax> {
    ensure!(
        UNCOMPRESSED.contains(&transfer_syntax),
        "transfer syntax {transfer_syntax} is not supported here"
    );
    TransferSyntaxRegistry
        .get(transfer_syntax)
        .context("unknown transfer syntax")
}

/// The parser behind `decode_data` would follow any nesting and reserve any length that a peer
/// claims, either of which can end the process. This pass does neither. It also stops at a
/// delimiter that ends nothing, because the library panics on what follows one, and at a length
/// that splits a number, because the parser would then lose step with this pass.
fn check_structure(bytes: &[u8], syntax: &TransferSyntax) -> Result<()> {
    let mut reader = LazyDataSetReader::new_with_ts(Cursor::new(bytes), syntax)?;
    // open sequences and open items; the innermost of the two is an item when they are equal
    let (mut depth, mut items) = (0, 0);
    while let Some(token) = reader.advance() {
        // without the cause, which could quote the data
        let token = token.map_err(|_| anyhow!("malformed data set"))?;
        match &token {
            LazyDataToken::SequenceStart { .. } => depth += 1,
            LazyDataToken::ItemStart { .. } => items += 1,
            LazyDataToken::ItemEnd => {
                ensure!(items > 0 && items == depth, "malformed data set");
                items -= 1;
            }
            LazyDataToken::SequenceEnd => {
                ensure!(depth > items, "malformed data set");
                depth -= 1;
            }
            LazyDataToken::LazyValue { header, .. } => {
                let unit = match header.vr {
                    VR::SS | VR::US | VR::OW => 2,
                    VR::AT | VR::FL | VR::OF | VR::SL | VR::UL | VR::OL => 4,
                    VR::FD | VR::OD | VR::SV | VR::UV | VR::OV => 8,
                    _ => 1,
                };
                let length = header.len.get().context("malformed data set")?;
                ensure!(
                    length as usize <= bytes.len() && length % unit == 0,
                    "malformed data set"
                );
            }
            LazyDataToken::PixelSequenceStart => bail!("unexpected image in a data set"),
            _ => {}
        }
        ensure!(depth <= MAX_DEPTH, "the data set is nested too deeply");
        token.skip().map_err(|_| anyhow!("malformed data set"))?;
    }
    Ok(())
}

/// The most data that fits in one fragment for this peer. Fragments must have an even length.
fn fragment_length(peer_max_pdu: u32) -> Result<usize> {
    let length = (peer_max_pdu.saturating_sub(PDV_HEADER) & !1) as usize;
    ensure!(
        length > 0,
        "the peer accepts PDUs of {peer_max_pdu} bytes, which is too small to send anything"
    );
    Ok(length.min(MAX_FRAGMENT))
}

/// Cuts a command or data set into fragments; an empty one still needs a last fragment.
fn split(
    context_id: u8,
    value_type: PDataValueType,
    bytes: &[u8],
    length: usize,
) -> impl Iterator<Item = PDataValue> {
    let count = bytes.len().div_ceil(length).max(1);
    (0..count).map(move |i| PDataValue {
        presentation_context_id: context_id,
        value_type: value_type.clone(),
        is_last: i + 1 == count,
        data: bytes[i * length..bytes.len().min((i + 1) * length)].to_vec(),
    })
}

/// Puts one message together. `next` gives the following fragment, or `None` once the peer asks to
/// release the association, which it may only do between messages.
fn assemble(mut next: impl FnMut() -> Result<Option<PDataValue>>) -> Result<Option<Message>> {
    let Some(first) = next()? else {
        return Ok(None);
    };
    let context_id = first.presentation_context_id;
    let mut collect = |first: Option<PDataValue>, value_type: PDataValueType, limit: usize| {
        let mut bytes = Vec::new();
        let mut fragment = first;
        loop {
            let part = match fragment.take() {
                Some(part) => part,
                None => next()?.context("the peer released the association inside a message")?,
            };
            ensure!(
                part.value_type == value_type && part.presentation_context_id == context_id,
                "the peer sent message fragments out of order"
            );
            ensure!(
                bytes.len() + part.data.len() <= limit,
                "the peer sent a message larger than {limit} bytes"
            );
            bytes.extend_from_slice(&part.data);
            if part.is_last {
                return Ok(bytes);
            }
        }
    };
    let command = decode_command(&collect(Some(first), PDataValueType::Command, MAX_COMMAND)?)?;
    let data = match u16_of(&command, tags::COMMAND_DATA_SET_TYPE)? {
        NO_DATA_SET => None,
        _ => Some(collect(None, PDataValueType::Data, MAX_DATA_SET)?),
    };
    Ok(Some(Message {
        context_id,
        command,
        data,
    }))
}

/// A connection of the network, encrypted or not.
pub trait Socket: Read + Write + CloseSocket {
    fn tcp(&self) -> &TcpStream;
}

impl Socket for TcpStream {
    fn tcp(&self) -> &TcpStream {
        self
    }
}

impl<C> Socket for StreamOwned<C, TcpStream>
where
    StreamOwned<C, TcpStream>: Read + Write + CloseSocket,
{
    fn tcp(&self) -> &TcpStream {
        &self.sock
    }
}

/// An association, whoever has asked for it and whatever it runs over.
pub trait Association: Send {
    fn send(&mut self, pdu: &Pdu) -> Result<()>;
    fn receive(&mut self) -> Result<Pdu>;
    fn presentation_contexts(&self) -> &[PresentationContextNegotiated];
    fn peer_max_pdu_length(&self) -> u32;
    fn set_read_timeout(&mut self, timeout: Duration) -> io::Result<()>;
    fn release(self: Box<Self>) -> Result<()>;
    fn abort(self: Box<Self>) -> Result<()>;
}

/// The type of the socket has to be part of this one, for the library leaves it open.
struct Over<A, S>(A, PhantomData<fn() -> S>);

impl<A: SyncAssociation<S> + Send, S: Socket> Association for Over<A, S> {
    fn send(&mut self, pdu: &Pdu) -> Result<()> {
        Ok(SyncAssociation::send(&mut self.0, pdu)?)
    }

    fn receive(&mut self) -> Result<Pdu> {
        Ok(SyncAssociation::receive(&mut self.0)?)
    }

    fn presentation_contexts(&self) -> &[PresentationContextNegotiated] {
        self.0.presentation_contexts()
    }

    fn peer_max_pdu_length(&self) -> u32 {
        self.0.peer_max_pdu_length()
    }

    fn set_read_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        self.0.inner_stream().tcp().set_read_timeout(Some(timeout))
    }

    fn release(self: Box<Self>) -> Result<()> {
        Ok(SyncAssociation::release(self.0)?)
    }

    fn abort(self: Box<Self>) -> Result<()> {
        Ok(SyncAssociation::abort(self.0)?)
    }
}

/// Sends and receives whole messages over an association.
pub struct Connection {
    pub association: Box<dyn Association>,
    received: VecDeque<PDataValue>,
    /// Requests of the peer that came while waiting for an answer.
    early: VecDeque<Message>,
    last_message_id: u16,
}

impl Connection {
    pub fn new<S: Socket + 'static>(
        mut association: impl SyncAssociation<S> + Send + 'static,
    ) -> Self {
        // A message is several small writes; Nagle's algorithm would hold the later ones back.
        // Without this it is slow, but it works.
        let _ = association.inner_stream().tcp().set_nodelay(true);
        Connection {
            association: Box::new(Over(association, PhantomData)),
            received: VecDeque::new(),
            early: VecDeque::new(),
            last_message_id: 0,
        }
    }

    pub fn next_message_id(&mut self) -> u16 {
        self.last_message_id = self.last_message_id.checked_add(1).unwrap_or(1);
        self.last_message_id
    }

    pub fn send(&mut self, context_id: u8, command: &Dataset, data: Option<&[u8]>) -> Result<()> {
        let length = fragment_length(self.association.peer_max_pdu_length())?;
        let command = encode_command(command, data.is_some())?;
        let parts = [
            (PDataValueType::Command, Some(&command[..])),
            (PDataValueType::Data, data),
        ];
        for (value_type, bytes) in parts {
            let Some(bytes) = bytes else { continue };
            for fragment in split(context_id, value_type, bytes, length) {
                let pdu = Pdu::PData {
                    data: vec![fragment],
                };
                self.association.send(&pdu).context("could not send")?;
            }
        }
        Ok(())
    }

    /// The next message, or `None` once the peer asks to release the association.
    pub fn receive(&mut self) -> Result<Option<Message>> {
        match self.early.pop_front() {
            Some(message) => Ok(Some(message)),
            None => self.read(),
        }
    }

    /// Confirms the reports that came while waiting for an answer, for peers that count on it.
    pub(crate) fn confirm_reports(&mut self) -> Result<()> {
        while let Some(report) = self.early.pop_front() {
            self.send(report.context_id, &response(&report.command, 0)?, None)?;
        }
        Ok(())
    }

    fn read(&mut self) -> Result<Option<Message>> {
        let Connection {
            association,
            received,
            ..
        } = self;
        assemble(|| {
            loop {
                if let Some(fragment) = received.pop_front() {
                    return Ok(Some(fragment));
                }
                match association.receive().context("connection lost")? {
                    Pdu::PData { data } => received.extend(data),
                    Pdu::ReleaseRQ => return Ok(None),
                    Pdu::AbortRQ { source } => {
                        bail!("the peer aborted the association: {source:?}")
                    }
                    // without its content, which may be personal data
                    _ => bail!("the peer sent a PDU that does not belong here"),
                }
            }
        })
    }

    /// Sends a request and waits for its response.
    pub fn call(
        &mut self,
        context_id: u8,
        command: &Dataset,
        data: Option<&[u8]>,
    ) -> Result<Message> {
        self.send(context_id, command, data)?;
        self.answer_to(command)
    }

    /// Waits for the response to a request, or for the next one if the request has several.
    pub fn answer_to(&mut self, command: &Dataset) -> Result<Message> {
        let answer = loop {
            let message = self
                .read()?
                .context("the peer released the association instead of answering")?;
            if command_field(&message.command)? & RESPONSE != 0 {
                break message;
            }
            ensure!(self.early.len() < MAX_EARLY, "the peer does not answer");
            self.early.push_back(message);
        };
        let id = u16_of(&answer.command, tags::MESSAGE_ID_BEING_RESPONDED_TO)?;
        ensure!(
            command_field(&answer.command)? == command_field(command)? | RESPONSE
                && id == u16_of(command, tags::MESSAGE_ID)?,
            "the peer answered another request"
        );
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dicom_core::Tag;
    use dicom_dictionary_std::{tags, uids};

    fn text(command: &Dataset, tag: Tag) -> Option<String> {
        let element = command.get(tag)?;
        Some(element.to_str().unwrap().into_owned())
    }

    #[test]
    fn every_operation_survives_encoding() {
        for op in Operation::ALL {
            let sent = request(op, 7, uids::CT_IMAGE_STORAGE, Some("1.2.3"));
            let read = decode_command(&encode_command(&sent, false).unwrap()).unwrap();
            assert_eq!(command_field(&read).unwrap(), op as u16);
            assert_eq!(Operation::from_field(op as u16), Some(op));
            assert_eq!(u16_of(&read, tags::MESSAGE_ID).unwrap(), 7);
        }
        assert_eq!(Operation::from_field(0x0FFF), None);
    }

    /// PS3.7: these four name an existing instance, so they use the Requested UIDs.
    #[test]
    fn n_get_set_action_delete_use_the_requested_uids() {
        use Operation::*;
        for op in Operation::ALL {
            let command = request(op, 1, "1.2", Some("1.2.3"));
            let requested = matches!(op, NGet | NSet | NAction | NDelete);
            let (class, instance) = if requested {
                (
                    tags::REQUESTED_SOP_CLASS_UID,
                    tags::REQUESTED_SOP_INSTANCE_UID,
                )
            } else {
                (
                    tags::AFFECTED_SOP_CLASS_UID,
                    tags::AFFECTED_SOP_INSTANCE_UID,
                )
            };
            assert_eq!(text(&command, class).as_deref(), Some("1.2"), "{op:?}");
            assert_eq!(text(&command, instance).as_deref(), Some("1.2.3"), "{op:?}");
            let priority = matches!(op, CStore | CFind | CGet | CMove);
            assert_eq!(command.get(tags::PRIORITY).is_some(), priority, "{op:?}");
        }
    }

    #[test]
    fn response_answers_the_request_with_affected_uids() {
        let rq = request(Operation::NSet, 42, "1.2", Some("1.2.3"));
        let rsp = response(&rq, 0x0110).unwrap();
        assert_eq!(command_field(&rsp).unwrap(), 0x8120);
        assert_eq!(
            u16_of(&rsp, tags::MESSAGE_ID_BEING_RESPONDED_TO).unwrap(),
            42
        );
        assert_eq!(u16_of(&rsp, tags::STATUS).unwrap(), 0x0110);
        assert_eq!(
            text(&rsp, tags::AFFECTED_SOP_CLASS_UID).as_deref(),
            Some("1.2")
        );
        assert_eq!(
            text(&rsp, tags::AFFECTED_SOP_INSTANCE_UID).as_deref(),
            Some("1.2.3")
        );
        assert!(rsp.get(tags::MESSAGE_ID).is_none());
    }

    #[test]
    fn group_length_and_data_set_flag_are_set_when_encoding() {
        let bytes = encode_command(&request(Operation::CEcho, 1, "1.2", None), false).unwrap();
        let length = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        assert_eq!(length as usize, bytes.len() - 12);
        let without = decode_command(&bytes).unwrap();
        assert_eq!(
            u16_of(&without, tags::COMMAND_DATA_SET_TYPE).unwrap(),
            NO_DATA_SET
        );
        let bytes = encode_command(&request(Operation::CStore, 1, "1.2", None), true).unwrap();
        let with = decode_command(&bytes).unwrap();
        assert_ne!(
            u16_of(&with, tags::COMMAND_DATA_SET_TYPE).unwrap(),
            NO_DATA_SET
        );
    }

    #[test]
    fn fragments_fit_the_peer_and_have_an_even_length() {
        assert_eq!(fragment_length(16384).unwrap(), 16378);
        assert_eq!(fragment_length(16383).unwrap(), 16376);
        assert_eq!(fragment_length(u32::MAX).unwrap(), MAX_FRAGMENT);
        assert!(fragment_length(7).is_err());
    }

    #[test]
    fn a_message_is_rebuilt_from_any_fragmentation() {
        let command =
            encode_command(&request(Operation::CStore, 1, "1.2", Some("1.2.3")), true).unwrap();
        let data: Vec<u8> = (0..101).collect();
        let mut fragments = split(3, PDataValueType::Command, &command, 10).collect::<Vec<_>>();
        fragments.extend(split(3, PDataValueType::Data, &data, 4));
        let mut source = fragments.into_iter();
        let message = assemble(|| Ok(source.next())).unwrap().unwrap();
        assert_eq!(message.context_id, 3);
        assert_eq!(message.data.as_deref(), Some(&data[..]));
        assert_eq!(
            command_field(&message.command).unwrap(),
            Operation::CStore as u16
        );
        assert!(source.next().is_none());
    }

    #[test]
    fn broken_messages_are_errors_and_a_release_between_messages_is_not() {
        assert!(assemble(|| Ok(None)).unwrap().is_none());

        let command = encode_command(&request(Operation::CStore, 1, "1.2", None), true).unwrap();
        // the peer stops before sending the data set it announced
        let mut only_command = split(1, PDataValueType::Command, &command, 1000);
        assert!(assemble(|| Ok(only_command.next())).is_err());
        // data without a command
        let mut only_data = split(1, PDataValueType::Data, &[0; 4], 1000);
        assert!(assemble(|| Ok(only_data.next())).is_err());
        // the data set arrives on another presentation context
        let mut mixed: Vec<_> = split(1, PDataValueType::Command, &command, 1000).collect();
        mixed.extend(split(3, PDataValueType::Data, &[0; 4], 1000));
        let mut mixed = mixed.into_iter();
        assert!(assemble(|| Ok(mixed.next())).is_err());
    }

    #[test]
    fn an_empty_data_set_still_sends_a_last_fragment() {
        let fragments: Vec<_> = split(1, PDataValueType::Data, &[], 100).collect();
        assert_eq!(fragments.len(), 1);
        assert!(fragments[0].is_last);
    }

    /// The parser behind `decode_command` believes any length and nests without limit, either of
    /// which would end the process.
    #[test]
    fn hostile_commands_are_errors() {
        // an element that claims 4 GB
        let huge = [0, 0, 2, 0, 0xFE, 0xFF, 0xFF, 0xFF, b'1', 0];
        assert!(decode_command(&huge).is_err());
        // sequences within sequences
        let level = [
            0x08, 0, 0x40, 0x11, 0xFF, 0xFF, 0xFF, 0xFF, 0xFE, 0xFF, 0, 0xE0, 0xFF, 0xFF, 0xFF,
            0xFF,
        ];
        assert!(decode_command(&level.repeat(4000)).is_err());
        // an element cut short
        assert!(decode_command(&[0, 0, 2]).is_err());
    }

    /// The library reads whole numbers only, but moves on by the length that the element claims. A
    /// length in between would show the parser other elements than the check has seen.
    #[test]
    fn a_length_that_splits_a_number_cannot_hide_nesting() {
        let level = [
            0x08, 0, 0x40, 0x11, 0xFF, 0xFF, 0xFF, 0xFF, 0xFE, 0xFF, 0, 0xE0, 0xFF, 0xFF, 0xFF,
            0xFF,
        ];
        let hidden = level.repeat(3000);
        let length = (hidden.len() as u32).to_le_bytes();
        // an FD of 15 bytes, of which the parser reads 8
        let data = [
            &[0x18, 0, 0x87, 0x90, 15, 0, 0, 0][..],
            &[0; 8],
            &[9, 0, 1, 0, 7, 0, 0],
            &[0, 9, 0, 1, 0x10],
            &length,
            &hidden,
        ]
        .concat();
        assert!(decode_data(&data, uids::IMPLICIT_VR_LITTLE_ENDIAN).is_err());
        // a group length of 7 bytes, of which the parser reads 4
        let command = [
            &[0, 0, 0, 0, 7, 0, 0, 0][..],
            &[0; 4],
            &[9, 0, 1],
            &[0, 0, 1, 0x10],
            &length,
            &hidden,
        ]
        .concat();
        assert!(decode_command(&command).is_err());
        for (vr, unit) in [(*b"US", 2), (*b"AT", 4), (*b"FL", 4), (*b"FD", 8)] {
            let element = |length: u8| {
                let header = [9, 0, 1, 0x10, vr[0], vr[1], length, 0];
                [&header[..], &vec![0; length.into()]].concat()
            };
            let syntax = uids::EXPLICIT_VR_LITTLE_ENDIAN;
            assert!(decode_data(&element(2 * unit), syntax).is_ok());
            assert!(decode_data(&element(2 * unit - 1), syntax).is_err());
        }
    }

    /// Damages a data set at random places: any result will do, except a panic or a crash.
    /// Set DAMAGE_ROUNDS for a longer run.
    #[test]
    fn random_damage_is_never_a_crash() {
        let rounds = std::env::var("DAMAGE_ROUNDS").map_or(4_000, |n| n.parse().unwrap());
        let element = |tag, vr, value| DataElement::new(tag, vr, value);
        let nest = |inner: Vec<Dataset>| {
            let items = dicom_core::value::DataSetSequence::from(inner);
            Dataset::from_element_iter([
                element(tags::PATIENT_NAME, VR::PN, PrimitiveValue::from("A^B")),
                element(tags::ROWS, VR::US, PrimitiveValue::from(1_u16)),
                element(
                    tags::EVENT_ELAPSED_TIMES,
                    VR::DS,
                    PrimitiveValue::from("1.5"),
                ),
                element(
                    tags::RECOMMENDED_DISPLAY_FRAME_RATE_IN_FLOAT,
                    VR::FL,
                    1_f32.into(),
                ),
                DataElement::new(tags::REFERENCED_IMAGE_SEQUENCE, VR::SQ, items),
            ])
        };
        let data = nest(vec![nest(vec![nest(vec![]), nest(vec![])]), nest(vec![])]);
        let command = encode_command(&request(Operation::CEcho, 1, "1.2", None), false).unwrap();
        let mut state = 0x2545_F491_4F6C_DD1D_u64; // xorshift, the same in every run
        let mut random = |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % below as u64) as usize
        };
        for syntax in UNCOMPRESSED {
            let good = encode_data(&data, syntax).unwrap();
            assert!(decode_data(&good, syntax).is_ok());
            for _ in 0..rounds {
                for (bytes, is_command) in [(&good, false), (&command, true)] {
                    let mut bytes = bytes.clone();
                    for _ in 0..=random(4) {
                        let at = random(bytes.len());
                        // small values and those of delimiters do the most harm
                        let harmful = [0, 1, 7, 8, 0xFE, 0xFF, 0xE0, 0x0D, 0xDD, random(256) as u8];
                        bytes[at] = harmful[random(harmful.len())];
                    }
                    if is_command {
                        let _ = decode_command(&bytes);
                    } else {
                        let _ = decode_data(&bytes, syntax);
                    }
                }
            }
        }
    }

    /// Data sets from peers go through the same trusting parser as commands.
    #[test]
    fn hostile_data_sets_are_errors() {
        let syntax = uids::IMPLICIT_VR_LITTLE_ENDIAN;
        let undefined = [
            0x08, 0, 0x40, 0x11, 0xFF, 0xFF, 0xFF, 0xFF, 0xFE, 0xFF, 0, 0xE0, 0xFF, 0xFF, 0xFF,
            0xFF,
        ];
        assert!(decode_data(&undefined.repeat(4000), syntax).is_err());
        // the same with explicit lengths, from the inside out
        let mut nested: Vec<u8> = Vec::new();
        for _ in 0..4000 {
            let item = [
                &[0xFE, 0xFF, 0, 0xE0][..],
                &(nested.len() as u32).to_le_bytes(),
            ]
            .concat();
            let length = (nested.len() + 8) as u32;
            let sequence = [&[0x08, 0, 0x40, 0x11][..], &length.to_le_bytes(), &item].concat();
            nested = [sequence, nested].concat();
        }
        assert!(decode_data(&nested, syntax).is_err());
        // a patient name that claims 4 GB
        let huge = [0x10, 0, 0x10, 0, 0xFE, 0xFF, 0xFF, 0xFF, b'A', b'B'];
        assert!(decode_data(&huge, syntax).is_err());
        // delimiters without the item or sequence that they would end
        let item = [0xFE, 0xFF, 0, 0xE0, 0, 0, 0, 0];
        let item_end = [0xFE, 0xFF, 0x0D, 0xE0, 0, 0, 0, 0];
        let sequence_end = [0xFE, 0xFF, 0xDD, 0xE0, 0, 0, 0, 0];
        let sequence = [0x08, 0, 0x40, 0x11, 0xFF, 0xFF, 0xFF, 0xFF];
        for stray in [
            [item_end, item].concat(),
            [item_end, sequence_end].concat(),
            [sequence, item_end, item].concat(),
            [sequence, item_end, sequence_end, item].concat(),
        ] {
            assert!(decode_data(&stray, syntax).is_err(), "{stray:02X?}");
        }
        // this one the library ignores, so it only must not panic
        let _ = decode_data(&sequence_end.repeat(2), syntax);
        // many tiny items take far more memory than bytes
        assert!(decode_data(&vec![0; MAX_DATA + 1], syntax).is_err());
        // a compressed data set could expand without limit
        assert!(decode_data(&[], uids::DEFLATED_EXPLICIT_VR_LITTLE_ENDIAN).is_err());
    }

    /// The library reads only the first of several character sets, so it would garble the others.
    #[test]
    fn a_switch_of_character_set_is_an_error_instead_of_a_wrong_name() {
        let syntax = uids::EXPLICIT_VR_LITTLE_ENDIAN;
        let data = |name: &[u8]| {
            let set = br"\ISO 2022 IR 127";
            [
                &[8, 0, 5, 0, b'C', b'S', set.len() as u8, 0][..],
                set,
                &[0x10, 0, 0x10, 0, b'P', b'N', name.len() as u8, 0],
                name,
            ]
            .concat()
        };
        assert!(decode_data(&data(b"PLAIN^A "), syntax).is_ok());
        assert!(decode_data(&data(b"\x1b-G\xc8\xe8^A "), syntax).is_err());
    }
}
