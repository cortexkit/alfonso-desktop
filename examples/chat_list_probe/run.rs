//! The probe itself, which `chat_list_probe.rs` runs as a program of its own and
//! a trial build of the app runs with `--chat-probe` (the feature `chat-probe`).

#[path = "checks.rs"]
mod checks;
#[path = "feed.rs"]
mod feed;

use std::{collections::HashSet, path::PathBuf, sync::Arc, time::Duration};

use alfonso_chat::transcript::Key;
use alfonso_core::wire::{conn::Conn, connect_daemon};

const USAGE: &str =
    "usage: chat_list_probe <harness>/<session> [...] [--seconds 60] [--back 400] [--out <folder>]";
const READS: usize = 4;

#[derive(Debug)]
struct Args {
    chats: Vec<Key>,
    time: Duration,
    back: usize,
    out: Option<PathBuf>,
}

impl Args {
    fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, &'static str> {
        let mut args = args.into_iter();
        let (mut seconds, mut back, mut out) = (None, None, None);
        let mut chats = Vec::new();
        let mut seen = HashSet::new();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--seconds" if seconds.is_none() => {
                    seconds = Some(
                        args.next()
                            .and_then(|n| n.parse::<u64>().ok())
                            .filter(|&n| {
                                n > 0
                                    && std::time::Instant::now()
                                        .checked_add(Duration::from_secs(n))
                                        .is_some()
                            })
                            .ok_or("--seconds needs a positive duration")?,
                    );
                }
                "--back" if back.is_none() => {
                    back = Some(
                        args.next()
                            .and_then(|n| n.parse::<usize>().ok())
                            .filter(|&n| n.checked_add(feed::HEADROOM).is_some())
                            .ok_or("--back needs a nonnegative entry count")?,
                    );
                }
                "--out" if out.is_none() => {
                    out = Some(PathBuf::from(
                        args.next()
                            .filter(|s| !s.is_empty() && !s.starts_with("--"))
                            .ok_or("--out needs a folder")?,
                    ));
                }
                _ if arg.starts_with('-') => return Err("unknown or repeated option"),
                _ => {
                    let (harness, session) = arg
                        .split_once('/')
                        .ok_or("name each chat as harness/session")?;
                    if harness.is_empty() || session.is_empty() || arg.chars().any(char::is_control)
                    {
                        return Err("invalid chat name");
                    }
                    let key = (harness.to_owned(), session.to_owned());
                    if !seen.insert(key.clone()) {
                        return Err("the same chat was named twice");
                    }
                    chats.push(key);
                }
            }
        }
        if chats.is_empty() {
            return Err("name at least one chat");
        }
        Ok(Self {
            chats,
            time: Duration::from_secs(seconds.unwrap_or(60)),
            back: back.unwrap_or(400),
            out,
        })
    }
}

/// Checks the chats that `args` name and prints what it found: 0 for no fault,
/// 1 for a fault in a list, 2 when a chat could not be checked.
pub(crate) fn run(args: impl IntoIterator<Item = String>) -> u8 {
    let args = match Args::parse(args) {
        Ok(args) => args,
        Err(why) => {
            eprintln!("{why}\n{USAGE}");
            return 2;
        }
    };
    if let Some(folder) = &args.out {
        if !cfg!(unix) {
            eprintln!("--out requires Unix private file permissions");
            return 2;
        }
        if let Err(error) = std::fs::create_dir_all(folder) {
            eprintln!("couldn't create the report folder: {}", error.kind());
            return 2;
        }
    }
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        eprintln!("couldn't start the probe runtime");
        return 2;
    };
    runtime.block_on(probe(args))
}

async fn probe(args: Args) -> u8 {
    let Ok(daemon) = connect_daemon().await else {
        eprintln!("verdict: couldn't connect to this computer's daemon");
        return 2;
    };
    let conn = Conn::Here(Arc::new(daemon));
    let reports = feed::follow(&args, &conn).await;
    let mut verdict = 0;
    for (index, report) in reports.iter().enumerate() {
        report.print();
        verdict = verdict.max(report.verdict());
        if let Some(folder) = &args.out {
            let name = format!("chat-{:03}.json", index + 1);
            if let Err(error) = keep(&folder.join(&name), report) {
                eprintln!("couldn't write {name}: {}", error.kind());
                verdict = 2;
            }
        }
    }
    println!(
        "verdict: {}",
        match verdict {
            0 => "no faults found",
            1 => "list faults found",
            _ => "at least one chat could not be checked completely",
        }
    );
    verdict
}

/// Create a new file without inheriting broader permissions or following an existing link.
fn keep(path: &std::path::Path, report: &feed::Report) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    serde_json::to_writer_pretty(options.open(path)?, report)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_set_defaults_and_reject_duplicate_requests() {
        let parse = |args: &[&str]| Args::parse(args.iter().map(|arg| (*arg).into()));
        let args = parse(&["broca/one", "pi/two"]).unwrap();
        assert_eq!(args.chats.len(), 2);
        assert_eq!((args.time.as_secs(), args.back), (60, 400));
        let args = parse(&[
            "--seconds",
            "1",
            "broca/one",
            "--back",
            "0",
            "--out",
            "reports",
        ])
        .unwrap();
        assert_eq!((args.time.as_secs(), args.back), (1, 0));
        assert_eq!(args.out, Some(PathBuf::from("reports")));
        assert!(parse(&["broca/one", "broca/one"]).is_err());
        assert!(parse(&["broca/one", "--seconds", "0"]).is_err());
        assert!(parse(&["broca/one", "--back", "-1"]).is_err());
    }

    #[test]
    fn diagnostics_never_serialize_held_words() {
        let answer = serde_json::from_value(serde_json::json!({
            "log":"log", "asOf":1, "stretches":[{}], "entries":[
                {"id":"m1", "rev":1, "kind":"person", "place":"a", "content":{"text":"not for diagnostics"}}
            ]
        })).unwrap();
        let mut held = alfonso_chat::list::shared::Held::new();
        held.opened(&answer);
        let report = feed::Report {
            list: checks::Snapshot::from(&held),
            ..feed::Report::default()
        };
        assert_eq!(
            report.list.end().unwrap().1[0].text(),
            Some("not for diagnostics")
        );
        assert!(
            !serde_json::to_string(&report)
                .unwrap()
                .contains("not for diagnostics")
        );
    }
}
