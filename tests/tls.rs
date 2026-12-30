//! Encrypted connections, who is trusted on them, and the user that a peer may ask for.
mod common;
use common::*;

use std::fs;
use std::net::TcpListener;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use dicom_object::open_file;
use dicom_ul::association::server::{AccessControl, ServerAssociationOptions};
use dicom_ul::pdu::{AssociationRJServiceUserReason, UserIdentity, UserIdentityType};
use modality_emulator::scp::{Event, Listener};
use modality_emulator::scu::{self, Peer, Secret};
use modality_emulator::tls::{self, Protection, Stranger};
use rcgen::{CertificateParams, Issuer, KeyPair};
use rustls::ServerConfig;
use rustls::crypto::ring;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::sign::{CertifiedKey, SingleCertAndKey};

fn secure(folder: &Path, protection: Protection) -> (Listener, Receiver<Event>) {
    let (sender, events) = channel();
    let config = tls::listener(protection, folder).unwrap();
    let stations = vec!["CT1".into()];
    let received = folder.join("received");
    let listener = Listener::start(("127.0.0.1", 0), stations, received, sender, config).unwrap();
    (listener, events)
}

fn over_tls(port: u16, folder: &Path) -> Peer {
    Peer {
        tls: Some(folder.into()),
        ..peer("CT1", port)
    }
}

/// The certificate that was refused.
fn stranger(peer: &Peer) -> Stranger {
    let error = scu::echo("RIS", peer).unwrap_err();
    let stranger = error.downcast_ref::<Stranger>();
    stranger.unwrap_or_else(|| panic!("{error:#}")).clone()
}

fn failure(peer: &Peer) -> String {
    format!("{:#}", scu::echo("RIS", peer).unwrap_err())
}

fn fail_event(events: &Receiver<Event>) -> String {
    match next(events) {
        Event::Failed { error, .. } => error,
        other => panic!("{other:?}"),
    }
}

/// Puts a certificate where one of the lists of who is trusted is read from.
fn add(folder: &Path, list: &str, pem: &str) {
    let list = folder.join(list);
    fs::create_dir_all(&list).unwrap();
    let count = fs::read_dir(&list).unwrap().count();
    fs::write(list.join(format!("{count}.pem")), pem).unwrap();
}

/// An authority, and what it signs for a name.
struct Authority(CertificateParams, KeyPair);

impl Authority {
    fn new() -> Self {
        let mut params = CertificateParams::new(vec![]).unwrap();
        params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        Authority(params, KeyPair::generate().unwrap())
    }

    fn pem(&self) -> String {
        self.0.self_signed(&self.1).unwrap().pem()
    }

    /// A folder whose own certificate is signed by this authority.
    fn sign(&self, name: &str, folder: &Path) {
        let key = KeyPair::generate().unwrap();
        let params = CertificateParams::new(vec![name.into()]).unwrap();
        let issuer = Issuer::from_params(&self.0, &self.1);
        let certificate = params.signed_by(&key, &issuer).unwrap();
        fs::write(folder.join("certificate.pem"), certificate.pem()).unwrap();
        fs::write(folder.join("key.pem"), key.serialize_pem()).unwrap();
    }
}

#[test]
fn an_unknown_certificate_is_refused_until_it_is_trusted() {
    let (here, there) = (dir("tls-here"), dir("tls-there"));
    let (listener, events) = secure(&there, Protection::Tls);
    let peer = over_tls(listener.port(), &here);

    let unknown = stranger(&peer);
    let shown = unknown.fingerprint();
    assert_eq!(shown.len(), 32 * 3 - 1, "{shown}");
    assert!(failure(&peer).contains(&shown));
    assert!(matches!(next(&events), Event::Failed { .. }));
    assert!(matches!(next(&events), Event::Failed { .. }));

    tls::trust(&here, &unknown).unwrap();
    scu::echo("RIS", &peer).unwrap();
    assert!(matches!(next(&events), Event::Echo { .. }));

    let sent = ct(&here, "2.25.1");
    let results = scu::store("PACS", &peer, &[&sent]).unwrap();
    assert_eq!(results[0].as_ref().unwrap().status, 0);
    let Event::Stored { path, .. } = next(&events) else {
        panic!()
    };
    assert_eq!(*open_file(&sent).unwrap(), *open_file(&path).unwrap());
}

#[test]
fn trusting_twice_leaves_one_certificate_and_a_new_one_is_refused_again() {
    let (here, there) = (dir("tls-twice"), dir("tls-changed"));
    let (first, _events) = secure(&there, Protection::Tls);
    let unknown = stranger(&over_tls(first.port(), &here));
    tls::trust(&here, &unknown).unwrap();
    tls::trust(&here, &unknown).unwrap();
    assert_eq!(fs::read_dir(here.join("trusted")).unwrap().count(), 1);

    fs::remove_file(there.join("certificate.pem")).unwrap();
    fs::remove_file(there.join("key.pem")).unwrap();
    let (second, _events) = secure(&there, Protection::Tls);
    let changed = stranger(&over_tls(second.port(), &here));
    assert_ne!(changed.fingerprint(), unknown.fingerprint());
}

