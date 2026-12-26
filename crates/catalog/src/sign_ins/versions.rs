//! Choosing which value of a synced name to keep, when the person's
//! computers saved different values under one name (a "conflict").
//!
//! The chooser lists every value the vault offers (a candidate: one
//! `{item_id, version}` pair), with the computer that made it and when, and
//! marks only the one the vault serves on this computer. Nothing is chosen
//! when it opens. Keeping one sends `sync.resolve` naming exactly the set of
//! candidates the person chose among, and the vault keeps that value on
//! every computer.
//!
//! The choice holds only while that set does. When a listing names another
//! set (a value added, or one edited in place, which raises its version and
//! keeps its id and creation time) the choice resets and the chooser says a
//! new version arrived. When two candidates can't be told apart by what the
//! chooser shows, nothing can be chosen.

use std::borrow::Cow;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::clock::Zone;
use crate::gate::Operation;
use crate::phrases::and_list;
use crate::sign_ins::state::Input;
use crate::wire::Request;
use crate::wire::sync::{self, Candidate, Item, ResolveError, same_set};

/// Counts the choosers opened while the app runs.
static OPENINGS: AtomicU64 = AtomicU64::new(0);

/// The gate's name for keeping a value: the vault's own method.
pub const RESOLVE: &str = "sync.resolve";

/// Shown above the candidates once the set they were chosen among changed.
pub const CHANGED: &str = "A new version arrived. Check the list and choose again.";

/// The Keep button's words while nothing is chosen.
pub const KEEP_SELECTED: &str = "Keep selected version";

pub const CANCEL: &str = "Cancel";

/// Said under the candidates, for every name.
pub const OFFLINE: &str = "Offline computers will switch when they next sync.";

/// The computer that made a value, when the person's computers list has
/// no name for it.
pub const UNNAMED: &str = crate::panes::spending::computers::ANOTHER_COMPUTER;

/// What kind of entry the name is, as the chooser's sentences call it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Noun {
    Key,
    SignIn,
    Secret,
}

impl Noun {
    fn plural(self) -> &'static str {
        match self {
            Self::Key => "keys",
            Self::SignIn => "sign-ins",
            Self::Secret => "secrets",
        }
    }

    fn singular(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::SignIn => "sign-in",
            Self::Secret => "secret",
        }
    }
}

/// What the person is choosing for: the vault's id for the name in
/// `sync.resolve`, the name as its row shows it, what kind of entry it is,
/// and the list sections a sign-in or key is listed under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    pub id: String,
    pub name: String,
    pub noun: Noun,
    pub uses: Vec<&'static str>,
}

/// How a listing changed what the chooser shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    /// The same set of candidates: the choice stands.
    Same,
    /// Another set: the choice was reset and the chooser says so.
    Changed,
    /// The name has no conflict any more, or is gone: nothing to choose.
    Gone,
}

/// What came of a `sync.resolve` the chooser sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The vault kept the chosen value: the chooser closes.
    Kept,
    /// The vault refused it because the set changed: the choice was reset,
    /// and the list is read again so the new set shows.
    Changed,
    /// Refused for another reason, or not answered: the choice stands and
    /// the chooser says what happened. A fresh press may try again.
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chooser {
    /// This opening's number among every chooser opened while the app
    /// runs, so an answer to one opening's Keep is never taken for
    /// another's.
    serial: u64,
    subject: Subject,
    /// The candidates as last listed. The choice is made among exactly
    /// these.
    candidates: Vec<Candidate>,
    picked: Option<Item>,
    /// The set changed since the chooser opened.
    changed: bool,
    /// A `sync.resolve` is on its way: nothing else is sent meanwhile.
    sending: bool,
    /// Why the last press did not keep a value, other than a changed set.
    problem: Option<Cow<'static, str>>,
}

