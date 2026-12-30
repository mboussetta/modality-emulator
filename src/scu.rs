//! Outgoing services: what a modality asks of a RIS or PACS.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use dicom_dictionary_std::{tags, uids};
use dicom_encoding::transfer_syntax::TransferSyntaxIndex;
use dicom_object::{FileMetaTable, open_file};
use dicom_transfer_syntax_registry::TransferSyntaxRegistry;
use dicom_ul::association::client::{ClientAssociation, ClientAssociationOptions};

use crate::dimse::{Connection, Operation, request, u16_of};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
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
type Proposal = (String, Vec<String>);
type Client = Connection<ClientAssociation<TcpStream>, TcpStream>;

fn connect(calling: &str, peer: &Peer, proposals: &[Proposal]) -> Result<Client> {
    ensure!(
        proposals.len() <= MAX_CONTEXTS,
        "{} different kinds of file, but one association carries at most {MAX_CONTEXTS}",
        proposals.len()
    );
    let mut options = ClientAssociationOptions::new()
        .calling_ae_title(calling)
        .called_ae_title(peer.ae_title.as_str())
        .connection_timeout(CONNECT_TIMEOUT)
        .read_timeout(ANSWER_TIMEOUT)
        .write_timeout(ANSWER_TIMEOUT);
    for (sop_class, syntaxes) in proposals {
        options = options.with_presentation_context(sop_class.clone(), syntaxes.clone());
    }
    let mut association = options
        .establish((peer.host.as_str(), peer.port))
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

/// C-ECHO: checks that the peer answers.
pub fn echo(calling: &str, peer: &Peer) -> Result<()> {
    let proposal = (
        uids::VERIFICATION.to_owned(),
        vec![uids::IMPLICIT_VR_LITTLE_ENDIAN.to_owned()],
    );
    let mut connection = connect(calling, peer, &[proposal])?;
    let context_id = connection.association.presentation_contexts()[0].id;
    let id = connection.next_message_id();
    let command = request(Operation::CEcho, id, uids::VERIFICATION, None);
    let answer = connection.call(context_id, &command, None)?;
    // the peer has answered, whatever happens to the goodbye
    let _ = connection.association.release();
    let status = u16_of(&answer.command, tags::STATUS)?;
    ensure!(status == 0, "the peer answered with status {status:04X}H");
    Ok(())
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
