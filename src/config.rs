//! The stations to emulate and the systems they talk to, kept in a file.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::modality::KINDS;
use crate::scu::Peer;
use crate::workflow::replace_file;

const FILE: &str = "config.toml";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    /// Where storage commitment results and objects are received.
    pub listen_port: u16,
    /// Ask for the exams of today only, instead of any date.
    pub today_only: bool,
    pub stations: Vec<Station>,
    pub peers: Vec<Remote>,
}

/// An emulated device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Station {
    pub modality: String,
    pub ae_title: String,
    /// Name of the peer that has its worklist, or empty.
    pub ris: String,
    /// Name of the peer that gets its objects, or empty.
    pub pacs: String,
    /// Make a report after the images, if this kind of device does.
    #[serde(default = "yes")]
    pub reports: bool,
    /// A DICOM file, or a folder of them, to send in place of what it would make. Or empty.
    #[serde(default)]
    pub templates: String,
}

fn yes() -> bool {
    true
}

/// A peer, with what the user has said about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remote {
    pub name: String,
    pub ae_title: String,
    pub host: String,
    pub port: u16,
    /// As a RIS: tell it when exams start and end.
    pub mpps: bool,
    /// As a RIS: tell it which objects the archive has.
    #[serde(default)]
    pub availability: bool,
    /// As a PACS: ask it to take charge of the objects.
    pub commitment: bool,
    /// It prints images.
    #[serde(default)]
    pub printer: bool,
    /// Anything else needs a confirmation before an exam is sent to it.
    pub test_system: bool,
}

impl Remote {
    pub fn new(name: &str) -> Self {
        Remote {
            name: name.into(),
            ae_title: name.into(),
            host: "127.0.0.1".into(),
            port: 11112,
            mpps: true,
            availability: false,
            commitment: true,
            printer: false,
            test_system: true,
        }
    }

    pub fn peer(&self) -> Peer {
        Peer {
            ae_title: self.ae_title.clone(),
            host: self.host.clone(),
            port: self.port,
        }
    }
}

impl Default for Config {
    /// One station of every kind, one RIS and one PACS.
    fn default() -> Self {
        let station = |modality: &str| Station {
            modality: modality.into(),
            ae_title: format!("SIM_{modality}"),
            ris: "RIS".into(),
            pacs: "PACS".into(),
            reports: true,
            templates: String::new(),
        };
        Config {
            listen_port: 11113,
            today_only: true,
            stations: KINDS.iter().map(|kind| station(kind.code)).collect(),
            peers: vec![Remote::new("RIS"), Remote::new("PACS")],
        }
    }
}

/// What DICOM allows, and accents and outer spaces left out because peers disagree about them.
fn check_ae_title(title: &str) -> Result<()> {
    let allowed = |c: char| c.is_ascii_graphic() && c != '\\' || c == ' ';
    ensure!(
        (1..=16).contains(&title.len()) && title.chars().all(allowed) && title.trim() == title,
        "{title:?} is not an AE title: 1 to 16 letters, digits or signs, no accents"
    );
    Ok(())
}

impl Config {
    /// `None` if nothing has been set up yet.
    pub fn load(dir: &Path) -> Result<Option<Self>> {
        let path = dir.join(FILE);
        let contents = match fs::read_to_string(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            contents => contents,
        };
        let config = contents.map_err(anyhow::Error::from).and_then(|contents| {
            let config: Config = toml::from_str(&contents)?;
            config.check()?;
            Ok(config)
        });
        config
            .map(Some)
            .with_context(|| format!("unreadable settings in {}", path.display()))
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        let path = dir.join(FILE);
        // somebody may want to repair a file that could not be read
        if Self::load(dir).is_err() {
            fs::rename(&path, path.with_added_extension("damaged"))?;
        }
        replace_file(&path, toml::to_string(self)?.as_bytes())
            .with_context(|| format!("cannot write {}", path.display()))
    }

    /// The peer with this name.
    pub fn peer(&self, name: &str) -> Option<&Remote> {
        self.peers.iter().find(|p| p.name == name)
    }

    /// Fails with what the user has to correct.
    pub fn check(&self) -> Result<()> {
        ensure!(self.listen_port != 0, "the listener needs a port");
        let mut names = HashSet::new();
        for peer in &self.peers {
            let name = &peer.name;
            ensure!(!name.trim().is_empty(), "a system needs a name");
            ensure!(names.insert(name), "two systems are called {name}");
            check_ae_title(&peer.ae_title)?;
            ensure!(!peer.host.trim().is_empty(), "{name} needs a host");
            ensure!(peer.port != 0, "{name} needs a port");
        }
        let mut titles = HashSet::new();
        for station in &self.stations {
            let title = &station.ae_title;
            check_ae_title(title)?;
            ensure!(titles.insert(title), "two stations are called {title}");
            ensure!(
                KINDS.iter().any(|kind| kind.code == station.modality),
                "{title} is of an unknown kind, {}",
                station.modality
            );
            for name in [&station.ris, &station.pacs] {
                ensure!(
                    name.is_empty() || self.peer(name).is_some(),
                    "{title} uses {name}, which does not exist"
                );
            }
        }
        Ok(())
    }
}

/// Where the application keeps its settings and exams. MODALITY_EMULATOR_DIR overrides it.
pub fn directory() -> Result<PathBuf> {
    let set = |name: &str| {
        env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if let Some(dir) = set("MODALITY_EMULATOR_DIR") {
        return Ok(dir);
    }
    let base = if cfg!(windows) {
        set("LOCALAPPDATA")
    } else {
        set("XDG_DATA_HOME").or_else(|| Some(env::home_dir()?.join(".local/share")))
    };
    let base = base.context("this user has no home directory")?;
    Ok(base.join("modality-emulator"))
}
