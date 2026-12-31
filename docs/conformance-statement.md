# DICOM Conformance Statement

Product: DICOM Modality Emulator, version 1.0.0

Publisher: Mounir BOUSSETTA

DICOM Modality Emulator is a test tool. It is not a medical device. Do not use it for diagnosis or for the care of patients. The objects that it generates are synthetic.

## 1 Conformance statement overview

DICOM Modality Emulator is a desktop program and a command-line program. Both act as medical imaging equipment towards a RIS and a PACS under test. They emulate 22 kinds of equipment. A station queries a worklist, reports the progress of the exam, generates objects, stores them and asks the archive to commit them. It can also query and retrieve from an archive, notify a RIS of the availability of objects, print, and write a DICOM file-set to a folder.

Table 1: Network services

| Service | SOP class | UID | User (SCU) | Provider (SCP) |
|---|---|---|---|---|
| Verification | Verification SOP Class | 1.2.840.10008.1.1 | Yes | Yes |
| Worklist | Modality Worklist Information Model - FIND | 1.2.840.10008.5.1.4.31 | Yes | No |
| Procedure step | Modality Performed Procedure Step SOP Class | 1.2.840.10008.3.1.2.3.3 | Yes | No |
| Storage | The 23 classes of table 2, and any class of the user's own files (annex A.2) | See table 2 | Yes | See next row |
| Storage | The 203 classes of annex D | See annex D | See previous row | Yes |
| Storage commitment | Storage Commitment Push Model SOP Class | 1.2.840.10008.1.20.1 | Yes | No |
| Query | Study Root Query/Retrieve Information Model - FIND | 1.2.840.10008.5.1.4.1.2.2.1 | Yes | No |
| Retrieve | Study Root Query/Retrieve Information Model - MOVE | 1.2.840.10008.5.1.4.1.2.2.2 | Yes | No |
| Retrieve | Study Root Query/Retrieve Information Model - GET | 1.2.840.10008.5.1.4.1.2.2.3 | Yes | No |
| Availability | Instance Availability Notification SOP Class | 1.2.840.10008.5.1.4.33 | Yes | No |
| Print | Basic Grayscale Print Management Meta SOP Class | 1.2.840.10008.5.1.1.9 | Yes | No |
| Print | Basic Color Print Management Meta SOP Class | 1.2.840.10008.5.1.1.18 | Yes | No |

Table 2: Storage SOP classes of the generated objects

| SOP class | UID | Kinds |
|---|---|---|
| CT Image Storage | 1.2.840.10008.5.1.4.1.1.2 | CT |
| MR Image Storage | 1.2.840.10008.5.1.4.1.1.4 | MR |
| Computed Radiography Image Storage | 1.2.840.10008.5.1.4.1.1.1 | CR |
| Digital X-Ray Image Storage - For Presentation | 1.2.840.10008.5.1.4.1.1.1.1 | DX, PX |
| Digital Mammography X-Ray Image Storage - For Presentation | 1.2.840.10008.5.1.4.1.1.1.2 | MG |
| Digital Intra-Oral X-Ray Image Storage - For Presentation | 1.2.840.10008.5.1.4.1.1.1.3 | IO |
| X-Ray Radiofluoroscopic Image Storage | 1.2.840.10008.5.1.4.1.1.12.2 | RF |
| X-Ray Angiographic Image Storage | 1.2.840.10008.5.1.4.1.1.12.1 | XA |
| Ultrasound Image Storage | 1.2.840.10008.5.1.4.1.1.6.1 | US |
| Ultrasound Multi-frame Image Storage | 1.2.840.10008.5.1.4.1.1.3.1 | US, IVUS |
| 12-lead ECG Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.1.1 | ECG |
| Cardiac Electrophysiology Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.3.1 | EPS |
| Hemodynamic Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.2.1 | HD |
| Nuclear Medicine Image Storage | 1.2.840.10008.5.1.4.1.1.20 | NM |
| Positron Emission Tomography Image Storage | 1.2.840.10008.5.1.4.1.1.128 | PT |
| VL Endoscopic Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.1 | ES |
| VL Photographic Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.4 | XC |
| Ophthalmic Photography 8 Bit Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.5.1 | OP |
| Ophthalmic Tomography Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.5.4 | OPT |
| Encapsulated PDF Storage | 1.2.840.10008.5.1.4.1.1.104.1 | DOC, ECG, OPT |
| Secondary Capture Image Storage | 1.2.840.10008.5.1.4.1.1.7 | OT |
| X-Ray Radiation Dose SR Storage | 1.2.840.10008.5.1.4.1.1.88.67 | CT, DX, MG, RF, XA |
| Comprehensive SR Storage | 1.2.840.10008.5.1.4.1.1.88.33 | US |

Table 3: Media

| Service | File-set creator | File-set reader | File-set updater |
|---|---|---|---|
| DICOM file-set with DICOMDIR, in a folder | Yes | No | No |

Table 4: Not supported

| Function | Statement |
|---|---|
| C-CANCEL | Not supported. The program never sends it, and ignores it when it receives it. |
| SOP class extended negotiation | Not supported. The program proposes none and does not answer it. There are no relational queries. |
| Asynchronous operations window | Not supported. There is one outstanding operation per association. |
| Several character sets with code extensions (ISO 2022) in one data set | Not supported. See section 5. |
| Incoming user identity | Not supported. The listener ignores it and does not answer it. |
| Patient Root Query/Retrieve | Not supported. |
| Query/Retrieve and worklist as a provider | Not supported. |
| Storage commitment as a provider | Not supported. |
| DICOMweb (WADO-RS, STOW-RS, QIDO-RS) | Not supported. |
| Unified Procedure Step (UPS) | Not supported. |
| Print annotations, presentation LUTs and print jobs | Not supported. |
| Lossy compression by the program | Not supported. |

## 2 Introduction

### 2.1 Audience

This document is for people who connect a RIS, a PACS or a printer to the emulator. They need to know the DICOM standard.

### 2.2 Remarks

This statement describes what the program does. It does not guarantee that the program works with another system. Test each connection. The structure follows DICOM PS3.2.

The emulator changes data in the systems that it is connected to: it changes the state of orders and adds objects to patients. Use it with test systems only.

Generated objects carry the patient of the worklist item. The pixels, waveforms and documents are synthetic, but the patient attributes are those that the RIS sent. Objects that the program receives from an archive can be of real patients. It keeps them as they are, without encryption, until the user deletes them.

### 2.3 Terms

| Term | Meaning |
|---|---|
| Station | An emulated piece of equipment. It has its own AE title. |
| Kind | The type of a station, such as CT. There are 22 kinds. |
| Listener | The part of the program that accepts associations. |
| Exam | One procedure step at a station, with its objects. |
| Replay | Use of the user's own DICOM files in place of generated objects. |
| AE | Application Entity |
| IAN | Instance Availability Notification |
| MPPS | Modality Performed Procedure Step |
| MWL | Modality Worklist |
| SPS | Scheduled Procedure Step |

## 3 Networking

### 3.1 Implementation model

#### 3.1.1 Application data flow

| Real-world activity | Local AE | Direction | Remote system |
|---|---|---|---|
| Test a connection | Station | Starts an association, C-ECHO | Any |
| Get the worklist | Station | Starts an association, C-FIND | RIS |
| Start and end an exam | Station | Starts one association each, N-CREATE and N-SET | RIS |
| Store objects | Station | Starts an association, C-STORE | PACS |
| Request storage commitment | Station | Starts an association, N-ACTION | PACS |
| Receive the commitment result | Station | N-EVENT-REPORT on the same association, or on one that the listener accepts | PACS |
| Notify of availability | Station | Starts an association, N-CREATE | RIS |
| Search an archive | Station | Starts an association, C-FIND | PACS |
| Retrieve with C-GET | Station | Starts an association, C-GET, and receives C-STORE on it | PACS |
| Retrieve with C-MOVE | Station | Starts an association, C-MOVE. The listener accepts the association for C-STORE | PACS |
| Print | Station | Starts an association, N-GET, N-CREATE, N-SET, N-ACTION, N-DELETE | Printer |
| Receive objects | Listener | Accepts an association, C-STORE | Any |
| Answer a connection test | Listener | Accepts an association, C-ECHO | Any |

#### 3.1.2 Application entities

Each station is an application entity. The desktop program can have many stations. They share one listener, which answers to the AE titles of all of them. The command-line program is one station per run. All stations have the same network behaviour; they differ in their AE titles and in the objects that they generate.

#### 3.1.3 Order of the activities of an exam

The steps are in this order. A step is left out if it is not configured.

| Step | Activity | Condition |
|---|---|---|
| 1 | MWL query | The desktop program can also run an unscheduled exam without it |
| 2 | MPPS N-CREATE, IN PROGRESS | |
| 3 | Generation of the objects, or replay | |
| 4 | Storage | |
| 5 | MPPS N-SET, COMPLETED or DISCONTINUED | Also sent if the storage failed |
| 6 | IAN | Only if the archive accepted every object |
| 7 | Storage commitment request | Only if the archive accepted every object |

The command-line program does the export and the printing between steps 5 and 6. In the desktop program these are actions of the user. The desktop program can also run an exam step by step. The user then chooses when each step runs, and IAN and storage commitment only need one stored object.

### 3.2 Station AE

#### 3.2.1 SOP classes

The station AE provides standard conformance to the SOP classes of table 1.

#### 3.2.2 Association policies

| Parameter | Value |
|---|---|
| Application context name | DICOM Application Context Name, 1.2.840.10008.3.1.1.1 |
| Maximum PDU length received | 32762 bytes. A larger PDU is an error. |
| Maximum PDU length sent | The maximum of the peer, with at most 128 KiB of data. 32762 bytes if the peer gives none. |
| Associations as a requestor | A new one for each activity. No association stays open between activities. |
| Simultaneous associations as a requestor | The desktop program queries the worklists of up to 8 stations of one RIS at the same time. Activities of different exams can also overlap. |
| Simultaneous associations as an acceptor | 16. The listener closes further TCP connections without an A-ASSOCIATE-RJ. |
| Asynchronous operations | Not supported |
| Implementation class UID | 2.25.268051044599311345688996422911472681751 |
| Implementation version name | DICOM-rs 0.10.1 |

The implementation class UID and version name are those of the DICOM library that the program uses. They are also in the file meta information of the files that it writes.

| Time-out | Value |
|---|---|
| TCP connection | 10 s for each address of the host |
| Answer from a peer, and sending to a peer | 60 s |
| Answer to a C-MOVE request | 300 s for each response |
| Commitment result on the same association | 10 s, then the station releases the association |
| Idle association at the listener | 60 s |

These values cannot be configured.

| Limit | Value |
|---|---|
| Command set received | 64 KiB |
| Object received | 512 MiB |
| Any other data set received | 4 MiB, and 32 levels of nested sequences |
| Answers to one query | 10,000 items and 16 MiB. More is an error: the query gives no result. |
| Presentation contexts proposed | 128 |

#### 3.2.3 Presentation contexts for all services except storage

The station proposes one presentation context, with both transfer syntaxes in this order. It has the role of SCU and proposes no role selection, except for C-GET (section 3.2.11).

Table 5: Transfer syntaxes proposed

| Order | Transfer syntax | UID |
|---|---|---|
| 1 | Explicit VR Little Endian | 1.2.840.10008.1.2.1 |
| 2 | Implicit VR Little Endian | 1.2.840.10008.1.2 |

Table 6: Abstract syntaxes proposed, one per association

| Activity | Abstract syntax | UID |
|---|---|---|
| Test a connection | Verification SOP Class | 1.2.840.10008.1.1 |
| Get the worklist | Modality Worklist Information Model - FIND | 1.2.840.10008.5.1.4.31 |
| Start or end an exam | Modality Performed Procedure Step SOP Class | 1.2.840.10008.3.1.2.3.3 |
| Request storage commitment | Storage Commitment Push Model SOP Class | 1.2.840.10008.1.20.1 |
| Notify of availability | Instance Availability Notification SOP Class | 1.2.840.10008.5.1.4.33 |
| Search an archive | Study Root Query/Retrieve Information Model - FIND | 1.2.840.10008.5.1.4.1.2.2.1 |
| Retrieve with C-MOVE | Study Root Query/Retrieve Information Model - MOVE | 1.2.840.10008.5.1.4.1.2.2.2 |
| Print grey images | Basic Grayscale Print Management Meta SOP Class | 1.2.840.10008.5.1.1.9 |
| Print colour images | Basic Color Print Management Meta SOP Class | 1.2.840.10008.5.1.1.18 |

