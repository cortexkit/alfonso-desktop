//! The programs of other makers that some sign-ins and models work through,
//! such as Claude Code: how each stands on this computer, installing one and
//! removing the copy CortexKit installed. Third-Party Harnesses
//! (`thalamus-harness`) serves three operations, each wrapped in
//! `{"result": …}` and only for this computer:
//!
//! - `harness.status {}`: one row per program.
//! - `harness.install {harness}`: starts an installation, or joins the one
//!   that runs. It answers at once with the program's row. How the
//!   installation goes on, and whether it fails, is read with
//!   `harness.status`.
//! - `harness.remove {harness}`: deletes CortexKit's own copy and answers
//!   with the program's row.
//!
//! Pinned by `fixtures/thalamus-harness-install-v1`. That recording has no
//! `sign_ins`, `download_bytes`, `reason_code` or `can_install`, which newer
//! services send: they are read as optional, over the made-up samples in
//! `fixtures/harness-install-made-up`.
//!
//! [`Programs`] keeps what was read and says when to read again. It never
//! starts an installation or a removal by itself: a write follows one press,
//! and one whose answer was lost is followed by a single status read.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, CallOptions, SubcConsumer};

use super::{Op, call_options, harness_switch, maybe_sent, operation_options, out_of_reach};
use crate::gate::Operation;

#[cfg(test)]
mod tests;

/// The module that serves the operations, which its settings page is kept
/// under too.
pub const MODULE_ID: &str = "thalamus-harness";

/// The programs as these three operations name them.
pub const CLAUDE_CODE: &str = "claude-code";
pub const ANTIGRAVITY: &str = "antigravity";
pub const OPENCODE: &str = "opencode";
pub const PI: &str = "pi";

/// How often an installation's progress is read while someone looks at it.
pub const FOLLOW: Duration = Duration::from_secs(1);

/// The program a chat or a hire runs in, as these operations name it, by the
/// name its chats carry. None for Model Runner, which needs no program, and
/// for one these operations don't know.
pub fn of_chat(harness: &str) -> Option<&'static str> {
    match harness {
        harness_switch::CLAUDE_CODE => Some(CLAUDE_CODE),
        harness_switch::ANTIGRAVITY => Some(ANTIGRAVITY),
        harness_switch::OPENCODE => Some(OPENCODE),
        "pi" => Some(PI),
        _ => None,
    }
}

/// Whether CortexKit can install the program, for a service whose status row
/// doesn't say it ([`Program::installable`]): `harness.install` refuses the
/// others with `unsupported_harness`, and a button that can only be refused
/// is never shown.
fn installable(harness: &str) -> bool {
    matches!(harness, CLAUDE_CODE | ANTIGRAVITY)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    NotInstalled,
    Installing,
    Ready,
    /// A copy is there, and it doesn't work with CortexKit.
    NeedsUpdate,
    /// The last installation failed, or the program the settings name can't
    /// be used.
    Failed,
    /// A state newer than this app. Nothing is said about such a program.
    #[serde(other)]
    Unknown,
}

/// What CortexKit's list of tested versions says of the version found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Label {
    Verified,
    NotVerifiedYet,
    KnownBroken,
    #[serde(other)]
    Unknown,
}

/// Whose copy it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// The person's own.
    Person,
    /// The copy CortexKit installed for itself.
    Thalamus,
    /// The program named in Third-Party Harnesses' settings. It alone is
    /// used, so installing another copy changes nothing.
    Config,
    #[serde(other)]
    Unknown,
}

/// Why an installation failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasonCode {
    DownloadFailed,
    ChecksumMismatch,
    DiskFull,
    DoesntStart,
    TookTooLong,
    UnsafePath,
    /// `internal`, and any code newer than this app, which reads the same.
    #[serde(other)]
    Internal,
}

