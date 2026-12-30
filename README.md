# DICOM Modality Emulator

A desktop application for Linux and Windows that behaves like DICOM imaging equipment on the
network: CT, MR, X-ray, ultrasound, angiography, ECG and more. Use it to test a RIS, PACS or CVIS
without a real scanner.

**This is a test tool, not a medical device.** Everything it generates is synthetic. Do not send its
images to a production system.

## Status

Phases 0 to 6 are complete; phase 7 is next. The application and the command-line program run full
exams (worklist, MPPS, storage, storage commitment) for 22 kinds of equipment. They also find and copy
studies of an archive, tell a RIS what is available, print, and write a folder for a CD. Connections can be
encrypted, and images compressed without loss. They are tested
against DCMTK, dcm4chee and pynetdicom, and the objects pass `dciodvfy`, with one exception for OPT
that `tests/dciodvfy.sh` explains. The screens have been checked on Linux only.

| Phase | Scope | Done |
|---|---|---|
| 0 | Project setup | 6 of 6 |
| 1 | DICOM messaging | 5 of 5 |
| 2 | Exam workflow | 7 of 7 |
| 3 | User interface, first modalities | 12 of 12 |
| 4 | All modalities | 15 of 15 |
| 5 | Further services | 4 of 4 |
| 6 | Security and compression | 3 of 3 |
| 7 | Release | 0 of 5 |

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

Dose and echo reports are DICOM structured reports. Reports and PDFs have a series of their own. The
numbers in them are made up: they fit the images, but no patient.

### Your own files instead

A station can send your DICOM files in place of made-up images: a file, or a folder with all that is in
it. They get the patient, the study and the dates of the exam and new UIDs; series stay apart, and
references between the files still work. Names, texts, private elements, overlays and the like are
removed or replaced, and "SIMULATED" is burned into the pixels.

**Look at the images first.** The program cannot see what is in the pixels:

- Text in an image stays, unless the file says that it is there. Such files are refused, and so are
  documents, voice recordings and raw data. One refused file stops the exam before it starts.
- A face can be recognised in CT and MR images of a head.
- Compressed pixels are sent as they are. They do not get the "SIMULATED" mark, only their tags do; the
  program says how many there are. ICC colour profiles are kept too.

