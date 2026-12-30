//! The command-line program itself, against a fake hospital.
mod common;
use common::*;

use std::path::Path;
use std::process::{Command, Output};

use dicom_core::{DataElement, PrimitiveValue, VR};
use dicom_dictionary_std::tags;
use modality_emulator::dimse::{Operation, response};
use modality_emulator::scp::{Event, Listener};
use modality_emulator::scu;
use modality_emulator::tls::{self, Protection};

fn run(dir: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_modality-emulator-cli"))
        .args(arguments)
        .current_dir(dir)
        .output()
        .unwrap()
}

/// What it wrote, once it is known to have worked and to say nothing about the patient.
fn done(output: &Output) -> String {
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{text}{errors}");
    for secret in ["SECRET", "SIM-000", "19800101"] {
        assert!(!text.contains(secret) && !errors.contains(secret), "{text}");
    }
    text
}

#[test]
fn an_exam_uses_every_service_it_is_told_to() {
    let (port, seen) = hospital(Hospital::default());
    let dir = dir("cli-exam");
    let peer = format!("PACS@127.0.0.1:{port}");
    #[rustfmt::skip]
    let arguments = [
        "exam", "--station", "CT1", "--images", "2", "--worklist", &peer, "--mpps", &peer,
        "--store", &peer, "--notify", &peer, "--print", &peer, "--export", "disc",
    ];
    let text = done(&run(&dir, &arguments));
    for line in [
        "stored: 3 of 3",
        "told of: 3",
        "printed: 2 images, films: 1",
        "exported: disc",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    assert!(dir.join("disc/DICOMDIR").is_file());
    let seen = operations(&seen);
    assert_eq!(seen.last(), Some(&(Operation::NCreate as u16)), "{seen:?}");
    // the folder is there now, so the RIS does not hear of a second exam
    assert_eq!(run(&dir, &arguments).status.code(), Some(2));
}

#[test]
fn studies_are_listed_and_copied() {
    let (port, _seen) = hospital(Hospital::default());
    let dir = dir("cli-get");
    let peer = format!("PACS@127.0.0.1:{port}");
    let text = done(&run(&dir, &["query", &peer, "--patient-id", "SIM-0001"]));
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3, "{text}");
    assert_eq!(lines[1], "20190102\tCT\\SR\tOLD1\t1\t2.25.901");
    let text = done(&run(&dir, &["get", &peer, "--study", "2.25.901"]));
    assert!(text.contains("received: 1 of 1"), "{text}");
    assert!(dir.join("received/2.25.5.dcm").is_file());
}

/// What the RIS or a printer says is no reason for the archive not to take charge.
#[test]
fn a_step_that_fails_does_not_keep_the_others_from_their_part() {
    let (ris, _seen) = hospital(Hospital {
        status: |field| {
            if field == Operation::NCreate as u16 {
                0x0110
            } else {
                0
            }
        },
        ..Hospital::default()
    });
    let (pacs, _seen) = hospital(Hospital::default());
    let dir = dir("cli-failures");
    let ris = format!("RIS@127.0.0.1:{ris}");
    let pacs = format!("PACS@127.0.0.1:{pacs}");
    #[rustfmt::skip]
    let arguments = [
        "exam", "--station", "CT1", "--images", "1", "--worklist", &ris, "--store", &pacs,
        "--print", "NOBODY@127.0.0.1:1", "--notify", &ris, "--commit", &pacs, "--timeout", "10",
    ];
    let output = run(&dir, &arguments);
    let text = String::from_utf8_lossy(&output.stdout);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{text}{errors}");
    assert!(text.contains("committed: 2 of 2"), "{text}{errors}");
    for said in ["0110H", "printing"] {
        assert!(errors.contains(said), "{said}: {errors}");
    }
}

