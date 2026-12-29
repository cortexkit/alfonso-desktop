//! Runs the reads of the review that removes a project together with its
//! records, against this computer's daemon, and prints what they count: for
//! checking that every service answers its part.
//!
//! ```text
//! cargo run --example removal_reads -- <project id> [<folder for the replies>]
//! ```
//!
//! It only reads. Every request goes through core's
//! `wire::projects::removal::reads`, the sender the app's review uses,
//! which refuses any operation that isn't one of the review's reads, so
//! nothing here can remove a project.
//!
//! It prints no name, id or path: computers are numbered, this one first,
//! and a refusal shows only its code. With a folder it also writes each
//! reply there whole, to a new file only this user can read, so that what a
//! removal deletes can be compared with what the review listed. Another computer is reached only
//! through the app, over the account's own link, so its line says that it
//! wasn't checked. The registry's combined preview needs every computer's
//! review, so it is asked for only when the project is on this computer
//! alone.

use std::{
    cell::Cell,
    io::Write,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use alfonso_core::{
    panes::projects::removal::served::{Served, serves},
    wire::{
        Op, connect_daemon,
        projects::{
            Request,
            removal::{
                Failure, Plan, Target, preview,
                reads::Here,
                review::{Counts, Facts, GroupId, Owner, Review, Sharing},
                roster,
                selection::{Reading, Selection},
            },
        },
    },
};
use subc_client_rs::CallError;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (project, folder) = match args.as_slice() {
        [project] => (project, None),
        [project, folder] => (project, Some(PathBuf::from(folder))),
        _ => {
            eprintln!("usage: removal_reads <project id> [<folder for the replies>]");
            std::process::exit(2);
        }
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a tokio runtime");
    if let Err(stopped) = runtime.block_on(probe(project, folder)) {
        println!("stopped: {stopped}");
        std::process::exit(1);
    }
}

/// Why a read has no answer, without the service's own words, which can
/// name a project or a folder.
fn why(error: &CallError) -> String {
    match error {
        CallError::Module(refusal) => format!("refused ({})", refusal.code),
        _ => "didn't answer".into(),
    }
}

/// Core's sender of the review's reads, which also keeps each reply in the
/// folder the person named.
struct Reads {
    here: Here,
    folder: Option<PathBuf>,
    asked: Cell<u32>,
}

impl Reads {
    async fn read(&self, request: &Request) -> Result<Vec<u8>, CallError> {
        let reply = self.here.read(request).await?;
        if let Some(folder) = &self.folder {
            let number = self.asked.get() + 1;
            self.asked.set(number);
            let name = format!("{number:02}-{}.json", request.op().name());
            if let Err(error) = keep(&folder.join(&name), &reply) {
                println!("couldn't write {name}: {}", error.kind());
            }
        }
        Ok(reply)
    }
}

/// Writes a new file only this user can read, and never over one there.
fn keep(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut new = std::fs::OpenOptions::new();
    new.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
    new.open(path)?.write_all(bytes)
}

fn service(owner: Owner) -> &'static str {
    match owner {
        Owner::AgentCoordination => "Agent Coordination",
        Owner::MagicContext => "Magic Context",
        Owner::ChatViews => "Chat Views",
    }
}

async fn probe(project: &str, folder: Option<PathBuf>) -> Result<(), String> {
    let consumer = std::sync::Arc::new(
        connect_daemon()
            .await
            .map_err(|_| "the daemon can't be reached".to_owned())?,
    );
    let catalog = consumer
        .catalog_list()
        .await
        .map_err(|error| format!("module catalog: {}", why(&error)))?;
    let served = Served::from_catalog(&catalog);
    println!(
        "serves the review: {}; lists a shared project's computers: {}",
        served.review(),
        served.members()
    );
    for op in [
        Op::CoreProjectRemovalReview,
        Op::CoreProjectRemovalStatus,
        Op::McProjectRemovalReview,
        Op::McProjectRemovalStatus,
        Op::OccipitalRemovalPreview,
        Op::OccipitalRemovalStatus,
        Op::NodeSelf,
        Op::HubMembers,
    ] {
        if !serves(&catalog, op) {
            println!("  not listed: {} {}", op.module(), op.name());
        }
    }

    let here = Reads {
        here: Here::new(consumer.clone(), consumer.current_epoch()),
        folder,
        asked: Cell::new(0),
    };
    let target = Target::Project(project.to_owned());
    let plan = preview(&target, here.read(&target.preview()).await).map_err(|failure| {
        let words = match failure {
            Failure::CannotAsk => "couldn’t ask for confirmation".into(),
            Failure::Refused(code) => format!("refused ({code})"),
            Failure::InUse(fonsos) => format!("{} Fonsos still work on it", fonsos.len()),
            Failure::Unreadable => "an answer this app can't read".into(),
            Failure::NoAnswer => "didn't answer".into(),
        };
        format!("registration preview: {words}")
    })?;
    println!(
        "registration preview: read; shared: {}; computers with folders: {}",
        plan.shared,
        plan.computers.iter().filter(|pc| pc.folders > 0).count()
    );

    let node = here
        .read(&roster::this_computer_read())
        .await
        .map_err(|error| format!("this computer's id: {}", why(&error)))?;
    let this = roster::this_computer(&node)
        .map_err(|problem| format!("this computer's id: {problem:?}"))?;
    let members = match roster::members_read(&plan) {
        Ok(Some(request)) => Some(
            here.read(&request)
                .await
                .map_err(|error| format!("member list: {}", why(&error)))?,
        ),
        _ => None,
    };
    let roster = roster::roster(&plan, &this.id, members.as_deref())
        .map_err(|problem| format!("computers to review: {problem:?}"))?;
    println!("computers to review: {}", roster.computers().len());

    println!("computer 1 (this one):");
    let mine = this_computer(&here, project, &this.id).await?;
    let others = roster.computers().len() - 1;
    for number in 0..others {
        println!(
            "computer {}: couldn't check: reached only through the app",
            number + 2
        );
    }
    let Some(selection) = mine else {
        return Err("this computer's review is incomplete".into());
    };
    if others > 0 {
        println!("combined preview: not asked: it needs every computer's review");
        return Ok(());
    }
    combined(&here, &plan, selection).await
}