/// One program's row. Every member but the first two is left out where it
/// says nothing.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Program {
    pub harness: String,
    pub state: State,
    /// Omitted for an enabled program. Installing it and allowing it to
    /// run chats are independent, so even a ready copy can be switched off.
    #[serde(default)]
    pub switched_off: bool,
    /// Only some failed downloads identify the connection problem.
    #[serde(default)]
    pub connection: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub label: Option<Label>,
    #[serde(default)]
    pub source: Option<Source>,
    /// Why it failed or can't be used, as the service wrote it.
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub reason_code: Option<ReasonCode>,
    #[serde(default)]
    pub received_bytes: Option<u64>,
    #[serde(default)]
    pub total_bytes: Option<u64>,
    /// How large the download would be, when known: for a copy of the
    /// person's own, only what CortexKit adds to it.
    #[serde(default)]
    pub download_bytes: Option<u64>,
    /// The vault ids the program serves, or their beginnings. None from a
    /// service that doesn't say, and then nothing follows about any sign-in.
    #[serde(default)]
    pub sign_ins: Option<Vec<String>>,
    /// Whether CortexKit can install the program on this computer. None from
    /// a service that doesn't say.
    #[serde(default, rename = "can_install")]
    pub installs: Option<bool>,
}

impl Program {
    pub fn ready(&self) -> bool {
        !self.switched_off && self.state == State::Ready
    }

    /// Whether the sign-in kept as `vault_id` works through this program:
    /// its id is one the row names, or begins with one and a colon, as a
    /// second account's does.
    pub fn serves(&self, vault_id: &str) -> bool {
        self.sign_ins.iter().flatten().any(|named| {
            !named.is_empty()
                && vault_id
                    .strip_prefix(named.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
        })
    }

    /// The program the settings name is there but can't be used, or isn't
    /// there. Only the settings change that.
    pub fn settings_copy_fails(&self) -> bool {
        self.source == Some(Source::Config)
            && matches!(self.state, State::Failed | State::NeedsUpdate)
    }

    /// The person has a copy of their own that works and that CortexKit
    /// doesn't use yet. `harness.install` takes that one into use, and
    /// downloads only what it lacks.
    pub fn own_unused(&self) -> bool {
        self.state == State::NotInstalled && self.source == Some(Source::Person)
    }

    /// Whether CortexKit can install the program at all, whatever its state:
    /// as its row says, else as this app knows it of the services that don't
    /// say.
    pub fn installable(&self) -> bool {
        self.installs.unwrap_or_else(|| installable(&self.harness))
    }

    /// Whether a press on Install can help now.
    pub fn can_install(&self) -> bool {
        !self.switched_off
            && self.installable()
            && !self.settings_copy_fails()
            && matches!(
                self.state,
                State::NotInstalled | State::NeedsUpdate | State::Failed
            )
    }
}

/// The rows of a status reply. A row this app can't read is left out and
/// logged, so the others still show.
pub fn status(body: &[u8]) -> Result<Vec<Program>, String> {
    #[derive(Deserialize)]
    struct Reply {
        result: Body,
    }
    #[derive(Deserialize)]
    struct Body {
        harnesses: Vec<Value>,
    }
    let reply: Reply = serde_json::from_slice(body).map_err(|error| error.to_string())?;
    let sent = reply.result.harnesses.len();
    let rows: Vec<Program> = reply
        .result
        .harnesses
        .into_iter()
        .filter_map(|row| serde_json::from_value(row).ok())
        .collect();
    if rows.len() < sent {
        crate::log_line!(
            "harness.status: {} of {sent} rows couldn't be read",
            sent - rows.len()
        );
    }
    Ok(rows)
}

/// What a press asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Write {
    Install,
    /// Deletes the copy CortexKit installed, never the person's own.
    Remove,
}

impl Write {
    pub fn op(self) -> Op {
        match self {
            Self::Install => Op::HarnessInstall,
            Self::Remove => Op::HarnessRemove,
        }
    }

    /// The one operation a press on this program authorises.
    pub fn operation(self, harness: &str) -> Operation {
        Operation {
            kind: self.op().name(),
            target: harness.to_owned(),
            choice: String::new(),
        }
    }
}