#[test]
fn a_listener_for_known_systems_wants_their_certificate() {
    let (here, there) = (dir("mutual-here"), dir("mutual-there"));
    let error = tls::listener(Protection::KnownOnly, &there).unwrap_err();
    assert!(format!("{error:#}").contains("trusted"), "{error:#}");

    // it knows somebody, but not us
    let somebody = Authority::new();
    add(&there, "trusted", &somebody.pem());
    let (listener, events) = secure(&there, Protection::KnownOnly);
    let own = fs::read_to_string(there.join("certificate.pem")).unwrap();
    add(&here, "trusted", &own);
    let peer = over_tls(listener.port(), &here);
    let said = failure(&peer);
    let ours = here.join("certificate.pem");
    assert!(said.contains(ours.to_str().unwrap()), "{said}");
    let error = fail_event(&events);
    assert!(error.contains("SHA-256"), "{error}");
    drop(listener);

    add(&there, "trusted", &fs::read_to_string(&ours).unwrap());
    let (listener, events) = secure(&there, Protection::KnownOnly);
    let peer = over_tls(listener.port(), &here);
    scu::echo("RIS", &peer).unwrap();
    assert!(matches!(next(&events), Event::Echo { .. }));
}

#[test]
fn a_listener_takes_what_an_authority_has_signed_for_known() {
    let (here, there) = (dir("signed-here"), dir("signed-there"));
    let authority = Authority::new();
    authority.sign("modality.example", &here);
    add(&there, "authorities", &authority.pem());
    let (listener, _events) = secure(&there, Protection::KnownOnly);
    let own = fs::read_to_string(there.join("certificate.pem")).unwrap();
    add(&here, "trusted", &own);
    scu::echo("RIS", &over_tls(listener.port(), &here)).unwrap();
}

#[test]
fn an_authority_vouches_for_the_name_that_it_has_signed_only() {
    let authority = Authority::new();
    let here = dir("authority-here");
    add(&here, "authorities", &authority.pem());

    let good = dir("authority-good");
    authority.sign("127.0.0.1", &good);
    let (listener, _events) = secure(&good, Protection::Tls);
    scu::echo("RIS", &over_tls(listener.port(), &here)).unwrap();

    let other = dir("authority-other");
    authority.sign("pacs.example", &other);
    let (listener, _events) = secure(&other, Protection::Tls);
    let peer = over_tls(listener.port(), &here);
    let refused = stranger(&peer);
    assert!(failure(&peer).contains("pacs.example"));
    // the user may know better
    tls::trust(&here, &refused).unwrap();
    scu::echo("RIS", &peer).unwrap();
}

/// Whoever holds the key of one trusted device must not be able to pass for the others.
#[test]
fn a_trusted_device_is_no_authority() {
    let (here, there) = (dir("leaf-here"), dir("leaf-there"));
    let device = Authority::new();
    add(&here, "trusted", &device.pem());
    device.sign("127.0.0.1", &there);
    let (listener, _events) = secure(&there, Protection::Tls);
    stranger(&over_tls(listener.port(), &here));
}

/// The certificate is public. What counts is that the peer has its key.
#[test]
fn a_trusted_certificate_without_its_key_is_refused() {
    let (here, there) = (dir("stolen-here"), dir("stolen-there"));
    let _own = tls::listener(Protection::Tls, &there).unwrap();
    let pem = fs::read_to_string(there.join("certificate.pem")).unwrap();
    add(&here, "trusted", &pem);
    let certificate = CertificateDer::from_pem_slice(pem.as_bytes()).unwrap();
    let other = KeyPair::generate().unwrap().serialize_pem();
    let other = PrivateKeyDer::from_pem_slice(other.as_bytes()).unwrap();
    let key = ring::sign::any_supported_type(&other).unwrap();
    let stolen = CertifiedKey::new(vec![certificate], key);
    for versions in [&[&rustls::version::TLS12], &[&rustls::version::TLS13]] {
        #[expect(deprecated, reason = "only for its lack of post-quantum key exchange")]
        let provider = Arc::new(ring::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(versions)
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(SingleCertAndKey::from(stolen.clone())));
        let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = socket.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            ServerAssociationOptions::new()
                .accept_any()
                .with_abstract_syntax(dicom_dictionary_std::uids::VERIFICATION)
                .tls_config(config)
                .establish_tls(socket.accept().unwrap().0)
                .is_ok()
        });
        let said = failure(&over_tls(port, &here));
        assert!(said.contains("BadSignature"), "{said}");
        assert!(!server.join().unwrap());
    }
}