/// The archive's own count is not proof: it may have another computer under this AE title.
#[test]
fn a_move_counts_what_has_arrived() {
    let dir = dir("cli-move");
    let free = std::net::TcpListener::bind(("0.0.0.0", 0)).unwrap();
    let listen = free.local_addr().unwrap().port();
    drop(free);
    let from = dir.join("from");
    std::fs::create_dir(&from).unwrap();
    let object = ct(&from, "2.25.5");
    let port = fake_peer(move |command, data| {
        let study = text(&data.unwrap(), tags::STUDY_INSTANCE_UID);
        if study == "2.25.901" {
            let here = peer("CT1", listen);
            scu::store("PACS", &here, std::slice::from_ref(&object)).unwrap();
        }
        let mut answer = response(command, 0).unwrap();
        let count = PrimitiveValue::from(1_u16);
        let tag = tags::NUMBER_OF_COMPLETED_SUBOPERATIONS;
        answer.put(DataElement::new(tag, VR::US, count));
        vec![(answer, None)]
    });
    let (archive, listen) = (format!("PACS@127.0.0.1:{port}"), listen.to_string());
    #[rustfmt::skip]
    let arguments = |study| [
        "move", archive.as_str(), "--study", study, "--listen", &listen, "--station", "CT1",
    ];
    let text = done(&run(&dir, &arguments("2.25.901")));
    assert!(text.contains("received: 1 of 1"), "{text}");
    assert!(dir.join("received/2.25.5.dcm").is_file());
    let output = run(&dir, &arguments("2.25.902"));
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    assert!(errors.contains("did not arrive here"), "{errors}");
}

#[test]
fn files_are_stored_and_printed() {
    let (port, _seen) = hospital(Hospital::default());
    let dir = dir("cli-files");
    let file = ct(&dir, "2.25.5").display().to_string();
    let peer = format!("PACS@127.0.0.1:{port}");
    let text = done(&run(&dir, &["store", &peer, &file]));
    assert!(text.contains("stored, 0000H"), "{text}");
    let text = done(&run(&dir, &["print", &peer, &file]));
    assert_eq!(text, "printed: 1 images, films: 1\n");
}

/// Runs it with its own folder for settings and certificates, and with a password.
fn run_as_somebody(dir: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_modality-emulator-cli"))
        .args(arguments)
        .current_dir(dir)
        .env("MODALITY_EMULATOR_DIR", dir.join("settings"))
        .env("MODALITY_EMULATOR_PASSWORD", "S3CRET")
        .output()
        .unwrap()
}

#[test]
fn a_certificate_is_trusted_before_files_go_over_tls() {
    let dir = dir("cli-tls");
    let own = tls::listener(Protection::Tls, &dir.join("there")).unwrap();
    let (sender, events) = std::sync::mpsc::channel();
    let to = dir.join("stored");
    let titles = vec!["PACS".into()];
    let archive = Listener::start(("127.0.0.1", 0), titles, to.clone(), sender, own).unwrap();
    let file = ct(&dir, "2.25.5").display().to_string();
    let peer = format!("PACS@127.0.0.1:{}/tls", archive.port());
    #[rustfmt::skip]
    let arguments = ["store", &peer, &file, "--compress", "jpeg-2000", "--user", "somebody"];

    let output = run_as_somebody(&dir, &arguments);
    assert_eq!(output.status.code(), Some(1));
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(errors.contains("SHA-256"), "{errors}");
    let shown = done(&run_as_somebody(&dir, &["trust", &peer]));
    let fingerprint = shown.lines().next().unwrap().rsplit(' ').next().unwrap();
    assert!(errors.contains(fingerprint), "{errors}{shown}");
    let again = done(&run_as_somebody(&dir, &["trust", &peer]));
    assert_eq!(again, "echo: answered\n");

    let text = done(&run_as_somebody(&dir, &arguments));
    assert!(text.contains("stored as JPEG 2000, 0000H"), "{text}");
    let stored = events
        .try_iter()
        .filter(|e| matches!(e, Event::Stored { .. }));
    assert_eq!(stored.count(), 1);
    for said in [&errors, &*shown, &*text] {
        assert!(!said.contains("S3CRET"));
    }
}