/// Why the service didn't take a write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// `no_list` or `not_listed`: no tested version is known yet.
    NoList,
    /// Its copy is in use, or another change is under way.
    Busy,
    /// The program isn't busy. A confirmation window already waits for the person.
    AlreadyAsking,
    TooManyQuestions,
    Unanswered,
    /// The tested version needs a newer CortexKit.
    UpdateRequired,
    /// The maker has no version for this kind of computer.
    UnsupportedPlatform,
    /// The program the settings name doesn't work.
    HarnessBroken,
    /// CortexKit's record of what it installed can't be used.
    RecordDamaged,
    /// The person declined the system's check of them, or it ended without an
    /// answer.
    Declined,
    /// This computer has no way yet to ask whether it's the person.
    CannotAsk,
    Other,
}

/// A write the service didn't take, with the sentence it gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub why: Why,
    pub message: String,
}

impl Refusal {
    pub fn of(code: &str, message: &str, detail: Option<&Value>) -> Self {
        let reason = detail.and_then(|d| d.get("reason")).and_then(Value::as_str);
        let why = match code {
            "no_list" | "not_listed" => Why::NoList,
            "busy" if reason == Some("already_asking") => Why::AlreadyAsking,
            "busy" if reason == Some("too_many_questions") => Why::TooManyQuestions,
            "busy" => Why::Busy,
            "update_required" => Why::UpdateRequired,
            "unsupported_platform" => Why::UnsupportedPlatform,
            "harness_broken" => Why::HarnessBroken,
            "list_damaged" | "install_state_damaged" | "unsafe_path" => Why::RecordDamaged,
            "operator_declined" | "operator_confirmation_declined" | "confirmation_declined" => {
                Why::Declined
            }
            super::projects::PRESENCE_UNAVAILABLE if reason == Some("not_answered_in_time") => {
                Why::Unanswered
            }
            _ if super::projects::cannot_ask(code, detail) => Why::CannotAsk,
            super::projects::PRESENCE_UNAVAILABLE => Why::Declined,
            _ => Why::Other,
        };
        Self {
            why,
            message: message.to_owned(),
        }
    }
}

/// What a write's call came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Row(Program),
    Refused(Refusal),
    /// It never left this computer, for the reason these words give.
    NotSent(String),
    /// No answer came, or one this app can't read: it may have been taken.
    Lost,
}

/// Reads the reply to a write on `harness`.
pub fn answer(write: Write, harness: &str, reply: Result<Vec<u8>, CallError>) -> Answer {
    #[derive(Deserialize)]
    struct Reply {
        result: Program,
    }
    let name = write.op().name();
    match reply {
        Ok(body) => match serde_json::from_slice::<Reply>(&body) {
            Ok(Reply { result }) if result.harness == harness => Answer::Row(result),
            Ok(_) => {
                crate::log_line!("{name}: answered for another program");
                Answer::Lost
            }
            Err(error) => {
                crate::log_line!("{name}: an answer this app can't read: {error}");
                Answer::Lost
            }
        },
        Err(CallError::Module(refusal)) => {
            super::log_write_refusal(MODULE_ID, name, &refusal);
            Answer::Refused(Refusal::of(
                &refusal.code,
                &refusal.message,
                refusal.detail.as_ref(),
            ))
        }
        Err(error) => {
            let words = out_of_reach(MODULE_ID, &error);
            if maybe_sent(&error) {
                Answer::Lost
            } else {
                Answer::NotSent(words)
            }
        }
    }
}

/// A status read that brought no rows. The log says why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unread;

/// Reads how the programs stand, once.
pub async fn read(consumer: &SubcConsumer) -> Result<Vec<Program>, Unread> {
    let (target, identity, body) = super::request(Op::HarnessStatus, &json!({}));
    status_reply(super::call(consumer, target, identity, body, call_options()).await)
}

