# DICOM Modality Emulator

A desktop application for Linux and Windows that behaves like DICOM imaging equipment on the
network: CT, MR, X-ray, ultrasound, angiography, ECG and more. Use it to test a RIS, PACS or CVIS
without a real scanner.

**This is a test tool, not a medical device.** Everything it generates is synthetic. Do not send its
images to a production system.

## Status

Phases 0 and 1 are complete; phase 2 is next. The DICOM messaging works and is tested against DCMTK, but
only as a library: the application itself is still an empty window.

| Phase | Scope | Done |
|---|---|---|
| 0 | Project setup | 6 of 6 |
| 1 | DICOM messaging | 5 of 5 |
| 2 | Exam workflow | 0 of 7 |
| 3 | User interface, first modalities | 0 of 12 |
| 4 | All modalities | 0 of 14 |
| 5 | Further services | 0 of 4 |
| 6 | Security and compression | 0 of 3 |
| 7 | Release | 0 of 4 |

## Build and run

Needs Rust 1.95 or later.

```sh
cargo run               # start the application
cargo test              # run the tests
cargo test -- --include-ignored   # also exchange images with DCMTK (needs it in /usr/bin)
cargo build --release   # optimised build, in target/release/
```

GitLab CI checks every push and builds the Linux binary and the Windows `.exe`. Download them from
the job artifacts.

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

- [ ] Modality Worklist query (C-FIND)
- [ ] Names with accents and in Arabic survive from worklist to image
- [ ] MPPS: in progress, completed, discontinued (N-CREATE, N-SET)
- [ ] Storage Commitment, with the reply on the same or a new association
- [ ] Exam state machine, with exams saved to disk
- [ ] Command-line program for automated tests, sharing the application's code
- [ ] Full exam passes against dcm4chee

### Phase 3: User interface, first modalities

- [ ] Stations and peers setup
- [ ] Worklist shown on launch, full exam in one click
- [ ] Unscheduled exam in one click, with a synthetic patient
- [ ] Step-by-step mode and discontinue
- [ ] Activity log without patient data
- [ ] "SIMULATED" mark on every image; confirmation before sending to a non-test peer
- [ ] CT
- [ ] DX
- [ ] US and echo, still and cine
- [ ] ECG
- [ ] XA
- [ ] Hemodynamics (HD)

### Phase 4: All modalities

- [ ] MR
- [ ] CR
- [ ] MG
- [ ] Dental: IO and PX
- [ ] RF
- [ ] Electrophysiology (EPS)
- [ ] NM and PT
- [ ] Endoscopy and photography: ES and XC
- [ ] Ophthalmology: OP and OPT
- [ ] IVUS
- [ ] Secondary capture and encapsulated PDF
- [ ] Structured reports: radiation dose and echo
- [ ] Template replay: send any DICOM file with its patient data and UIDs replaced
- [ ] Every generated object passes `dciodvfy` without errors

### Phase 5: Further services

- [ ] Query/Retrieve (C-FIND, C-MOVE, C-GET)
- [ ] Instance Availability Notification
- [ ] Print, greyscale and colour
- [ ] DICOMDIR export

### Phase 6: Security and compression

- [ ] TLS, including mutual authentication
- [ ] User identity
- [ ] More compressed transfer syntaxes

### Phase 7: Release

- [ ] Linux packages (AppImage, deb)
- [ ] Windows installer (MSI)
- [ ] User guide
- [ ] DICOM conformance statement

Out of scope: DICOMweb, UPS and fault injection.

## More

[PROJECT-CONTEXT.md](PROJECT-CONTEXT.md) covers the architecture, conventions and domain terms.
