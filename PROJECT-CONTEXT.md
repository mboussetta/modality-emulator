# PROJECT-CONTEXT: DICOM Modality Emulator

Last refreshed: 2026-12-30 (phase 4 complete). Update this file when the architecture or commands change.

## What it is

A desktop application for Linux and Windows that behaves like DICOM imaging equipment on the
network. It is meant for testing RIS, PACS and CVIS systems without a real scanner.
It is a test tool, not a medical device: everything it generates is synthetic.

**Status: phases 0 to 4 complete.** The application and the command-line program run full exams for the
22 kinds of equipment in `KINDS` (`src/modality/mod.rs`), or send the user's own files.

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
| `src/bin/modality-emulator-cli.rs` | Command-line program: one exam or one service, then exits | exists |
| `src/lib.rs` | The library that both programs use; all of the below | exists |
| `src/ui.rs` | The window: worklist, exams, log, settings. No logic of its own | exists |
| `src/app.rs` | The application without its window: worklist, exams, log; one thread per network job, results through a channel | exists |
| `src/config.rs` | Stations and peers, in `config.toml`; where the application keeps its files | exists |
| `src/workflow.rs` | Exam state machine; each exam in a folder: `exam.json` (states, UIDs), `worklist.dcm`, objects | exists |
| `src/mpps.rs` | Contents of the MPPS messages | exists |
| `src/modality/` | What each modality makes: `mod.rs` the list of kinds, `image.rs` pixels and OT, `xray.rs`, `scan.rs` (MR, NM, PT, US, IVUS), `photo.rs` (ES, XC, OP, OPT), `waveform.rs` (ECG, EPS, HD), `report.rs` dose and echo reports, `document.rs` PDFs | exists |
| `src/modality/replay.rs` | Sends the user's own files: cleans them of their patient, or refuses | exists |
| `src/dimse.rs` | C-* and N-* commands; whole messages over an association | exists |
| `src/scu.rs` | Outgoing services: echo, store, worklist, MPPS, storage commitment | exists; more in phase 5 |
| `src/scp.rs` | Listener: echo, store, commitment results | exists |

To add a modality: write its `make` function and add a line to `KINDS` in `src/modality/mod.rs`. The
settings, the window, the SIMULATED test and `tests/dciodvfy.sh` take it from there; what is special
about it needs its own test in `tests/modalities.rs`.

`tests/ui.rs` drives the window by clicks and keys without a screen, and counts the clicks.

## Roadmap and progress

The phases, their tasks and their progress live in `README.md`; do not copy them here.
When a task is **verified**, tick its box in the same commit and update the phase's count in the
Status table. Code that is written but not verified stays unticked. Add new tasks as they appear.

Decided: the command-line mode, for automated tests of FireRIS and FireCVIS, is a second executable
in the same package. It cannot be part of the main one: Windows release builds of
the application have no console (`windows_subsystem` in `src/main.rs`), so scripts could not rely on
its output and exit codes. The DICOM code is therefore in a library that both executables use.

Known limits, to lift when a need shows up:

- Names in a data set that switches character sets (ISO 2022, several values in 0008,0005) are an
  error: dicom-rs reads only the first set and would garble them. Single sets, UTF-8 included, work.
- `scu` cannot cancel a query (C-CANCEL); a worklist answer stops at 10 000 items.

- A station has one RIS, for its worklist and its MPPS both, and one PACS, for storage and commitment.
- Replay keeps compressed pixels as they are: no burned-in mark, only the notes in front of a JPEG are
  taken out. Undeclared text in pixels and ICC profiles stay. The README tells the user.
- The dose reports were checked by hand with PixelMed's `DicomSRValidator`. It is from 2018 and knows only
  the older SRT codes, so the SNOMED codes were translated in a copy first. No script in this repository.
- The application reads every exam ever made when it starts, and never deletes one.

Out of scope: DICOMweb, UPS, fault injection.

## Commands

```sh
cargo run                                      # start the app
cargo test
cargo test -- --include-ignored                # also the exchanges with DCMTK, from /usr/bin
tests/dcm4chee/run.sh                          # full exams against dcm4chee in Docker; not in CI
tests/dciodvfy.sh                              # every modality against dciodvfy, in Docker; not in CI
cargo clippy --all-targets -- -D warnings
cargo fmt
cargo build --release
```

CI (`.gitlab-ci.yml`) runs all of these on Linux except `cargo run` and the two Docker checks, and cross-compiles the Windows
`.exe` with MinGW. No test runs on Windows itself: check the `.exe` there by hand.

## Conventions

- Tests first. Review by the four roles (PM, architect, developer, QA) before each commit.
- An exam has the series of its images, and one more for each report or replayed series
  (`Image.series`). MPPS lists all of them.
- **Safety:** every generated image carries a burned-in "SIMULATED" mark and says so in its tags.
  Peers count as test systems by default; sending to any other peer needs a confirmation.
- **Privacy:** never log patient data, only statuses and UIDs. (The `worklist` command also lists
  accession numbers: scripts need them to choose an exam.) Errors about templates do not name the
  file: paths of exports have names of patients. What replay cannot clean it refuses; when adding to what
  it keeps, compare with PS3.15 table E.1-1. `*.dcm` is git-ignored, but DICOM files without that
  extension are not: check what you stage.
- **Fewest clicks:** a full scheduled exam is one click. The only question is before sending to a peer that is
  not a test system; it starts on Cancel. Settings save themselves and have an undo.
- Objects are sent and stored as the bytes they came in. They are re-encoded only between Explicit
  and Implicit VR Little Endian, when the peer picks the other one.
- The listener is open to the network: treat what arrives as hostile (sizes, UIDs used as file names).
- An answer that is lost is not a refusal: the peer may have done what it was told. Save what was sent
  before sending it, and only repeat the same.
- Keep the worklist's character set through to the objects sent (French and Arabic names).

## Domain terms

- **Kind:** a type of equipment, by its DICOM modality code where it has one.
- **Template:** a DICOM file of the user that a station sends in place of what it would make.
- **Station:** one emulated device, a modality type plus its own AE title.
- **Peer:** a remote DICOM system (RIS, PACS, printer), given by AE title, host and port.
- **Exam:** one run of the workflow: worklist item, MPPS, objects sent, storage commitment.
