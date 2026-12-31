# DICOM Modality Emulator user guide

DICOM Modality Emulator behaves like DICOM imaging equipment on the network: CT, MR, X-ray,
ultrasound, angiography, ECG and more. Use it to test a RIS, PACS or CVIS without a real scanner. It
has two programs: an application with a window, and a command-line program for automated tests.

A full exam takes the order from the worklist, reports its start and end to the RIS (MPPS, Modality
Performed Procedure Step), stores the objects on the PACS and asks the PACS to take charge of them
(storage commitment).

The [DICOM conformance statement](conformance-statement.md) lists what the programs send and accept.

## Read this before you connect to a system

**This is a test tool, not a medical device.** Everything it generates is synthetic. Do not send its
images to a production system.

- **An exam of the worklist goes to the real patient of that order.** The images say "SIMULATED", but
  they are in that patient's file. ECG, EPS (electrophysiology) and HD (hemodynamics) say it in an
  annotation and in their tags, which not every viewer shows.
- **A study that you copy from an archive may be of a real patient.** The copy stays on your computer
  until you delete it.
- **Every new system is marked as a test system.** For any system that has real patients, untick
  **Test system** in the settings. The application then asks before it sends an exam there, prints
  there or copies a study from there. The command-line program never asks.

## Install

### Install on Windows

You need an administrator account.

1. Run `modality-emulator-1.0.0-x64.msi`. The installer is not signed, so Windows SmartScreen may
   warn you.
2. If it does, select **More info**, then **Run anyway**.
3. Start the application from the Start menu.
4. If Windows asks to let the program through the firewall, allow it. The PACS needs this to send you
   storage commitment results and studies (C-MOVE).

The installer also adds `modality-emulator-cli` to the `PATH`. Open a new terminal to use it.

### Install on Debian or Ubuntu

```sh
sudo apt install ./modality-emulator_1.0.0_amd64.deb
```

Start **DICOM Modality Emulator** from the applications menu, or `modality-emulator` in a terminal.
The command-line program is `modality-emulator-cli`.

### Install on another Linux

```sh
chmod +x modality-emulator-1.0.0-x86_64.AppImage
./modality-emulator-1.0.0-x86_64.AppImage          # the application
./modality-emulator-1.0.0-x86_64.AppImage cli --help   # the command-line program
```

If it says that it cannot mount the AppImage, FUSE is missing. Add `--appimage-extract-and-run` as the
first option, or install the `fuse3` package. This guide writes `modality-emulator-cli` for the
command-line program: with the AppImage, use the file name and `cli` in its place.

The programs need a 64-bit Intel or AMD computer. On Linux they need glibc 2.35 or later, such as in
Ubuntu 22.04 or Debian 12.

### Update

Install the newer version over the old one. Your settings and exams stay.

### Remove

Remove the program as you remove other programs: in the Windows settings, with
`sudo apt remove modality-emulator`, or by deleting the AppImage file.

Your settings and exams stay, and they hold patient data. They are in
`%LOCALAPPDATA%\modality-emulator` on Windows and `~/.local/share/modality-emulator` on Linux. See
"Where your files are" before you delete them.

### Documents and licences

The emulator is by Mounir BOUSSETTA, under the MIT licence. That licence (`LICENSE.txt` on Windows, `copyright` on
Linux), this guide, the conformance statement and the licences of the libraries (`licences.html`) are
installed with the programs: in `C:\Program Files\DICOM Modality Emulator` on Windows, and in
`/usr/share/doc/modality-emulator` with the `.deb`. For the AppImage, run it with
`--appimage-extract`, then look in `squashfs-root/usr/share/doc/modality-emulator`.

## Run your first exam

You need the host, port and AE (Application Entity) title of your RIS and of your PACS.

### Ask your RIS and PACS administrator to configure them

Each emulated device is a **station** with its own AE title. A new installation has one station of
each kind, named `SIM_CT`, `SIM_MR` and so on. You can rename them to titles that your systems
already know.

| System | What the administrator configures |
|---|---|
| RIS | The AE title of each station that you use. Orders scheduled for that AE title and for the station's kind |
| PACS | The AE title of each station that you use |
| PACS, for storage commitment and C-MOVE | For each station: its AE title, the IPv4 address of this computer and port `11113` |
| Firewalls | Incoming connections to port `11113` on this computer |