/// A paired computer can refuse this read if it needs an update. Other failures
/// tell us nothing about the programs that computer has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairedUnread {
    UpdateComputer,
    Unavailable,
}

/// Reads the programs over the selected computer's link, never on this computer.
pub async fn read_paired(conn: &super::conn::Conn) -> Result<Vec<Program>, PairedUnread> {
    if conn.paired_fingerprint().is_none() {
        return Err(PairedUnread::Unavailable);
    }
    match conn
        .call(Op::HarnessStatus, &json!({}), call_options())
        .await
    {
        Err(CallError::Module(error)) if error.code == "caller_forbidden" => {
            Err(PairedUnread::UpdateComputer)
        }
        reply => status_reply(reply).map_err(|Unread| PairedUnread::Unavailable),
    }
}

/// What a status call came to. Why one failed goes to the log.
pub fn status_reply(reply: Result<Vec<u8>, CallError>) -> Result<Vec<Program>, Unread> {
    match reply {
        Ok(body) => status(&body).map_err(|error| {
            crate::log_line!("harness.status: an answer this app can't read: {error}");
            Unread
        }),
        Err(error) => {
            // For the log alone: no page says that this read failed.
            let _ = out_of_reach(MODULE_ID, &error);
            Err(Unread)
        }
    }
}

/// Sends `write` for `harness`, once. The service may ask the person to
/// verify it's them first, so the call waits as long as that may take.
pub async fn send(consumer: &SubcConsumer, write: Write, harness: &str) -> Answer {
    let (target, identity, body) = super::request(write.op(), &json!({ "harness": harness }));
    let reply = super::call(consumer, target, identity, body, options(write.op())).await;
    answer(write, harness, reply)
}

fn options(op: Op) -> CallOptions {
    operation_options(op, call_options(), None)
}

/// Why a press didn't lead to what it asked for, until the next press or
/// until its dialog is opened again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    Refused(Refusal),
    NotSent(String),
    /// The answer was lost, and the status read after it says that nothing
    /// came of the press.
    NothingCame,
    /// The answer was lost, and so was the status read after it.
    NobodyKnows,
}

/// A write whose answer is awaited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sent {
    write: Write,
    /// The answer was lost, and the status read that follows says what
    /// became of it.
    lost: bool,
}

/// One status read. Its answer counts only while nothing newer is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket(u64);

/// How the programs stand on this computer, as far as this app knows, and
/// when to read it again.
#[derive(Debug, Default)]
pub struct Programs {
    rows: Option<Vec<Program>>,
    sent: BTreeMap<String, Sent>,
    trouble: BTreeMap<String, (Write, Trouble)>,
    /// Numbers reads and writes in the order they left.
    serial: u64,
    /// A read that left before this one says nothing about the write that
    /// left, or was answered, after it.
    counts_from: u64,
    reading: Option<Ticket>,
    /// A read is due as soon as a place that shows a program is in sight.
    due_in_sight: bool,
    /// A read is due whatever is in sight.
    due: bool,
    /// When the last read was answered.
    answered: Option<Instant>,
    /// How many status reads were answered, well or not.
    answers: u64,
    /// The programs a read saw become ready, and when.
    became_ready: BTreeMap<String, Instant>,
}

/// How long routing can go on saying that no sign-in fits a program that has
/// just become ready. It looks at every program each five minutes, and doesn't
/// hear of a new one in between.
pub const NOT_LOOKED_AT: Duration = Duration::from_secs(330);

impl Programs {
    /// The rows as last read. None before a first read was answered.
    pub fn rows(&self) -> Option<&[Program]> {
        self.rows.as_deref()
    }

    pub fn row(&self, harness: &str) -> Option<&Program> {
        self.rows()?.iter().find(|row| row.harness == harness)
    }

    /// Whether CortexKit can install `harness`, by its row when there is one.
    pub fn installable(&self, harness: &str) -> bool {
        self.row(harness)
            .map_or_else(|| installable(harness), Program::installable)
    }

