//! Encrypted connections (DICOM PS3.15, annex B): the certificate of this computer, and whose
//! certificates it accepts. All of it is in one folder:
//!
//! - `certificate.pem` and `key.pem`: its own, made when they are first needed. The user can put
//!   others there.
//! - `trusted/`: certificates of single systems, accepted as they are.
//! - `authorities/`: certificates of authorities. What they have signed is accepted: when this
//!   computer connects, for the name that it was signed for only.

use std::fmt::{self, Display};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, Result, ensure};
use chrono::Datelike;
use rcgen::{CertificateParams, DnType, ExtendedKeyUsagePurpose, KeyPair, KeyUsagePurpose};
use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{
    CryptoProvider, WebPkiSupportedAlgorithms, ring, verify_tls12_signature, verify_tls13_signature,
};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::server::{ParsedCertificate, WebPkiClientVerifier};
use rustls::{
    AlertDescription, CertificateError, ClientConfig, DigitallySignedStruct, DistinguishedName,
    OtherError, RootCertStore, ServerConfig, SignatureScheme,
};
use serde::{Deserialize, Serialize};

use crate::workflow::replace_file;

const CERTIFICATE: &str = "certificate.pem";
const KEY: &str = "key.pem";
const TRUSTED: &str = "trusted";
const AUTHORITIES: &str = "authorities";

/// How the listener protects its connections.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Protection {
    #[default]
    None,
    /// Encrypted, for everybody.
    Tls,
    /// Encrypted, for systems whose certificate is known.
    KnownOnly,
}

/// The certificate of a peer that nobody has said to trust.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stranger {
    certificate: Vec<u8>,
    reason: String,
}

impl Stranger {
    /// The SHA-256 of the certificate, written as other programs do.
    pub fn fingerprint(&self) -> String {
        let bytes = digest(&self.certificate);
        bytes.map(|b| format!("{b:02X}")).join(":")
    }
}

impl Display for Stranger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Stranger { reason, .. } = self;
        let fingerprint = self.fingerprint();
        write!(
            f,
            "its certificate is not trusted: {reason}. SHA-256 {fingerprint}"
        )
    }
}

impl std::error::Error for Stranger {}

fn digest(bytes: &[u8]) -> [u8; 32] {
    let digest = ::ring::digest::digest(&::ring::digest::SHA256, bytes);
    digest.as_ref().try_into().expect("SHA-256 has 32 bytes")
}

/// The certificate of this computer.
pub(crate) fn certificate(folder: &Path) -> PathBuf {
    folder.join(CERTIFICATE)
}

/// Accepts this certificate from now on, whatever is wrong with it.
pub fn trust(folder: &Path, stranger: &Stranger) -> Result<()> {
    let folder = folder.join(TRUSTED);
    let name = digest(&stranger.certificate).map(|b| format!("{b:02x}"));
    let path = folder.join(name.concat() + ".crt");
    let write = || -> Result<()> {
        fs::create_dir_all(&folder)?;
        replace_file(&path, &stranger.certificate)
    };
    write().with_context(|| format!("cannot write {}", path.display()))
}

/// The certificates in a folder, in any of the usual formats.
fn certificates(folder: &Path) -> Result<Vec<CertificateDer<'static>>> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries.with_context(|| format!("cannot read {}", folder.display()))?,
    };
    let mut found = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "part")
        {
            continue; // `replace_file` is writing it
        }
        let read = || -> Result<Vec<CertificateDer<'static>>> {
            let bytes = fs::read(&path)?;
            let mut read = CertificateDer::pem_slice_iter(&bytes).collect::<Result<Vec<_>, _>>()?;
            if read.is_empty() {
                read.push(bytes.into());
            }
            for certificate in &read {
                ParsedCertificate::try_from(certificate)?;
            }
            Ok(read)
        };
        found.extend(read().with_context(|| format!("no certificate in {}", path.display()))?);
    }
    Ok(found)
}