The PACS does not need your address for commitment results if it answers on the same connection
(association).

### Set up the systems

The settings open on first launch, with the cursor on the host of your RIS. Later, select
**Settings**.

1. Under **Systems**, fill in **Host**, **Port** and **AE title** for **RIS** and for **PACS**.
2. Select **Test** on each row. The window says, for example, `RIS answers.`
3. Untick **Test system** for any system that has real patients.
4. Under **Stations**, check the **AE title** of the station that you want to use.
5. Select **Back to the worklist**, or press Esc.

The application saves your changes as you make them. **Undo changes** restores what you had when you
opened the screen. **Test** calls the system with the AE title of the first station in the list.

![The settings screen: a table of systems with host, port, AE title and options, and below it a table of stations with their kind, AE title, RIS and PACS](images/settings.png)

### Run the exam

1. Look at the worklist. It has the exams of today for all your stations.
2. Select **Run exam** on one row. **This sends simulated images to the patient of that order.**

To test without an order, select a station's button after **Unscheduled exam:**. The exam gets a
made-up patient, named `SIMULATED PATIENT`, with a patient ID that starts with `SIM-`.

The exam appears under **Exams**. It is complete when **State** is **Completed**, and **Stored** and
**Committed** show the same number twice, such as `21 of 21`. A `-` means that the step does not
apply. The log at the bottom shows each step.

![The main window after an exam: the worklist at the top, the finished exam with its state, stored and committed counts in the middle, and the log at the bottom](images/worklist.png)

Then check in your systems:

- The PACS has the study, under the right patient and accession number.
- The images show "SIMULATED".
- The dose report, echo report or PDF is in a series of its own.
- The RIS shows the order as performed, if **MPPS** is ticked for the RIS.

## Do everyday tasks

Clicks are counted from the main window. A system that is not marked as a test system adds one click
to confirm.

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
| Send your own files from a station | 2: **Settings**, its last field; then paste the path, and **Back to the worklist** |

### Set up stations

| Kind | Device | Usual exam |
|---|---|---|
| CT | Computed tomography | 20 slices, dose report |
| MR | Magnetic resonance | 20 slices |
| CR | Computed radiography | 1 image |
| DX | Digital radiography | 1 image, dose report |
| MG | Mammography | 4 views, dose report |
| IO, PX | Intra-oral and panoramic dental X-ray | 1 image |
| RF | Radiofluoroscopy | 1 cine, dose report |
| XA | X-ray angiography | 1 cine, dose report |
| US | Ultrasound and echocardiography | a still and a cine, echo report |
| IVUS | Intravascular ultrasound | 1 pullback |
| ECG | Electrocardiography | 12 leads, a PDF |
| EPS, HD | Electrophysiology, hemodynamics | 1 set of waveforms |
| NM | Nuclear medicine | 1 whole body scan |
| PT | Positron emission tomography (PET) | 20 slices |
| ES, XC | Endoscopy, photography | 1 colour image |
| OP | Ophthalmic photography | both eyes |
| OPT | Ophthalmic tomography | both eyes, a PDF |
| OT | Secondary capture | 1 image |
| DOC | Documents | 1 PDF |

Dose and echo reports are DICOM structured reports. Reports and PDFs have a series of their own. The
numbers in them are made up: they fit the images, but no patient.

- To add a station, select its kind after **Add a station:**. It uses the RIS and PACS of the last
  station in the list.
- To delete a station or a system, select **Remove** on its row.
- To add a system, such as a printer or a second PACS, select **Add a system**.
- To leave out the RIS or PACS steps, set the station's **RIS** or **PACS** to **None**.
- An AE title has 1 to 16 characters, without accents or backslashes. Each station needs its own.

For each system, these boxes say what it does.

| Box | Meaning when ticked |
|---|---|
| **MPPS** | As a RIS, it hears when exams start and end |
| **Notify** | As a RIS, it hears which objects the PACS has (Instance Availability Notification), after the storage |
| **Commit** | As a PACS, it is asked to take charge of the objects |
| **Printer** | It prints images |
| **Test system** | The application sends to it without asking |

### Work with the worklist

- Select **Refresh**, or press F5, to ask again.
- Untick **Today only** to see the other days. If nothing is scheduled today, you can also select
  **Show all dates**.
- A station that sends your own files has "(files)" next to its kind.

### Run an exam step by step

