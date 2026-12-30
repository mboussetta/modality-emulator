# PROJECT-CONTEXT: DICOM Modality Emulator

Last refreshed: 2026-12-30 (phase 1 complete). Update this file when the architecture or commands change.

## What it is

A desktop application for Linux and Windows that behaves like DICOM imaging equipment on the
network. It is meant for testing RIS, PACS and CVIS systems without a real scanner.
It is a test tool, not a medical device: everything it generates is synthetic.

**Status: phases 0 and 1 complete.** The DICOM messaging exists as a library; the application is still an
empty window. Everything marked "planned" below is not built.

## Stack

- Rust (edition 2024, minimum 1.95), one Cargo package. Versions: `Cargo.toml`, `Cargo.lock`.
- UI: egui through eframe, with the default wgpu renderer. On Windows it can fall back to software
  rendering, which matters on VMs and remote desktops.
- dicom-rs (`dicom-object`, `dicom-ul`) for objects and associations. Threads and channels;
  no async runtime, no database.

## Architecture

| Path | Role | State |
|---|---|---|
| `src/main.rs` | Window startup | exists |
| `src/lib.rs` | The library, for the application and the planned command-line program | exists |
| `src/ui/` | Worklist, exam, stations and peers, log | planned, phase 3 |
| `src/dimse.rs` | C-* and N-* commands; whole messages over an association | exists |
| `src/scu.rs` | Outgoing services | echo and store exist; more in phases 2, 5 |
| `src/scp.rs` | Listener: echo, store, commitment results | echo and store exist; commitment in phase 2 |
| `src/workflow.rs` | Exam state machine | planned, phase 2 |
| `src/modality/`, `src/synth/` | Per-modality profiles; synthetic pixels and waveforms | planned, phases 3, 4 |
| `src/config.rs` | Stations and peers (TOML); exams as DICOM files + JSON | planned |

## Roadmap and progress

The phases, their tasks and their progress live in `README.md`; do not copy them here.
When a task is **verified**, tick its box in the same commit and update the phase's count in the
Status table. Code that is written but not verified stays unticked. Add new tasks as they appear.

Decided: the command-line mode, for automated tests of FireRIS and FireCVIS, is a second executable
in the same package, built in phase 2. It cannot be part of the main one: Windows release builds of
the application have no console (`windows_subsystem` in `src/main.rs`), so scripts could not rely on
its output and exit codes. The DICOM code is therefore in a library that both executables use.

Known needs of phase 2, found while reviewing phase 1:

- The listener must answer SCP/SCU role selection for Storage Commitment, or dcm4che-based archives
  such as dcm4chee will not deliver the result on a new association.
- `Connection::call` treats a request that arrives before the response as an error. An
  N-EVENT-REPORT may do that after an N-ACTION, so such requests must be queued.
- `dimse::response` must copy Event Type ID and Action Type ID. C-CANCEL cannot be built yet.

Out of scope: DICOMweb, UPS, fault injection.

## Commands

```sh
cargo run                                      # start the app
cargo test
cargo test -- --include-ignored                # also the exchanges with DCMTK, from /usr/bin
cargo clippy --all-targets -- -D warnings
cargo fmt
cargo build --release
```

CI (`.gitlab-ci.yml`) runs all of these except `cargo run` on Linux, and cross-compiles the Windows
`.exe` with MinGW. No test runs on Windows itself: check the `.exe` there by hand.

## Conventions

These also bind the features that are not built yet.

- Tests first. Review by the four roles (PM, architect, developer, QA) before each commit.
- **Safety:** every generated image carries a burned-in "SIMULATED" mark and says so in its tags.
  Peers count as test systems by default; sending to any other peer needs a confirmation.
- **Privacy:** never log patient data, only statuses and UIDs. Strip identifiers from imported
  templates. `*.dcm` is git-ignored, but DICOM files without that
  extension are not: check what you stage.
- **Fewest clicks:** a full scheduled exam is one click. Confirm only irreversible acts.
- Objects are sent and stored as the bytes they came in. They are re-encoded only between Explicit
  and Implicit VR Little Endian, when the peer picks the other one.
- The listener is open to the network: treat what arrives as hostile (sizes, UIDs used as file names).
- Keep the worklist's character set through to the objects sent (French and Arabic names).

## Domain terms

- **Station:** one emulated device, a modality type plus its own AE title.
- **Peer:** a remote DICOM system (RIS, PACS, printer), given by AE title, host and port.
- **Exam:** one run of the workflow: worklist item, MPPS, objects sent, storage commitment.