#[test]
fn plain_and_encrypted_do_not_mix_and_say_so() {
    let (here, there) = (dir("mix-tls-here"), dir("mix-tls-there"));
    let (listener, events) = secure(&there, Protection::Tls);
    let said = failure(&peer("CT1", listener.port()));
    assert!(said.contains("turn TLS on"), "{said}");
    fail_event(&events);

    let (listener, events) = common::listener(&there);
    let said = failure(&over_tls(listener.port(), &here));
    assert!(said.contains("has no TLS on this port"), "{said}");
    let error = fail_event(&events);
    assert!(error.contains("TLS"), "{error}");
}

#[test]
fn the_own_certificate_is_made_once_and_its_key_is_private() {
    let folder = dir("own");
    let _first = tls::listener(Protection::Tls, &folder).unwrap();
    let (certificate, key) = (folder.join("certificate.pem"), folder.join("key.pem"));
    let made = fs::read_to_string(&certificate).unwrap();
    assert!(!made.contains("PRIVATE"));
    let _again = tls::listener(Protection::Tls, &folder).unwrap();
    assert_eq!(fs::read_to_string(&certificate).unwrap(), made);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&key).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // what the user has put there is never replaced
    fs::remove_file(&certificate).unwrap();
    let error = tls::listener(Protection::Tls, &folder).unwrap_err();
    assert!(format!("{error:#}").contains("certificate.pem"));
    assert!(key.exists());
}

#[test]
fn many_connections_at_once_make_one_certificate() {
    let (here, there) = (dir("race-here"), dir("race-there"));
    let (listener, _events) = secure(&there, Protection::Tls);
    let own = fs::read_to_string(there.join("certificate.pem")).unwrap();
    add(&here, "trusted", &own);
    let peer = over_tls(listener.port(), &here);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| scu::echo("RIS", &peer).unwrap());
        }
    });
}

#[test]
fn a_file_that_is_no_certificate_is_named() {
    let (here, there) = (dir("junk-here"), dir("junk-there"));
    let (listener, _events) = secure(&there, Protection::Tls);
    for list in ["trusted", "authorities"] {
        fs::create_dir_all(here.join(list)).unwrap();
        let junk = here.join(list).join("notes.txt");
        fs::write(&junk, "not a certificate").unwrap();
        let said = failure(&over_tls(listener.port(), &here));
        assert!(said.contains("notes.txt"), "{said}");
        fs::remove_file(junk).unwrap();
    }
}

struct Guard(std::sync::mpsc::Sender<Option<UserIdentity>>);

impl AccessControl for Guard {
    fn check_access(
        &self,
        _this: &str,
        _calling: &str,
        _called: &str,
        identity: Option<&UserIdentity>,
    ) -> Result<(), AssociationRJServiceUserReason> {
        self.0.send(identity.cloned()).unwrap();
        Ok(())
    }
}

#[test]
fn the_user_and_password_reach_the_peer_and_no_message() {
    let socket = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = socket.local_addr().unwrap().port();
    let (sender, seen) = channel();
    std::thread::spawn(move || {
        for stream in socket.incoming() {
            let _ = ServerAssociationOptions::new()
                .ae_access_control(Guard(sender.clone()))
                .with_abstract_syntax(dicom_dictionary_std::uids::VERIFICATION)
                .establish(stream.unwrap());
        }
    });
    let mut peer = peer("PACS", port);
    let mut ask = |user: &str, password: &str| {
        peer.user = user.into();
        peer.password = Secret(password.into());
        assert!(!format!("{peer:?}").contains("s3cret"), "{peer:?}");
        // it goes away without an answer
        let said = failure(&peer);
        assert!(!said.contains("s3cret"), "{said}");
        seen.recv().unwrap()
    };
    assert!(ask("", "").is_none());
    let user = ask("émile", "").unwrap();
    assert_eq!(user.identity_type(), UserIdentityType::Username);
    assert_eq!(user.primary_field(), "émile".as_bytes());
    let user = ask("émile", "s3cret").unwrap();
    assert_eq!(user.identity_type(), UserIdentityType::UsernamePassword);
    assert_eq!(user.primary_field(), "émile".as_bytes());
    assert_eq!(user.secondary_field(), b"s3cret");
}

/// As a port scan or a health check does.
#[test]
fn whoever_hangs_up_early_frees_the_listener() {
    use std::io::Write;
    let folder = dir("tls-hang-up");
    for protection in [Protection::None, Protection::Tls] {
        let (listener, events) = secure(&folder, protection);
        let hello = [0x16, 3, 1, 2, 0, 1]; // the start of a TLS connection
        for start in [
            &hello[..0],
            &hello[..1],
            &hello,
            &[1],
            &[1, 0, 0, 0, 0, 9, 0],
        ] {
            let mut socket = std::net::TcpStream::connect(("127.0.0.1", listener.port())).unwrap();
            socket.write_all(start).unwrap();
            drop(socket);
            fail_event(&events);
        }
    }
}