Use this to stop between two steps, or to discontinue an exam.

1. Tick **Step by step**.
2. Select **Start exam** on a worklist row, or select a station after **Unscheduled exam:**.
3. Press Enter for each next step, or select its button. The next step is highlighted.

The steps are **Start**, **Acquire**, **Store**, **Complete**, **Tell the RIS** and **Ask for
commitment**. You see only the steps that apply to your systems. **Acquire more** adds images.

### Discontinue an exam

**You cannot undo this.** **Discontinue** is offered while an exam is **In progress**.

1. Select **Discontinue** on the exam's row. Its state changes to **Discontinued**.

### Try again after a failure

The row of the exam shows the error in red. Correct the cause, then:

- Select **Finish**. It does everything that is left.
- If you work step by step, select the same step again.

The application keeps your exams when you close it. You can finish them later.

### See earlier studies and search the archive

1. Select **Priors** on a worklist row. You see what the PACS has of that patient ID.
2. Or select **Archive**. It opens with the studies of today.
3. In the search field, type a patient ID, an accession number or a name, family name first. Press
   Enter or select **Search**. The application looks for all three.

If your stations use more than one PACS, choose it in the list next to **Search**.

![The archive screen: a search field and a list of studies with date, kind, patient, accession number and number of objects, each with Get and Move buttons](images/archive.png)

### Copy a study to this computer

**The study may be of a real patient.** The application asks first if the archive is not marked as a
test system. Copies stay in the `received` folder until you delete them.

1. Select **Get** or **Move** on the study's row.

| Button | What happens | What it needs |
|---|---|---|
| **Get** | Copies the study over the connection that asks for it (C-GET). Uncompressed objects only | Nothing more |
| **Move** | The archive sends the study to the station (C-MOVE) | The archive knows the station's AE title, this computer's address and port `11113` |

The row then shows the result. For **Move**, the count is what the archive says it sent. For **Move**, the
log lists each object that arrived.

### Print an exam

**Print** appears once a system is ticked as a **Printer** in the settings.

1. Select **Print** on the exam's row. With more than one printer, select **Print on** and the name.

It prints the first frame of each image, up to 20 on a film. Compressed images, and your own files
that do not say "SIMULATED" in their pixels, are not printed. If the printer stops halfway, the exam
says how many images are out. Enter never prints.

### Export an exam for a CD or USB stick

1. Select **Export** on the exam's row. The exam shows the new folder, in `exports`.
2. Copy what is in that folder to the top of a CD or USB stick.

The folder has a DICOMDIR, as on the CD that a patient gets. **The files have the patient of the
exam.** Your own radiotherapy plans, presentation states and the like cannot be exported, nor an exam
with one of them.

### Send your own files

A station can send your DICOM files in place of made-up images: one file, or a folder with all that is
in it.

**Look at the images first.** The program cannot see what is in the pixels:

- Text in an image stays, unless the file says that it is there. Such files are refused, and so are
  documents, voice recordings and raw data. One refused file stops the exam before it starts.
- A face can be recognised in CT and MR images of a head.
- Compressed pixels are sent as they are. They do not get the "SIMULATED" mark, only their tags do.
  The log says how many images have no mark. Images whose pixels are not 8 or 16 bits do not get it
  either.
- ICC colour profiles are kept.

Use images of phantoms or volunteers, or files that were made anonymous before.

1. Select **Settings**.
2. In the station's **Send this file or folder instead** field, paste the path.
3. Select **Back to the worklist**.

Your files get the patient, the study and the dates of the exam, and new UIDs (unique identifiers).
Series stay apart, and references between the files still work. Names, texts, private elements,
overlays and the like are removed or replaced, and "SIMULATED" is burned into the pixels.

## Encrypt, name a user and compress

Each system in the settings has these three. All are off until you turn them on.

### Encrypt the connection to a system

1. In **Settings**, set **Port** to the system's TLS port. It is often another one.
2. Tick **TLS**. The application tests the connection at once. A certificate that is not known here is
   refused, and shown by its SHA-256 fingerprint.
3. **Compare the SHA-256 with that of the system itself.** Whoever is between you and that system
   could show you their own.
4. If they match, select **Trust** followed by the system's name.

To stop trusting a system, delete its file in the `tls/trusted` folder and restart the application.