    /// The program the sign-in kept as `vault_id` works through, as the rows
    /// say.
    pub fn needed_by(&self, vault_id: &str) -> Option<&Program> {
        self.rows()?.iter().find(|row| row.serves(vault_id))
    }

    /// Whether the service says at all which sign-ins a program serves.
    pub fn names_sign_ins(&self) -> bool {
        self.rows()
            .is_some_and(|rows| rows.iter().any(|row| row.sign_ins.is_some()))
    }

    /// The write on `harness` whose answer is awaited.
    pub fn sending(&self, harness: &str) -> Option<Write> {
        self.sent.get(harness).map(|sent| sent.write)
    }

    /// Why the last press on `harness` came to nothing.
    pub fn trouble(&self, harness: &str) -> Option<(Write, &Trouble)> {
        self.trouble
            .get(harness)
            .map(|(write, trouble)| (*write, trouble))
    }

    /// Whether `harness` became ready so short a time ago that routing may not
    /// have looked at it since ([`NOT_LOOKED_AT`]).
    pub fn just_ready(&self, harness: &str, now: Instant) -> bool {
        let at = self.became_ready.get(harness);
        at.is_some_and(|at| now.saturating_duration_since(*at) < NOT_LOOKED_AT)
    }

    /// How many status reads were answered so far, well or not.
    pub fn answers(&self) -> u64 {
        self.answers
    }

    /// Forgets why the last press on `harness` came to nothing, as its
    /// dialog is opened afresh. Returns whether there was anything.
    pub fn put_away(&mut self, harness: &str) -> bool {
        self.trouble.remove(harness).is_some()
    }

    /// Forgets the presses that failed because this computer couldn't ask the
    /// person, once it can. Returns whether there was one.
    pub fn put_away_cannot_ask(&mut self) -> bool {
        let before = self.trouble.len();
        self.trouble.retain(|_, (_, trouble)| {
            !matches!(trouble, Trouble::Refused(refusal) if refusal.why == Why::CannotAsk)
        });
        self.trouble.len() != before
    }

    /// Asks for a read as soon as a place that shows a program is in sight:
    /// one just came into sight, or the connection came back.
    pub fn look(&mut self) {
        self.due_in_sight = true;
    }

    /// Asks for a read now, as after a sign-in.
    pub fn look_now(&mut self) {
        self.due = true;
    }

    /// Notes a press's write on `harness` as sent. False, noting nothing,
    /// while an earlier one there awaits its answer: one press sends one.
    pub fn begin(&mut self, write: Write, harness: &str) -> bool {
        if self.sent.contains_key(harness)
            || (write == Write::Install && self.row(harness).is_some_and(|row| row.switched_off))
        {
            return false;
        }
        self.trouble.remove(harness);
        self.sent
            .insert(harness.to_owned(), Sent { write, lost: false });
        self.newer();
        true
    }

    /// From here on an answer to a read that has already left is old.
    fn newer(&mut self) {
        self.serial += 1;
        self.counts_from = self.serial;
    }

    /// Takes the answer to the write on `harness`.
    pub fn answered(&mut self, harness: &str, answer: Answer) {
        let Some(sent) = self.sent.get_mut(harness) else {
            return;
        };
        let write = sent.write;
        let trouble = match answer {
            Answer::Lost => {
                sent.lost = true;
                self.newer();
                self.due = true;
                return;
            }
            Answer::Row(row) => {
                self.put(row);
                None
            }
            Answer::Refused(refusal) => Some(Trouble::Refused(refusal)),
            Answer::NotSent(words) => Some(Trouble::NotSent(words)),
        };
        self.sent.remove(harness);
        if let Some(trouble) = trouble {
            self.trouble.insert(harness.to_owned(), (write, trouble));
        }
        self.newer();
        self.due_in_sight = true;
    }

