# PROJECT-CONTEXT: DICOM Modality Emulator

Last refreshed: 2026-12-30 (phase 7, release 1.0.0). Update this file when the architecture or commands change.

## What it is

A desktop application for Linux and Windows that behaves like DICOM imaging equipment on the
network. It is meant for testing RIS, PACS and CVIS systems without a real scanner.
It is a test tool, not a medical device: everything it generates is synthetic.

**Status: all phases are complete; version 1.0.0.** The application and the command-line program run full exams for the
22 kinds of equipment in `KINDS` (`src/modality/mod.rs`), or send the user's own files.

## Stack

- Rust (edition 2024, minimum 1.95), one Cargo package. Versions: `Cargo.toml`, `Cargo.lock`.
- UI: egui through eframe, with the default wgpu renderer. On Windows it can fall back to software
  rendering, which matters on VMs and remote desktops.
- dicom-rs (`dicom-object`, `dicom-ul`) for objects and associations. Threads and channels;
  no async runtime, no database.
- TLS: rustls with ring, which also builds for Windows with MinGW alone; rcgen makes the certificate.
- Compression: RLE and JPEG Lossless are written here; JPEG-LS and JPEG 2000 come from `pure_jpegls` and
  `pure_jpeg2k`, which are pure Rust.

## Architecture

| Path | Role | State |
|---|---|---|
| `src/main.rs` | Window startup | exists |
| `src/bin/modality-emulator-cli.rs` | Command-line program: one exam or one service, then exits | exists |
| `src/lib.rs` | The library that both programs use; all of the below | exists |
| `src/ui.rs` | The window: worklist, exams, log, settings. No logic of its own | exists |
| `src/app.rs` | The application without its window: worklist, exams, log; one thread per network job, results through a channel | exists |
| `src/app/search.rs` | Studies found in an archive, and copying them | exists |
| `src/config.rs` | Stations and peers, in `config.toml`; where the application keeps its files | exists |
| `src/workflow.rs` | Exam state machine; each exam in a folder: `exam.json` (states, UIDs), `worklist.dcm`, objects | exists |
| `src/mpps.rs` | Contents of the MPPS and Instance Availability messages | exists |
| `src/modality/` | What each modality makes: `mod.rs` the list of kinds, `image.rs` pixels and OT, `xray.rs`, `scan.rs` (MR, NM, PT, US, IVUS), `photo.rs` (ES, XC, OP, OPT), `waveform.rs` (ECG, EPS, HD), `report.rs` dose and echo reports, `document.rs` PDFs | exists |
| `src/modality/replay.rs` | Sends the user's own files: cleans them of their patient, or refuses | exists |
| `src/dimse.rs` | C-* and N-* commands; whole messages over an association | exists |
| `src/scu.rs` | Outgoing services: echo, store, worklist, MPPS, storage commitment | exists |
| `src/tls.rs` | Certificates: that of this computer, and who is trusted | exists |
| `src/compress.rs` | Images compressed without loss, just before they are sent | exists |
| `src/archive.rs` | Query/Retrieve: C-FIND, C-GET, C-MOVE | exists |
| `src/print.rs` | Basic Print Management, and images as a printer takes them | exists |
| `src/media.rs` | A folder with a DICOMDIR | exists |
| `src/scp.rs` | Listener: echo, store, commitment results | exists |
| `vendor/dicom-ul/` | dicom-ul 0.10.1 with one fix, explained in its `Cargo.toml`: a peer that hung up early kept a thread of the listener busy for ever. Remove it once a release has the fix | exists |
| `docs/` | User guide and DICOM conformance statement; `packaging/` makes HTML of them | exists |
| `packaging/` | `linux.sh` (.deb, AppImage) and `windows.sh` (.msi, by `wixl`); both call `documents.sh` | exists |

When a service, a limit or a text on the screen changes, change `docs/` in the same commit: the
conformance statement lists every SOP class, status and limit, and the guide quotes the messages.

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
- TLS needs 1.3, or 1.2 with ECDHE and AES-GCM: rustls has no AES-CBC. The certificate made here is ECDSA, for ring
  makes no RSA keys: who calls back needs an ECDSA cipher suite. No post-quantum key exchange, for ring has none. The listener
  has one protection for all, reads its certificates when it starts, and cannot answer a user identity
  (dicom-ul cannot). A new dcm4chee has outdated ciphers on its TLS port: `run.sh` changes them.