If the peer does not accept the context, the activity fails.

#### 3.2.4 Behaviour on communication failure

| Event | Behaviour |
|---|---|
| No TCP connection or no association | The activity fails. The program reports the reason. |
| Association rejected | The activity fails. The program reports the reason. |
| No answer in time, or the association is lost | The activity fails. |
| A response that belongs to another request | The activity fails. |
| The peer sends A-RELEASE-RQ in place of an answer | The activity fails. |

The program does not try again by itself. The user can repeat the activity in the desktop program. During storage, the station sends an A-ABORT after a failure. In query, retrieve and print, and when the archive refuses a commitment request, the station can close the TCP connection after a failure without an A-RELEASE or an A-ABORT.

#### 3.2.5 Verification

The station sends C-ECHO. Only status 0000H is a success.

#### 3.2.6 Modality Worklist

The desktop program sends one query for each station that has a RIS, when it starts, when the settings change and when the user asks for it. The command-line program sends one query per run and uses the first item of the answer for an exam.

Table 7: Matching keys

| Attribute | Tag | Desktop program | Command-line program |
|---|---|---|---|
| Accession Number | (0008,0050) | Universal | Value of `--accession`, otherwise universal |
| Scheduled Procedure Step Sequence | (0040,0100) | One item | One item |
| > Modality | (0008,0060) | Kind of the station | Value of `--modality`, otherwise universal |
| > Scheduled Station AE Title | (0040,0001) | AE title of the station | AE title of the station. Universal with `--any-station` |
| > Scheduled Procedure Step Start Date | (0040,0002) | Today by default. Universal if this setting is off | Date or range of `--date`, otherwise universal |

Table 8: Return keys, always sent without a value

| Level | Attributes |
|---|---|
| Worklist item | Referring Physician's Name (0008,0090), Referenced Study Sequence (0008,1110), Referenced Patient Sequence (0008,1120), Patient's Name (0010,0010), Patient ID (0010,0020), Issuer of Patient ID (0010,0021), Patient's Birth Date (0010,0030), Patient's Sex (0010,0040), Patient's Size (0010,1020), Patient's Weight (0010,1030), Medical Alerts (0010,2000), Allergies (0010,2110), Pregnancy Status (0010,21C0), Study Instance UID (0020,000D), Requesting Physician (0032,1032), Requested Procedure Description (0032,1060), Requested Procedure Code Sequence (0032,1064), Requested Procedure ID (0040,1001), Requested Procedure Priority (0040,1003) |
| Item of the Scheduled Procedure Step Sequence | Scheduled Procedure Step Start Time (0040,0003), Scheduled Performing Physician's Name (0040,0006), Scheduled Procedure Step Description (0040,0007), Scheduled Protocol Code Sequence (0040,0008), Scheduled Procedure Step ID (0040,0009), Scheduled Station Name (0040,0010), Scheduled Procedure Step Location (0040,0011) |

The query does not contain Specific Character Set (0008,0005). Annex B shows where each returned value goes. The program uses only the first item of the Scheduled Procedure Step Sequence.

Table 9: Status handling

| Status | Behaviour |
|---|---|
| FF00H, FF01H | Takes the item and waits for the next. |
| 0000H | The worklist is complete. |
| Any other | The query fails. The items received before are not used. |

If the item has no Study Instance UID, the program creates one. If the item has a Study Instance UID that is not valid, the program refuses the exam.

#### 3.2.7 Modality Performed Procedure Step

The station creates the SOP Instance UID of the step and sends it in the N-CREATE. It sends one N-CREATE and one N-SET. It sends no intermediate N-SET. Table B.2 of annex B lists the attributes.

N-SET sets these attributes:

| Attribute | Tag | Value |
|---|---|---|
| Performed Procedure Step End Date | (0040,0250) | Date of the end |
| Performed Procedure Step End Time | (0040,0251) | Time of the end |
| Performed Procedure Step Status | (0040,0252) | COMPLETED or DISCONTINUED |
| Performed Procedure Step Discontinuation Reason Code Sequence | (0040,0281) | Only for DISCONTINUED: 110513, DCM, "Discontinued for unspecified reason" |
| Performed Series Sequence | (0040,0340) | One item per series. One item without objects if the exam has none. |
| > Retrieve AE Title | (0008,0054) | Empty |
| > Series Description | (0008,103E) | SIMULATED |
| > Performing Physician's Name | (0008,1050) | Empty |
| > Operators' Name | (0008,1070) | Empty |
| > Referenced Image Sequence | (0008,1140) | The images of the series |
| > Protocol Name | (0018,1030) | SIMULATED |
| > Series Instance UID | (0020,000E) | UID of the series |
| > Referenced Non-Image Composite SOP Instance Sequence | (0040,0220) | The other objects of the series: waveforms, reports, documents |

The N-SET lists all objects that the exam made. This includes objects that the archive did not accept.

Table 10: Status handling

| Status | Behaviour |
|---|---|
| 0000H, 0107H, 0116H | Success |
| 0111H for N-CREATE | Success. The RIS has the step from an earlier attempt. |
| 0110H with Error ID (0000,0903) = A710H, for an N-SET that is repeated | Success. The RIS has recorded the earlier attempt. |
| Any other, for N-CREATE | The exam does not start. It stays scheduled. |
| Any other, for N-SET | The exam stays in progress. |

If there is no connection, the state of the exam does not change. If the answer is lost, the user of the desktop program can repeat the message. It then has the same SOP Instance UID, date and time. After a lost answer to the N-SET, only the same end, COMPLETED or DISCONTINUED, can be repeated.

If the objects cannot be made, the command-line program ends the exam as DISCONTINUED.

#### 3.2.8 Storage

The station opens one association for all the objects of an exam that the archive does not have. It sends them one after the other. It proposes one presentation context for each different combination of SOP class and transfer syntaxes in table 11.

Table 11: Presentation contexts for storage

| Object | Contexts for its SOP class | Transfer syntaxes in the context |
|---|---|---|
| Generated, or a file in Explicit VR Little Endian | One | Explicit VR Little Endian (1.2.840.10008.1.2.1), Implicit VR Little Endian (1.2.840.10008.1.2) |
| File in Implicit VR Little Endian | One | Implicit VR Little Endian (1.2.840.10008.1.2), Explicit VR Little Endian (1.2.840.10008.1.2.1) |
| Compressed file of the user | One | Only the transfer syntax of the file |
| Uncompressed image, with compression turned on | Two | First context: only the chosen transfer syntax of table 12. Second context: as in the first two rows |

The station converts between the two uncompressed transfer syntaxes if the archive chooses the other one. It never decompresses.

Table 12: Compression that can be turned on for an archive. It is off by default.

| Setting | Transfer syntax | UID |
|---|---|---|
| RLE | RLE Lossless | 1.2.840.10008.1.2.5 |
| JPEG Lossless | JPEG Lossless, Non-Hierarchical, First-Order Prediction (Process 14 [Selection Value 1]) | 1.2.840.10008.1.2.4.70 |
| JPEG-LS | JPEG-LS Lossless Image Compression | 1.2.840.10008.1.2.4.80 |
| JPEG 2000 | JPEG 2000 Image Compression (Lossless Only) | 1.2.840.10008.1.2.4.90 |

All four are lossless. The object keeps its SOP Instance UID. JPEG 2000 changes Photometric Interpretation (0028,0004) of colour images from RGB to YBR_RCT. The other attributes do not change.

Compression applies to uncompressed images that meet all of these conditions:

- The image has one sample per pixel, or it is unsigned RGB with Planar Configuration 0.
- Bits Allocated is 8 or 16.
- Bits Stored is 2 or more, and High Bit is Bits Stored minus 1.

Other images go uncompressed. If the archive does not accept the compressed transfer syntax, the image also goes uncompressed. An image with data outside its stored bits is not sent if it was to be compressed.

Table 13: Status handling

| Status | Behaviour |
|---|---|
| 0000H | The object is stored. |
| BxxxH | The object is stored. |
| Any other | The archive refused the object. The station goes on with the next one. |
| No answer in time, or the association is lost | The station sends an A-ABORT. It does not send the remaining objects. |
| No context accepted for an object | The object is not sent. The station goes on with the next one. |

The next attempt sends the objects that are not stored, and those that the archive did not commit.

#### 3.2.9 Storage commitment

The station sends N-ACTION to Storage Commitment Push Model SOP Instance, 1.2.840.10008.1.20.1.1, with Action Type ID 1. The data set has a new Transaction UID (0008,1195) and the Referenced SOP Sequence (0008,1199) with all objects that the archive accepted and has not committed yet.

| Status of the N-ACTION | Behaviour |
|---|---|
| 0000H | The station waits for the result. |
| Any other | The request fails. |

The archive can send the N-EVENT-REPORT in two ways:

- On the same association, within 10 s. The station answers the report and releases the association.
- On a new association to the listener. See section 3.3.5.

The station does not propose a role selection. The command-line program waits 60 s for the result by default (`--timeout`). It needs `--listen` to receive the result on a new association. The desktop program waits without a limit, also after a restart.

Table 14: Handling of the N-EVENT-REPORT

| Content | Behaviour |
|---|---|
| Object in the Referenced SOP Sequence (0008,1199) | The object is committed. |
| Object in the Failed SOP Sequence (0008,1198) | The object is not committed. The program keeps the Failure Reason (0008,1197). The next storage attempt sends the object again. |
| Object in neither sequence | The state of the object does not change. |
| Unknown Transaction UID | The report has no effect. The status of the answer is 0000H. |

The program does not evaluate Event Type ID (0000,1002). It evaluates the two sequences.

#### 3.2.10 Query

The program sends C-FIND at the levels STUDY, SERIES and IMAGE. The desktop program uses only STUDY. The matching values come from the user, from a worklist item (Patient ID) or from the date of today. The program refuses a query at STUDY level without a matching value.

Table 15: Keys. The matching keys are also return keys.

| Level | Matching keys | Return keys |
|---|---|---|
| STUDY | Study Date (0008,0020) (date or range), Accession Number (0008,0050), Modalities in Study (0008,0061), Patient's Name (0010,0010) (wild cards), Patient ID (0010,0020) | Study Time (0008,0030), Study Description (0008,1030), Study Instance UID (0020,000D), Study ID (0020,0010), Number of Study Related Series (0020,1206), Number of Study Related Instances (0020,1208) |
| SERIES | Study Instance UID (0020,000D), Modality (0008,0060) | Series Instance UID (0020,000E), Series Number (0020,0011), Series Description (0008,103E), Number of Series Related Instances (0020,1209) |
| IMAGE | Study Instance UID (0020,000D), Series Instance UID (0020,000E) | SOP Class UID (0008,0016), SOP Instance UID (0008,0018), Instance Number (0020,0013) |

Queries at STUDY level have Specific Character Set (0008,0005) with the value ISO_IR 192. The Study Instance UID at the levels SERIES and IMAGE, and the Series Instance UID at the level IMAGE, are unique keys and always have a value.

A search in the desktop program can send up to three queries for the same text: as a Patient ID, as an Accession Number if the text has at most 16 characters, and as a Patient's Name. For the name, `*` replaces spaces and is added at the end. A search without a text asks for the studies of today.

The status handling is that of table 9.

#### 3.2.11 Retrieve

The keys are Query/Retrieve Level (0008,0052), Study Instance UID (0020,000D), and also Series Instance UID (0020,000E) and SOP Instance UID (0008,0018) at the levels SERIES and IMAGE. The desktop program retrieves whole studies only.

**C-GET.** The station proposes 128 presentation contexts: one for Study Root Query/Retrieve Information Model - GET (1.2.840.10008.5.1.4.1.2.2.3), and one for each of the 127 storage classes that annex D marks with "Yes" in the column "C-GET". Each context has the transfer syntaxes of table 5. For the storage classes the station proposes the SCP role with role selection (SCU role 0, SCP role 1). The archive therefore has to send the objects uncompressed. Use C-MOVE for compressed objects and for the other storage classes. The station handles each C-STORE as section 3.3.4 says.

**C-MOVE.** The Move Destination (0000,0600) is the AE title of the station. The archive has to know this AE title, with the address and the listener port of the computer. The objects arrive at the listener, on an association that the archive starts.

Table 16: Status handling

