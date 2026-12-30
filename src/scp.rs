//! The listener: answers C-ECHO and receives C-STORE for the emulated stations.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, ensure};
use dicom_dictionary_std::{tags, uids};
use dicom_object::FileMetaTableBuilder;
use dicom_transfer_syntax_registry::TransferSyntaxRegistry;
use dicom_ul::Pdu;
use dicom_ul::association::Association;
use dicom_ul::association::server::{AccessControl, Negotiation, ServerAssociationOptions};
use dicom_ul::pdu::{
    AssociationRJServiceUserReason, PresentationContextNegotiated, PresentationContextResultReason,
    RequestorRoles, UserIdentity,
};
use rustls::ServerConfig;

use crate::dimse::{
    Connection, Message, Operation, RESPONSE, association_error, command_field, decode_data,
    response, u16_of, uid_of,
};
use crate::tls;

const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
// ponytail: the timeout is per read, so a hostile peer that trickles bytes keeps its place.
// Give the association setup a deadline if the listener ever faces an open network.
const MAX_CONNECTIONS: usize = 16;
const C_CANCEL: u16 = 0x0FFF;

const SUCCESS: u16 = 0x0000;
const PROCESSING_FAILURE: u16 = 0x0110;
const INVALID_INSTANCE: u16 = 0x0117;
const CLASS_NOT_SUPPORTED: u16 = 0x0122;
const UNRECOGNIZED_OPERATION: u16 = 0x0211;
const OUT_OF_RESOURCES: u16 = 0xA700;
const CANNOT_UNDERSTAND: u16 = 0xC000;

/// What happened on the listener. Carries no patient data, so it is safe to log.
#[derive(Debug)]
pub enum Event {
    Echo {
        from: String,
    },
    Stored {
        from: String,
        sop_instance: String,
        path: PathBuf,
    },
    /// The answer to a storage commitment request, by transaction UID.
    Commitment {
        from: String,
        transaction: String,
        /// SOP instance UIDs that the archive has taken charge of.
        committed: Vec<String>,
        /// Those it has not, with the DICOM failure reason.
        failed: Vec<(String, u16)>,
    },
    Failed {
        /// AE title of the peer, once it is known.
        from: Option<String>,
        error: String,
    },
}

/// Runs until dropped. Associations that are open at that moment end on their own.
pub struct Listener {
    address: SocketAddr,
    stopping: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    /// Listens for associations addressed to one of `ae_titles` and stores files in `dir`. With
    /// `tls`, which comes from `tls::listener`, encrypted ones only.
    pub fn start(
        address: impl ToSocketAddrs,
        ae_titles: Vec<String>,
        dir: PathBuf,
        events: Sender<Event>,
        tls: Option<Arc<ServerConfig>>,
    ) -> Result<Self> {
        fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
        let socket = TcpListener::bind(address).context("cannot listen")?;
        let address = socket.local_addr()?;
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = stopping.clone();
        let thread = thread::spawn(move || {
            // each connection holds a clone while it is open
            let shared = Arc::new((ae_titles, dir, tls));
            for stream in socket.incoming() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let events = events.clone();
                let fail = |error: String| {
                    // nobody may be listening to events any more; that is not a problem
                    let _ = events.send(Event::Failed { from: None, error });
                };
                let stream = match stream {
                    Ok(stream) => stream,
                    Err(error) => {
                        fail(format!("cannot accept a connection: {error}"));
                        // such as too many open files: do not spin
                        thread::sleep(Duration::from_millis(100));
                        continue;
                    }
                };
                if Arc::strong_count(&shared) > MAX_CONNECTIONS {
                    fail("too many open connections".into());
                    continue;
                }
                let shared = shared.clone();
                thread::spawn(move || {
                    let (ae_titles, dir, tls) = &*shared;
                    let mut from = None;
                    let accepted = accept(stream, ae_titles, tls.as_ref(), &mut from);
                    let served = accepted.and_then(|connection| {
                        serve(
                            connection,
                            from.as_deref().unwrap_or_default(),
                            dir,
                            &events,
                        )
                    });
                    if let Err(error) = served {
                        let error = format!("{error:#}");
                        let _ = events.send(Event::Failed { from, error });
                    }
                });
            }
        });
        Ok(Listener {
            address,
            stopping,
            thread: Some(thread),
        })
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        // wake the thread, which is waiting for a connection
        let mut address = self.address;
        if address.ip().is_unspecified() {
            address.set_ip(match address.ip() {
                IpAddr::V4(_) => Ipv4Addr::LOCALHOST.into(),
                IpAddr::V6(_) => Ipv6Addr::LOCALHOST.into(),
            });
        }
        let woken = TcpStream::connect_timeout(&address, Duration::from_secs(1)).is_ok();
        if let Some(thread) = self.thread.take()
            && woken
        {
            let _ = thread.join();
        }
    }
}

