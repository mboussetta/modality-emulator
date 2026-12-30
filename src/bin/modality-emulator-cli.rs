//! The command-line program, for automated tests. Prints states and UIDs, never who the patient is:
//! no names, patient IDs or birth dates.

use std::collections::HashSet;
use std::env::VarError;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use dicom_core::Tag;
use dicom_dictionary_std::tags;
use modality_emulator::archive::{self, Keys, Retrieved, Selection};
use modality_emulator::compress::Compression;
use modality_emulator::config;
use modality_emulator::dimse::Dataset;
use modality_emulator::print;
use modality_emulator::scp::{Event, Listener};
use modality_emulator::scu::{self, Compressed, Peer, Query, Secret, Sent};
use modality_emulator::tls::{self, Protection, Stranger};
use modality_emulator::workflow::{Exam, ImageState, check_templates};
use serde::Deserialize;
use serde::de::value::{Error as Unknown, StrDeserializer};

const USAGE: &str = "\
Emulates DICOM imaging equipment, for testing a RIS or PACS. Use it with test systems only.

  modality-emulator-cli echo PEER [--station AE]
  modality-emulator-cli trust PEER [--station AE]
  modality-emulator-cli worklist PEER [--station AE] [filters]
  modality-emulator-cli store PEER FILE... [--compress HOW] [--station AE]
  modality-emulator-cli print PEER FILE... [--station AE]
  modality-emulator-cli query PEER [--patient-id ID] [--name NAME] [--accession N] [--date DATE]
                              [--modality CT] [--study UID [--series UID]] [--station AE]
  modality-emulator-cli get PEER --study UID [--series UID [--image UID]] [--dir DIR]
                            [--station AE]
  modality-emulator-cli move PEER --study UID [--series UID [--image UID]] --listen PORT
                             [--dir DIR] [--station AE]
  modality-emulator-cli exam --worklist PEER [--mpps PEER] [--store PEER] [--commit PEER]
                             [--notify PEER] [--print PEER] [--export DIR]
                             [--station AE] [filters] [--discontinue]
                             [--images N | --template PATH] [--no-reports] [--compress HOW]
                             [--listen PORT] [--timeout SECONDS] [--dir DIR]

A PEER is written AE@host:port, such as PACS@192.0.2.10:11112, and AE@host:port/tls to encrypt the
connection. Every command also takes --user NAME, to name a user to each PEER, with the password in
the variable MODALITY_EMULATOR_PASSWORD if there is one. Without /tls anybody on the network can
read both.

With /tls a PEER needs a certificate that is known here. echo refuses an unknown one and shows its
SHA-256: compare it with that of the system itself. Then trust accepts the one that it has now.

exam runs the first exam of the worklist that matches, with synthetic objects of its modality (CT,
MR, CR, DX, MG, IO, PX, RF, XA, US, IVUS, ECG, EPS, HD, NM, PT, ES, XC, OP, OPT, DOC; plain images
for others): it changes that order and adds objects to that patient. Steps without a peer are left
out. store and print send files as they are; only --compress changes that.

query lists the studies of an archive, or the series of the study that is given, or the objects of
the series that is given. get copies objects over its own connection (C-GET); move has the archive
send them to this station (C-MOVE), which the archive has to know. They may be of real patients:
the files are kept until you delete them.
  --station AE       AE title to use; the worklist is asked for its exams (default MODALITY)
  --any-station      ask the worklist for the exams of every station
  --modality CT      only this modality
  --date DATE        YYYYMMDD, or a range YYYYMMDD-YYYYMMDD (default: any)
  --accession N      only this accession number
  --images N         number of images to make (default: 20 for CT, MR and PT, 4 for MG, 2 for US, OP
                     and OPT, otherwise 1)
  --no-reports       no dose report, echo report or PDF after the images
  --template PATH    send this DICOM file, or all those in this folder, in place of images: with the
                     patient of the exam and new UIDs. Text that is part of the pixels stays
  --notify PEER      tell this RIS which objects the archive has (Instance Availability Notification)
  --print PEER       print the images on this printer after the exam
  --export DIR       write the objects and a DICOMDIR to this new folder after the exam
  --discontinue      stop the exam after the images instead of completing it
  --compress HOW     send images compressed without loss if the archive accepts that: rle,
                     jpeg-lossless, jpeg-ls or jpeg-2000
  --listen PORT      where the archive can deliver the storage commitment result, or the objects of
                     move. PORT/tls is for encrypted connections, and PORT/mutual-tls for those of
                     systems with a certificate that is known here
  --timeout SECONDS  how long to wait for that result (default 60)
  --dir DIR          where to keep the exams (default: exams), or what get and move copy (default:
                     received)
  --name NAME        family^given name of the patient; * stands for any text
  --patient-id ID    only the studies of this patient
  --study UID        the study to list or to copy, as query shows it
  --series UID       only this series of the study
  --image UID        only this object of the series

