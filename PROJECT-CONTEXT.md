# PROJECT-CONTEXT: DICOM Modality Emulator

Last refreshed: 2026-12-30 (phase 0). Update this file when the architecture or commands change.

## What it is

A desktop application for Linux and Windows that behaves like DICOM imaging equipment on the
network. It is meant for testing RIS, PACS and CVIS systems without a real scanner.
It is a test tool, not a medical device: everything it generates is synthetic.

**Status: phase 0. Only an empty window exists.** Everything marked "planned" below is not built.

## Stack

- Rust (edition 2024, minimum 1.95), one Cargo package. Versions: `Cargo.toml`, `Cargo.lock`.
- UI: egui through eframe, with the default wgpu renderer. On Windows it can fall back to software
  rendering, which matters on VMs and remote desktops.
- Planned: dicom-rs (`dicom-object`, `dicom-ul`) for objects and associations. Threads and channels;
  no async runtime, no database.

## Architecture

| Path | Role | State |
|---|---|---|
| `src/main.rs` | Window startup | exists |
| `src/ui/` | Worklist, exam, stations and peers, log | planned, phase 3 |
| `src/dimse.rs` | C-* and N-* command encoding and decoding | planned, phase 1 |
| `src/scu.rs` | Outgoing services | planned, phases 1, 2, 5 |
| `src/scp.rs` | Listener: echo, store, commitment results | planned, phases 1, 2 |
| `src/workflow.rs` | Exam state machine | planned, phase 2 |
| `src/modality/`, `src/synth/` | Per-modality profiles; synthetic pixels and waveforms | planned, phases 3, 4 |
| `src/config.rs` | Stations and peers (TOML); exams as DICOM files + JSON | planned |

## Phases

| # | Scope |
|---|---|
| 0 | Repository, CI, empty window |
| 1 | DIMSE layer, C-ECHO, C-STORE, listener |
| 2 | Worklist, MPPS, storage commitment, exam state machine |
| 3 | UI with CT, DX, US, ECG, XA and hemodynamics (HD) |
| 4 | Remaining modalities; template replay of any DICOM file |
| 5 | Query/Retrieve, instance availability notification, print, DICOMDIR |
| 6 | TLS, user identity, extra compression |
| 7 | Installers, user guide, conformance statement |

A command-line mode, for automated tests of FireRIS and FireCVIS, is approved; its phase is not fixed.
Release builds on Windows have no console (`windows_subsystem` in `src/main.rs`), so that mode has
to attach to the parent console or ship as a second binary.

Out of scope: DICOMweb, UPS, fault injection.

## Commands

```sh
cargo run                                      # start the app
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt
cargo build --release
```

CI (`.gitlab-ci.yml`) runs all of these except `cargo run` on Linux, and cross-compiles the Windows
`.exe` with MinGW. No test runs on Windows itself: check the `.exe` there by hand.

## Conventions

- Tests first. Review by the four roles (PM, architect, developer, QA) before each commit.
- **Safety:** every generated image carries a burned-in "SIMULATED" mark and says so in its tags.
  Peers count as test systems by default; sending to any other peer needs a confirmation.
- **Privacy:** never log patient data, only statuses and UIDs. Strip identifiers from imported
  templates. `*.dcm` is git-ignored, but DICOM files without that
  extension are not: check what you stage.
- **Fewest clicks:** a full scheduled exam is one click. Confirm only irreversible acts.
- Keep the worklist's character set through to the objects sent (French and Arabic names).

## Domain terms

- **Station:** one emulated device, a modality type plus its own AE title.
- **Peer:** a remote DICOM system (RIS, PACS, printer), given by AE title, host and port.
- **Exam:** one run of the workflow: worklist item, MPPS, objects sent, storage commitment.