struct Stations<'a>(&'a [String]);

impl AccessControl for Stations<'_> {
    fn check_access(
        &self,
        _this: &str,
        _calling: &str,
        called: &str,
        _identity: Option<&UserIdentity>,
    ) -> Result<(), AssociationRJServiceUserReason> {
        if self.0.iter().any(|title| title == called.trim()) {
            Ok(())
        } else {
            Err(AssociationRJServiceUserReason::CalledAETitleNotRecognized)
        }
    }
}

/// The storage SOP classes of the DICOM dictionary, retired ones included, without the prefix that
/// they share. dicom-dictionary-std knows them but does not let its list be read.
const STORAGE_PREFIX: &str = "1.2.840.10008.5.1.4.1.1.";
const STORAGE_CLASSES: &[&str] = &[
    "1", "1.1", "1.1.1", "1.2", "1.2.1", "1.3", "1.3.1", "2", "2.1", "2.2", "2.3", "2.4", "2.5",
    "3", "3.1", "4", "4.1", "4.2", "4.3", "4.4", "5", "6", "6.1", "6.2", "6.3", "7", "7.1", "7.2",
    "7.3", "7.4", "8", "9", "9.1", "9.1.1", "9.1.2", "9.1.3", "9.1.4", "9.2.1", "9.3.1", "9.4.1",
    "9.4.2", "9.5.1", "9.6.1", "9.6.2", "9.7.1", "9.7.2", "9.7.3", "9.7.4", "9.8.1", "9.100.1",
    "9.100.2", "10", "11", "11.1", "11.2", "11.3", "11.4", "11.5", "11.6", "11.7", "11.8", "11.9",
    "11.10", "11.11", "11.12", "12.1", "12.1.1", "12.2", "12.2.1", "12.3", "13.1.1", "13.1.2",
    "13.1.3", "13.1.4", "13.1.5", "14.1", "14.2", "20", "30", "66", "66.1", "66.2", "66.3", "66.4",
    "66.5", "66.6", "66.7", "66.8", "67", "68.1", "68.2", "77.1", "77.1.1", "77.1.1.1", "77.1.2",
    "77.1.2.1", "77.1.3", "77.1.4", "77.1.4.1", "77.1.5.1", "77.1.5.2", "77.1.5.3", "77.1.5.4",
    "77.1.5.5", "77.1.5.6", "77.1.5.7", "77.1.5.8", "77.1.6", "77.1.7", "77.1.8", "77.1.9", "77.2",
    "78.1", "78.2", "78.3", "78.4", "78.5", "78.6", "78.7", "78.8", "79.1", "80.1", "81.1", "82.1",
    "88.1", "88.2", "88.3", "88.4", "88.11", "88.22", "88.33", "88.34", "88.35", "88.40", "88.50",
    "88.59", "88.65", "88.67", "88.68", "88.69", "88.70", "88.71", "88.72", "88.73", "88.74",
    "88.75", "88.76", "88.77", "90.1", "91.1", "104.1", "104.2", "104.3", "104.4", "104.5", "128",
    "128.1", "129", "130", "131", "200.1", "200.2", "200.3", "200.7", "200.8", "201.1", "481.1",
    "481.2", "481.3", "481.4", "481.5", "481.6", "481.7", "481.8", "481.9", "481.10", "481.11",
    "481.12", "481.13", "481.14", "481.15", "481.16", "481.17", "481.18", "481.19", "481.20",
    "481.21", "481.22", "481.23", "481.24", "481.25", "501.1", "501.2.1", "501.2.2", "501.3",
    "501.4", "501.5", "501.6", "601.1", "601.2", "601.3", "601.4", "601.5",
];