/// The certificate of this computer, followed by those that vouch for it, and its key.
fn own(folder: &Path) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> {
    /// Connections are made on several threads, but there must be one certificate only.
    static MAKING: Mutex<()> = Mutex::new(());
    let _guard = MAKING.lock().unwrap_or_else(PoisonError::into_inner);
    let (certificate, key) = (folder.join(CERTIFICATE), folder.join(KEY));
    if !certificate.exists() && !key.exists() {
        make(folder).with_context(|| format!("cannot make {}", certificate.display()))?;
    }
    let read = |path: &Path| fs::read(path).with_context(|| format!("no {}", path.display()));
    let (chain, secret) = (read(&certificate)?, read(&key)?);
    let chain = CertificateDer::pem_slice_iter(&chain).collect::<Result<Vec<_>, _>>();
    let chain = chain.ok().filter(|chain| !chain.is_empty());
    let chain = chain.with_context(|| format!("no certificate in {}", certificate.display()))?;
    let secret = PrivateKeyDer::from_pem_slice(&secret).ok();
    let secret = secret.with_context(|| {
        format!(
            "no key in {}: it has to be in PEM format, without a password",
            key.display()
        )
    })?;
    Ok((chain, secret))
}

/// A certificate that vouches for itself, for ten years.
fn make(folder: &Path) -> Result<()> {
    let mut params = CertificateParams::new(vec!["localhost".into(), "127.0.0.1".into()])?;
    let number = uuid::Uuid::new_v4().simple().to_string();
    let name = format!("DICOM Modality Emulator {}", &number[..8]);
    params.distinguished_name = rcgen::DistinguishedName::new();
    params.distinguished_name.push(DnType::CommonName, name);
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![
        ExtendedKeyUsagePurpose::ServerAuth,
        ExtendedKeyUsagePurpose::ClientAuth,
    ];
    let year = chrono::Utc::now().year();
    params.not_before = rcgen::date_time_ymd(year - 1, 1, 1); // the clock of a peer may be late
    params.not_after = rcgen::date_time_ymd(year + 10, 12, 31);
    let key = KeyPair::generate()?;
    let certificate = params.self_signed(&key)?;
    fs::create_dir_all(folder)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(folder.join(KEY))?;
    file.write_all(key.serialize_pem().as_bytes())?;
    file.sync_all()?;
    replace_file(&folder.join(CERTIFICATE), certificate.pem().as_bytes())
}

// ponytail: ring has no post-quantum algorithms, which imaging devices do not ask for. The other
// provider, aws-lc-rs, needs more tools to build for Windows; change to it once one does.
#[expect(deprecated)]
fn provider() -> Arc<CryptoProvider> {
    Arc::new(ring::default_provider())
}

/// Decides whose certificates are accepted.
#[derive(Debug)]
struct Doorkeeper {
    trusted: Vec<CertificateDer<'static>>,
    /// What authorities have signed, of servers and of clients.
    signed: Option<(Arc<WebPkiServerVerifier>, Arc<dyn ClientCertVerifier>)>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl Doorkeeper {
    fn read(folder: &Path) -> Result<Self> {
        let mut roots = RootCertStore::empty();
        for authority in certificates(&folder.join(AUTHORITIES))? {
            roots.add(authority)?;
        }
        let signed = if roots.is_empty() {
            None
        } else {
            let roots = Arc::new(roots);
            let servers =
                WebPkiServerVerifier::builder_with_provider(roots.clone(), provider()).build()?;
            let clients = WebPkiClientVerifier::builder_with_provider(roots, provider()).build()?;
            Some((servers, clients))
        };
        Ok(Doorkeeper {
            trusted: certificates(&folder.join(TRUSTED))?,
            signed,
            algorithms: provider().signature_verification_algorithms,
        })
    }

    fn knows_nobody(&self) -> bool {
        self.trusted.is_empty() && self.signed.is_none()
    }

    /// `signed` says whether an authority vouches for it. That the peer has the key that belongs
    /// to it is not checked here but by the signature, in every case.
    fn check(
        &self,
        certificate: &CertificateDer,
        signed: Result<(), rustls::Error>,
    ) -> Result<(), rustls::Error> {
        if self.trusted.iter().any(|t| t == certificate) {
            return Ok(());
        }
        signed.map_err(|error| {
            let reason = match error {
                rustls::Error::InvalidCertificate(CertificateError::UnknownIssuer) => {
                    "it is not known here".into()
                }
                // with names out of the certificate, which may have anything in them
                error => {
                    let error = error.to_string().replace(char::is_control, "?");
                    error.chars().take(300).collect()
                }
            };
            let certificate = certificate.to_vec();
            let stranger = Stranger {
                certificate,
                reason,
            };
            CertificateError::Other(OtherError(Arc::new(stranger))).into()
        })
    }
}

const NOBODY: rustls::Error = rustls::Error::InvalidCertificate(CertificateError::UnknownIssuer);

impl ServerCertVerifier for Doorkeeper {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        others: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let signed = self.signed.as_ref().ok_or(NOBODY).and_then(|(servers, _)| {
            servers.verify_server_cert(certificate, others, name, ocsp, now)
        });
        self.check(certificate, signed.map(drop))?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, certificate, signature, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, certificate, signature, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

impl ClientCertVerifier for Doorkeeper {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[] // devices need not guess which of their certificates is meant
    }

