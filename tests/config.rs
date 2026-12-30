//! Stations and peers, and the file they are kept in.
mod common;
use common::dir;

use modality_emulator::compress::Compression;
use modality_emulator::config::{self, Config};
use modality_emulator::scu::Secret;
use modality_emulator::tls::Protection;

#[test]
fn there_is_a_station_of_every_kind_to_begin_with() {
    let config = Config::default();
    let kinds: Vec<&str> = config
        .stations
        .iter()
        .map(|s| s.modality.as_str())
        .collect();
    assert_eq!(
        kinds,
        [
            "CT", "MR", "CR", "DX", "MG", "IO", "PX", "RF", "XA", "US", "IVUS", "ECG", "EPS", "HD",
            "NM", "PT", "ES", "XC", "OP", "OPT", "OT", "DOC"
        ]
    );
    assert!(
        config
            .stations
            .iter()
            .all(|s| s.reports && s.templates.is_empty())
    );
    config.check().unwrap();
    assert!(config.peers.iter().all(|p| p.test_system));
    let station = &config.stations[0];
    assert!(config.peer(&station.ris).is_some() && config.peer(&station.pacs).is_some());
}

#[test]
fn settings_survive_a_restart() {
    let dir = dir("config-restart");
    assert_eq!(Config::load(&dir).unwrap(), None);
    let mut config = Config::default();
    config.peers[1].host = "pacs.example".into();
    config.peers[1].test_system = false;
    config.stations[0].pacs.clear();
    config.save(&dir).unwrap();
    assert_eq!(Config::load(&dir).unwrap(), Some(config));
}

#[test]
fn a_damaged_file_is_an_error_and_is_kept() {
    let dir = dir("config-damaged");
    std::fs::write(dir.join("config.toml"), "stations = 7").unwrap();
    Config::load(&dir).unwrap_err();
    // new settings must not wipe out what may still be repaired by hand
    Config::default().save(&dir).unwrap();
    let kept = std::fs::read_to_string(dir.join("config.toml.damaged")).unwrap();
    assert_eq!(kept, "stations = 7");
}

/// The text of the error is shown and may be copied to others.
#[test]
fn an_error_in_the_settings_does_not_show_the_password() {
    let dir = dir("config-typo");
    for (line, contents) in [
        (2, "listen_port = 1\npassword = S3CRET\n"),
        (1, "listen_port = \"S3CRET\"\n"),
    ] {
        std::fs::write(dir.join("config.toml"), contents).unwrap();
        let error = Config::load(&dir).unwrap_err();
        let said = format!("{error:#} {error:?}");
        assert!(!said.contains("S3CRET"), "{said}");
        assert!(said.contains(&format!("line {line}")), "{said}");
    }
}

#[test]
fn settings_that_cannot_work_are_refused() {
    let refused = |what: &str, change: fn(&mut Config)| {
        let mut config = Config::default();
        change(&mut config);
        assert!(config.check().is_err(), "{what}");
    };
    refused("no AE title", |c| c.stations[0].ae_title.clear());
    refused("long AE title", |c| c.stations[0].ae_title = "A".repeat(17));
    refused("backslash", |c| c.peers[0].ae_title = "A\\B".into());
    refused("outer space", |c| c.peers[0].ae_title = " A".into());
    refused("accent", |c| c.stations[0].ae_title = "ÉCHO".into());
    refused("same AE title twice", |c| {
        c.stations[1].ae_title = c.stations[0].ae_title.clone();
    });
    refused("same name twice", |c| {
        c.peers[1].name = c.peers[0].name.clone()
    });
    refused("no name", |c| c.peers[0].name.clear());
    refused("no host", |c| c.peers[0].host = " ".into());
    refused("no port", |c| c.peers[0].port = 0);
    refused("no listener port", |c| c.listen_port = 0);
    refused("unknown peer", |c| c.stations[0].ris = "gone".into());
    refused("password without a user", |c| {
        c.peers[0].password = Secret("secret".into());
    });
    refused("unknown kind", |c| c.stations[0].modality = "??".into());
}

/// Settings of before there were reports and templates.
#[test]
fn older_settings_can_still_be_read() {
    let dir = dir("config-older");
    let mut config = Config::default();
    config.save(&dir).unwrap();
    let path = dir.join("config.toml");
    let contents = std::fs::read_to_string(&path).unwrap();
    let new = |line: &&str| !line.starts_with("reports") && !line.starts_with("templates");
    let older: Vec<_> = contents.lines().filter(new).collect();
    assert!(older.len() < contents.lines().count());
    std::fs::write(&path, older.join("\n")).unwrap();
    config = Config::load(&dir).unwrap().unwrap();
    assert_eq!(config, Config::default());
}

/// Settings of an earlier version do not have the services that came later.
#[test]
fn settings_of_an_earlier_version_can_be_read() {
    let dir = dir("config-earlier");
    Config::default().save(&dir).unwrap();
    let path = dir.join("config.toml");
    let written = std::fs::read_to_string(&path).unwrap();
    let earlier = written.lines().filter(|line| {
        ![
            "availability",
            "printer",
            "reports",
            "templates",
            "protection",
            "tls",
            "user",
            "password",
            "compression",
        ]
        .iter()
        .any(|name| line.starts_with(name))
    });
    std::fs::write(&path, earlier.collect::<Vec<_>>().join("\n")).unwrap();
    let config = Config::load(&dir).unwrap().unwrap();
    assert_eq!(config, Config::default());
    assert!(config.peers.iter().all(|p| !p.availability && !p.printer));
}

/// The file has a password.
#[cfg(unix)]
#[test]
fn only_the_user_can_read_the_settings() {
    use std::os::unix::fs::PermissionsExt;
    let dir = dir("config-private");
    let mut config = Config::default();
    config.peers[1].tls = true;
    config.peers[1].user = "somebody".into();
    config.peers[1].password = Secret("S3CRET".into());
    config.peers[1].compression = Some(Compression::Jpeg2000);
    config.protection = Protection::KnownOnly;
    config.save(&dir).unwrap();
    let mode = std::fs::metadata(dir.join("config.toml"))
        .unwrap()
        .permissions();
    assert_eq!(mode.mode() & 0o777, 0o600);
    assert!(!format!("{config:?}").contains("S3CRET"));
    assert_eq!(Config::load(&dir).unwrap(), Some(config));
}

/// The exams and what an archive sent are in it.
#[cfg(unix)]
#[test]
fn other_accounts_cannot_look_into_the_new_folder() {
    use std::os::unix::fs::PermissionsExt;
    let folder = dir("config-folder").join("new");
    config::create(&folder).unwrap();
    config::create(&folder).unwrap(); // at the next start it is there
    let mode = std::fs::metadata(&folder).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}