/// Those to propose where only 127 fit: without the trial ones and what hospitals seldom keep, such
/// as the newest of radiotherapy, scans of baggage and materials, and brain waves.
pub(crate) fn usual_storage_classes() -> impl Iterator<Item = String> {
    const GROUPS: [&str; 19] = [
        "9.5.", "9.6.", "9.7.", "9.8.", "9.100.", "68.", "78.", "79.", "80.", "81.", "82.",
        "88.74", "88.75", "200.", "201.", "501.", "601.", "66.6", "66.7",
    ];
    const OTHERS: [&str; 14] = [
        "8", "9", "9.1", "10", "11", "12.3", "66.8", "77.1", "77.2", "88.1", "88.2", "88.3",
        "88.4", "129",
    ];
    let new_radiotherapy = |class: &str| {
        class
            .strip_prefix("481.")
            .is_some_and(|number| number.len() > 1)
    };
    let usual = move |class: &&&str| {
        let seldom = GROUPS.iter().any(|group| class.starts_with(group));
        !seldom && !OTHERS.contains(class) && !new_radiotherapy(class)
    };
    let classes = STORAGE_CLASSES.iter().filter(usual);
    classes.map(|class| format!("{STORAGE_PREFIX}{class}"))
}

fn is_storage(sop_class: &str) -> bool {
    let class = sop_class.strip_prefix(STORAGE_PREFIX);
    class.is_some_and(|class| STORAGE_CLASSES.contains(&class))
}

/// Sets up the association. Gives `from` its AE title.
fn accept(
    stream: TcpStream,
    ae_titles: &[String],
    config: Option<&Arc<ServerConfig>>,
    from: &mut Option<String>,
) -> Result<Connection> {
    let mut options = ServerAssociationOptions::new()
        .ae_access_control(Stations(ae_titles))
        .read_timeout(IDLE_TIMEOUT)
        .write_timeout(IDLE_TIMEOUT)
        .with_negotiation(CommitmentProvider)
        .with_abstract_syntax(uids::STORAGE_COMMITMENT_PUSH_MODEL)
        .with_abstract_syntax(uids::VERIFICATION);
    for class in STORAGE_CLASSES {
        options = options.with_abstract_syntax(format!("{STORAGE_PREFIX}{class}"));
    }
    // files are kept as received, so any known transfer syntax will do
    for syntax in TransferSyntaxRegistry.iter() {
        options = options.with_transfer_syntax(syntax.uid());
    }
    let mut known = |association: &dyn Association| {
        let peer = association.peer_ae_title().trim();
        *from = Some(peer.replace(char::is_control, "?")); // it goes into logs
    };
    if let Some(config) = config {
        let options = options.tls_config(config.clone());
        let association = options.establish_tls(stream).map_err(association_error);
        let association = association.map_err(|error| tls::explain(error, None))?;
        known(&association);
        Ok(Connection::new(association))
    } else {
        let association = options.establish(stream).map_err(association_error)?;
        known(&association);
        Ok(Connection::new(association))
    }
}

fn serve(mut connection: Connection, peer: &str, dir: &Path, events: &Sender<Event>) -> Result<()> {
    let result = answer(&mut connection, peer, dir, events);
    if result.is_err() {
        // the connection may be gone already
        let _ = connection.association.abort();
    }
    result
}