Exit codes: 0 success, 1 failure, 2 wrong arguments.";

/// Arguments by position, and options in the order given.
struct Args {
    values: Vec<String>,
    options: Vec<(String, String)>,
}

const PASSWORD: &str = "MODALITY_EMULATOR_PASSWORD";
const FLAGS: [&str; 3] = ["--any-station", "--discontinue", "--no-reports"];

impl Args {
    fn parse(mut args: impl Iterator<Item = String>, known: &[&str]) -> Result<Self> {
        let (mut values, mut options) = (Vec::new(), Vec::new());
        while let Some(arg) = args.next() {
            if !arg.starts_with("--") {
                values.push(arg);
                continue;
            }
            ensure!(known.contains(&arg.as_str()), "unknown option {arg}");
            let value = if FLAGS.contains(&arg.as_str()) {
                String::new()
            } else {
                // an empty one comes from a variable that is not set, and would mean anything
                args.next()
                    .filter(|value| !value.trim().is_empty())
                    .with_context(|| format!("{arg} needs a value"))?
            };
            ensure!(
                !options.iter().any(|(name, _)| *name == arg),
                "{arg} is given twice"
            );
            options.push((arg, value));
        }
        Ok(Args { values, options })
    }

    fn option(&self, name: &str) -> Option<&str> {
        let found = self.options.iter().find(|(option, _)| option == name);
        found.map(|(_, value)| value.as_str())
    }

    fn number(&self, name: &str, default: u16) -> Result<u16> {
        let value = self.option(name).map(str::parse);
        value
            .unwrap_or(Ok(default))
            .with_context(|| format!("{name} needs a whole number"))
    }

    fn peer(&self, name: &str) -> Result<Option<Peer>> {
        self.option(name)
            .map(|text| self.complete(text))
            .transpose()
    }

    /// A peer with what the options say about all of them.
    fn complete(&self, text: &str) -> Result<Peer> {
        let mut peer = peer(text)?;
        if let Some(user) = self.own("--user") {
            let password = match std::env::var(PASSWORD) {
                Err(VarError::NotUnicode(_)) => bail!("{PASSWORD} is not text"),
                password => password.unwrap_or_default(),
            };
            (peer.user, peer.password) = (user, Secret(password));
        }
        let how = self
            .option("--compress")
            .map(StrDeserializer::<Unknown>::new);
        let how = how.map(Compression::deserialize).transpose();
        peer.compression = how.context("--compress")?;
        Ok(peer)
    }

    /// The port to listen on, and for which connections.
    fn listen(&self) -> Result<Option<(u16, Protection)>> {
        let parse = |text: &str| {
            let (port, protection) = match text.split_once('/') {
                None => (text, Protection::None),
                Some((port, "tls")) => (port, Protection::Tls),
                Some((port, "mutual-tls")) => (port, Protection::KnownOnly),
                Some(_) => return None,
            };
            Some((port.parse().ok()?, protection))
        };
        let port = self.option("--listen").map(parse);
        port.map(|port| port.context("--listen needs PORT, PORT/tls or PORT/mutual-tls"))
            .transpose()
    }

    fn own(&self, name: &str) -> Option<String> {
        self.option(name).map(str::to_owned)
    }

    fn given(&self, name: &str) -> Result<Option<u16>> {
        let given = self.option(name);
        given.map(|_| self.number(name, 0)).transpose()
    }

    fn station(&self) -> &str {
        self.option("--station").unwrap_or("MODALITY")
    }