| Status | Behaviour |
|---|---|
| FF00H, FF01H | Waits for the next response. |
| 0000H, B000H | The retrieval is complete. The program reports the number of failed sub-operations. |
| A801H for C-MOVE | Fails: the archive does not know the station. |
| A702H for C-MOVE | Fails: the archive could not send to the station. |
| Any other | Fails. |

A retrieval without any object is a failure.

#### 3.2.12 Instance Availability Notification

The station sends one N-CREATE with a new SOP Instance UID after the storage. In the desktop program, this service is off by default.

| Attribute | Tag | Value |
|---|---|---|
| Referenced Performed Procedure Step Sequence | (0008,1111) | One item, or none if the RIS was not told of the step |
| > Referenced SOP Class UID | (0008,1150) | Modality Performed Procedure Step SOP Class, 1.2.840.10008.3.1.2.3.3 |
| > Referenced SOP Instance UID | (0008,1155) | UID of the step |
| > Performed Workitem Code Sequence | (0040,4019) | Empty |
| Study Instance UID | (0020,000D) | UID of the study |
| Referenced Series Sequence | (0008,1115) | One item per series with stored objects |
| > Series Instance UID | (0020,000E) | UID of the series |
| > Referenced SOP Sequence | (0008,1199) | One item per stored object |
| >> Referenced SOP Class UID | (0008,1150) | SOP class of the object |
| >> Referenced SOP Instance UID | (0008,1155) | UID of the object |
| >> Instance Availability | (0008,0056) | ONLINE |
| >> Retrieve AE Title | (0008,0054) | AE title of the archive |

The program sets ONLINE because the archive accepted the object. It does not ask the archive.

The statuses 0000H, 0107H and 0116H are a success. Any other status is a failure.

#### 3.2.13 Print

The program prints grey images and colour images on separate associations.

Table 17: SOP classes of the print meta SOP classes that the program uses

| SOP class | UID | Operations |
|---|---|---|
| Printer SOP Class | 1.2.840.10008.5.1.1.16 | N-GET without an attribute list, on the Printer SOP Instance (1.2.840.10008.5.1.1.17). Answers N-EVENT-REPORT with 0000H. |
| Basic Film Session SOP Class | 1.2.840.10008.5.1.1.1 | N-CREATE, N-DELETE |
| Basic Film Box SOP Class | 1.2.840.10008.5.1.1.2 | N-CREATE, N-ACTION (print) |
| Basic Grayscale Image Box SOP Class | 1.2.840.10008.5.1.1.4 | N-SET |
| Basic Color Image Box SOP Class | 1.2.840.10008.5.1.1.4.1 | N-SET |

The operations are in this order: N-GET of the printer; N-CREATE of the film session; for each film N-CREATE of the film box, N-SET of each image box that is used, and N-ACTION on the film box; N-DELETE of the film session.

Table 18: Attributes sent

| Object | Attribute | Tag | Value |
|---|---|---|---|
| Film session | Number of Copies | (2000,0010) | 1 |
| Film session | Print Priority | (2000,0020) | MED |
| Film session | Film Session Label | (2000,0050) | SIMULATED |
| Film box | Image Display Format | (2010,0010) | STANDARD\\1,1 or 1,2 or 2,2 or 2,3 or 3,4 or 4,5 (columns, rows) |
| Film box | Film Orientation | (2010,0040) | PORTRAIT |
| Film box | Referenced Film Session Sequence | (2010,0500) | The film session |
| Image box | Image Box Position | (2020,0010) | From 1 |
| Image box | Basic Grayscale Image Sequence | (2020,0110) | MONOCHROME2, 8 bits |
| Image box | Basic Color Image Sequence | (2020,0111) | RGB, 8 bits, Planar Configuration 1 |
| Image box | > Pixel Aspect Ratio | (0028,0034) | Only if the pixels are not square |

The program does not send a film size, a medium type or a magnification. The printer uses its own defaults. A film has at most 20 images. The program prints the first frame of each image.

The program applies the rescale slope and intercept, and then the first window of the image. If the image has no window, it uses the range from the lowest to the highest value. It can print uncompressed images in MONOCHROME1 and MONOCHROME2 with 8 or 16 bits allocated, and in RGB and YBR_FULL with 8 bits. For an exam, it prints only the images that have the word SIMULATED in their pixels.

| Status or event | Behaviour |
|---|---|
| 0000H, 0107H, 0116H, BxxxH | Success |
| Any other | Printing stops. Films that are already printed stay printed. |
| Printer Status (2110,0010) is FAILURE | Printing does not start. |

### 3.3 Listener AE

#### 3.3.1 SOP classes

The listener provides standard conformance, as an SCP, to Verification SOP Class (1.2.840.10008.1.1) and to the storage SOP classes of annex D. As an SCU it receives the N-EVENT-REPORT of Storage Commitment Push Model SOP Class (1.2.840.10008.1.20.1).

The desktop program listens while it runs, after the settings were saved for the first time. The command-line program listens only during `move`, and during `exam` with `--listen`.

#### 3.3.2 Association acceptance

| Condition | Answer |
|---|---|
| The called AE title is that of a station. Outer spaces do not count. Upper and lower case differ. | Accepted |
| The called AE title is unknown | A-ASSOCIATE-RJ: permanent, service user, called AE title not recognized |
| Another application context name | A-ASSOCIATE-RJ: permanent, service user, application context name not supported |
| Another protocol version | A-ASSOCIATE-RJ: permanent, service user, no reason given |
| Any calling AE title | Accepted. The listener does not check the calling AE title. |
| No presentation context can be accepted | The association is accepted without any accepted context. |

#### 3.3.3 Accepted presentation contexts

| Abstract syntax | UID | Role of the listener | Transfer syntaxes |
|---|---|---|---|
| Verification SOP Class | 1.2.840.10008.1.1 | SCP | Table D.1 |
| Storage SOP classes | Table D.2 | SCP | Table D.1 |
| Storage Commitment Push Model SOP Class | 1.2.840.10008.1.20.1 | SCU | Table D.1, but see section 3.3.5 |

If the requestor sends a role selection for Storage Commitment Push Model, the listener answers with SCU role 0 and with the SCP role that the requestor proposed. It does not answer role selections for other classes.

The listener accepts the first transfer syntax in the list of the requestor that is in table D.1. The requestor's order decides. A requestor that wants a certain transfer syntax has to put it first or into a context of its own.

Table D.1 in annex D lists the 43 accepted transfer syntaxes. The listener does not accept Deflated Explicit VR Little Endian (1.2.840.10008.1.2.1.99), JPIP Referenced Deflate (1.2.840.10008.1.2.4.95) and JPIP HTJ2K Referenced Deflate (1.2.840.10008.1.2.4.205).

#### 3.3.4 Storage as a provider

The listener writes each object to a file, `<SOP Instance UID>.dcm`. It writes the data set as it was received, in the transfer syntax of the context, and does not decode it. The file meta information is new. Its Source Application Entity Title (0002,0016) is the AE title of the sender. This is storage of level 2 (full): all attributes stay, private ones too.

The listener does not compare the data set with the UIDs of the command. If the same SOP Instance UID arrives again, the new object replaces the file, also if its content is different.

Table 19: Status of the C-STORE response

| Status | Meaning |
|---|---|
| 0000H | The object is stored. |
| 0117H | The Affected SOP Instance UID is not a valid UID. |
| 0122H | The SOP class is not the one of the presentation context. |
| A700H | The file cannot be written. |
| C000H | The message has no data set, or its presentation context was not accepted. |

The program does not display, forward or delete the objects that it receives. They are not available to other systems.

#### 3.3.5 Storage commitment result

The archive starts an association to the AE title of the station that sent the request, and sends N-EVENT-REPORT. Table 14 describes the evaluation.

| Status of the response | Meaning |
|---|---|
| 0000H | The report was read. |
| 0110H | The report could not be read. |

The listener can read the report only in Explicit VR Little Endian (1.2.840.10008.1.2.1) and Implicit VR Little Endian (1.2.840.10008.1.2). Propose one of these first. If the first proposal is another transfer syntax of table D.1, the listener accepts it but answers the report with 0110H.

#### 3.3.6 Other messages

| Message | Behaviour |
|---|---|
| C-ECHO | Status 0000H |
| C-CANCEL | Ignored |
| Any other request | Status 0211H, unrecognized operation |

### 3.4 Network interfaces

The program uses TCP/IP, with or without TLS (section 6). It connects to IPv4 and IPv6 addresses and host names. The listener accepts connections on all IPv4 addresses of the computer. It does not listen on IPv6.

### 3.5 Configuration

#### 3.5.1 Desktop program

The settings are in the file `config.toml`.

| System | Folder |
|---|---|
| Linux | `$XDG_DATA_HOME/modality-emulator`, or `~/.local/share/modality-emulator` |
| Windows | `%LOCALAPPDATA%\modality-emulator` |
| Any, if this variable is set | The folder in `MODALITY_EMULATOR_DIR` |

Table 20: Settings and defaults

| Setting | Default |
|---|---|
| Listener port | 11113 |
| Protection of the listener | None. The others are TLS, and TLS with known certificates only. |
| Worklist of today only | On |
| Stations | One of each kind, 22 in total |
| Station: AE title | `SIM_` and the code of the kind, such as `SIM_CT` |
| Station: RIS and PACS | The systems `RIS` and `PACS` |
| Station: reports | On |
| Station: the user's own files | None |
| Remote systems | `RIS` and `PACS` |
| Remote system: AE title | `RIS` and `PACS` |
| Remote system: host and port | 127.0.0.1, 11112 |
| Remote system: MPPS | On |
| Remote system: IAN | Off |
| Remote system: storage commitment | On |
| Remote system: printer | Off |
| Remote system: test system | On. If it is off, the program asks the user before it runs an exam with this system, prints on it or retrieves from it. |
| Remote system: TLS | Off |
| Remote system: user and password | None |
| Remote system: compression | None |

An AE title has 1 to 16 ASCII characters, no backslash and no outer spaces. Each station has a different AE title. A station has one RIS and one PACS. The RIS receives the worklist queries, the MPPS and the IAN. The PACS receives the objects, the commitment requests, the queries and the retrievals.

#### 3.5.2 Command-line program

| Parameter | Option | Default |
|---|---|---|
| AE title of the station | `--station` | `MODALITY` |
| Remote system | `AE@host:port`, or `AE@host:port/tls` | None |
| Listener | `--listen PORT`, `PORT/tls` or `PORT/mutual-tls` | No listener |
| User | `--user`, with the password in `MODALITY_EMULATOR_PASSWORD` | None |
| Compression | `--compress` with `rle`, `jpeg-lossless`, `jpeg-ls` or `jpeg-2000` | None |
| Time to wait for the commitment result | `--timeout` | 60 s |
| Folder for exams | `--dir` | `exams` |
| Folder for retrieved objects | `--dir` | `received`. For `exam --listen`: `received` in the folder for exams |

Each activity of an exam can have its own remote system: `--worklist`, `--mpps`, `--store`, `--commit`, `--notify` and `--print`. The rules for AE titles are those of the desktop program.

## 4 Media interchange

The program writes the objects of one exam to a new folder as a DICOM file-set. It does not write to a disc. It is a file-set creator only.

| Item | Value |
|---|---|
| Directory | `DICOMDIR`, Media Storage Directory Storage, 1.2.840.10008.1.3.10 |
| Transfer syntax of the directory | Explicit VR Little Endian, 1.2.840.10008.1.2.1 |
| File names | `DICOM\IM000001`, `DICOM\IM000002` and so on |
| File-set ID (0004,1130) | Empty |
| Transfer syntax of the objects | That of the files of the exam: Explicit VR Little Endian (1.2.840.10008.1.2.1) for generated objects |
| Application profile | None claimed |

Table 21: Directory records

| Record | Keys |
|---|---|
| PATIENT | Patient's Name, Patient ID ("UNKNOWN" if it is empty) |
| STUDY | Study Date, Study Time, Study Description, Study Instance UID, Study ID (the Performed Procedure Step ID if it is empty), Accession Number |
| SERIES | Modality, Series Instance UID, Series Number |
| IMAGE | Instance Number |
| WAVEFORM | Instance Number, Content Date, Content Time |
| SR DOCUMENT | Instance Number, Content Date, Content Time, Concept Name Code Sequence, Completion Flag, Verification Flag. Also the concept modifiers and the Verification DateTime if they exist |
| KEY OBJECT DOC | Instance Number, Content Date, Content Time, Concept Name Code Sequence. Also the concept modifiers |
| ENCAP DOC | Instance Number, Content Date, Content Time, Concept Name Code Sequence, Document Title, MIME Type of Encapsulated Document |