A system may want to know this computer too (mutual authentication). Give it the certificate file that
the settings name after **Certificate of this computer**. The program makes it at the first use of
TLS, valid for ten years.

### Set what may connect to this computer

Use the list next to the port of this computer.

| Choice | Who may connect |
|---|---|
| **Not encrypted** | Anybody, without TLS |
| **TLS** | Anybody, over TLS |
| **TLS, from trusted systems only** | Trusted systems, over TLS |

The port takes either encrypted connections or plain ones, not both. If a system calls back over TLS,
with commitment results for example, set the port to TLS. Systems without TLS cannot call back then.
A system may use another certificate when it calls than when it is called: put that one in the
`tls/trusted` folder and restart.

### Use the certificates of your organisation

Put these files in the `tls` folder, next to your settings, and restart.

| File | What it is |
|---|---|
| `certificate.pem`, `key.pem` | The certificate of this computer, followed by any that vouch for it, and its key without a password |
| `authorities/` | Certificates of authorities: every system with a certificate that they signed is trusted. When this computer connects, the certificate must be for the host name in the settings |
| `trusted/` | Certificates of single systems |

TLS 1.3 is needed, or TLS 1.2 with ECDHE and AES-GCM. The certificate that this program makes has an
ECDSA key. A system that calls back needs a cipher suite for that, such as
`TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256`. Old devices that only have AES-CBC cannot connect. The TLS
port of a new dcm4chee cannot connect either until you change its cipher suites.

### Name a user

Fill in **User** and **Password** on the system's row. They go to the system with every connection.

**Without TLS, anybody on the network can read them.** The password is also **readable in the settings
file**, which only your account can open on Linux. Use an account made for testing.

This computer does not check the users that others name when they connect. It does not answer a system
that insists on a reply to that. Kerberos, SAML and JWT are not supported.

### Send images compressed

Choose a kind in the system's **Compression** list: RLE, JPEG Lossless, JPEG-LS or JPEG 2000. It is
always without loss.

- If the system does not accept that kind, the images go uncompressed and the exam says so.
- Files on this computer stay uncompressed. Your own files that are already compressed go as they are.
- Your own images may have pixels that these kinds cannot hold, such as 32 bits. Those go
  uncompressed, and the exam says how many.
- Images with something outside of the stored bits, such as an old overlay, are **not sent**, because
  compression would lose it.

## Run exams from the command line

`modality-emulator-cli` runs one command and exits. Use it for automated tests.

**Use it with test systems only.** It never asks before it sends. `exam` takes the first worklist exam
that matches, whoever the patient is. It changes the state of that order and adds simulated images to
that patient. Choose the exam with `--accession`, `--modality` or `--date`.

It starts the exam, makes the images and the report, sends them, completes the exam and waits for the
PACS to commit to keeping them.

### Write an automated test

First schedule a CT exam of a synthetic patient on your test RIS, for the station `SIM_CT` and with the
accession number `A1234`. This shell script then runs it.

```sh
#!/bin/sh
modality-emulator-cli exam --station SIM_CT \
    --worklist RIS@192.0.2.10:11112 --mpps RIS@192.0.2.10:11112 \
    --store PACS@192.0.2.20:11112 --commit PACS@192.0.2.20:11112 --listen 11113 \
    --accession A1234 --images 3
status=$?

case $status in
    0) echo "PASS" ;;
    1) echo "FAIL: see the output above" ;;
    2) echo "FAIL: wrong arguments" ;;
esac
exit $status
```

| Exit code | Meaning |
|---|---|
| 0 | Success |
| 1 | Failure |
| 2 | Wrong arguments. Nothing was sent. An option with an empty value counts as wrong |

If the RIS refuses the start of the exam, nothing is made or stored. If the images cannot be stored, the
exam is still completed, so that the order does not stay in progress, but the exit code is 1. If the RIS
refuses the end of the exam, the command stops there: no export, printing, notification or commitment.
If one of those four fails, the others are still tried, and the last line names what failed.

### Options of `exam`

A system is written `AE@host:port`, or `AE@host:port/tls` to encrypt the connection. Steps without a
system are left out.