    fn query(&self) -> Query {
        let any = self.option("--any-station").is_some();
        Query {
            station: (!any).then(|| self.station().to_owned()),
            modality: self.own("--modality"),
            date: self.own("--date"),
            accession: self.own("--accession"),
        }
    }
}

/// The folder with the certificates: the same as that of the desktop application.
fn certificates() -> Result<PathBuf> {
    Ok(config::certificates(&config::directory()?))
}

/// Listens for one station on every address of this computer.
fn listener(
    (port, protection): (u16, Protection),
    station: &str,
    dir: PathBuf,
    events: Sender<Event>,
) -> Result<Listener> {
    let tls = match protection {
        Protection::None => None,
        _ => tls::listener(protection, &certificates()?)?,
    };
    Listener::start(
        ("0.0.0.0", port),
        vec![station.to_owned()],
        dir,
        events,
        tls,
    )
}

fn peer(text: &str) -> Result<Peer> {
    let (address, tls) = match text.strip_suffix("/tls") {
        Some(address) => (address, Some(certificates()?)),
        None => (text, None),
    };
    let parts = address.split_once('@').and_then(|(ae_title, address)| {
        let (host, port) = address.rsplit_once(':')?;
        let port = port.parse().ok()?;
        // an IPv6 address has brackets here but not in the socket address
        let host = host.trim_start_matches('[').trim_end_matches(']');
        (!host.is_empty()).then(|| Peer {
            ae_title: ae_title.into(),
            host: host.into(),
            port,
            tls,
            ..Peer::default()
        })
    });
    let peer = parts
        .with_context(|| format!("{text:?} is not of the form AE@host:port or AE@host:port/tls"))?;
    config::check_ae_title(&peer.ae_title)?;
    Ok(peer)
}

/// What to do, with every argument checked, so that wrong ones have no effect at all.
enum Command {
    Echo(Peer, Args),
    Trust(Peer, Args),
    Worklist(Peer, Args),
    Store(Peer, Args),
    Print(Peer, Args),
    Query(Peer, Args, Keys),
    Retrieve(Retrieval),
    Exam(Box<ExamPlan>),
}

struct Retrieval {
    station: String,
    archive: Peer,
    what: Selection,
    /// Where the archive sends it, or none if it comes over the connection that asks.
    listen: Option<(u16, Protection)>,
    dir: PathBuf,
}

struct ExamPlan {
    station: String,
    query: Query,
    worklist: Peer,
    mpps: Option<Peer>,
    store: Option<Peer>,
    commit: Option<Peer>,
    notify: Option<Peer>,
    print: Option<Peer>,
    export: Option<PathBuf>,
    images: Option<u16>,
    reports: bool,
    template: Option<PathBuf>,
    discontinue: bool,
    listen: Option<(u16, Protection)>,
    timeout: Duration,
    dir: PathBuf,
}