Each record has the Specific Character Set of the object if there is one. An exam with other kinds of objects, such as presentation states or radiotherapy plans, cannot be exported. Such objects can only come from the user's own files.

## 5 Support of character sets

The program can read data sets with one of the character sets in table 22.

Table 22: Values of Specific Character Set (0008,0005)

| Value | Repertoire |
|---|---|
| None or ISO_IR 6 | Default |
| ISO_IR 100 | Latin alphabet No. 1 |
| ISO_IR 101 | Latin alphabet No. 2 |
| ISO_IR 109 | Latin alphabet No. 3 |
| ISO_IR 110 | Latin alphabet No. 4 |
| ISO_IR 144 | Cyrillic |
| ISO_IR 127 | Arabic |
| ISO_IR 126 | Greek |
| ISO_IR 138 | Hebrew |
| ISO_IR 13 | Japanese, JIS X 0201 |
| ISO_IR 166 | Thai |
| ISO_IR 192 | Unicode in UTF-8 |
| GB18030 | Chinese |
| GBK | Chinese |

Code extensions with several character sets are not supported. If (0008,0005) has more than one value and the data set contains escape sequences, the program cannot read the data set, and the query fails. If there are several values but no escape sequences, the program uses the first one. Use ISO_IR 192.

| Where | Specific Character Set |
|---|---|
| Generated objects and MPPS of a scheduled exam | That of the worklist item |
| Unscheduled exam | ISO_IR 192 |
| C-FIND at STUDY level | ISO_IR 192 |
| MWL query, C-FIND at SERIES and IMAGE level, IAN | Not sent |

## 6 Security

### 6.1 Secure transport

TLS is off by default. It can be turned on for each remote system, and for the listener. One protection applies to the whole listener port.

| Item | Value |
|---|---|
| Versions | TLS 1.2 and TLS 1.3 |
| Cipher suites of TLS 1.3 | TLS_AES_256_GCM_SHA384, TLS_AES_128_GCM_SHA256, TLS_CHACHA20_POLY1305_SHA256 |
| Cipher suites of TLS 1.2 | TLS_ECDHE_ECDSA_WITH_ and TLS_ECDHE_RSA_WITH_, each with AES_256_GCM_SHA384, AES_128_GCM_SHA256 and CHACHA20_POLY1305_SHA256 |
| Key exchange groups | secp384r1, x25519, secp256r1 |

The program does not claim conformance to a secure transport connection profile of DICOM PS3.15.

| Connection | Certificate of the emulator | Certificate of the peer |
|---|---|---|
| To a remote system | Sent if the peer asks for it | Has to be trusted |
| To the listener, setting TLS | Sent | Not requested |
| To the listener, setting known certificates only | Sent | Required, and has to be trusted |

A certificate is trusted in one of two cases:

- The same certificate is in the folder `tls/trusted`. The program then checks neither its names nor its dates.
- An authority in the folder `tls/authorities` signed it. The program then checks the dates, and for a remote system also the host name.

The program does not check revocation lists. It reads the certificates for the listener when the listener starts.

The program creates its own certificate at the first use of TLS. It is self-signed, with an ECDSA key on the curve P-384. The files are `tls/certificate.pem` and `tls/key.pem`, in PEM format. The user can replace them. The folder `tls` is in the folder of the settings (section 3.5.1), for both programs.

### 6.2 User identity

| Direction | Support |
|---|---|
| Outgoing | User identity type 1 (user name), or type 2 (user name and passcode) if there is a password. The program does not request a positive response. |
| Incoming | Not supported. The listener ignores the item and does not answer it. |
| Kerberos, SAML and JWT | Not supported |

Without TLS, the user name and the password go over the network in clear text.

### 6.3 Access to the listener

The listener does not check the calling AE title or the address of the peer. Without the setting for known certificates only, any system that can reach the port and knows an AE title of a station can store objects. Restrict the access to the port with a firewall.

### 6.4 Audit trail

The program does not send audit messages. The desktop program shows a log on the screen.

## Annex A: IOD contents

### A.1 Generated objects

Generated objects are in Explicit VR Little Endian (1.2.840.10008.1.2.1). Every object says that it is synthetic: images have the word SIMULATED in the pixels of every frame, waveforms have it in an annotation, and reports and documents have it in their text.

#### A.1.1 Objects of each kind of station

Table A.1: Images, waveforms and documents. The size is in columns x rows. The number is the default. The command-line program can make another number (`--images`).

| Kind | Name | Number | SOP class | UID | Format |
|---|---|---|---|---|---|
| CT | Computed tomography | 20 | CT Image Storage | 1.2.840.10008.5.1.4.1.1.2 | 512 x 512, 12 bits |
| MR | Magnetic resonance | 20 | MR Image Storage | 1.2.840.10008.5.1.4.1.1.4 | 256 x 256, 12 bits |
| CR | Computed radiography | 1 | Computed Radiography Image Storage | 1.2.840.10008.5.1.4.1.1.1 | 1024 x 1280, 10 bits |
| DX | Digital radiography | 1 | Digital X-Ray Image Storage - For Presentation | 1.2.840.10008.5.1.4.1.1.1.1 | 1024 x 1280, 12 bits |
| MG | Mammography | 4 | Digital Mammography X-Ray Image Storage - For Presentation | 1.2.840.10008.5.1.4.1.1.1.2 | 1024 x 1280, 12 bits |
| IO | Intra-oral radiography | 1 | Digital Intra-Oral X-Ray Image Storage - For Presentation | 1.2.840.10008.5.1.4.1.1.1.3 | 1024 x 768, 12 bits |
| PX | Panoramic X-ray | 1 | Digital X-Ray Image Storage - For Presentation | 1.2.840.10008.5.1.4.1.1.1.1 | 2048 x 1024, 12 bits |
| RF | Radiofluoroscopy | 1 | X-Ray Radiofluoroscopic Image Storage | 1.2.840.10008.5.1.4.1.1.12.2 | 512 x 512, 8 bits, 30 frames |
| XA | X-ray angiography | 1 | X-Ray Angiographic Image Storage | 1.2.840.10008.5.1.4.1.1.12.1 | 512 x 512, 8 bits, 30 frames |
| US | Ultrasound | 1 of 2 | Ultrasound Image Storage | 1.2.840.10008.5.1.4.1.1.6.1 | 640 x 480, 8 bits |
| US | Ultrasound | 1 of 2 | Ultrasound Multi-frame Image Storage | 1.2.840.10008.5.1.4.1.1.3.1 | 640 x 480, 8 bits, 30 frames |
| IVUS | Intravascular ultrasound | 1 | Ultrasound Multi-frame Image Storage | 1.2.840.10008.5.1.4.1.1.3.1 | 480 x 480, 8 bits, 30 frames |
| ECG | Electrocardiography | 1 | 12-lead ECG Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.1.1 | 12 channels, 500 Hz, 10 s, 16 bits |
| EPS | Cardiac electrophysiology | 1 | Cardiac Electrophysiology Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.3.1 | 6 channels, 1000 Hz, 10 s, 16 bits |
| HD | Hemodynamics | 1 | Hemodynamic Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.2.1 | 3 channels, 250 Hz, 10 s, 16 bits |
| NM | Nuclear medicine | 1 | Nuclear Medicine Image Storage | 1.2.840.10008.5.1.4.1.1.20 | 256 x 1024, 16 bits, 2 frames |
| PT | Positron emission tomography | 20 | Positron Emission Tomography Image Storage | 1.2.840.10008.5.1.4.1.1.128 | 128 x 128, 16 bits |
| ES | Endoscopy | 1 | VL Endoscopic Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.1 | 640 x 480, RGB, 8 bits |
| XC | Photography | 1 | VL Photographic Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.4 | 800 x 600, RGB, 8 bits |
| OP | Ophthalmic photography | 2 | Ophthalmic Photography 8 Bit Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.5.1 | 1024 x 1024, RGB, 8 bits |
| OPT | Ophthalmic tomography | 2 | Ophthalmic Tomography Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.5.4 | 512 x 480, 8 bits, 16 frames |
| DOC | Documents (PDF) | 1 | Encapsulated PDF Storage | 1.2.840.10008.5.1.4.1.1.104.1 | PDF, one page |
| OT | Secondary capture | 1 | Secondary Capture Image Storage | 1.2.840.10008.5.1.4.1.1.7 | 512 x 512, 8 bits |

A worklist item for the command-line program can have another modality code. The program then makes an OT object, with the Modality of the worklist item.

US makes a still image and a cine in turn: odd numbers are Ultrasound Image Storage, even numbers are Ultrasound Multi-frame Image Storage. The emulator does not generate "For Processing" images, enhanced CT images or enhanced MR images.

Table A.2: Reports. A station makes one report after the images if its setting is on. The report has a series of its own.

| Kind | SOP class | UID | Modality | Template |
|---|---|---|---|---|
| CT | X-Ray Radiation Dose SR Storage | 1.2.840.10008.5.1.4.1.1.88.67 | SR | TID 10011 |
| DX, MG, RF, XA | X-Ray Radiation Dose SR Storage | 1.2.840.10008.5.1.4.1.1.88.67 | SR | TID 10001 |
| US | Comprehensive SR Storage | 1.2.840.10008.5.1.4.1.1.88.33 | SR | TID 5200 |
| ECG, OPT | Encapsulated PDF Storage | 1.2.840.10008.5.1.4.1.1.104.1 | DOC | None |

#### A.1.2 Attributes of all generated objects

Annex B lists the attributes that come from the worklist. These attributes come from the program:

| Attribute | Tag | Value |
|---|---|---|
| SOP Class UID | (0008,0016) | Tables A.1 and A.2 |
| SOP Instance UID | (0008,0018) | New, `2.25.` and a random number (UUID) |
| Study Date, Series Date, Content Date | (0008,0020), (0008,0021), (0008,0023) | Date of the start of the exam |
| Study Time, Series Time, Content Time | (0008,0030), (0008,0031), (0008,0033) | Time of the start of the exam |
| Modality | (0008,0060) | From the worklist. SR or DOC for reports, DOC for documents. |
| Manufacturer | (0008,0070) | SIMULATED |
| Station Name | (0008,1010) | AE title of the station |
| Series Description | (0008,103E) | SIMULATED |
| Referenced Performed Procedure Step Sequence | (0008,1111) | The MPPS, if the RIS was told of it. Empty in structured reports without MPPS. |
| Series Instance UID | (0020,000E) | New |
| Series Number | (0020,0011) | 1 for the images. The next number for a report. |
| Instance Number | (0020,0013) | From 1 |
| Performed Procedure Step Start Date | (0040,0244) | Date of the start of the exam |
| Performed Procedure Step Start Time | (0040,0245) | Time of the start of the exam |
| Performed Procedure Step ID | (0040,0253) | 16 digits: date (YYMMDD) and time (HHMMSS) of the start of the exam, and 4 random digits |

Structured reports do not have the attributes of group 0040 in this table, and do not have Performed Procedure Step Description (0040,0254).

#### A.1.3 Attributes of all generated images

| Attribute | Tag | Value |
|---|---|---|
| Image Comments | (0020,4000) | SIMULATED |
| Samples per Pixel | (0028,0002) | 1 or 3 |
| Photometric Interpretation | (0028,0004) | MONOCHROME2 or RGB |
| Planar Configuration | (0028,0006) | 0, only for RGB |
| Bits Allocated | (0028,0100) | 8 for 8 bits stored, otherwise 16 |
| High Bit | (0028,0102) | Bits Stored minus 1 |
| Pixel Representation | (0028,0103) | 0 (unsigned) |

#### A.1.4 Attributes of each kind

Table A.3: Anatomy, laterality and orientation. "Empty" means that the attribute is there without a value. "-" means that the attribute is absent.