| Option | What it does |
|---|---|
| `--worklist` | The RIS that has the worklist. Required |
| `--mpps` | The RIS that hears when the exam starts and ends |
| `--store` | The PACS that gets the objects |
| `--commit` | The PACS that is asked to take charge. Needs `--store` |
| `--station AE` | The emulator's AE title (default `MODALITY`). Only the exams scheduled for it are taken |
| `--any-station` | Also takes exams scheduled for other stations |
| `--accession`, `--modality` | Take only this accession number or modality |
| `--date` | `YYYYMMDD`, or a range `YYYYMMDD-YYYYMMDD` (default: any date) |
| `--images N` | How many images to make. The default is the usual exam of the kind |
| `--no-reports` | Leaves out the dose report, echo report or PDF. Otherwise it comes on top of the images: `--images 3` for CT makes 4 objects |
| `--template PATH` | Sends your own files in place of images. See "Send your own files" |
| `--discontinue` | Stops the exam instead of completing it |
| `--listen PORT` | Where the PACS delivers the commitment result. The PACS must know the station's AE title, address and this port, unless it answers on the same connection. `PORT/tls` takes encrypted connections only, and `PORT/mutual-tls` those of trusted systems only |
| `--timeout SECONDS` | How long to wait for that result (default 60) |
| `--compress HOW` | `rle`, `jpeg-lossless`, `jpeg-ls` or `jpeg-2000`. The output says how many images were compressed. Needs `--store` |
| `--user NAME` | Names a user to every system, with the password in the variable `MODALITY_EMULATOR_PASSWORD` |
| `--notify` | The RIS that is told which objects the PACS has. Needs `--store` |
| `--print` | The printer that prints the images |
| `--export DIR` | Writes the objects and a DICOMDIR to a new folder |
| `--dir DIR` | Where to keep the exams (default: `exams` in the current folder) |

`--help` lists every option.

### Run a single step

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

`query` lists studies, the series of a study (`--study`) or the objects of a series (`--series`).
`get` and `move` copy them to the `received` folder, whoever the patient is: use them with test systems
only. `move` counts what arrived, and fails if that is less than the archive says it sent.

The output has states, UIDs, accession numbers and your file paths, but never a patient's name, ID or
birth date. Exams are kept in `exams`, **with the patient data of the worklist**.

## Fix a problem

Errors show in red in the window and in the log. In the messages below, `NAME` stands for a name or AE
title of yours.

### Worklist and connection

| Message or symptom | Cause | What to do |
|---|---|---|
| `Nothing is scheduled today for NAME` | The RIS has no order today for that AE title and kind | Select **Show all dates**. Check the station's AE title and kind, and the schedule in the RIS |
| `No station has a RIS to ask for its worklist` | Every station has **RIS** set to **None** | In **Settings**, choose a RIS for a station |
| `no worklist from NAME:` followed by a reason | The query failed | Find the reason in the rows below. Then select **Refresh** |
| `no association with NAME at host:port` (connection refused, timed out) | Nothing answers there: wrong host or port, system stopped, or firewall | Check **Host** and **Port**, then select **Test** |
| `called AE title not recognized` | The **AE title** of the system in the settings is not the one that it uses | Correct it, then select **Test** |
| The association is rejected for another reason | The system may not know the station's AE title | Add the station's AE title in that system |
| `the peer uses TLS: turn TLS on here too` | The port expects TLS | Tick **TLS** for that system |
| `the peer has no TLS on this port, or only what is out of use` | Wrong port, no TLS, or old ciphers | Check the TLS port. The system needs TLS 1.3, or TLS 1.2 with ECDHE and AES-GCM |
| `its certificate is not trusted` | This computer does not know the certificate | Select **Test** in the settings, compare the SHA-256, then select **Trust** |
| `the peer does not trust the certificate of this computer` | The system does not know your certificate | Give it the file that the message names |

### Exams

