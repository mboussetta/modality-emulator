//! The command-line program, for automated tests. Prints states and UIDs, never who the patient is:
//! no names, patient IDs or birth dates.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use dicom_core::Tag;
use dicom_dictionary_std::tags;
use modality_emulator::dimse::Dataset;
use modality_emulator::scp::Listener;
use modality_emulator::scu::{self, Peer, Query};
use modality_emulator::workflow::{Exam, ImageState, check_templates};

const USAGE: &str = "\
Emulates DICOM imaging equipment, for testing a RIS or PACS. Use it with test systems only.

  modality-emulator-cli echo PEER [--station AE]
  modality-emulator-cli worklist PEER [--station AE] [filters]
  modality-emulator-cli store PEER FILE... [--station AE]
  modality-emulator-cli exam --worklist PEER [--mpps PEER] [--store PEER] [--commit PEER]
                             [--station AE] [filters] [--discontinue]
                             [--images N | --template PATH] [--no-reports]
                             [--listen PORT] [--timeout SECONDS] [--dir DIR]

A PEER is written AE@host:port, such as PACS@192.0.2.10:11112.

exam runs the first exam of the worklist that matches, with synthetic objects of its modality (CT,
MR, CR, DX, MG, IO, PX, RF, XA, US, IVUS, ECG, EPS, HD, NM, PT, ES, XC, OP, OPT, DOC; plain images
for others): it changes that order and adds objects to that patient. Steps without a peer are left
out. store sends files as they are.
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
  --discontinue      stop the exam after the images instead of completing it
  --listen PORT      where the archive can deliver the storage commitment result
  --timeout SECONDS  how long to wait for that result (default 60)
  --dir DIR          where to keep the exams (default: exams)

Exit codes: 0 success, 1 failure, 2 wrong arguments.";

/// Arguments by position, and options in the order given.
struct Args {
    values: Vec<String>,
    options: Vec<(String, String)>,
}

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
                args.next()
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
        self.option(name).map(peer).transpose()
    }

    fn station(&self) -> &str {
        self.option("--station").unwrap_or("MODALITY")
    }

    fn query(&self) -> Query {
        let own = |name| self.option(name).map(str::to_owned);
        let any = self.option("--any-station").is_some();
        Query {
            station: (!any).then(|| self.station().to_owned()),
            modality: own("--modality"),
            date: own("--date"),
            accession: own("--accession"),
        }
    }
}

fn peer(text: &str) -> Result<Peer> {
    let parts = text.split_once('@').and_then(|(ae_title, address)| {
        let (host, port) = address.rsplit_once(':')?;
        let port = port.parse().ok()?;
        // an IPv6 address has brackets here but not in the socket address
        let host = host.trim_start_matches('[').trim_end_matches(']');
        (!ae_title.is_empty() && !host.is_empty()).then(|| Peer {
            ae_title: ae_title.into(),
            host: host.into(),
            port,
        })
    });
    parts.with_context(|| format!("{text:?} is not of the form AE@host:port"))
}

/// What to do, with every argument checked, so that wrong ones have no effect at all.
enum Command {
    Echo(Peer, Args),
    Worklist(Peer, Args),
    Store(Peer, Args),
    Exam(Box<ExamPlan>),
}

struct ExamPlan {
    station: String,
    query: Query,
    worklist: Peer,
    mpps: Option<Peer>,
    store: Option<Peer>,
    commit: Option<Peer>,
    images: Option<u16>,
    reports: bool,
    template: Option<PathBuf>,
    discontinue: bool,
    listen: Option<u16>,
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
    let name = args.next().context("no command")?;
    let known: Vec<&str> = match name.as_str() {
        "echo" | "store" => vec!["--station"],
        "worklist" => FILTERS.to_vec(),
        "exam" => [
            &FILTERS[..],
            &[
                "--worklist",
                "--mpps",
                "--store",
                "--commit",
                "--images",
                "--no-reports",
                "--template",
                "--discontinue",
                "--listen",
                "--timeout",
                "--dir",
            ],
        ]
        .concat(),
        _ => bail!("unknown command {name}"),
    };
    let mut args = Args::parse(args, &known)?;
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
            images: args
                .option("--images")
                .map(|_| args.number("--images", 0))
                .transpose()?,
            reports: args.option("--no-reports").is_none(),
            template: args.option("--template").map(PathBuf::from),
            discontinue: args.option("--discontinue").is_some(),
            listen: args
                .option("--listen")
                .map(|_| args.number("--listen", 0))
                .transpose()?,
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
        ensure!(
            plan.commit.is_none() || plan.store.is_some(),
            "--commit needs --store"
        );
        ensure!(
            plan.commit.is_none() || plan.images != Some(0),
            "--commit needs images"
        );
        return Ok(Command::Exam(Box::new(plan)));
    }
    ensure!(!args.values.is_empty(), "{name} needs a PEER");
    let peer = peer(&args.values.remove(0))?;
    ensure!(
        args.values.is_empty() != (name == "store"),
        if name == "store" {
            "store needs files"
        } else {
            "too many arguments"
        }
    );
    Ok(match name.as_str() {
        "echo" => Command::Echo(peer, args),
        "store" => Command::Store(peer, args),
        _ => Command::Worklist(peer, args),
    })
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1).peekable();
    if matches!(
        args.peek().map(String::as_str),
        Some("help" | "--help" | "-h")
    ) {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let command = match command(args) {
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
        Command::Worklist(peer, args) => worklist(&peer, &args),
        Command::Store(peer, args) => store(&peer, &args),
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

/// One line per exam, tab-separated.
fn worklist(peer: &Peer, args: &Args) -> Result<()> {
    println!("date\ttime\tmodality\taccession\tstep\tstudy");
    for item in scu::worklist(args.station(), peer, &args.query())? {
        let steps = item.get(tags::SCHEDULED_PROCEDURE_STEP_SEQUENCE);
        let step = steps
            .and_then(|e| e.items())
            .and_then(|items| items.first());
        let value = |object: Option<&Dataset>, tag: Tag| {
            let text = object
                .and_then(|o| o.get(tag))
                .and_then(|e| e.to_str().ok());
            let text = text.map(|t| t.trim_end_matches(['\0', ' ']).to_owned());
            text.unwrap_or_default().replace(char::is_control, "?")
        };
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
            Ok(status) if scu::is_stored(status) => println!("{file}: stored, {status:04X}H"),
            Ok(status) => {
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
        .map(|port| {
            let stations = vec![plan.station.clone()];
            Listener::start(
                ("0.0.0.0", port),
                stations,
                plan.dir.join("received"),
                events.clone(),
            )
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
            Ok(()) => println!("stored: {count} of {count}"),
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

    ensure!(stored, "not every image was stored");
    let Some(archive) = &plan.commit else {
        return Ok(());
    };
    exam.request_commitment(archive, &events)?;
    let deadline = Instant::now() + plan.timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        // other events must not extend the wait
        let event = (!left.is_zero()).then(|| results.recv_timeout(left).ok());
        let event = event.flatten().with_context(|| {
            let seconds = plan.timeout.as_secs();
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
    let committed = exam.count(ImageState::Committed);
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
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn exam_options_have_defaults() {
        let Ok(Command::Exam(plan)) = parse("exam --worklist R@h:1 --station CT1 --listen 11113")
        else {
            panic!()
        };
        assert_eq!(
            (plan.images, plan.listen, plan.timeout.as_secs()),
            (None, Some(11113), 60)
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
}