    /// Puts `row`, which a write answered with, in its place. A row that
    /// leaves out what the status said before keeps it.
    fn put(&mut self, mut row: Program) {
        let rows = self.rows.get_or_insert_with(Vec::new);
        match rows.iter_mut().find(|held| held.harness == row.harness) {
            Some(held) => {
                row.sign_ins = row.sign_ins.or_else(|| held.sign_ins.take());
                row.installs = row.installs.or(held.installs);
                *held = row;
            }
            None => rows.push(row),
        }
    }

    /// The status read that is due now, noted as sent. `in_sight` says
    /// whether any window shows a place that tells how a program stands.
    pub fn next_read(&mut self, in_sight: bool, now: Instant) -> Option<Ticket> {
        if self.reading.is_some() {
            return None;
        }
        let follows = self
            .follows_in(in_sight, now)
            .is_some_and(|wait| wait.is_zero());
        if !(self.due || in_sight && self.due_in_sight || follows) {
            return None;
        }
        self.due = false;
        self.due_in_sight = false;
        self.serial += 1;
        let ticket = Ticket(self.serial);
        self.reading = Some(ticket);
        Some(ticket)
    }

    /// How long until an installation someone looks at is read again.
    pub fn follows_in(&self, in_sight: bool, now: Instant) -> Option<Duration> {
        let installs = self
            .rows()?
            .iter()
            .any(|row| row.state == State::Installing);
        (in_sight && installs && self.reading.is_none()).then(|| {
            self.answered.map_or(Duration::ZERO, |at| {
                (at + FOLLOW).saturating_duration_since(now)
            })
        })
    }

    /// Takes the answer to the read `ticket`. Returns whether what a window
    /// shows changed.
    pub fn read_answered(
        &mut self,
        ticket: Ticket,
        answer: Result<Vec<Program>, Unread>,
        now: Instant,
    ) -> bool {
        if self.reading != Some(ticket) {
            return false;
        }
        self.reading = None;
        self.answered = Some(now);
        if ticket.0 < self.counts_from {
            // It left before a write did, or before that write's answer
            // came: what it says may be over already.
            self.due = true;
            return false;
        }
        self.answers += 1;
        let failed = answer.is_err();
        let mut changed = false;
        if let Ok(rows) = answer
            && self.rows.as_ref() != Some(&rows)
        {
            for row in &rows {
                let was = self.row(&row.harness).map(|row| row.state);
                if row.state != State::Ready {
                    self.became_ready.remove(&row.harness);
                } else if was.is_some_and(|was| was != State::Ready) {
                    self.became_ready.insert(row.harness.clone(), now);
                }
            }
            self.rows = Some(rows);
            changed = true;
        }
        let lost: Vec<(String, Write)> = self
            .sent
            .iter()
            .filter(|(_, sent)| sent.lost)
            .map(|(harness, sent)| (harness.clone(), sent.write))
            .collect();
        for (harness, write) in lost {
            self.sent.remove(&harness);
            changed = true;
            let done = self.row(&harness).is_some_and(|row| match write {
                Write::Install => {
                    matches!(row.state, State::Installing | State::Ready | State::Failed)
                }
                Write::Remove => row.source != Some(Source::Thalamus),
            });
            let trouble = if failed {
                Trouble::NobodyKnows
            } else if done {
                continue;
            } else {
                Trouble::NothingCame
            };
            self.trouble.insert(harness, (write, trouble));
        }
        // An installation that runs, or is done, overtakes what an earlier
        // press here came to, also when another program started it.
        let rows = self.rows.as_deref().unwrap_or_default();
        self.trouble.retain(|harness, (write, _)| {
            let over = *write == Write::Install
                && rows.iter().any(|row| {
                    row.harness == *harness && matches!(row.state, State::Installing | State::Ready)
                });
            changed |= over;
            !over
        });
        changed
    }

    /// The link to this computer's daemon came back: what was read before
    /// may be over.
    pub fn reconnected(&mut self) {
        self.due_in_sight = true;
    }

    /// The programs as rows a picture or a test gives.
    pub fn shown(rows: Vec<Program>) -> Self {
        Self {
            rows: Some(rows),
            ..Self::default()
        }
    }
}