fn answer(
    connection: &mut Connection,
    peer: &str,
    dir: &Path,
    events: &Sender<Event>,
) -> Result<()> {
    while let Some(message) = connection.receive()? {
        let field = command_field(&message.command)?;
        if field & RESPONSE != 0 || field == C_CANCEL {
            continue; // these get no answer
        }
        let contexts = connection.association.presentation_contexts();
        let context = contexts.iter().find(|c| {
            c.id == message.context_id && c.reason == PresentationContextResultReason::Acceptance
        });
        let (status, event) = match Operation::from_field(field) {
            Some(Operation::CEcho) => (SUCCESS, Event::Echo { from: peer.into() }),
            Some(Operation::CStore) => keep(&message, context, peer, dir),
            Some(Operation::NEventReport) => {
                commitment(&message, context.map(|c| c.transfer_syntax.as_str()), peer)
            }
            _ => (
                UNRECOGNIZED_OPERATION,
                Event::Failed {
                    from: Some(peer.into()),
                    error: format!("command {field:04X}H is not supported"),
                },
            ),
        };
        let answer = response(&message.command, status)?;
        if matches!(event, Event::Commitment { .. }) {
            // after the answer: whoever waits for this result may exit on it
            let sent = connection.send(message.context_id, &answer, None);
            let _ = events.send(event);
            sent?;
        } else {
            // before the answer: an object is there even if the peer never hears of it
            let _ = events.send(event);
            connection.send(message.context_id, &answer, None)?;
        }
    }
    connection
        .association
        .send(&Pdu::ReleaseRP)
        .context("could not confirm the release")
}

/// Stores the object of a C-STORE request. Gives the status to answer.
pub(crate) fn keep(
    message: &Message,
    context: Option<&PresentationContextNegotiated>,
    peer: &str,
    dir: &Path,
) -> (u16, Event) {
    match write_file(message, context, peer, dir) {
        Ok((sop_instance, path)) => (
            SUCCESS,
            Event::Stored {
                from: peer.into(),
                sop_instance,
                path,
            },
        ),
        Err((status, error)) => (
            status,
            Event::Failed {
                from: Some(peer.into()),
                error: format!("object refused: {error:#}"),
            },
        ),
    }
}

/// Lets an archive call back as the provider of storage commitment; some insist on being told so.
/// Not as its user: the emulator does not provide the service.
struct CommitmentProvider;

impl Negotiation for CommitmentProvider {
    fn negotiate_roles(&self, class: &str, _scu: bool, scp: bool) -> Option<RequestorRoles> {
        (class == uids::STORAGE_COMMITMENT_PUSH_MODEL).then_some(RequestorRoles { scu: false, scp })
    }
}

/// Reads an N-EVENT-REPORT of storage commitment. Gives the status to answer.
pub(crate) fn commitment(
    message: &Message,
    transfer_syntax: Option<&str>,
    peer: &str,
) -> (u16, Event) {
    let read = || -> Result<Event> {
        let class = uid_of(&message.command, tags::AFFECTED_SOP_CLASS_UID)?;
        ensure!(
            class == uids::STORAGE_COMMITMENT_PUSH_MODEL,
            "not about storage commitment"
        );
        let data = message.data.as_deref().context("no data set")?;
        let syntax = transfer_syntax.context("a presentation context that was refused")?;
        let data = decode_data(data, syntax)?;
        let objects = |tag| data.get(tag).and_then(|e| e.items()).unwrap_or_default();
        let instance = |object| uid_of(object, tags::REFERENCED_SOP_INSTANCE_UID);
        Ok(Event::Commitment {
            from: peer.into(),
            transaction: uid_of(&data, tags::TRANSACTION_UID)?,
            committed: objects(tags::REFERENCED_SOP_SEQUENCE)
                .iter()
                .map(instance)
                .collect::<Result<_>>()?,
            failed: objects(tags::FAILED_SOP_SEQUENCE)
                .iter()
                .map(|object| Ok((instance(object)?, u16_of(object, tags::FAILURE_REASON)?)))
                .collect::<Result<_>>()?,
        })
    };
    match read() {
        Ok(event) => (SUCCESS, event),
        Err(error) => {
            let error = format!("event report refused: {error:#}");
            let from = Some(peer.into());
            (PROCESSING_FAILURE, Event::Failed { from, error })
        }
    }
}