Use images of phantoms or volunteers, or files that were made anonymous before.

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
```

GitLab CI checks every push and builds both programs for Linux and Windows. Download them from the
job artifacts. The dcm4chee and dciodvfy checks are not part of CI: run them by hand before a release.

## The application

**First launch:** the settings open with the cursor on the host of your RIS. Fill in the systems (AE
title, host, port), check each with **Test**, and go back to the worklist. There is one station of
every kind; give them the AE titles that your RIS and PACS know. Changes are saved as you make them.
Settings from an earlier version keep their stations: add each new kind with one click.

| To | Clicks |
|---|---|
| Run a full exam of the worklist, from start to storage commitment | 1: **Run exam** |
| Run an exam that nobody has ordered, with a made-up patient | 1: its station, under the title |
| Go through an exam step by step | 2: **Step by step**, **Start exam**; then Enter for each step |
| Discontinue an exam | 1: **Discontinue** |
| Try again after a failure | 1: **Finish**, or the same step again when going step by step |
| Ask for the worklist again | 1, or F5 |
| See earlier studies of a patient of the worklist | 1: **Priors** |
| Copy one of them to this computer | 1 more: **Get** or **Move** |
| Look for any study | 1: **Archive**; then type and press Enter |
| Print an exam | 1: **Print** |
| Write an exam and its DICOMDIR to a folder | 1: **Export** |
| Encrypt the connection to a system | 2 in the settings: its **TLS** box, **Trust** |
| Send images compressed | 2 in the settings: its **Compression**, the kind |
| Turn the reports of a station off | 2: **Settings**, its **Report** box |
| Send your own files from a station | 2: **Settings**, its last field; then paste the path |

- The worklist has the exams of today for all stations. Untick **Today only** for the other days.
- **An exam of the worklist goes to the patient of that order.** The images say "SIMULATED", but
  they are in that patient's file. ECG, EPS and hemodynamics say it in an annotation and in their
  tags, which not every viewer shows. Untick **Test system** in the settings for any system that has real
  patients: the application then asks before it sends an exam there.
- For commitment results, the PACS must know the station's AE title, this computer's address and the
  port in the settings (11113), unless it answers on the same association.
- **Archive** opens with the studies of today. Type a patient ID, an accession number or a name, family
  name first; it looks for all three.
- **Get** copies a study over the connection that asks for it (C-GET). **Move** has the archive send it to
  the station (C-MOVE), so the archive must know that AE title, this computer's address and the port in the
  settings. Get takes uncompressed objects only; use Move if it says that some failed.
- **A study that you copy may be of a real patient.** The application asks first if the archive is not
  marked as a test system. Copies stay in the `received` folder until you delete them.
- **Print** appears once a system is marked as a **Printer** in the settings. It prints the first frame of
  each image, up to 20 on a film. Compressed images, and your own files that do not say "SIMULATED" in
  their pixels, are not printed. If the printer stops halfway, the exam says how many images are out.
- **Export** writes a new folder in `exports`, with a DICOMDIR, as on the CD that a patient gets. The exam
  says where. Copy what is in it to the top of a CD or USB stick. The files have the patient of the exam.
  Your own radiotherapy plans, presentation states and the like cannot be exported, nor an exam with one.
- Tick **Notify** for a RIS that wants to know which objects the archive has (Instance
  Availability Notification). The exam then tells it after the storage.
- A station that sends your own files has "(files)" next to its kind.
- The log has states and UIDs, never a patient's name or ID.

### Encryption, users and compression

Each system in the settings has these three. All are off until you turn them on.

- **TLS** encrypts the connection. Ticking it tests the connection at once. A certificate that is not known
  here is refused, and shown by its SHA-256. **Compare it with that of the system itself** before you press
  **Trust**: whoever is between you and that system could show you their own.
- A system may want to know this computer too (mutual authentication). Give it the certificate file that the
  settings name. The program makes it at the first use of TLS, valid for ten years.
- The list next to the port of this computer sets what may connect to it: anybody, anybody over **TLS**, or
  **TLS, from trusted systems only**. A system may use another certificate when it calls than when it is
  called: then put that one in the `trusted` folder.
- The port takes either encrypted connections or plain ones, not both. If a system calls back over TLS, with
  commitment results for example, set the port to TLS; systems without TLS cannot call back then.
- To stop trusting a system, delete its file in the `trusted` folder and restart.
- **User** and **Password** go to the system with every connection. Without TLS, anybody on the network can read
  them. The password is also **readable in the settings file**, which only your account can open on Linux:
  use an account made for testing.
- **Compression** sends images as RLE, JPEG Lossless, JPEG-LS or JPEG 2000, always without loss. If the
  system does not accept that kind, the images go uncompressed and the exam says so. Files on this computer
  stay uncompressed, and your own files that are already compressed go as they are.
  Your own images may have pixels that these kinds cannot hold, such as 32 bits: those go uncompressed too, and
  the exam says how many. Images with something outside of the stored bits, such as an old overlay, are **not
  sent**, for compression would lose it.

To use certificates of your organisation, put these files in the `tls` folder of the settings, and restart:

| File | What it is |
|---|---|
| `certificate.pem`, `key.pem` | the certificate of this computer, followed by any that vouch for it, and its key without a password |
| `authorities/` | certificates of authorities: every system with a certificate that they signed is trusted. When this computer connects, it must be for the host name in the settings |
| `trusted/` | certificates of single systems |

TLS 1.3 is needed, or TLS 1.2 with ECDHE and AES-GCM. The certificate that this program makes has an ECDSA
key: a system that calls back needs a cipher suite for that, such as
`TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256`. Old devices that only have AES-CBC cannot connect, nor can the TLS
port of a new dcm4chee until you change its cipher suites. This computer does not check the users that others
name when they connect, and does not answer a system that insists on a reply to that. Kerberos, SAML and JWT
are not supported.

### Where the files are

Settings, exams and received objects are in `~/.local/share/modality-emulator` on Linux and
`%LOCALAPPDATA%\modality-emulator` on Windows. Set `MODALITY_EMULATOR_DIR` to use another folder. The
exams there, and what is in `exports`, have **the patient data of the worklist**, and `received` that of the
archive. Delete them when you no longer need them.

## Command line

`modality-emulator-cli` runs one exam and exits, for automated tests:

```sh
modality-emulator-cli exam --station CT1 --worklist RIS@192.0.2.10:11112 --mpps RIS@192.0.2.10:11112 \
    --store PACS@192.0.2.20:11112 --commit PACS@192.0.2.20:11112 --listen 11113 \
    --accession A1234 --images 3