/// Reads both services' reviews on this computer, then has Chat Views
/// count the records of every chat found. None when any didn't answer.
async fn this_computer(here: &Reads, project: &str, id: &str) -> Result<Option<Selection>, String> {
    let (mut reading, queries) = Reading::start(project, &[id.to_owned()])
        .map_err(|problem| format!("reviews: {problem:?}"))?;
    let mut complete = true;
    for query in queries {
        let request = query.request();
        let owner = if request.op() == Op::McProjectRemovalReview {
            Owner::MagicContext
        } else {
            Owner::AgentCoordination
        };
        let taken = match here.read(&request).await {
            Ok(bytes) => reading
                .accept(query, &bytes)
                .map_err(|problem| format!("unusable answer ({problem:?})")),
            Err(error) => Err(why(&error)),
        };
        if let Err(why) = taken {
            println!("  {}: {why}", service(owner));
            complete = false;
        }
    }
    if !complete {
        return Ok(None);
    }
    let mut selection = reading
        .finish(now_ms())
        .map_err(|problem| format!("reviews: {problem:?}"))?;
    for review in selection.reviews() {
        print_review(review);
    }
    count_records(here, &mut selection, id).await;
    Ok(Some(selection))
}

fn print_review(review: &Review) {
    println!("  {}:", service(review.owner()));
    match review.facts() {
        Facts::MagicContext { sharing } => {
            println!("    sharing: {}", *sharing == Sharing::On);
        }
        Facts::AgentCoordination(kept) => println!(
            "    kept whatever is chosen: {} quick sessions, {} worker chats",
            kept.quick_sessions, kept.worker_chats
        ),
    }
    for group in review.groups() {
        let id = group.id.as_str();
        match group.counts {
            Counts::Chats { chats } => println!("    {id}: {chats} chats"),
            Counts::Memories {
                memories,
                observations,
                not_synced,
            } => println!(
                "    {id}: {memories} memories, {observations} observations, not synced: {}",
                or_dash(not_synced)
            ),
            Counts::Answers {
                answers,
                not_synced,
            } => println!(
                "    {id}: {answers} answers, not synced: {}",
                or_dash(not_synced)
            ),
            Counts::ChatSummaries {
                chats,
                notes_in_chats,
                summaries,
            } => println!(
                "    {id}: {chats} chats, {notes_in_chats} notes in chats, {summaries} summaries"
            ),
            Counts::Notes { notes } => println!("    {id}: {notes} notes"),
            Counts::Records {
                answer_candidates,
                docs_proposals,
                indexed_commits,
                keeper_rows,
                task_runs,
            } => println!(
                "    {id}: {answer_candidates} answer candidates, {docs_proposals} docs proposals, \
                 {indexed_commits} indexed commits, {keeper_rows} keeper rows, {task_runs} task runs"
            ),
        }
    }
}

/// A count the service left out is not zero.
fn or_dash(count: Option<u64>) -> String {
    count.map_or_else(|| "–".into(), |n| n.to_string())
}

/// Chat Views counts only chats picked for deletion, so this picks every
/// chat in a selection that is dropped at the end.
async fn count_records(here: &Reads, selection: &mut Selection, id: &str) {
    println!("  Chat Views:");
    let picked = [GroupId::QuickSessions, GroupId::WorkerChats]
        .into_iter()
        .filter(|group| selection.set(id, *group, true).is_ok())
        .count();
    let query = match selection.begin_records(id, now_ms()) {
        Ok(Some(query)) if picked > 0 => query,
        Ok(_) => {
            println!("    not asked: there are no chats to count");
            return;
        }
        Err(problem) => {
            println!("    not asked: {problem:?}");
            return;
        }
    };
    let bytes = match here.read(&query.request()).await {
        Ok(bytes) => bytes,
        Err(error) => {
            println!("    {}", why(&error));
            return;
        }
    };
    if let Err(problem) = selection.accept_records(query, &bytes, now_ms()) {
        println!("    unusable answer ({problem:?})");
        return;
    }
    if let Some(review) = selection.record_review(id) {
        println!(
            "    display: {} tool cards, {} saved outputs, {} notices",
            review.display.cards, review.display.outputs, review.display.notices
        );
        println!(
            "    send_records: {} delivery records, {} messages still waiting",
            review.sends.records, review.sends.held
        );
    }
}

/// The registry's own preview of the choices, which the removal would be
/// built from. It is read and dropped.
async fn combined(here: &Reads, plan: &Plan, selection: Selection) -> Result<(), String> {
    let pending = selection
        .into_preview(now_ms())
        .map_err(|problem| format!("combined preview: {problem:?}"))?;
    let answer = here.read(pending.request()).await;
    let reviewed = pending
        .accept(plan, answer, now_ms())
        .map_err(|failure| format!("combined preview: {failure:?}"))?;
    for part in reviewed.affected() {
        println!(
            "combined preview: {}: {} groups on {} computers",
            service(part.owner()),
            part.selected_groups(),
            part.computers().len()
        );
    }
    Ok(())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}