| Kind | Body Part Examined (0018,0015) | Image Laterality (0020,0062) | Patient Orientation (0020,0020) | View Position (0018,5101) |
|---|---|---|---|---|
| CT | CHEST | - | - | - |
| MR | HEAD | - | - | - |
| CR | CHEST | - | L\\F | PA |
| DX | CHEST | U | L\\F | PA |
| MG, image 1 | BREAST | R | P\\L | CC |
| MG, image 2 | BREAST | L | A\\R | CC |
| MG, image 3 | BREAST | R | P\\FL | MLO |
| MG, image 4 | BREAST | L | A\\FR | MLO |
| IO | - | R | A\\F | - |
| PX | JAW | B | L\\F | - |
| RF | ESOPHAGUS | - | Empty | - |
| XA | HEART | - | Empty | - |
| US, IVUS | HEART | - | Empty | - |
| NM | WHOLEBODY | - | Empty | - |
| PT | CHEST | - | - | - |
| ES | COLON | - | Empty | - |
| XC | BACK | - | Empty | - |
| OP, odd image | EYE | R | Empty | - |
| OP, even image | EYE | L | Empty | - |
| OPT, odd image | - | R | - | - |
| OPT, even image | - | L | - | - |
| OT | - | - | Empty | - |

OT and HD objects also have Laterality (0020,0060) without a value.

Table A.4: Geometry and display

| Kind | Geometry | Rescale | Window (centre, width) |
|---|---|---|---|
| CT | Pixel Spacing 0.78125 mm, axial slices of 5 mm, 5 mm apart, from the feet up. Patient Position HFS. Image Position, Image Orientation 1\\0\\0\\0\\1\\0, Frame of Reference UID | Slope 1, intercept -1024, HU | 40, 400 |
| MR | Pixel Spacing 0.9375 mm, otherwise as CT | - | 1700, 3400 |
| PT | Pixel Spacing 4 mm, slices as CT. Patient orientation by codes, no Patient Position | Slope 1, intercept 0, Units BQML | 10000, 20000 |
| CR | Imager Pixel Spacing 0.3 mm | - | 512, 1024 |
| DX | Imager Pixel Spacing 0.3 mm | Slope 1, intercept 0, US | 2048, 4096 |
| MG | Imager Pixel Spacing 0.2 mm | As DX | As DX |
| IO | Imager Pixel Spacing 0.04 mm | As DX | As DX |
| PX | Imager Pixel Spacing 0.1 mm | As DX | As DX |
| RF | Imager Pixel Spacing 0.5 mm, Frame Time 66.67 ms | - | - |
| XA | Imager Pixel Spacing 0.3 mm, Frame Time 66.67 ms | - | - |
| US | One ultrasound region, 0.04 cm per pixel, Frame Time 33.33 ms for the cine | - | - |
| IVUS | One ultrasound region, 0.002 cm per pixel, Frame Time 33.33 ms | - | - |
| NM | Pixel Spacing 2 mm. Frame 1 is anterior, frame 2 is posterior | - | 100, 200 |
| OP | Pixel Spacing 0.0125 mm | - | - |
| OPT | Pixel Spacing 0.004\\0.012 mm, frames 0.2 mm apart, Frame of Reference UID | - | - |

Other attributes:

- CT, CR, DX, MG, IO, PX, RF and XA images have KVP, X-Ray Tube Current, Exposure Time and Irradiation Event UID (0008,3010). For CT, each group of 20 images shares one irradiation event. For the other kinds, each image has its own.
- CT images have CTDIvol (0018,9345), 10 mGy, and the phantom type.
- DX, MG, IO and PX images have Presentation Intent Type (0008,0068) FOR PRESENTATION and Presentation LUT Shape (2050,0020) IDENTITY.
- NM and PT images have the Radiopharmaceutical Information Sequence. PT images have Decay Correction START. A viewer can calculate uptake values only if the worklist has the Patient's Weight.
- OPT images use functional groups, with Frame Laterality (0020,9072) and one stack. They have In-concatenation Number 1, In-concatenation Total Number 1 and Concatenation Frame Offset Number 0, although the image is not split.
- DX, MG, IO, PX, ES, XC, OP and OPT images have Lossy Image Compression (0028,2110) 00.
- DX, MG, IO, PX, OP, OPT and PDF objects have Burned In Annotation (0028,0301) NO. The word SIMULATED in the pixels does not identify a patient.
- Structured reports and OPT images have Manufacturer's Model Name `modality-emulator`, Device Serial Number SIMULATED, and the version number of the build in Software Versions (0018,1020).
- Structured reports have Completion Flag COMPLETE and Verification Flag UNVERIFIED. They refer to the images in the Current Requested Procedure Evidence Sequence (0040,A375). The PDF reports of ECG and OPT refer to them in the Source Instance Sequence (0042,0013).

### A.2 Replay of the user's own files

A station can use the user's own DICOM files in place of generated objects. This is a setting of the station in the desktop program, and `--template` in the command-line program.

If one file is refused, the exam does not start. Only pixels that are compressed while the header says that they are not are found after the start: the command-line program then discontinues the exam. The program refuses these files:

- Objects with a SOP class UID that does not start with 1.2.840.10008.5.1.4.1.1
- Encapsulated documents (classes that start with 1.2.840.10008.5.1.4.1.1.104), voice recordings (classes that start with 1.2.840.10008.5.1.4.1.1.9.4) and Raw Data Storage (1.2.840.10008.5.1.4.1.1.66)
- Files with the value YES in Burned In Annotation (0028,0301), Recognizable Visual Features (0028,0302) or Specimen Label in Image (0048,0010)
- Files in Explicit VR Big Endian (Retired) (1.2.840.10008.1.2.2) or Deflated Explicit VR Little Endian (1.2.840.10008.1.2.1.99)

The program leaves out DICOMDIR files, and files with a SOP Instance UID that it has read before.

| Content | Change |
|---|---|
| Patient, study, request and procedure step | Those of the exam, as in annex B |
| SOP Instance UID, Series Instance UID and other instance UIDs | New. References between the files stay consistent. |
| Modality, Series Number, Instance Number | Kept, if they have a value |
| Private attributes, overlays and curves | Removed |
| Free text | Replaced |
| Image Comments | SIMULATED |
| Uncompressed pixels | The word SIMULATED is burned in, where the format allows it |
| Compressed pixels | Not decompressed. Comments within JPEG, JPEG-LS and JPEG 2000 data are removed. The word SIMULATED is not burned in. |

An uncompressed file becomes Explicit VR Little Endian (1.2.840.10008.1.2.1). A compressed file keeps its transfer syntax.

This is not a de-identification according to a profile of DICOM PS3.15. The program cannot see text or faces in the pixels. Use files of phantoms, or files that were de-identified before.

The commands `store` and `print` of the command-line program take files without an exam. `store` sends them as they are and does not change any attribute, except with `--compress`.

## Annex B: Attribute mapping

Table B.1: From the worklist to the objects and the MPPS. "-" means that the attribute is not used there.

| Worklist attribute | Tag | Generated objects | MPPS N-CREATE |
|---|---|---|---|
| Specific Character Set | (0008,0005) | Same attribute | Same attribute |
| Accession Number | (0008,0050) | Same attribute | Scheduled Step Attributes Sequence > Accession Number |
| Referring Physician's Name | (0008,0090) | Same attribute | - |
| Referenced Study Sequence | (0008,1110) | Same attribute | Scheduled Step Attributes Sequence > Referenced Study Sequence |
| Referenced Patient Sequence | (0008,1120) | - | Same attribute |
| Patient's Name | (0010,0010) | Same attribute | Same attribute |
| Patient ID | (0010,0020) | Same attribute | Same attribute |
| Issuer of Patient ID | (0010,0021) | Same attribute | Same attribute |
| Patient's Birth Date | (0010,0030) | Same attribute | Same attribute |
| Patient's Sex | (0010,0040) | Same attribute | Same attribute |
| Patient's Size | (0010,1020) | Same attribute, only with a value | - |
| Patient's Weight | (0010,1030) | Same attribute, only with a value | - |
| Study Instance UID | (0020,000D) | Same attribute | Scheduled Step Attributes Sequence > Study Instance UID |
| Requested Procedure Description | (0032,1060) | Study Description (0008,1030); Request Attributes Sequence | Scheduled Step Attributes Sequence > Requested Procedure Description |
| Requested Procedure Code Sequence | (0032,1064) | Only structured reports: Referenced Request Sequence | Procedure Code Sequence (0008,1032) |
| Requested Procedure ID | (0040,1001) | Study ID (0020,0010); Request Attributes Sequence | Study ID (0020,0010); Scheduled Step Attributes Sequence > Requested Procedure ID |
| > Modality | (0008,0060) | Same attribute, except reports and documents | Same attribute |
| > Scheduled Procedure Step Description | (0040,0007) | Performed Procedure Step Description (0040,0254); Request Attributes Sequence | Performed Procedure Step Description (0040,0254); Scheduled Step Attributes Sequence > Scheduled Procedure Step Description |
| > Scheduled Protocol Code Sequence | (0040,0008) | Request Attributes Sequence | Performed Protocol Code Sequence (0040,0260); Scheduled Step Attributes Sequence > Scheduled Protocol Code Sequence |
| > Scheduled Procedure Step ID | (0040,0009) | Request Attributes Sequence | Scheduled Step Attributes Sequence > Scheduled Procedure Step ID |

The Request Attributes Sequence (0040,0275) is present if the worklist item has a Requested Procedure ID or a Scheduled Procedure Step ID. Structured reports have the Referenced Request Sequence (0040,A370) in its place, if the item has a Requested Procedure ID.

The other return keys of table 8 are not copied to the objects or to the MPPS: Medical Alerts, Allergies, Pregnancy Status, Requesting Physician, Requested Procedure Priority, Scheduled Performing Physician's Name, Scheduled Station Name, Scheduled Procedure Step Location and Scheduled Procedure Step Start Time.

Table B.2: Other attributes of the MPPS N-CREATE

| Attribute | Tag | Value |
|---|---|---|
| Performed Station AE Title | (0040,0241) | AE title of the station |
| Performed Station Name | (0040,0242) | Empty |
| Performed Location | (0040,0243) | Empty |
| Performed Procedure Step Start Date | (0040,0244) | Date of the start |
| Performed Procedure Step Start Time | (0040,0245) | Time of the start |
| Performed Procedure Step End Date | (0040,0250) | Empty |
| Performed Procedure Step End Time | (0040,0251) | Empty |
| Performed Procedure Step Status | (0040,0252) | IN PROGRESS |
| Performed Procedure Step ID | (0040,0253) | 16 digits: date (YYMMDD) and time (HHMMSS) of the start, and 4 random digits |
| Performed Procedure Type Description | (0040,0255) | Empty |
| Performed Procedure Step Discontinuation Reason Code Sequence | (0040,0281) | Empty |
| Performed Series Sequence | (0040,0340) | Empty |

Table B.3: Unscheduled exams of the desktop program

| Attribute | Value |
|---|---|
| Specific Character Set | ISO_IR 192 |
| Patient's Name | `SIMULATED^PATIENT` |
| Patient ID | SIM- and 8 random digits |
| Patient's Birth Date | 19700101 |
| Patient's Sex | O |
| Study Instance UID | New |
| Requested Procedure Description, Scheduled Procedure Step Description | "Unscheduled" and the code of the kind |
| Accession Number, Requested Procedure ID, Scheduled Procedure Step ID | Without a value |

If MPPS is on, the station also sends MPPS for an unscheduled exam. The RIS has to accept a step without an order.

## Annex C: Coded terminology

The program uses the coding schemes DCM (DICOM), SCT (SNOMED CT), LN (LOINC), UCUM and MDC (ISO/IEEE 11073). The codes cannot be configured. The program does not map the codes that it receives.

Table C.1: Images