/// One candidate as the chooser shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub item: Item,
    /// The name of the computer that made it.
    pub computer: String,
    /// "Created 14 Dec 2026 at 10:42".
    pub created: String,
    /// The vault serves this value on this computer.
    pub in_use: bool,
    pub picked: bool,
}

/// A run of the sentence under the candidates; the computers' names (or
/// days) in it are bold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub words: String,
    pub bold: bool,
}

/// Everything the chooser shows, worded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub title: String,
    pub notice: Option<Cow<'static, str>>,
    pub lead: String,
    pub choices: Vec<Choice>,
    pub summary: Vec<Run>,
    pub note: String,
    pub keep: String,
    /// Whether Keep can be pressed: a value is chosen, the candidates can
    /// be told apart, and nothing is being sent.
    pub can_keep: bool,
    /// Whether a candidate can be chosen at all.
    pub can_pick: bool,
}

/// How a candidate is told from the others in the sentences: by its
/// computer's name, or, where one computer made several, by its day (and
/// time, when the days match too).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Label {
    Computer(String),
    When(String),
}

impl Label {
    fn words(&self) -> &str {
        match self {
            Self::Computer(words) | Self::When(words) => words,
        }
    }

    fn keep(&self) -> String {
        match self {
            Self::Computer(name) => format!("Keep version from {name}"),
            Self::When(when) => format!("Keep {when} version"),
        }
    }
}

impl Chooser {
    /// Opens with nothing chosen. None when there is nothing to choose.
    pub fn open(subject: Subject, candidates: &[Candidate]) -> Option<Self> {
        (candidates.len() > 1).then(|| Self {
            serial: OPENINGS.fetch_add(1, Ordering::Relaxed),
            subject,
            candidates: candidates.to_vec(),
            picked: None,
            changed: false,
            sending: false,
            problem: None,
        })
    }

    pub fn id(&self) -> &str {
        &self.subject.id
    }

    pub fn serial(&self) -> u64 {
        self.serial
    }

    pub fn subject(&self) -> &Subject {
        &self.subject
    }

    pub fn sending(&self) -> bool {
        self.sending
    }

    /// Takes a new listing of the name: `now` is its candidates, None when
    /// it no longer has a conflict or is no longer listed.
    pub fn refresh(&mut self, now: Option<&[Candidate]>) -> Refresh {
        let Some(now) = now.filter(|now| now.len() > 1) else {
            return Refresh::Gone;
        };
        if same_set(&items(now), &items(&self.candidates)) {
            // Which value the vault serves can move without the set
            // changing: show it as listed, and leave the choice.
            if self.candidates != now {
                self.candidates = now.to_vec();
            }
            return Refresh::Same;
        }
        self.reset(now);
        Refresh::Changed
    }

    fn reset(&mut self, now: &[Candidate]) {
        self.candidates = now.to_vec();
        self.picked = None;
        self.changed = true;
        self.problem = None;
    }

    /// Chooses `item`, which sends nothing. Refused while sending, for an
    /// item not listed, or when the candidates can't be told apart.
    pub fn pick(
        &mut self,
        item: &Item,
        names: &dyn Fn(&str) -> Option<String>,
        zone: Zone,
    ) -> bool {
        if self.sending
            || self.picked.as_ref() == Some(item)
            || !self
                .candidates
                .iter()
                .any(|candidate| candidate.item() == *item)
            || labels(&self.candidates, names, zone).is_none()
        {
            return false;
        }
        self.picked = Some(item.clone());
        self.problem = None;
        true
    }

