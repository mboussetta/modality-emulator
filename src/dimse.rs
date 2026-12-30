//! DIMSE messages (DICOM PS3.7): building commands, and moving messages over an association.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::marker::PhantomData;

use anyhow::{Context, Result, bail, ensure};
use dicom_core::{DataElement, PrimitiveValue, Tag, VR};
use dicom_dictionary_std::tags;
use dicom_object::InMemDicomObject;
use dicom_transfer_syntax_registry::entries::IMPLICIT_VR_LITTLE_ENDIAN;
use dicom_ul::Pdu;
use dicom_ul::association::{CloseSocket, SyncAssociation};
use dicom_ul::pdu::{PDataValue, PDataValueType};

pub type Dataset = InMemDicomObject;

/// Value of (0000,0800) Command Data Set Type for a message without a data set.
pub const NO_DATA_SET: u16 = 0x0101;
const HAS_DATA_SET: u16 = 0x0001;
/// Set in the command field of every response.
pub const RESPONSE: u16 = 0x8000;

/// Bytes around the data in a P-DATA PDU, counted in the peer's maximum length.
const PDV_HEADER: u32 = 6;
const MAX_FRAGMENT: usize = 128 * 1024;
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
    Dataset::read_dataset_with_ts(bytes, &IMPLICIT_VR_LITTLE_ENDIAN.erased())
        .context("unreadable command")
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

/// Sends and receives whole messages over an association.
pub struct Connection<A, S> {
    pub association: A,
    received: VecDeque<PDataValue>,
    last_message_id: u16,
    socket: PhantomData<S>,
}

impl<A, S> Connection<A, S>
where
    A: SyncAssociation<S>,
    S: Read + Write + CloseSocket,
{
    pub fn new(association: A) -> Self {
        Connection {
            association,
            received: VecDeque::new(),
            last_message_id: 0,
            socket: PhantomData,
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
                SyncAssociation::send(&mut self.association, &pdu).context("could not send")?;
            }
        }
        Ok(())
    }

    /// The next message, or `None` once the peer asks to release the association.
    pub fn receive(&mut self) -> Result<Option<Message>> {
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
                match SyncAssociation::receive(association).context("connection lost")? {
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
        let answer = self
            .receive()?
            .context("the peer released the association instead of answering")?;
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
}