| Kind | Attribute | Code | Scheme | Meaning |
|---|---|---|---|---|
| CT | CTDI Phantom Type Code Sequence | 113691 | DCM | IEC 320mm Body CT Dosimetry Phantom |
| DX | Anatomic Region Sequence | 816094009 | SCT | Chest |
| DX | View Code Sequence | 272479007 | SCT | postero-anterior |
| MG | Anatomic Region Sequence | 76752008 | SCT | Breast |
| MG | View Code Sequence | 399162004 | SCT | cranio-caudal |
| MG | View Code Sequence | 399368009 | SCT | medio-lateral oblique |
| IO, PX | Anatomic Region Sequence | 661005 | SCT | Jaw region |
| IO | Primary Anatomic Structure Sequence | 865995000 | SCT | Permanent maxillary right first molar tooth |
| NM | Radionuclide Code Sequence | 72454006 | SCT | `^99m^Technetium` |
| NM | Radiopharmaceutical Code Sequence | 96390006 | SCT | `Technetium Tc^99m^ medronate` |
| NM | View Code Sequence | 399321004 | SCT | Anterior projection |
| NM | View Code Sequence | 399001007 | SCT | Posterior projection |
| PT | Radionuclide Code Sequence | 77004003 | SCT | `^18^Fluorine` |
| PT | Radiopharmaceutical Code Sequence | 35321007 | SCT | `Fluorodeoxyglucose F^18^` |
| NM, PT | Patient Orientation Code Sequence | 102538003 | SCT | recumbent |
| NM, PT | Patient Orientation Modifier Code Sequence | 40199007 | SCT | supine |
| NM, PT | Patient Gantry Relationship Code Sequence | 102540008 | SCT | headfirst |
| ES | Anatomic Region Sequence | 71854001 | SCT | Colon |
| XC | Anatomic Region Sequence | 77568009 | SCT | Back |
| OP, OPT | Anatomic Region Sequence | 81745001 | SCT | Eye |
| OP, OPT | Primary Anatomic Structure Sequence | 5665001 | SCT | Retina |
| OP | Acquisition Device Type Code Sequence | 409898007 | SCT | Fundus Camera |
| OPT | Acquisition Device Type Code Sequence | 392012008 | SCT | Optical Coherence Tomography Scanner |

Table C.2: Waveform channels (Channel Source Sequence)

| Kind | Channel | Code | Scheme | Meaning |
|---|---|---|---|---|
| ECG | I | 2:1 | MDC | Lead I |
| ECG | II | 2:2 | MDC | Lead II |
| ECG | III | 2:61 | MDC | Lead III |
| ECG | aVR | 2:62 | MDC | aVR, augmented voltage, right |
| ECG | aVL | 2:63 | MDC | aVL, augmented voltage, left |
| ECG | aVF | 2:64 | MDC | aVF, augmented voltage, foot |
| ECG | V1 | 2:3 | MDC | Lead V1 |
| ECG | V2 | 2:4 | MDC | Lead V2 |
| ECG | V3 | 2:5 | MDC | Lead V3 |
| ECG | V4 | 2:6 | MDC | Lead V4 |
| ECG | V5 | 2:7 | MDC | Lead V5 |
| ECG | V6 | 2:8 | MDC | Lead V6 |
| EPS | II | 2:2 | MDC | Lead II |
| EPS | V1 | 2:3 | MDC | Lead V1 |
| EPS | HRA | 128591008 | SCT | High right atrium |
| EPS | HIS | 345000 | SCT | Atrioventricular bundle |
| EPS | CS | 90219004 | SCT | Coronary sinus |
| EPS | RVA | 128565007 | SCT | Apex of right ventricle |
| HD | II | 2:2 | MDC | Lead II |
| HD | AO | 128444004 | SCT | Aortic pressure waveform |
| HD | LV | 128438003 | SCT | Left ventricle pressure waveform |

The units of the channels are uV (microvolt) and mm[Hg] (mmHg), scheme UCUM.

Table C.3: MPPS

| Attribute | Code | Scheme | Meaning |
|---|---|---|---|
| Performed Procedure Step Discontinuation Reason Code Sequence | 110513 | DCM | Discontinued for unspecified reason |

Table C.4: Structured reports. The template column shows where the code is used.

| Code | Scheme | Meaning | Template |
|---|---|---|---|
| 110180 | DCM | Study Instance UID | 10001, 10011 |
| 111526 | DCM | DateTime Started | 10001 |
| 111631 | DCM | Average Glandular Dose | 10001 |
| 111636 | DCM | Entrance Exposure at RP | 10001 |
| 111637 | DCM | Accumulated Average Glandular Dose | 10001 |
| 113014 | DCM | Study | 10001, 10011 |
| 113016 | DCM | Performed Procedure Step | 10001, 10011 |
| 113611 | DCM | Stationary Acquisition | 10001 |
| 113622 | DCM | Single Plane | 10001 |
| 113631 | DCM | Pulsed | 10001 |
| 113691 | DCM | IEC 320mm Body CT Dosimetry Phantom | 10011 |
| 113701 | DCM | X-Ray Radiation Dose Report | 10001, 10011 |
| 113702 | DCM | Accumulated X-Ray Dose Data | 10001 |
| 113704 | DCM | Projection X-Ray | 10001 |
| 113705 | DCM | Scope of Accumulation | 10001, 10011 |
| 113706 | DCM | Irradiation Event X-Ray Data | 10001 |
| 113721 | DCM | Irradiation Event Type | 10001 |
| 113722 | DCM | Dose Area Product Total | 10001 |
| 113725 | DCM | Dose (RP) Total | 10001 |
| 113726 | DCM | Fluoro Dose Area Product Total | 10001 |
| 113727 | DCM | Acquisition Dose Area Product Total | 10001 |
| 113728 | DCM | Fluoro Dose (RP) Total | 10001 |
| 113729 | DCM | Acquisition Dose (RP) Total | 10001 |
| 113730 | DCM | Total Fluoro Time | 10001 |
| 113732 | DCM | Fluoro Mode | 10001 |
| 113733 | DCM | KVP | 10001, 10011 |
| 113734 | DCM | X-Ray Tube Current | 10001, 10011 |
| 113738 | DCM | Dose (RP) | 10001 |
| 113764 | DCM | Acquisition Plane | 10001 |
| 113768 | DCM | Number of Pulses | 10001 |
| 113769 | DCM | Irradiation Event UID | 10001, 10011 |
| 113780 | DCM | Reference Point Definition | 10001 |
| 113791 | DCM | Pulse Rate | 10001 |
| 113795 | DCM | Acquired Image | 10001 |
| 113809 | DCM | Start of X-Ray Irradiation | 10011 |
| 113810 | DCM | End of X-Ray Irradiation | 10011 |
| 113811 | DCM | CT Accumulated Dose Data | 10011 |
| 113812 | DCM | Total Number of Irradiation Events | 10011 |
| 113813 | DCM | CT Dose Length Product Total | 10011 |
| 113819 | DCM | CT Acquisition | 10011 |
| 113820 | DCM | CT Acquisition Type | 10011 |
| 113822 | DCM | CT Acquisition Parameters | 10011 |
| 113823 | DCM | Number of X-Ray Sources | 10011 |
| 113824 | DCM | Exposure Time | 10001, 10011 |
| 113825 | DCM | Scanning Length | 10011 |
| 113826 | DCM | Nominal Single Collimation Width | 10011 |
| 113827 | DCM | Nominal Total Collimation Width | 10011 |
| 113828 | DCM | Pitch Factor | 10011 |
| 113829 | DCM | CT Dose | 10011 |
| 113830 | DCM | Mean CTDIvol | 10011 |
| 113831 | DCM | CT X-Ray Source Parameters | 10011 |
| 113832 | DCM | Identification of the X-Ray Source | 10011 |
| 113833 | DCM | Maximum X-Ray Tube Current | 10011 |
| 113834 | DCM | Exposure Time per Rotation | 10011 |
| 113835 | DCM | CTDIw Phantom Type | 10011 |
| 113838 | DCM | DLP | 10011 |
| 113854 | DCM | Source of Dose Information | 10001, 10011 |
| 113855 | DCM | Total Acquisition Time | 10001 |
| 113856 | DCM | Automated Data Collection | 10001, 10011 |
| 113860 | DCM | 15cm from Isocenter toward Source | 10001 |
| 113865 | DCM | 4.2cm above Breast Support Surface | 10001 |
| 113957 | DCM | Fluoroscopy-Guided Projection Radiography System | 10001 |
| 113958 | DCM | Integrated Projection Radiography System | 10001 |
| 121005 | DCM | Observer Type | 5200, 10001, 10011 |
| 121007 | DCM | Device | 5200, 10001, 10011 |
| 121012 | DCM | Device Observer UID | 5200, 10001, 10011 |
| 121013 | DCM | Device Observer Name | 5200, 10001, 10011 |
| 121058 | DCM | Procedure reported | 10001, 10011 |
| 121106 | DCM | Comment | 10001, 10011 |
| 121126 | DCM | Performed Procedure Step SOP Instance UID | 10001, 10011 |
| 122130 | DCM | Dose Area Product | 10001 |
| 122142 | DCM | Acquisition Device Type | 10001 |
| 123014 | DCM | Target Region | 10001, 10011 |
| 125007 | DCM | Measurement Group | 5200 |
| 125200 | DCM | Adult Echocardiography Procedure Report | 5200 |
| 125203 | DCM | Acquisition Protocol | 5200 |
| 18026-5 | LN | Left Ventricular End Diastolic Volume | 5200 |
| 18043-0 | LN | Left Ventricular Ejection Fraction by US | 5200 |
| 18148-7 | LN | Left Ventricular End Systolic Volume | 5200 |
| 29436-3 | LN | Left Ventricle Internal End Diastolic Dimension | 5200 |
| 29438-9 | LN | Left Ventricle Internal Systolic Dimension | 5200 |
| 59776-5 | LN | Findings | 5200 |
| 7771000 | SCT | Left | 10001 |
| 24028007 | SCT | Right | 10001 |
| 32849002 | SCT | Esophagus | 10001 |
| 44491008 | SCT | Fluoroscopy | 10001 |
| 71651007 | SCT | Mammography | 10001 |
| 73056007 | SCT | Right breast | 10001 |
| 76752008 | SCT | Breast | 10001 |
| 77477000 | SCT | Computed tomography | 10011 |
| 80248007 | SCT | Left breast | 10001 |
| 80891009 | SCT | Heart | 10001 |
| 87878005 | SCT | Left Ventricle | 5200 |
| 116152004 | SCT | Spiral Acquisition | 10011 |
| 261004008 | SCT | Diagnostic Intent | 10001, 10011 |
| 272741003 | SCT | Laterality | 10001 |
| 363698007 | SCT | Finding Site | 5200 |
| 363703001 | SCT | Has Intent | 10001, 10011 |
| 399064001 | SCT | 2D mode | 5200 |
| 399264008 | SCT | Image Mode | 5200 |
| 816094009 | SCT | Chest | 10001, 10011 |

The units in the structured reports have the scheme UCUM: %, 1, Gy, Gy.m2, cm, kV, mA, mGy, mGy.cm, ml, mm, ms, s, {X-Ray sources}, {events}, {pulse}/s, {ratio}.

## Annex D: Presentation contexts that the listener accepts

Table D.1: Accepted transfer syntaxes