    pub fn face(&self, names: &dyn Fn(&str) -> Option<String>, zone: Zone) -> Face {
        let labels = labels(&self.candidates, names, zone);
        let noun = self.subject.noun;
        let picked = self
            .picked
            .as_ref()
            .and_then(|item| {
                self.candidates
                    .iter()
                    .position(|candidate| candidate.item() == *item)
            })
            .filter(|_| labels.is_some());
        let choices = self
            .candidates
            .iter()
            .enumerate()
            .map(|(at, candidate)| Choice {
                item: candidate.item(),
                computer: computer(names, &candidate.owner),
                created: created(candidate.created_at_ms, zone),
                in_use: candidate.in_use,
                picked: picked == Some(at),
            })
            .collect();
        let (summary, keep) = match (picked, &labels) {
            (Some(at), Some(labels)) => {
                let mut summary = vec![plain("Keep the version from "), bold(labels[at].words())];
                if let [other] = (0..labels.len())
                    .filter(|other| *other != at)
                    .collect::<Vec<_>>()
                    .as_slice()
                {
                    summary.push(plain(" on all computers and remove the one from "));
                    summary.push(bold(labels[*other].words()));
                    summary.push(plain("."));
                } else {
                    summary.push(plain(" on all computers and remove the others."));
                }
                (summary, labels[at].keep())
            }
            _ => (
                vec![plain(
                    "Your computers will keep one version and remove the others.",
                )],
                KEEP_SELECTED.to_owned(),
            ),
        };
        let mut note = OFFLINE.to_owned();
        if let Some(uses) = uses_sentence(noun, &self.subject.uses) {
            note.push(' ');
            note.push_str(&uses);
        }
        // Candidates that read alike can't be chosen between: the chooser
        // says, as for a new version, to check the list again. Otherwise the
        // newest word shows: why the last Keep didn't keep, or that the set
        // changed.
        let notice = if labels.is_none() {
            Some(Cow::Borrowed(CHANGED))
        } else {
            self.problem
                .clone()
                .or_else(|| self.changed.then_some(Cow::Borrowed(CHANGED)))
        };
        Face {
            title: format!("Choose a version of {}", self.subject.name),
            notice,
            lead: format!(
                "These {} have the same name but different values.",
                noun.plural()
            ),
            choices,
            summary,
            note,
            keep,
            can_keep: picked.is_some() && !self.sending,
            can_pick: labels.is_some() && !self.sending,
        }
    }

    /// The operation the input gate is told Keep authorises, with Keep's
    /// own words. None while Keep can't be pressed.
    pub fn operation(&self, face: &Face) -> Option<Operation> {
        face.can_keep.then(|| Operation {
            kind: RESOLVE,
            target: self.subject.id.clone(),
            choice: face.keep.clone(),
        })
    }

    /// `sync.resolve` keeping the chosen value, over exactly the listed
    /// set, as `face` showed it. None while Keep can't be pressed.
    pub fn request(&self, face: &Face) -> Option<Request> {
        let keep = self.picked.as_ref().filter(|_| face.can_keep)?;
        Some(sync::resolve_request(
            &self.subject.id,
            &keep.item_id,
            &items(&self.candidates),
        ))
    }

    /// The request went out, from this opening or an earlier one of the
    /// same list: nothing more is sent until it is answered.
    pub fn sent(&mut self) {
        self.sending = true;
        self.problem = None;
    }

    /// Keep's press, made on the chooser as `drawn` showed it. It sends only
    /// while the name's candidates, `now` as the vault last listed them, are
    /// still exactly the set the person chose among (otherwise the choice
    /// resets and nothing is sent), while what the chooser shows (the
    /// choice, the values and their computers' names) is exactly what was
    /// drawn, and only when the input gate authorises Keep's operation for
    /// this press. Then it returns the one `sync.resolve` to send.
    pub fn keep(
        &mut self,
        now: Option<&[Candidate]>,
        names: &dyn Fn(&str) -> Option<String>,
        zone: Zone,
        drawn: &Face,
        input: Input<'_>,
    ) -> Option<Request> {
        if self.sending || self.refresh(now) != Refresh::Same {
            return None;
        }
        let face = self.face(names, zone);
        if face != *drawn {
            return None;
        }
        let operation = self.operation(&face)?;
        let request = self.request(&face)?;
        input.gate.press(&operation, input.press, input.now).ok()?;
        self.sent();
        Some(request)
    }

