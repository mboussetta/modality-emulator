# DICOM Modality Emulator

A desktop application for Linux and Windows that behaves like DICOM imaging equipment on the
network: CT, MR, X-ray, ultrasound, angiography, ECG and more. Use it to test a RIS, PACS or CVIS
without a real scanner.

**This is a test tool, not a medical device.** Everything it generates is synthetic. Do not send its
images to a production system.

## Status

All eight phases are complete: this is version 1.0.0. The application and the command-line program
run full exams (worklist, MPPS, storage, storage commitment) for 22 kinds of equipment. They also
find and copy studies of an archive, tell a RIS what is available, print, and write a folder for a
CD. Connections can be encrypted, and images compressed without loss. They are tested against DCMTK,
dcm4chee and pynetdicom, and the objects pass `dciodvfy`, with one exception for OPT that
`tests/dciodvfy.sh` explains. The installer and the programs have been checked on Windows too.

| Phase | Scope | Done |
|---|---|---|
| 0 | Project setup | 6 of 6 |
| 1 | DICOM messaging | 5 of 5 |
| 2 | Exam workflow | 7 of 7 |
| 3 | User interface, first modalities | 12 of 12 |
| 4 | All modalities | 15 of 15 |
| 5 | Further services | 4 of 4 |
| 6 | Security and compression | 3 of 3 |
| 7 | Release | 5 of 5 |

## What it emulates

| Kind | Usual exam |
|---|---|
| CT | 20 slices, dose report |
| MR | 20 slices |
| CR | 1 image |
| DX | 1 image, dose report |
| MG | 4 views, dose report |
| IO, PX (dental) | 1 image |
| RF | 1 cine, dose report |
| XA | 1 cine, dose report |
| US and echo | a still and a cine, echo report |
| IVUS | 1 pullback |
| ECG | 12 leads, a PDF |
| EPS, HD | 1 set of waveforms |
| NM | 1 whole body scan |
| PT | 20 slices |
| ES, XC (endoscopy, photography) | 1 colour image |
| OP | both eyes |
| OPT | both eyes, a PDF |
| OT (secondary capture) | 1 image |
| DOC | 1 PDF |

## Install and use

The [user guide](docs/user-guide.md) covers installation, the application, the command line and
troubleshooting. The [DICOM conformance statement](docs/conformance-statement.md) lists what the
programs send and accept.

| System | File |
|---|---|
| Windows 10 or later | `modality-emulator-1.0.0-x64.msi` |
| Debian 12, Ubuntu 22.04, or later | `modality-emulator_1.0.0_amd64.deb` |
| Other Linux | `modality-emulator-1.0.0-x86_64.AppImage` |

Each has the application, the command-line program, these two documents, its licence and
those of the libraries.

## Build and run

Needs Rust 1.95 or later.

```sh
cargo run               # start the application
cargo test              # run the tests
cargo test -- --include-ignored   # also with DCMTK and OpenJPEG (needs them in /usr/bin)
                                  # and pynetdicom (needs it in Python 3)
tests/dcm4chee/run.sh   # full exams against a dcm4chee in Docker; "run.sh down" removes it
tests/dciodvfy.sh       # check the objects of every modality with dciodvfy, in Docker
cargo build --release   # optimised build, in target/release/
packaging/linux.sh      # then the .deb and the AppImage, in target/package/ (build on Debian 13 or older)
packaging/windows.sh    # the .msi, after a build for x86_64-pc-windows-gnu; the scripts say what they need
```

GitLab CI checks every push and makes the packages. Download them from the job artifacts, which are
kept for one week. For a release, select **Keep** on the page of both jobs. The dcm4chee and
dciodvfy checks are not part of CI: run them by hand before a release.

## Roadmap

A box is ticked only once the task has been verified, not when its code is written.

### Phase 0: Project setup

- [x] Git repository and GitLab remote
- [x] Project context file and README
- [x] Empty window opens on Linux
- [x] Windows `.exe` builds
- [x] CI pipeline passes on GitLab
- [x] Empty window opens on a Windows PC

### Phase 1: DICOM messaging

- [x] Message layer: encode and decode C-* and N-* commands
- [x] Verification (C-ECHO), sending and answering
- [x] Storage (C-STORE), sending
- [x] Storage (C-STORE), receiving
- [x] Exchanges with DCMTK succeed in both directions

### Phase 2: Exam workflow

- [x] Modality Worklist query (C-FIND)
- [x] Names with accents and in Arabic survive from worklist to image
- [x] MPPS: in progress, completed, discontinued (N-CREATE, N-SET)
- [x] Storage Commitment, with the reply on the same or a new association
- [x] Exam state machine, with exams saved to disk
- [x] Command-line program for automated tests, sharing the application's code
- [x] Full exam passes against dcm4chee

### Phase 3: User interface, first modalities

- [x] Stations and peers setup
- [x] Worklist shown on launch, full exam in one click
- [x] Unscheduled exam in one click, with a synthetic patient
- [x] Step-by-step mode and discontinue
- [x] Activity log without patient data
- [x] "SIMULATED" mark on every image; confirmation before sending to a non-test peer
- [x] CT
- [x] DX
- [x] US and echo, still and cine
- [x] ECG
- [x] XA
- [x] Hemodynamics (HD)

### Phase 4: All modalities

- [x] Several series in one exam, for dose reports and PDFs next to images
- [x] MR
- [x] CR
- [x] MG
- [x] Dental: IO and PX
- [x] RF
- [x] Electrophysiology (EPS)
- [x] NM and PT
- [x] Endoscopy and photography: ES and XC
- [x] Ophthalmology: OP and OPT
- [x] IVUS
- [x] Secondary capture and encapsulated PDF
- [x] Structured reports: radiation dose and echo
- [x] Template replay: send any DICOM file with its patient data and UIDs replaced
- [x] Every generated object passes `dciodvfy` without errors

### Phase 5: Further services

- [x] Query/Retrieve (C-FIND, C-MOVE, C-GET)
- [x] Instance Availability Notification
- [x] Print, greyscale and colour
- [x] DICOMDIR export

### Phase 6: Security and compression

- [x] TLS, including mutual authentication
- [x] User identity
- [x] More compressed transfer syntaxes

### Phase 7: Release

- [x] Linux packages (AppImage, deb)
- [x] Windows installer (MSI)
- [x] User guide
- [x] DICOM conformance statement
- [x] Licences of the libraries, shipped with the programs

Out of scope: DICOMweb, UPS and fault injection.

## More

[PROJECT-CONTEXT.md](PROJECT-CONTEXT.md) covers the architecture, conventions and domain terms.

## Licence

MIT, copyright 2026 Mounir BOUSSETTA: see [LICENSE](LICENSE). The licences of the libraries come with the packages.