| Transfer syntax | UID |
|---|---|
| Implicit VR Little Endian | 1.2.840.10008.1.2 |
| Explicit VR Little Endian | 1.2.840.10008.1.2.1 |
| Encapsulated Uncompressed Explicit VR Little Endian | 1.2.840.10008.1.2.1.98 |
| Explicit VR Big Endian (Retired) | 1.2.840.10008.1.2.2 |
| JPEG Baseline (Process 1) | 1.2.840.10008.1.2.4.50 |
| JPEG Extended (Process 2 & 4) | 1.2.840.10008.1.2.4.51 |
| JPEG Lossless, Non-Hierarchical (Process 14) | 1.2.840.10008.1.2.4.57 |
| JPEG Lossless, Non-Hierarchical, First-Order Prediction (Process 14 [Selection Value 1]) | 1.2.840.10008.1.2.4.70 |
| JPEG-LS Lossless Image Compression | 1.2.840.10008.1.2.4.80 |
| JPEG-LS Lossy (Near-Lossless) Image Compression | 1.2.840.10008.1.2.4.81 |
| JPEG 2000 Image Compression (Lossless Only) | 1.2.840.10008.1.2.4.90 |
| JPEG 2000 Image Compression | 1.2.840.10008.1.2.4.91 |
| JPEG 2000 Part 2 Multi-component Image Compression (Lossless Only) | 1.2.840.10008.1.2.4.92 |
| JPEG 2000 Part 2 Multi-component Image Compression | 1.2.840.10008.1.2.4.93 |
| JPIP Referenced | 1.2.840.10008.1.2.4.94 |
| MPEG2 Main Profile / Main Level | 1.2.840.10008.1.2.4.100 |
| Fragmentable MPEG2 Main Profile / Main Level | 1.2.840.10008.1.2.4.100.1 |
| MPEG2 Main Profile / High Level | 1.2.840.10008.1.2.4.101 |
| Fragmentable MPEG2 Main Profile / High Level | 1.2.840.10008.1.2.4.101.1 |
| MPEG-4 AVC/H.264 High Profile / Level 4.1 | 1.2.840.10008.1.2.4.102 |
| Fragmentable MPEG-4 AVC/H.264 High Profile / Level 4.1 | 1.2.840.10008.1.2.4.102.1 |
| MPEG-4 AVC/H.264 BD-compatible High Profile / Level 4.1 | 1.2.840.10008.1.2.4.103 |
| Fragmentable MPEG-4 AVC/H.264 BD-compatible High Profile / Level 4.1 | 1.2.840.10008.1.2.4.103.1 |
| MPEG-4 AVC/H.264 High Profile / Level 4.2 For 2D Video | 1.2.840.10008.1.2.4.104 |
| Fragmentable MPEG-4 AVC/H.264 High Profile / Level 4.2 For 2D Video | 1.2.840.10008.1.2.4.104.1 |
| MPEG-4 AVC/H.264 High Profile / Level 4.2 For 3D Video | 1.2.840.10008.1.2.4.105 |
| Fragmentable MPEG-4 AVC/H.264 High Profile / Level 4.2 For 3D Video | 1.2.840.10008.1.2.4.105.1 |
| MPEG-4 AVC/H.264 Stereo High Profile / Level 4.2 | 1.2.840.10008.1.2.4.106 |
| Fragmentable MPEG-4 AVC/H.264 Stereo High Profile / Level 4.2 | 1.2.840.10008.1.2.4.106.1 |
| HEVC/H.265 Main Profile / Level 5.1 | 1.2.840.10008.1.2.4.107 |
| HEVC/H.265 Main 10 Profile / Level 5.1 | 1.2.840.10008.1.2.4.108 |
| JPEG XL Lossless | 1.2.840.10008.1.2.4.110 |
| JPEG XL JPEG Recompression | 1.2.840.10008.1.2.4.111 |
| JPEG XL | 1.2.840.10008.1.2.4.112 |
| High-Throughput JPEG 2000 Image Compression (Lossless Only) | 1.2.840.10008.1.2.4.201 |
| High-Throughput JPEG 2000 with RPCL Options Image Compression (Lossless Only) | 1.2.840.10008.1.2.4.202 |
| High-Throughput JPEG 2000 Image Compression | 1.2.840.10008.1.2.4.203 |
| JPIP HTJ2K Referenced | 1.2.840.10008.1.2.4.204 |
| RLE Lossless | 1.2.840.10008.1.2.5 |
| SMPTE ST 2110-20 Uncompressed Progressive Active Video | 1.2.840.10008.1.2.7.1 |
| SMPTE ST 2110-20 Uncompressed Interlaced Active Video | 1.2.840.10008.1.2.7.2 |
| SMPTE ST 2110-30 PCM Digital Audio | 1.2.840.10008.1.2.7.3 |
| Deflated Image Frame Compression | 1.2.840.10008.1.2.8.1 |

Table D.2: Accepted storage SOP classes

The listener accepts these 203 SOP classes in the transfer syntaxes of table D.1. The column "C-GET" shows the 127 classes that the station also proposes in a C-GET association. The listener does not accept storage classes outside this table, such as Hanging Protocol Storage (1.2.840.10008.5.1.4.38.1).