    /// Another opening's `sync.resolve` was answered: this one may choose
    /// and keep again. Its choice is left as it was.
    pub fn release(&mut self) {
        self.sending = false;
    }

    /// Takes the vault's reply to the `sync.resolve` sent, or `unanswered`'s
    /// words when there was none.
    pub fn reply(&mut self, body: Result<&[u8], Cow<'static, str>>) -> Answer {
        self.answered(match body {
            Ok(body) => sync::decode_resolve(body).map_err(Answered::Refused),
            Err(words) => Err(Answered::Unanswered(words)),
        })
    }

    /// Takes the vault's answer. A refusal for a changed set resets the
    /// choice; any other refusal leaves it, saying so in `problem`.
    pub fn answered(&mut self, answer: Result<(), Answered>) -> Answer {
        self.sending = false;
        match answer {
            Ok(()) => Answer::Kept,
            Err(Answered::Refused(error)) if error.set_changed() => {
                let now = self.candidates.clone();
                self.reset(&now);
                Answer::Changed
            }
            Err(Answered::Refused(_)) => {
                self.problem = Some("The vault refused this.".into());
                Answer::Failed
            }
            Err(Answered::Unanswered(words)) => {
                self.problem = Some(words);
                Answer::Failed
            }
        }
    }
}

/// Why a `sync.resolve` didn't keep a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answered {
    Refused(ResolveError),
    /// No answer, worded for the person.
    Unanswered(Cow<'static, str>),
}

fn items(candidates: &[Candidate]) -> Vec<Item> {
    candidates.iter().map(Candidate::item).collect()
}

fn computer(names: &dyn Fn(&str) -> Option<String>, owner: &str) -> String {
    names(owner)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| UNNAMED.to_owned())
}

/// "Created 14 Dec 2026 at 10:42", on this computer's calendar.
fn created(ms: i64, zone: Zone) -> String {
    zone.at(ms).map_or_else(
        || "Created —".to_owned(),
        |at| format!("Created {}", at.format("%-d %b %Y at %H:%M")),
    )
}

/// How each candidate is told from the others, or None when two read alike.
fn labels(
    candidates: &[Candidate],
    names: &dyn Fn(&str) -> Option<String>,
    zone: Zone,
) -> Option<Vec<Label>> {
    let computers: Vec<String> = candidates
        .iter()
        .map(|candidate| computer(names, &candidate.owner))
        .collect();
    let when = |candidate: &Candidate, format: &str| {
        zone.at(candidate.created_at_ms)
            .map(|at| at.format(format).to_string())
    };
    let unique = |pick: &dyn Fn(usize) -> Option<String>, at: usize, among: &[usize]| {
        let mine = pick(at)?;
        among
            .iter()
            .filter(|other| **other != at)
            .all(|other| pick(*other).as_ref() != Some(&mine))
            .then_some(mine)
    };
    (0..candidates.len())
        .map(|at| {
            let same: Vec<usize> = (0..candidates.len())
                .filter(|other| computers[*other] == computers[at])
                .collect();
            if same.len() == 1 {
                return Some(Label::Computer(computers[at].clone()));
            }
            let day = |i: usize| when(&candidates[i], "%-d %b");
            let minute = |i: usize| when(&candidates[i], "%-d %b at %H:%M");
            unique(&day, at, &same)
                .or_else(|| unique(&minute, at, &same))
                .map(Label::When)
        })
        .collect()
}

fn uses_sentence(noun: Noun, uses: &[&str]) -> Option<String> {
    let list = match uses {
        [] | [_] => return None,
        two @ [_, _] => format!("both {}", and_list(two)),
        several => and_list(several),
    };
    Some(format!("This {} is used for {list}.", noun.singular()))
}

fn plain(words: &str) -> Run {
    Run {
        words: words.to_owned(),
        bold: false,
    }
}

fn bold(words: &str) -> Run {
    Run {
        words: words.to_owned(),
        bold: true,
    }
}

#[cfg(test)]
mod tests;