#[test]
fn an_exam_says_what_was_compressed() {
    let (port, _seen) = hospital(Hospital::default());
    let dir = dir("cli-squeeze");
    let peer = format!("PACS@127.0.0.1:{port}");
    #[rustfmt::skip]
    let arguments = [
        "exam", "--station", "CT1", "--images", "2", "--worklist", &peer, "--store", &peer,
        "--compress", "rle",
    ];
    let text = done(&run(&dir, &arguments));
    for line in [
        "stored: 3 of 3",
        "compressed: 0 as RLE",
        "not compressed: PACS does not accept RLE, images sent uncompressed: 2",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
}

#[test]
fn every_service_can_be_encrypted() {
    let dir = dir("cli-tls-all");
    let (port, seen) = hospital(Hospital {
        tls: tls::listener(Protection::Tls, &dir.join("there")).unwrap(),
        ..Hospital::default()
    });
    let peer = format!("PACS@127.0.0.1:{port}/tls");
    done(&run_as_somebody(&dir, &["trust", &peer]));
    operations(&seen);
    let listen = format!("{}/tls", free_port());
    #[rustfmt::skip]
    let arguments = [
        "exam", "--station", "CT1", "--images", "2", "--worklist", &peer, "--mpps", &peer,
        "--store", &peer, "--notify", &peer, "--print", &peer, "--commit", &peer,
        "--listen", &listen, "--user", "somebody",
    ];
    let text = done(&run_as_somebody(&dir, &arguments));
    for line in [
        "stored: 3 of 3",
        "told of: 3",
        "printed: 2",
        "committed: 3 of 3",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    let study = ["--station", "CT1", "--study", "2.25.901"];
    done(&run_as_somebody(
        &dir,
        &[&["get", &peer][..], &study].concat(),
    ));
    let query = ["query", &peer, "--station", "CT1", "--accession", "OLD1"];
    assert!(done(&run_as_somebody(&dir, &query)).contains("2.25.901"));
    let seen = operations(&seen);
    for operation in FULL.into_iter().chain([Operation::CGet as u16]) {
        assert!(seen.contains(&operation), "{operation:04X}: {seen:04X?}");
    }
}

/// Without a listener nobody could say what was committed, so the exam does not begin.
#[test]
fn an_exam_that_nobody_could_call_back_for_does_not_begin() {
    let (port, seen) = hospital(Hospital::default());
    let dir = dir("cli-nobody");
    let peer = format!("PACS@127.0.0.1:{port}");
    let listen = format!("{}/mutual-tls", free_port());
    #[rustfmt::skip]
    let arguments = [
        "exam", "--station", "CT1", "--worklist", &peer, "--mpps", &peer, "--store", &peer,
        "--commit", &peer, "--listen", &listen,
    ];
    let output = run_as_somebody(&dir, &arguments);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && errors.contains("no system is known yet"),
        "{errors}"
    );
    assert!(operations(&seen).is_empty());
}

/// Peers cut a longer one off or refuse it, which is hard to understand from their answer.
#[test]
fn an_ae_title_that_dicom_does_not_allow_is_a_wrong_argument() {
    let dir = dir("cli-title");
    let (long, fine) = ("A".repeat(17), "RIS@127.0.0.1:1");
    let peer = format!("{long}@127.0.0.1:1");
    for arguments in [
        &["echo", &peer][..],
        &["echo", fine, "--station", &long],
        &["echo", fine, "--station", "RÉA"],
        &["worklist", fine, "--station", &long],
    ] {
        let output = run(&dir, arguments);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{errors}");
        assert!(errors.contains("is not an AE title"), "{errors}");
    }
}

#[test]
fn help_is_there_after_a_command_too() {
    for arguments in [
        &["--help"][..],
        &["-h"],
        &["help"],
        &["exam", "--help"],
        &["echo", "-h"],
    ] {
        let output = run(Path::new("."), arguments);
        assert!(output.status.success(), "{arguments:?}");
        assert!(output.stderr.is_empty(), "{arguments:?}");
        assert!(done(&output).contains("Exit codes"), "{arguments:?}");
    }
}