- Images with data outside of the stored bits (old overlays) are not sent when compression is on.
- DCMTK cannot read JPEG-LS whose precision needs fewer bytes than the samples have, so images of 8 bits
  allocated are written with 8 bits, and those of 16 with at least 9.
- Compression takes two of the 128 contexts of an association for each class: a `store` of more than 64 classes
  at once cannot use it.
- Compression with loss comes only from templates that have it.
- `scu` cannot cancel a query (C-CANCEL); a worklist answer stops at 10 000 items.
- Query/Retrieve uses the Study Root model only. C-GET proposes only uncompressed syntaxes, and 127 of the
  storage classes: an association has no room for more. C-MOVE has neither limit.
- After a C-MOVE the command line counts what arrived; the window shows the archive's count, and its log what arrived.
- Printing takes the first frame of uncompressed images, without palettes. No presentation LUT.
- The DICOMDIR has records for images, waveforms, structured reports, PDFs and key objects. An exam with
  other templates (presentation states, radiotherapy) cannot be exported. One exam per folder.
- dcm4chee cannot receive availability notices or prints; pynetdicom (`tests/scp.py`) and `dcmprscp` stand in.
- A station has one RIS, for its worklist and its MPPS both, and one PACS, for storage and commitment.
- Replay keeps compressed pixels as they are: no burned-in mark, only the notes in front of a JPEG are
  taken out. Undeclared text in pixels and ICC profiles stay. The user guide tells the user.
- The dose reports were checked by hand with PixelMed's `DicomSRValidator`. It is from 2018 and knows only
  the older SRT codes, so the SNOMED codes were translated in a copy first. No script in this repository.
- The application reads every exam ever made when it starts, and never deletes one.

Out of scope: DICOMweb, UPS, fault injection.

## Commands

```sh
cargo run                                      # start the app
cargo test
cargo test -- --include-ignored                # also with DCMTK and OpenJPEG, from /usr/bin, and pynetdicom
tests/dcm4chee/run.sh                          # full exams against dcm4chee in Docker; not in CI
tests/dciodvfy.sh                              # every modality against dciodvfy, in Docker; not in CI
cargo clippy --all-targets -- -D warnings
cargo fmt
cargo build --release
packaging/linux.sh; packaging/windows.sh       # after a release build for that system
```

CI (`.gitlab-ci.yml`) runs all of these on Linux except `cargo run` and the two Docker checks, and cross-compiles for
Windows with MinGW. It also makes the packages. No test runs on Windows itself: check the `.msi` there by hand.

For a new version, change `version` in `Cargo.toml` (the packages take it from there), and the file names and
versions in `README.md` and `docs/`. Never change the `UpgradeCode` in the `.wxs`: by it the installer finds the
old version. The packages are not signed. Publisher: Mounir BOUSSETTA; licence: MIT (`LICENSE`). A library with a licence that `packaging/about.toml` does not list
stops the packaging: look at it before adding it.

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
- **Fewest clicks:** a full scheduled exam is one click. The only question is before sending to, printing on or
  copying from a peer that is not a test system; it starts on Cancel. Enter never prints: film costs money. Settings save themselves and have an undo.
- Objects are sent and stored as the bytes they came in. They are re-encoded only between Explicit
  and Implicit VR Little Endian, when the peer picks the other one.
- **Secrets:** a password is a `Secret`, which does not show itself in logs, and the command line takes it from the
  environment only. Files with keys and settings are for their owner only (0600). Whatever is wrong with a
  certificate, it is refused until the user trusts that very one, by its SHA-256.
- The listener is open to the network: treat what arrives as hostile (sizes, UIDs used as file names).
- An answer that is lost is not a refusal: the peer may have done what it was told. Save what was sent
  before sending it, and only repeat the same.
- Keep the worklist's character set through to the objects sent (French and Arabic names).

## Domain terms

- **Stranger:** a peer whose certificate is not trusted yet.
- **Kind:** a type of equipment, by its DICOM modality code where it has one.
- **Template:** a DICOM file of the user that a station sends in place of what it would make.
- **Station:** one emulated device, a modality type plus its own AE title.
- **Peer:** a remote DICOM system (RIS, PACS, printer), given by AE title, host and port.
- **Exam:** one run of the workflow: worklist item, MPPS, objects sent, storage commitment.