| Message or symptom | Cause | What to do |
|---|---|---|
| `the RIS refused the start with status` or `the end with status` | The RIS rejects the MPPS message | Check the RIS log with that status. Then select **Finish** |
| `the RIS knows of the start, so it has to hear of the end` | **MPPS** was unticked after the exam started | Tick **MPPS** again, then select **Finish** |
| State **Completed, not stored** | The exam ended but the PACS does not have every object. The row says why | Correct the cause, then select **Finish** |
| `the peer does not accept SOP class` | The PACS does not take this kind of object | Allow the SOP class and transfer syntax for the station in the PACS |
| State **Completed, waiting for the PACS**, or commitment never arrives | The PACS cannot call back, or has not answered yet | Check that the PACS knows the station's AE title, this computer's address and port `11113`. Check the firewall and the TLS setting of the port. Look in the log for `connection from`. Then select **Ask for commitment** |
| `the archive did not take charge of` some objects | The PACS refused commitment for them | Check the PACS log with the reason code. Then select **Finish** |
| `cannot receive on port 11113` | Another program, or a second copy of this one, uses the port. Or **TLS, from trusted systems only** is chosen and no system is trusted yet | Close the other program or change the port. Or add a certificate to `tls/trusted` |
| `images sent uncompressed` | The PACS does not accept that compression, or the pixels cannot be compressed | Choose another **Compression**, or allow it in the PACS. Otherwise, no action is needed |
| `not compressed as` followed by a kind | An image holds data outside of its stored bits, and is not sent | Set **Compression** to **None**, then select **Finish** |
| No **Print** button | No system is ticked as **Printer**, or the exam has no image that can be printed (waveforms, PDF, compressed files, files without "SIMULATED") | Tick **Printer** for your printer. Print an exam with uncompressed images |
| `only 20 of 40 images were printed` (numbers vary) | The printer stopped halfway | Check the films before you print again |
| `It does not exist.` or `cannot use file` | The path of your own files is wrong, or one file is refused | Correct the path, or take the refused file out of the folder |

### Archive

| Message or symptom | Cause | What to do |
|---|---|---|
| No **Archive** button | No station has a PACS | Choose a **PACS** for a station |
| `Nothing found.` | No study matches | Type the family name first, or the exact patient ID or accession number |
| **Get** says that some objects failed | Get takes uncompressed objects only, and not every kind | Use **Move** |
| `the archive does not know` your station | The archive has no destination with that AE title | Add it there, with this computer's address and port `11113` |
| `the archive could not send to` your station (A702H) | The address or port in the archive is wrong, or blocked | Correct it in the archive and check the firewall |
| `the archive has nothing to send for this` | The study has no objects to send | Check the study in the archive |

### Settings

| Message or symptom | Cause | What to do |
|---|---|---|
| `Not saved:` followed by a reason | A value is not valid, such as two stations with one AE title | Correct the value that the reason names |
| `unreadable settings in` a file | The settings file is damaged. The application starts with default settings | Close the application and correct the file first. Leaving the settings screen, even without a change, saves default settings and renames the old file to `config.toml.damaged` |

## Where your files are

| Program | Folder |
|---|---|
| Application, Linux | `~/.local/share/modality-emulator`, or under `XDG_DATA_HOME` if you set it |
| Application, Windows | `%LOCALAPPDATA%\modality-emulator` |
| Command line | `exams` and `received` in the current folder, or `--dir`. `exam --listen` uses `exams/received` |

Set `MODALITY_EMULATOR_DIR` to use another folder. The command-line program uses the certificates of
that folder too.

| In the folder | Contents | Patient data |
|---|---|---|
| `config.toml` | Settings, with passwords in readable text | No |
| `exams/` | One folder for each exam, with its worklist entry and objects | **Yes, from the worklist** |
| `exports/` | Folders that you exported | **Yes, from the worklist** |
| `received/` | Objects copied or received from an archive | **Yes, from the archive** |
| `tls/` | Certificates, and the private key of this computer | No |

- **Delete** `exams`, `exports` and `received` when you no longer need them. Close the application
  first. The application never deletes them.
- **Other accounts of a Linux computer** cannot open the folder that the application creates. A folder that
  was there before, and the folders of the command-line program, keep their usual permissions: restrict
  access to them yourself.
- **Back up** `config.toml` and `tls` to keep your setup and certificate. Protect the copy: it holds
  passwords and a private key.

## Limits

- Names in ISO 2022 (a data set that switches character sets) are refused. UTF-8, Latin and Arabic
  sets work.
- A station has one RIS, for its worklist and MPPS, and one PACS, for storage and commitment.
- **Get** takes uncompressed objects only.
- Printing takes the first frame of uncompressed images, without colour palettes.
- An exported folder holds one exam. Radiotherapy plans, presentation states and the like cannot be
  exported.
- Compressed pixels in your own files get no "SIMULATED" mark.
- TLS needs 1.3, or 1.2 with ECDHE and AES-GCM.
- This computer does not check user names. Kerberos, SAML and JWT are not supported.
- DICOMweb, Unified Procedure Step (UPS) and fault injection are not available.