```

**Use it with test systems only.** It takes the first worklist exam that matches, whoever the
patient is, changes the state of that order and adds simulated images to that patient. Choose the
exam with `--accession`, `--modality` or `--date`.

It starts the exam, makes the images and the report, sends them, completes the exam and waits for the archive to
commit to keeping them. If the images cannot be stored, the exam is still completed, so that the
order does not stay in progress, but the exit code is 1. The same goes for a printer or a RIS that refuses its
part: the rest is still done, and the last line names what failed.

- A peer is written `AE@host:port`, or `AE@host:port/tls` to encrypt the connection. Steps without a peer are
  left out.
- `--station` is the emulator's AE title (default `MODALITY`). Only the exams scheduled for it are
  taken, unless you add `--any-station`.
- `--images` sets how many images to make. By default it is what the [usual exam](#what-it-emulates)
  has.
- `--no-reports` leaves out the dose report, echo report or PDF. Otherwise it comes on top of the
  images: `--images 3` for CT makes 4 objects.
- `--template` sends [your own files](#your-own-files-instead) in place of images.
- `--discontinue` stops the exam instead of completing it.
- For `--commit`, the archive must know the station's AE title, address and `--listen` port, unless it
  answers on the same association.
- `--listen 11113/tls` takes encrypted connections only, and `--listen 11113/mutual-tls` those of trusted
  systems only.
- `--compress jpeg-ls` sends the images compressed (also `rle`, `jpeg-lossless`, `jpeg-2000`), and the output says
  how many were.
- `--user NAME` names a user to every peer, with the password in the variable `MODALITY_EMULATOR_PASSWORD`.
- `--notify` tells a RIS which objects the archive has, `--print` prints the images, and `--export` writes
  them with a DICOMDIR to a new folder.

More commands do a single step:

```sh
modality-emulator-cli echo PACS@192.0.2.20:11112 --station CT1
modality-emulator-cli echo PACS@192.0.2.20:2762/tls     # refused, but shows the SHA-256: compare it
modality-emulator-cli trust PACS@192.0.2.20:2762/tls    # accepts the certificate from now on
modality-emulator-cli worklist RIS@192.0.2.10:11112 --station CT1
modality-emulator-cli store PACS@192.0.2.20:11112 image.dcm --station CT1    # as they are, unless with --compress
modality-emulator-cli print PRINTER@192.0.2.30:104 image.dcm --station CT1    # prints them as they are
modality-emulator-cli query PACS@192.0.2.20:11112 --patient-id SIM-0001 --station CT1
modality-emulator-cli get PACS@192.0.2.20:11112 --study 1.2.3 --station CT1
modality-emulator-cli move PACS@192.0.2.20:11112 --study 1.2.3 --station CT1 --listen 11113
```

`query` lists studies, the series of a study (`--study`) or the objects of a series (`--series`). `get` and
`move` copy them to `received/`, whoever the patient is: use them with test systems only. `move` counts what
arrived, and fails if that is less than the archive says it sent.

`--help` lists every option. The exit code is 0 for success, 1 for a failure and 2 for wrong
arguments. The output has states, UIDs, accession numbers and your file paths, but never a patient's
name, ID or birth date. Exams are kept in `exams/`, **with the patient data of the worklist**.

Names in ISO 2022 (a data set that switches character sets) are refused. UTF-8, Latin and Arabic
sets work.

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

- [ ] Linux packages (AppImage, deb)
- [ ] Windows installer (MSI)
- [ ] User guide
- [ ] DICOM conformance statement
- [ ] Licences of the libraries, shipped with the programs

Out of scope: DICOMweb, UPS and fault injection.

## More

[PROJECT-CONTEXT.md](PROJECT-CONTEXT.md) covers the architecture, conventions and domain terms.