fn command(mut args: impl Iterator<Item = String>) -> Result<Command> {
    const FILTERS: [&str; 5] = [
        "--station",
        "--any-station",
        "--modality",
        "--date",
        "--accession",
    ];
    const RETRIEVAL: [&str; 5] = ["--station", "--study", "--series", "--image", "--dir"];
    let name = args.next().context("no command")?;
    let mut known: Vec<&str> = match name.as_str() {
        "echo" | "trust" | "print" => vec!["--station"],
        "store" => vec!["--station", "--compress"],
        "query" => vec![
            "--station",
            "--patient-id",
            "--name",
            "--accession",
            "--date",
            "--modality",
            "--study",
            "--series",
        ],
        "get" => RETRIEVAL.to_vec(),
        "move" => [&RETRIEVAL[..], &["--listen"]].concat(),
        "worklist" => FILTERS.to_vec(),
        "exam" => [
            &FILTERS[..],
            &[
                "--worklist",
                "--mpps",
                "--store",
                "--commit",
                "--notify",
                "--print",
                "--export",
                "--images",
                "--no-reports",
                "--template",
                "--compress",
                "--discontinue",
                "--listen",
                "--timeout",
                "--dir",
            ],
        ]
        .concat(),
        _ => bail!("unknown command {name}"),
    };
    known.push("--user");
    let mut args = Args::parse(args, &known)?;
    config::check_ae_title(args.station())?;
    if name == "exam" {
        ensure!(
            args.values.is_empty(),
            "unexpected argument {}",
            args.values[0]
        );
        let plan = ExamPlan {
            station: args.station().into(),
            query: args.query(),
            worklist: args
                .peer("--worklist")?
                .context("exam needs --worklist PEER")?,
            mpps: args.peer("--mpps")?,
            store: args.peer("--store")?,
            commit: args.peer("--commit")?,
            notify: args.peer("--notify")?,
            print: args.peer("--print")?,
            export: args.option("--export").map(PathBuf::from),
            images: args.given("--images")?,
            reports: args.option("--no-reports").is_none(),
            template: args.option("--template").map(PathBuf::from),
            discontinue: args.option("--discontinue").is_some(),
            listen: args.listen()?,
            timeout: Duration::from_secs(args.number("--timeout", 60)?.into()),
            dir: args.option("--dir").unwrap_or("exams").into(),
        };
        ensure!(
            plan.images != Some(0) || plan.discontinue,
            "an exam without images cannot be completed"
        );
        ensure!(
            plan.images.is_none() || plan.template.is_none(),
            "--images and --template cannot be used together"
        );
        if let Some(path) = &plan.template {
            ensure!(path.exists(), "there is no {}", path.display());
        }
        for (option, given, needs_store) in [
            ("--commit", plan.commit.is_some(), true),
            ("--notify", plan.notify.is_some(), true),
            ("--print", plan.print.is_some(), false),
            ("--export", plan.export.is_some(), false),
            ("--compress", args.option("--compress").is_some(), true),
        ] {
            ensure!(!given || plan.images != Some(0), "{option} needs images");
            ensure!(
                !given || !needs_store || plan.store.is_some(),
                "{option} needs --store"
            );
        }
        // before the RIS hears of an exam that cannot be finished as asked
        if let Some(path) = &plan.export {
            ensure!(!path.exists(), "{} exists already", path.display());
        }
        return Ok(Command::Exam(Box::new(plan)));
    }
    ensure!(!args.values.is_empty(), "{name} needs a PEER");
    let address = args.values.remove(0);
    let mut peer = args.complete(&address)?;
    if name == "trust" && peer.tls.is_none() {
        peer.tls = Some(certificates()?);
    }
    let takes_files = matches!(name.as_str(), "store" | "print");
    ensure!(
        !takes_files || !args.values.is_empty(),
        "{name} needs files"
    );
    ensure!(
        takes_files || args.values.is_empty(),
        "too many arguments for {name}"
    );
    Ok(match name.as_str() {
        "echo" => Command::Echo(peer, args),
        "trust" => Command::Trust(peer, args),
        "store" => Command::Store(peer, args),
        "print" => Command::Print(peer, args),
        "query" => {
            let keys = Keys {
                patient_name: args.own("--name"),
                patient_id: args.own("--patient-id"),
                accession: args.own("--accession"),
                date: args.own("--date"),
                modality: args.own("--modality"),
                study: args.own("--study"),
                series: args.own("--series"),
            };
            ensure!(
                args.options
                    .iter()
                    .any(|(option, _)| option != "--station" && option != "--user"),
                "query needs something to look for"
            );
            ensure!(
                keys.series.is_none() || keys.study.is_some(),
                "--series needs --study"
            );
            Command::Query(peer, args, keys)
        }
        "get" | "move" => {
            let what = Selection {
                study: args
                    .own("--study")
                    .with_context(|| format!("{name} needs --study UID"))?,
                series: args.own("--series"),
                image: args.own("--image"),
            };
            ensure!(
                what.image.is_none() || what.series.is_some(),
                "--image needs --series"
            );
            let listen = args.listen()?;
            ensure!(
                name == "get" || listen.is_some(),
                "move needs --listen PORT, for the archive to connect to"
            );
            Command::Retrieve(Retrieval {
                station: args.station().into(),
                archive: peer,
                what,
                listen,
                dir: args.option("--dir").unwrap_or("received").into(),
            })
        }
        _ => Command::Worklist(peer, args),
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "help")
        || args.iter().any(|arg| arg == "--help" || arg == "-h")
    {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let command = match command(args.into_iter()) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("error: {error:#}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let result = match command {
        Command::Echo(peer, args) => {
            scu::echo(args.station(), &peer).map(|()| println!("echo: answered"))
        }
        Command::Trust(peer, args) => trust(&peer, args.station()),
        Command::Worklist(peer, args) => worklist(&peer, &args),
        Command::Store(peer, args) => store(&peer, &args),
        Command::Print(peer, args) => {
            print::print(args.station(), &peer, &args.values).map(printed)
        }
        Command::Query(peer, args, keys) => query(args.station(), &peer, &keys),
        Command::Retrieve(retrieval) => retrieve(&retrieval),
        Command::Exam(plan) => exam(&plan),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// Accepts the certificate that the peer has now, whoever has signed it.
fn trust(peer: &Peer, station: &str) -> Result<()> {
    // nobody has compared the certificate yet, so it does not get the password
    let peer = &Peer {
        user: String::new(),
        ..peer.clone()
    };
    let folder = peer.tls.as_deref().context("no folder for certificates")?;
    if let Err(error) = scu::echo(station, peer) {
        let stranger = error.downcast_ref::<Stranger>();
        let Some(stranger) = stranger else {
            return Err(error);
        };
        tls::trust(folder, stranger)?;
        println!("trusted: SHA-256 {}", stranger.fingerprint());
        // it may still refuse this computer
        scu::echo(station, peer)?;
    }
    println!("echo: answered");
    Ok(())
}

fn value(object: Option<&Dataset>, tag: Tag) -> String {
    let text = object
        .and_then(|o| o.get(tag))
        .and_then(|e| e.to_str().ok());
    let text = text.map(|t| t.trim_end_matches(['\0', ' ']).to_owned());
    text.unwrap_or_default().replace(char::is_control, "?")
}

/// One line per study, series or object, tab-separated. Not whose it is.
fn query(station: &str, archive: &Peer, keys: &Keys) -> Result<()> {
    let columns: &[(&str, Tag)] = match (&keys.study, &keys.series) {
        (None, _) => &[
            ("date", tags::STUDY_DATE),
            ("modality", tags::MODALITIES_IN_STUDY),
            ("accession", tags::ACCESSION_NUMBER),
            ("objects", tags::NUMBER_OF_STUDY_RELATED_INSTANCES),
            ("study", tags::STUDY_INSTANCE_UID),
        ],
        (_, None) => &[
            ("number", tags::SERIES_NUMBER),
            ("modality", tags::MODALITY),
            ("objects", tags::NUMBER_OF_SERIES_RELATED_INSTANCES),
            ("series", tags::SERIES_INSTANCE_UID),
        ],
        _ => &[
            ("number", tags::INSTANCE_NUMBER),
            ("class", tags::SOP_CLASS_UID),
            ("object", tags::SOP_INSTANCE_UID),
        ],
    };
    let heads: Vec<&str> = columns.iter().map(|(head, _)| *head).collect();
    println!("{}", heads.join("\t"));
    for answer in archive::find(station, archive, keys)? {
        let values = columns.iter().map(|(_, tag)| value(Some(&answer), *tag));
        println!("{}", values.collect::<Vec<_>>().join("\t"));
    }
    Ok(())
}

fn retrieve(plan: &Retrieval) -> Result<()> {
    let Retrieval {
        station,
        archive,
        what,
        dir,
        ..
    } = plan;
    let retrieved = if let Some(listen) = plan.listen {
        let (events, received) = channel();
        let _listener = listener(listen, station, dir.clone(), events)?;
        let moved = archive::move_to(station, archive, what, station);
        let mut arrived = HashSet::new();
        for event in received.try_iter() {
            match event {
                Event::Stored { sop_instance, .. } => drop(arrived.insert(sop_instance)),
                Event::Failed { error, .. } => eprintln!("listener: {error}"),
                _ => {}
            }
        }
        let moved = moved?;
        // the archive may know another computer under this AE title
        let lost = moved.done.saturating_sub(arrived.len());
        ensure!(
            lost == 0,
            "the archive says that it sent {} objects, but {lost} did not arrive here: check the \
             address and port it has for {station}",
            moved.done
        );
        moved
    } else {
        archive::get(station, archive, what, dir)?
    };
    let Retrieved {
        done,
        failed,
        reason,
    } = retrieved;
    println!("received: {done} of {}", done + failed);
    if done > 0 {
        println!("in: {}", dir.display());
    }
    let reason = reason.map(|r| format!(": {r}")).unwrap_or_default();
    ensure!(failed == 0, "{failed} objects were not received{reason}");
    Ok(())
}

fn printed(result: print::Printed) {
    println!("printed: {} images, films: {}", result.images, result.films);
}

/// One line per exam, tab-separated.
fn worklist(peer: &Peer, args: &Args) -> Result<()> {
    println!("date\ttime\tmodality\taccession\tstep\tstudy");
    for item in scu::worklist(args.station(), peer, &args.query())? {
        let steps = item.get(tags::SCHEDULED_PROCEDURE_STEP_SEQUENCE);
        let step = steps
            .and_then(|e| e.items())
            .and_then(|items| items.first());
        let columns = [
            value(step, tags::SCHEDULED_PROCEDURE_STEP_START_DATE),
            value(step, tags::SCHEDULED_PROCEDURE_STEP_START_TIME),
            value(step, tags::MODALITY),
            value(Some(&item), tags::ACCESSION_NUMBER),
            value(step, tags::SCHEDULED_PROCEDURE_STEP_ID),
            value(Some(&item), tags::STUDY_INSTANCE_UID),
        ];
        println!("{}", columns.join("\t"));
    }
    Ok(())
}

fn store(peer: &Peer, args: &Args) -> Result<()> {
    let mut failed = 0;
    let results = scu::store(args.station(), peer, &args.values)?;
    for (file, result) in args.values.iter().zip(results) {
        match result {
            Ok(Sent { status, compressed }) if scu::is_stored(status) => {
                let how = match (peer.compression, compressed) {
                    (Some(how), Some(Compressed::Yes)) => format!(" as {how}"),
                    (Some(how), Some(Compressed::Refused)) => {
                        format!(" uncompressed, for it does not accept {how}")
                    }
                    (Some(how), Some(Compressed::Unfit)) => {
                        format!(" uncompressed, for there is no {how} for such pixels")
                    }
                    _ => String::new(),
                };
                println!("{file}: stored{how}, {status:04X}H");
            }
            Ok(Sent { status, .. }) => {
                failed += 1;
                println!("{file}: refused, {status:04X}H");
            }
            Err(error) => {
                failed += 1;
                println!("{file}: not sent, {error:#}");
            }
        }
    }
    ensure!(
        failed == 0,
        "{failed} of {} files were not stored",
        args.values.len()
    );
    Ok(())
}

fn exam(plan: &ExamPlan) -> Result<()> {
    let (events, results) = channel();
    // first, so that a port in use stops the exam before the RIS hears of it
    let _listener = plan
        .listen
        .map(|listen| {
            let dir = plan.dir.join("received");
            listener(listen, &plan.station, dir, events.clone())
        })
        .transpose()?;
    if let Some(path) = &plan.template {
        check_templates(path)?;
    }
    let items = scu::worklist(&plan.station, &plan.worklist, &plan.query)?;
    println!("worklist: {} matching", items.len());
    let item = items
        .into_iter()
        .next()
        .context("no exam in the worklist matches")?;
    let mut exam = Exam::create(&plan.dir, &plan.station, item)?;
    println!("exam: {}", exam.dir().display());
    println!("study: {}", exam.study_uid);

    let ris = plan.mpps.as_ref();
    exam.start(ris).context("could not start the exam")?;
    println!("exam: started");
    let made = match plan.images {
        Some(count) => exam.acquire(count.into()).and_then(|()| {
            if plan.reports {
                exam.report()?;
            }
            Ok(())
        }),
        None => exam.acquire_usual(plan.reports, plan.template.as_deref()),
    };
    if let Err(error) = made {
        // nothing goes on with this exam, and the RIS has to hear of its end
        match exam.discontinue(ris) {
            Ok(()) => println!("exam: discontinued"),
            Err(error) => eprintln!("could not discontinue the exam: {error:#}"),
        }
        return Err(error);
    }
    if exam.unmarked() > 0 {
        println!("without SIMULATED in the pixels: {}", exam.unmarked());
    }
    let count = exam.images.len();
    // the RIS has to hear of the end of the exam even if the images cannot be stored
    let mut stored = true;
    if let Some(archive) = &plan.store {
        match exam.store(archive) {
            Ok(sent) => {
                println!("stored: {count} of {count}");
                if let Some(how) = archive.compression {
                    let compressed = sent.iter().filter(|s| s.is_compressed());
                    println!("compressed: {} as {how}", compressed.count());
                }
                if let Some(why) = scu::not_compressed(archive, &sent) {
                    println!("not compressed: {why}");
                }
            }
            Err(error) => {
                stored = false;
                eprintln!("storage failed: {error:#}");
            }
        }
    }
    if plan.discontinue {
        exam.discontinue(ris)
            .context("could not discontinue the exam")?;
    } else {
        exam.complete(ris).context("could not complete the exam")?;
    }
    println!(
        "exam: {}",
        if plan.discontinue {
            "discontinued"
        } else {
            "completed"
        }
    );

    // each on its own: what one system says must not keep the others from their part
    let mut failed = Vec::new();
    let mut check = |what: &'static str, result: Result<()>| {
        if let Err(error) = result {
            eprintln!("{what} failed: {error:#}");
            failed.push(what);
        }
    };
    if let Some(folder) = &plan.export {
        let result = exam.export(folder);
        check(
            "export",
            result.map(|()| println!("exported: {}", folder.display())),
        );
    }
    if let Some(printer) = &plan.print {
        check("printing", exam.print(printer).map(printed));
    }
    if !stored {
        check("storage", Err(anyhow!("not every image was stored")));
    } else {
        if let (Some(ris), Some(archive)) = (&plan.notify, &plan.store) {
            let result = exam.announce(ris, archive);
            check(
                "availability",
                result.map(|()| println!("told of: {count}")),
            );
        }
        if let Some(archive) = &plan.commit {
            let asked = exam.request_commitment(archive, &events);
            let result = asked.and_then(|()| committed(&mut exam, &results, plan.timeout));
            check("commitment", result);
        }
    }
    ensure!(
        failed.is_empty(),
        "the exam has ended, but not everything was done: {}",
        failed.join(", ")
    );
    Ok(())
}

/// Waits for the archive to say of which images it has taken charge.
fn committed(exam: &mut Exam, results: &Receiver<Event>, timeout: Duration) -> Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        // other events must not extend the wait
        let event = (!left.is_zero()).then(|| results.recv_timeout(left).ok());
        let event = event.flatten().with_context(|| {
            let seconds = timeout.as_secs();
            format!("no storage commitment result within {seconds} s")
        })?;
        if exam.record(&event)? {
            break;
        }
        eprintln!("listener: {event:?}");
    }
    for image in &exam.images {
        if let ImageState::NotCommitted(reason) = image.state {
            println!(
                "not committed: {}, reason {reason:04X}H",
                image.sop_instance
            );
        }
    }
    let (committed, count) = (exam.count(ImageState::Committed), exam.images.len());
    println!("committed: {committed} of {count}");
    ensure!(committed == count, "the archive did not commit every image");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Command> {
        command(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn a_peer_is_ae_at_host_and_port() {
        let found = peer("PACS@pacs.example:11112").unwrap();
        assert_eq!(
            (found.ae_title.as_str(), found.host.as_str(), found.port),
            ("PACS", "pacs.example", 11112)
        );
        assert_eq!(peer("A@[::1]:104").unwrap().host, "::1");
        for bad in [
            "",
            "PACS",
            "PACS@host",
            "@host:104",
            "PACS@:104",
            "PACS@host:99999",
        ] {
            assert!(peer(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn wrong_arguments_are_refused() {
        for bad in [
            "",
            "scan",
            "echo",
            "echo A@h:1 extra",
            "store A@h:1",
            "worklist A@h:1 --dir x",
            "exam",
            "exam --worklist",
            "exam --worklist A@h:1 --images many",
            "exam --worklist A@h:1 --images 0",
            "exam --worklist A@h:1 --images 1 --images 2",
            "exam --worklist A@h:1 --commit A@h:1",
            "exam --worklist A@h:1 --images 1 --template .",
            "exam --worklist A@h:1 --template /not/there",
            "worklist A@h:1 --no-reports",
            "print A@h:1",
            "query A@h:1",
            "query A@h:1 --station CT1",
            "query A@h:1 --series 1.2",
            "get A@h:1",
            "get A@h:1 --study 1.2 --image 1.2.3",
            "get A@h:1 --study 1.2 --listen 11113",
            "move A@h:1 --study 1.2",
            "exam --worklist A@h:1 --notify A@h:1",
            "exam --worklist A@h:1 --discontinue --images 0 --print A@h:1",
            "exam --worklist A@h:1 --export .",
            "exam --worklist A@h:1 --compress rle",
            "exam --worklist A@h:1 --listen 11113/ssl",
            "exam --worklist A@h:1 --listen 99999/tls",
            "store A@h:1 file --compress jpeg",
            "echo A@h:1 --compress rle",
            "echo A@h:1/ssl",
            "echo A@h:1 --user",
            "query A@h:1 --user somebody",
            "trust",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        // as from a variable that is not set: this must not mean any patient
        let unset = ["query", "A@h:1", "--patient-id", ""].map(str::to_owned);
        assert!(command(unset.into_iter()).is_err());
    }

    #[test]
    fn exam_options_have_defaults() {
        let Ok(Command::Exam(plan)) = parse("exam --worklist R@h:1 --station CT1 --listen 11113")
        else {
            panic!()
        };
        assert_eq!(
            (plan.images, plan.listen, plan.timeout.as_secs()),
            (None, Some((11113, Protection::None)), 60)
        );
        assert_eq!(plan.query.station.as_deref(), Some("CT1"));
        assert!(plan.mpps.is_none() && !plan.discontinue);
        assert!(plan.reports && plan.template.is_none());
        let Ok(Command::Exam(plan)) =
            parse("exam --worklist R@h:1 --any-station --discontinue --images 0")
        else {
            panic!()
        };
        assert!(plan.query.station.is_none() && plan.discontinue);
        let Ok(Command::Exam(plan)) = parse("exam --worklist R@h:1 --no-reports --template .")
        else {
            panic!()
        };
        assert!(!plan.reports && plan.template == Some(".".into()));
    }

    #[test]
    fn protection_and_compression_are_asked_for() {
        let line = "exam --worklist R@h:1 --store P@h:2/tls --compress jpeg-2000 --user me \
                    --listen 11113/mutual-tls";
        let Ok(Command::Exam(plan)) = parse(line) else {
            panic!()
        };
        let archive = plan.store.unwrap();
        assert!(archive.tls.unwrap().ends_with("tls") && plan.worklist.tls.is_none());
        assert_eq!((archive.port, archive.user.as_str()), (2, "me"));
        assert_eq!(plan.worklist.user, "me");
        assert_eq!(archive.compression, Some(Compression::Jpeg2000));
        assert_eq!(plan.listen, Some((11113, Protection::KnownOnly)));
        let Ok(Command::Trust(peer, _)) = parse("trust P@[::1]:2") else {
            panic!()
        };
        assert!(peer.tls.is_some());
    }

    #[test]
    fn a_retrieval_goes_where_it_is_told() {
        let Ok(Command::Retrieve(plan)) = parse("get P@h:1 --study 1.2 --series 1.2.3") else {
            panic!()
        };
        assert_eq!((plan.what.study.as_str(), plan.listen), ("1.2", None));
        assert_eq!(plan.what.series.as_deref(), Some("1.2.3"));
        assert_eq!(plan.dir, PathBuf::from("received"));
        let Ok(Command::Retrieve(plan)) =
            parse("move P@h:1 --study 1.2 --listen 11113 --dir x --station CT1")
        else {
            panic!()
        };
        assert_eq!(
            (plan.listen, &*plan.station),
            (Some((11113, Protection::None)), "CT1")
        );
        assert_eq!(plan.dir, PathBuf::from("x"));
    }
}