| SOP class | UID | C-GET |
|---|---|---|
| Computed Radiography Image Storage | 1.2.840.10008.5.1.4.1.1.1 | Yes |
| Digital X-Ray Image Storage - For Presentation | 1.2.840.10008.5.1.4.1.1.1.1 | Yes |
| Digital X-Ray Image Storage - For Processing | 1.2.840.10008.5.1.4.1.1.1.1.1 | Yes |
| Digital Mammography X-Ray Image Storage - For Presentation | 1.2.840.10008.5.1.4.1.1.1.2 | Yes |
| Digital Mammography X-Ray Image Storage - For Processing | 1.2.840.10008.5.1.4.1.1.1.2.1 | Yes |
| Digital Intra-Oral X-Ray Image Storage - For Presentation | 1.2.840.10008.5.1.4.1.1.1.3 | Yes |
| Digital Intra-Oral X-Ray Image Storage - For Processing | 1.2.840.10008.5.1.4.1.1.1.3.1 | Yes |
| CT Image Storage | 1.2.840.10008.5.1.4.1.1.2 | Yes |
| Enhanced CT Image Storage | 1.2.840.10008.5.1.4.1.1.2.1 | Yes |
| Legacy Converted Enhanced CT Image Storage | 1.2.840.10008.5.1.4.1.1.2.2 | Yes |
| CT Image Storage - For Processing | 1.2.840.10008.5.1.4.1.1.2.3 | Yes |
| Enhanced CT Image Storage - For Processing | 1.2.840.10008.5.1.4.1.1.2.4 | Yes |
| Legacy Converted Enhanced CT Image Storage - For Processing | 1.2.840.10008.5.1.4.1.1.2.5 | Yes |
| Ultrasound Multi-frame Image Storage (Retired) | 1.2.840.10008.5.1.4.1.1.3 | Yes |
| Ultrasound Multi-frame Image Storage | 1.2.840.10008.5.1.4.1.1.3.1 | Yes |
| MR Image Storage | 1.2.840.10008.5.1.4.1.1.4 | Yes |
| Enhanced MR Image Storage | 1.2.840.10008.5.1.4.1.1.4.1 | Yes |
| MR Spectroscopy Storage | 1.2.840.10008.5.1.4.1.1.4.2 | Yes |
| Enhanced MR Color Image Storage | 1.2.840.10008.5.1.4.1.1.4.3 | Yes |
| Legacy Converted Enhanced MR Image Storage | 1.2.840.10008.5.1.4.1.1.4.4 | Yes |
| Nuclear Medicine Image Storage (Retired) | 1.2.840.10008.5.1.4.1.1.5 | Yes |
| Ultrasound Image Storage (Retired) | 1.2.840.10008.5.1.4.1.1.6 | Yes |
| Ultrasound Image Storage | 1.2.840.10008.5.1.4.1.1.6.1 | Yes |
| Enhanced US Volume Storage | 1.2.840.10008.5.1.4.1.1.6.2 | Yes |
| Photoacoustic Image Storage | 1.2.840.10008.5.1.4.1.1.6.3 | Yes |
| Secondary Capture Image Storage | 1.2.840.10008.5.1.4.1.1.7 | Yes |
| Multi-frame Single Bit Secondary Capture Image Storage | 1.2.840.10008.5.1.4.1.1.7.1 | Yes |
| Multi-frame Grayscale Byte Secondary Capture Image Storage | 1.2.840.10008.5.1.4.1.1.7.2 | Yes |
| Multi-frame Grayscale Word Secondary Capture Image Storage | 1.2.840.10008.5.1.4.1.1.7.3 | Yes |
| Multi-frame True Color Secondary Capture Image Storage | 1.2.840.10008.5.1.4.1.1.7.4 | Yes |
| Standalone Overlay Storage (Retired) | 1.2.840.10008.5.1.4.1.1.8 | No |
| Standalone Curve Storage (Retired) | 1.2.840.10008.5.1.4.1.1.9 | No |
| Waveform Storage - Trial (Retired) | 1.2.840.10008.5.1.4.1.1.9.1 | No |
| 12-lead ECG Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.1.1 | Yes |
| General ECG Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.1.2 | Yes |
| Ambulatory ECG Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.1.3 | Yes |
| General 32-bit ECG Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.1.4 | Yes |
| Hemodynamic Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.2.1 | Yes |
| Cardiac Electrophysiology Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.3.1 | Yes |
| Basic Voice Audio Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.4.1 | Yes |
| General Audio Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.4.2 | Yes |
| Arterial Pulse Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.5.1 | No |
| Respiratory Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.6.1 | No |
| Multi-channel Respiratory Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.6.2 | No |
| Routine Scalp Electroencephalogram Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.7.1 | No |
| Electromyogram Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.7.2 | No |
| Electrooculogram Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.7.3 | No |
| Sleep Electroencephalogram Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.7.4 | No |
| Body Position Waveform Storage | 1.2.840.10008.5.1.4.1.1.9.8.1 | No |
| Waveform Presentation State Storage | 1.2.840.10008.5.1.4.1.1.9.100.1 | No |
| Waveform Acquisition Presentation State Storage | 1.2.840.10008.5.1.4.1.1.9.100.2 | No |
| Standalone Modality LUT Storage (Retired) | 1.2.840.10008.5.1.4.1.1.10 | No |
| Standalone VOI LUT Storage (Retired) | 1.2.840.10008.5.1.4.1.1.11 | No |
| Grayscale Softcopy Presentation State Storage | 1.2.840.10008.5.1.4.1.1.11.1 | Yes |
| Color Softcopy Presentation State Storage | 1.2.840.10008.5.1.4.1.1.11.2 | Yes |
| Pseudo-Color Softcopy Presentation State Storage | 1.2.840.10008.5.1.4.1.1.11.3 | Yes |
| Blending Softcopy Presentation State Storage | 1.2.840.10008.5.1.4.1.1.11.4 | Yes |
| XA/XRF Grayscale Softcopy Presentation State Storage | 1.2.840.10008.5.1.4.1.1.11.5 | Yes |
| Grayscale Planar MPR Volumetric Presentation State Storage | 1.2.840.10008.5.1.4.1.1.11.6 | Yes |
| Compositing Planar MPR Volumetric Presentation State Storage | 1.2.840.10008.5.1.4.1.1.11.7 | Yes |
| Advanced Blending Presentation State Storage | 1.2.840.10008.5.1.4.1.1.11.8 | Yes |
| Volume Rendering Volumetric Presentation State Storage | 1.2.840.10008.5.1.4.1.1.11.9 | Yes |
| Segmented Volume Rendering Volumetric Presentation State Storage | 1.2.840.10008.5.1.4.1.1.11.10 | Yes |
| Multiple Volume Rendering Volumetric Presentation State Storage | 1.2.840.10008.5.1.4.1.1.11.11 | Yes |
| Variable Modality LUT Softcopy Presentation State Storage | 1.2.840.10008.5.1.4.1.1.11.12 | Yes |
| X-Ray Angiographic Image Storage | 1.2.840.10008.5.1.4.1.1.12.1 | Yes |
| Enhanced XA Image Storage | 1.2.840.10008.5.1.4.1.1.12.1.1 | Yes |
| X-Ray Radiofluoroscopic Image Storage | 1.2.840.10008.5.1.4.1.1.12.2 | Yes |
| Enhanced XRF Image Storage | 1.2.840.10008.5.1.4.1.1.12.2.1 | Yes |
| X-Ray Angiographic Bi-Plane Image Storage (Retired) | 1.2.840.10008.5.1.4.1.1.12.3 | No |
| X-Ray 3D Angiographic Image Storage | 1.2.840.10008.5.1.4.1.1.13.1.1 | Yes |
| X-Ray 3D Craniofacial Image Storage | 1.2.840.10008.5.1.4.1.1.13.1.2 | Yes |
| Breast Tomosynthesis Image Storage | 1.2.840.10008.5.1.4.1.1.13.1.3 | Yes |
| Breast Projection X-Ray Image Storage - For Presentation | 1.2.840.10008.5.1.4.1.1.13.1.4 | Yes |
| Breast Projection X-Ray Image Storage - For Processing | 1.2.840.10008.5.1.4.1.1.13.1.5 | Yes |
| Intravascular Optical Coherence Tomography Image Storage - For Presentation | 1.2.840.10008.5.1.4.1.1.14.1 | Yes |
| Intravascular Optical Coherence Tomography Image Storage - For Processing | 1.2.840.10008.5.1.4.1.1.14.2 | Yes |
| Nuclear Medicine Image Storage | 1.2.840.10008.5.1.4.1.1.20 | Yes |
| Parametric Map Storage | 1.2.840.10008.5.1.4.1.1.30 | Yes |
| Raw Data Storage | 1.2.840.10008.5.1.4.1.1.66 | Yes |
| Spatial Registration Storage | 1.2.840.10008.5.1.4.1.1.66.1 | Yes |
| Spatial Fiducials Storage | 1.2.840.10008.5.1.4.1.1.66.2 | Yes |
| Deformable Spatial Registration Storage | 1.2.840.10008.5.1.4.1.1.66.3 | Yes |
| Segmentation Storage | 1.2.840.10008.5.1.4.1.1.66.4 | Yes |
| Surface Segmentation Storage | 1.2.840.10008.5.1.4.1.1.66.5 | Yes |
| Tractography Results Storage | 1.2.840.10008.5.1.4.1.1.66.6 | No |
| Label Map Segmentation Storage | 1.2.840.10008.5.1.4.1.1.66.7 | No |
| Height Map Segmentation Storage | 1.2.840.10008.5.1.4.1.1.66.8 | No |
| Real World Value Mapping Storage | 1.2.840.10008.5.1.4.1.1.67 | Yes |
| Surface Scan Mesh Storage | 1.2.840.10008.5.1.4.1.1.68.1 | No |
| Surface Scan Point Cloud Storage | 1.2.840.10008.5.1.4.1.1.68.2 | No |
| VL Image Storage - Trial (Retired) | 1.2.840.10008.5.1.4.1.1.77.1 | No |
| VL Endoscopic Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.1 | Yes |
| Video Endoscopic Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.1.1 | Yes |
| VL Microscopic Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.2 | Yes |
| Video Microscopic Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.2.1 | Yes |
| VL Slide-Coordinates Microscopic Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.3 | Yes |
| VL Photographic Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.4 | Yes |
| Video Photographic Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.4.1 | Yes |
| Ophthalmic Photography 8 Bit Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.5.1 | Yes |
| Ophthalmic Photography 16 Bit Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.5.2 | Yes |
| Stereometric Relationship Storage | 1.2.840.10008.5.1.4.1.1.77.1.5.3 | Yes |
| Ophthalmic Tomography Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.5.4 | Yes |
| Wide Field Ophthalmic Photography Stereographic Projection Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.5.5 | Yes |
| Wide Field Ophthalmic Photography 3D Coordinates Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.5.6 | Yes |
| Ophthalmic Optical Coherence Tomography En Face Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.5.7 | Yes |
| Ophthalmic Optical Coherence Tomography B-scan Volume Analysis Storage | 1.2.840.10008.5.1.4.1.1.77.1.5.8 | Yes |
| VL Whole Slide Microscopy Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.6 | Yes |
| Dermoscopic Photography Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.7 | Yes |
| Confocal Microscopy Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.8 | Yes |
| Confocal Microscopy Tiled Pyramidal Image Storage | 1.2.840.10008.5.1.4.1.1.77.1.9 | Yes |
| VL Multi-frame Image Storage - Trial (Retired) | 1.2.840.10008.5.1.4.1.1.77.2 | No |
| Lensometry Measurements Storage | 1.2.840.10008.5.1.4.1.1.78.1 | No |
| Autorefraction Measurements Storage | 1.2.840.10008.5.1.4.1.1.78.2 | No |
| Keratometry Measurements Storage | 1.2.840.10008.5.1.4.1.1.78.3 | No |
| Subjective Refraction Measurements Storage | 1.2.840.10008.5.1.4.1.1.78.4 | No |
| Visual Acuity Measurements Storage | 1.2.840.10008.5.1.4.1.1.78.5 | No |
| Spectacle Prescription Report Storage | 1.2.840.10008.5.1.4.1.1.78.6 | No |
| Ophthalmic Axial Measurements Storage | 1.2.840.10008.5.1.4.1.1.78.7 | No |
| Intraocular Lens Calculations Storage | 1.2.840.10008.5.1.4.1.1.78.8 | No |
| Macular Grid Thickness and Volume Report Storage | 1.2.840.10008.5.1.4.1.1.79.1 | No |
| Ophthalmic Visual Field Static Perimetry Measurements Storage | 1.2.840.10008.5.1.4.1.1.80.1 | No |
| Ophthalmic Thickness Map Storage | 1.2.840.10008.5.1.4.1.1.81.1 | No |
| Corneal Topography Map Storage | 1.2.840.10008.5.1.4.1.1.82.1 | No |
| Text SR Storage - Trial (Retired) | 1.2.840.10008.5.1.4.1.1.88.1 | No |
| Audio SR Storage - Trial (Retired) | 1.2.840.10008.5.1.4.1.1.88.2 | No |
| Detail SR Storage - Trial (Retired) | 1.2.840.10008.5.1.4.1.1.88.3 | No |
| Comprehensive SR Storage - Trial (Retired) | 1.2.840.10008.5.1.4.1.1.88.4 | No |
| Basic Text SR Storage | 1.2.840.10008.5.1.4.1.1.88.11 | Yes |
| Enhanced SR Storage | 1.2.840.10008.5.1.4.1.1.88.22 | Yes |
| Comprehensive SR Storage | 1.2.840.10008.5.1.4.1.1.88.33 | Yes |
| Comprehensive 3D SR Storage | 1.2.840.10008.5.1.4.1.1.88.34 | Yes |
| Extensible SR Storage | 1.2.840.10008.5.1.4.1.1.88.35 | Yes |
| Procedure Log Storage | 1.2.840.10008.5.1.4.1.1.88.40 | Yes |
| Mammography CAD SR Storage | 1.2.840.10008.5.1.4.1.1.88.50 | Yes |
| Key Object Selection Document Storage | 1.2.840.10008.5.1.4.1.1.88.59 | Yes |
| Chest CAD SR Storage | 1.2.840.10008.5.1.4.1.1.88.65 | Yes |
| X-Ray Radiation Dose SR Storage | 1.2.840.10008.5.1.4.1.1.88.67 | Yes |
| Radiopharmaceutical Radiation Dose SR Storage | 1.2.840.10008.5.1.4.1.1.88.68 | Yes |
| Colon CAD SR Storage | 1.2.840.10008.5.1.4.1.1.88.69 | Yes |
| Implantation Plan SR Storage | 1.2.840.10008.5.1.4.1.1.88.70 | Yes |
| Acquisition Context SR Storage | 1.2.840.10008.5.1.4.1.1.88.71 | Yes |
| Simplified Adult Echo SR Storage | 1.2.840.10008.5.1.4.1.1.88.72 | Yes |
| Patient Radiation Dose SR Storage | 1.2.840.10008.5.1.4.1.1.88.73 | Yes |
| Planned Imaging Agent Administration SR Storage | 1.2.840.10008.5.1.4.1.1.88.74 | No |
| Performed Imaging Agent Administration SR Storage | 1.2.840.10008.5.1.4.1.1.88.75 | No |
| Enhanced X-Ray Radiation Dose SR Storage | 1.2.840.10008.5.1.4.1.1.88.76 | Yes |
| Waveform Annotation SR Storage | 1.2.840.10008.5.1.4.1.1.88.77 | Yes |
| Content Assessment Results Storage | 1.2.840.10008.5.1.4.1.1.90.1 | Yes |
| Microscopy Bulk Simple Annotations Storage | 1.2.840.10008.5.1.4.1.1.91.1 | Yes |
| Encapsulated PDF Storage | 1.2.840.10008.5.1.4.1.1.104.1 | Yes |
| Encapsulated CDA Storage | 1.2.840.10008.5.1.4.1.1.104.2 | Yes |
| Encapsulated STL Storage | 1.2.840.10008.5.1.4.1.1.104.3 | Yes |
| Encapsulated OBJ Storage | 1.2.840.10008.5.1.4.1.1.104.4 | Yes |
| Encapsulated MTL Storage | 1.2.840.10008.5.1.4.1.1.104.5 | Yes |
| Positron Emission Tomography Image Storage | 1.2.840.10008.5.1.4.1.1.128 | Yes |
| Legacy Converted Enhanced PET Image Storage | 1.2.840.10008.5.1.4.1.1.128.1 | Yes |
| Standalone PET Curve Storage (Retired) | 1.2.840.10008.5.1.4.1.1.129 | No |
| Enhanced PET Image Storage | 1.2.840.10008.5.1.4.1.1.130 | Yes |
| Basic Structured Display Storage | 1.2.840.10008.5.1.4.1.1.131 | Yes |
| CT Defined Procedure Protocol Storage | 1.2.840.10008.5.1.4.1.1.200.1 | No |
| CT Performed Procedure Protocol Storage | 1.2.840.10008.5.1.4.1.1.200.2 | No |
| Protocol Approval Storage | 1.2.840.10008.5.1.4.1.1.200.3 | No |
| XA Defined Procedure Protocol Storage | 1.2.840.10008.5.1.4.1.1.200.7 | No |
| XA Performed Procedure Protocol Storage | 1.2.840.10008.5.1.4.1.1.200.8 | No |
| Inventory Storage | 1.2.840.10008.5.1.4.1.1.201.1 | No |
| RT Image Storage | 1.2.840.10008.5.1.4.1.1.481.1 | Yes |
| RT Dose Storage | 1.2.840.10008.5.1.4.1.1.481.2 | Yes |
| RT Structure Set Storage | 1.2.840.10008.5.1.4.1.1.481.3 | Yes |
| RT Beams Treatment Record Storage | 1.2.840.10008.5.1.4.1.1.481.4 | Yes |
| RT Plan Storage | 1.2.840.10008.5.1.4.1.1.481.5 | Yes |
| RT Brachy Treatment Record Storage | 1.2.840.10008.5.1.4.1.1.481.6 | Yes |
| RT Treatment Summary Record Storage | 1.2.840.10008.5.1.4.1.1.481.7 | Yes |
| RT Ion Plan Storage | 1.2.840.10008.5.1.4.1.1.481.8 | Yes |
| RT Ion Beams Treatment Record Storage | 1.2.840.10008.5.1.4.1.1.481.9 | Yes |
| RT Physician Intent Storage | 1.2.840.10008.5.1.4.1.1.481.10 | No |
| RT Segment Annotation Storage | 1.2.840.10008.5.1.4.1.1.481.11 | No |
| RT Radiation Set Storage | 1.2.840.10008.5.1.4.1.1.481.12 | No |
| C-Arm Photon-Electron Radiation Storage | 1.2.840.10008.5.1.4.1.1.481.13 | No |
| Tomotherapeutic Radiation Storage | 1.2.840.10008.5.1.4.1.1.481.14 | No |
| Robotic-Arm Radiation Storage | 1.2.840.10008.5.1.4.1.1.481.15 | No |
| RT Radiation Record Set Storage | 1.2.840.10008.5.1.4.1.1.481.16 | No |
| RT Radiation Salvage Record Storage | 1.2.840.10008.5.1.4.1.1.481.17 | No |
| Tomotherapeutic Radiation Record Storage | 1.2.840.10008.5.1.4.1.1.481.18 | No |
| C-Arm Photon-Electron Radiation Record Storage | 1.2.840.10008.5.1.4.1.1.481.19 | No |
| Robotic Radiation Record Storage | 1.2.840.10008.5.1.4.1.1.481.20 | No |
| RT Radiation Set Delivery Instruction Storage | 1.2.840.10008.5.1.4.1.1.481.21 | No |
| RT Treatment Preparation Storage | 1.2.840.10008.5.1.4.1.1.481.22 | No |
| Enhanced RT Image Storage | 1.2.840.10008.5.1.4.1.1.481.23 | No |
| Enhanced Continuous RT Image Storage | 1.2.840.10008.5.1.4.1.1.481.24 | No |
| RT Patient Position Acquisition Instruction Storage | 1.2.840.10008.5.1.4.1.1.481.25 | No |
| DICOS CT Image Storage | 1.2.840.10008.5.1.4.1.1.501.1 | No |
| DICOS Digital X-Ray Image Storage - For Presentation | 1.2.840.10008.5.1.4.1.1.501.2.1 | No |
| DICOS Digital X-Ray Image Storage - For Processing | 1.2.840.10008.5.1.4.1.1.501.2.2 | No |
| DICOS Threat Detection Report Storage | 1.2.840.10008.5.1.4.1.1.501.3 | No |
| DICOS 2D AIT Storage | 1.2.840.10008.5.1.4.1.1.501.4 | No |
| DICOS 3D AIT Storage | 1.2.840.10008.5.1.4.1.1.501.5 | No |
| DICOS Quadrupole Resonance (QR) Storage | 1.2.840.10008.5.1.4.1.1.501.6 | No |
| Eddy Current Image Storage | 1.2.840.10008.5.1.4.1.1.601.1 | No |
| Eddy Current Multi-frame Image Storage | 1.2.840.10008.5.1.4.1.1.601.2 | No |
| Thermography Image Storage | 1.2.840.10008.5.1.4.1.1.601.3 | No |
| Thermography Multi-frame Image Storage | 1.2.840.10008.5.1.4.1.1.601.4 | No |
| Ultrasound Waveform Storage | 1.2.840.10008.5.1.4.1.1.601.5 | No |