    fn verify_client_cert(
        &self,
        certificate: &CertificateDer<'_>,
        others: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        let signed = self.signed.as_ref().ok_or(NOBODY);
        let signed =
            signed.and_then(|(_, clients)| clients.verify_client_cert(certificate, others, now));
        self.check(certificate, signed.map(drop))?;
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, certificate, signature, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, certificate, signature, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

/// For a connection to a peer. Shows it the certificate of this computer if it asks.
pub(crate) fn client(folder: &Path) -> Result<ClientConfig> {
    let (chain, key) = own(folder)?;
    let doorkeeper = Arc::new(Doorkeeper::read(folder)?);
    let config = ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()?
        .dangerous() // for the certificates that the user trusts by themselves
        .with_custom_certificate_verifier(doorkeeper)
        .with_client_auth_cert(chain, key);
    config.with_context(|| {
        format!(
            "cannot use {} and {KEY}",
            folder.join(CERTIFICATE).display()
        )
    })
}

/// What the listener needs to protect its connections like this, if at all.
pub fn listener(protection: Protection, folder: &Path) -> Result<Option<Arc<ServerConfig>>> {
    let builder = ServerConfig::builder_with_provider(provider());
    let builder = builder.with_safe_default_protocol_versions()?;
    let builder = match protection {
        Protection::None => return Ok(None),
        Protection::Tls => builder.with_no_client_auth(),
        Protection::KnownOnly => {
            let doorkeeper = Doorkeeper::read(folder)?;
            ensure!(
                !doorkeeper.knows_nobody(),
                "no system is known yet: put their certificates in {}",
                folder.join(TRUSTED).display()
            );
            builder.with_client_cert_verifier(Arc::new(doorkeeper))
        }
    };
    let (chain, key) = own(folder)?;
    let config = builder.with_single_cert(chain, key);
    let own = folder.join(CERTIFICATE);
    let config = config.with_context(|| format!("cannot use {} and {KEY}", own.display()))?;
    Ok(Some(Arc::new(config)))
}

/// Finds an error of the TLS library among the causes. Those of the network may wrap one.
fn cause(error: &anyhow::Error) -> Option<&rustls::Error> {
    error.chain().find_map(|cause| {
        let wrapped = cause.downcast_ref::<io::Error>().and_then(|e| e.get_ref());
        let wrapped = wrapped.and_then(|e| e.downcast_ref());
        cause.downcast_ref().or(wrapped)
    })
}

/// Says what to do about an association that failed because of a certificate. A `Stranger` can be
/// taken out of the error again. `own` is the certificate of this computer.
pub(crate) fn explain(error: anyhow::Error, own: Option<&Path>) -> anyhow::Error {
    use AlertDescription as Alert;
    match cause(&error) {
        Some(rustls::Error::InvalidCertificate(CertificateError::Other(OtherError(other)))) => {
            match other.downcast_ref::<Stranger>() {
                Some(stranger) => stranger.clone().into(),
                None => error,
            }
        }
        Some(rustls::Error::AlertReceived(
            Alert::BadCertificate
            | Alert::CertificateRequired
            | Alert::CertificateUnknown
            | Alert::UnknownCA
            | Alert::AccessDenied
            | Alert::UnsupportedCertificate
            | Alert::CertificateExpired,
        )) => {
            let own = own.map(|own| format!(": give it {}", own.display()));
            error.context(format!(
                "the peer does not trust the certificate of this computer{}",
                own.unwrap_or_default()
            ))
        }
        // Some hang up without a word, and one without TLS may answer in its own way or not at all.
        None
        | Some(rustls::Error::InvalidMessage(_))
        | Some(rustls::Error::AlertReceived(
            Alert::HandshakeFailure | Alert::ProtocolVersion | Alert::InsufficientSecurity,
        )) if error.chain().any(|cause| {
            let cause = cause.downcast_ref::<dicom_ul::association::Error>();
            matches!(
                cause,
                Some(dicom_ul::association::Error::TlsHandshake { .. })
            )
        }) =>
        {
            error.context(
                "the peer has no TLS on this port, or only what is out of use: \
                 it needs TLS 1.3, or TLS 1.2 with ECDHE and AES-GCM",
            )
        }
        _ => error,
    }
}