pub(crate) fn is_uid(uid: &str) -> bool {
    (1..=64).contains(&uid.len()) && uid.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        // "." and ".." are directories
        && uid.bytes().any(|b| b.is_ascii_digit())
}

fn write_file(
    message: &Message,
    context: Option<&PresentationContextNegotiated>,
    peer: &str,
    dir: &Path,
) -> Result<(String, PathBuf), (u16, anyhow::Error)> {
    let refuse = |status, reason| Err((status, anyhow!("{reason}")));
    let (Some(data), Some(context)) = (&message.data, context) else {
        return refuse(
            CANNOT_UNDERSTAND,
            "no data set, or a context that was refused",
        );
    };
    let sop_class = uid_of(&message.command, tags::AFFECTED_SOP_CLASS_UID).unwrap_or_default();
    if sop_class != context.abstract_syntax || !is_storage(&sop_class) {
        return refuse(CLASS_NOT_SUPPORTED, "not the SOP class that was negotiated");
    }
    let sop_instance =
        uid_of(&message.command, tags::AFFECTED_SOP_INSTANCE_UID).unwrap_or_default();
    if !is_uid(&sop_instance) {
        return refuse(INVALID_INSTANCE, "the SOP instance UID is not a UID");
    }
    // ponytail: an object that is sent again replaces the first one, even if it differs
    let path = dir.join(format!("{sop_instance}.dcm"));
    let write = || -> Result<()> {
        // Written under a name of its own, then renamed: a file that is there is complete.
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let partial = dir.join(format!("{sop_instance}.{number}.part"));
        let meta = FileMetaTableBuilder::new()
            .media_storage_sop_class_uid(&sop_class)
            .media_storage_sop_instance_uid(&sop_instance)
            .transfer_syntax(context.transfer_syntax.as_str())
            .source_application_entity_title(peer)
            .build()?;
        let result = (|| -> Result<()> {
            let mut file = BufWriter::new(File::create(&partial)?);
            file.write_all(&[0; 128])?;
            file.write_all(b"DICM")?;
            meta.write(&mut file)?;
            file.write_all(data)?;
            file.flush()?;
            drop(file); // Windows does not rename open files
            fs::rename(&partial, &path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&partial);
        }
        result
    };
    write().map_err(|error| (OUT_OF_RESOURCES, error))?;
    Ok((sop_instance, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_classes_are_accepted_and_other_services_are_not() {
        assert!(is_storage(uids::CT_IMAGE_STORAGE));
        assert!(is_storage(uids::TWELVE_LEAD_ECG_WAVEFORM_STORAGE));
        assert!(is_storage(uids::X_RAY_RADIATION_DOSE_SR_STORAGE));
        assert!(!is_storage(uids::STORAGE_COMMITMENT_PUSH_MODEL));
        assert!(!is_storage(uids::MODALITY_WORKLIST_INFORMATION_MODEL_FIND));
    }

    /// One of the 128 presentation contexts is for the retrieval itself.
    #[test]
    fn the_usual_classes_fit_in_one_association() {
        let usual: Vec<String> = usual_storage_classes().collect();
        assert!((120..=127).contains(&usual.len()), "{}", usual.len());
        for class in [
            uids::CT_IMAGE_STORAGE,
            uids::RT_PLAN_STORAGE,
            uids::RT_IMAGE_STORAGE,
            uids::CARDIAC_ELECTROPHYSIOLOGY_WAVEFORM_STORAGE,
            uids::OPHTHALMIC_TOMOGRAPHY_IMAGE_STORAGE,
            uids::ENCAPSULATED_PDF_STORAGE,
            uids::X_RAY_RADIATION_DOSE_SR_STORAGE,
        ] {
            assert!(usual.iter().any(|c| c == class), "{class}");
        }
    }

    #[test]
    fn only_uids_become_file_names() {
        assert!(is_uid("1.2.840.10008"));
        for bad in ["", ".", "..", "../1", "1/2", "1\\2", "C:1", &"1".repeat(65)] {
            assert!(!is_uid(bad), "{bad}");
        }
    }
}
