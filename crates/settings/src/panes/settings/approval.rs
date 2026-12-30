//! Settings' "Settings protection" page: whether CortexKit uses a settings
//! file or a program file only once the person has approved it, what waits
//! for that, the review and the one press that turn it on or off, and the
//! notice that offers it on a computer where it was never turned on or off.
//!
//! The page is about this computer alone. Another computer of the account
//! has a switch of its own.

use std::collections::BTreeSet;

use serde_json::Value;
use subc_client_rs::CallError;
use subc_control::operator_prompt::{OperatorPrompt, OperatorPromptState};

use crate::clock::Zone;
use crate::gate::Operation;
use crate::panes::computer_check;
use crate::panes::settings::state::SettingsState;
use crate::settings_card_approval::hidden_sides;
use crate::wire::health::ModuleNames;
use crate::wire::maybe_sent;
use crate::wire::settings::approval::{
    ApprovalStatus, Installation, NoteKind, Origin, Signer, Turn, fields_with_hidden, installation,
    programs, turns,
};
use crate::wire::settings::safety::{Levels, SafetyLevel};
use crate::wire::settings::{ChangedField, Field, PlanView, said};

use super::file_change::{self, Group, Waiting};
use super::review::change_label;
use super::{forms, text_of};

mod notes;
pub use notes::{RowNote, RowNotes, Use, notes_on, row_notes, use_label};

pub const TITLE: &str = "Settings protection";
const TOO_OLD: &str = "Turning it on here needs a newer version of CortexKit.";
const NEEDS_RELEASE: &str = "To turn Settings protection on or off, use a released copy of Alfonso or run `ck config protect` in a terminal.";
const ON: &str = "On";
const OFF: &str = "Off";
pub const OFF_ABOUT: &str = "Any program on this computer, and any command of a Fonso, can \
     change CortexKit\u{2019}s settings without asking you.";
pub const ON_ABOUT: &str = "When a program or a Fonso changes CortexKit\u{2019}s settings, the \
     change waits for your approval. The same goes for a program of CortexKit that was replaced.";
pub const WAITING_FOR_YOU: &str = "Waiting for you";
pub const NO_CARD: &str =
    "There’s no approval card. Run “ck config plan” in a terminal to review the changes.";
pub const PROJECTS_WAITING: &str = "Projects’ files that wait";

pub struct ProjectFileRow<'a> {
    pub title: String,
    pub path: &'a str,
}

pub fn project_files<'a>(
    files: &'a [crate::wire::settings::file_change::WaitingProjectFile],
    state: &SettingsState,
    names: &ModuleNames,
    project_name: &dyn Fn(&str) -> Option<String>,
) -> Vec<ProjectFileRow<'a>> {
    files
        .iter()
        .map(|file| {
            let module = super::file_change::module_name(state, names, &file.module_id);
            let project = project_name(&file.project_id).unwrap_or_else(|| "A project".into());
            ProjectFileRow {
                title: format!("{module} · {project}"),
                path: &file.path,
            }
        })
        .collect()
}
pub const REVIEW: &str = file_change::BANNER_REVIEW;
pub const NOT_KNOWN: &str =
    "Alfonso can\u{2019}t tell right now whether settings protection is on.";
pub const TRY_AGAIN: &str = "Try again";
const NOT_A_RELEASE: &str = "Its program file isn\u{2019}t from a CortexKit release";

/// The question that offers the protection, over Settings and in the title
/// bar's Approvals list.
pub const INVITE_TITLE: &str = "Protect your settings?";
pub const INVITE_ABOUT: &str =
    "Programs and Fonsos can change them on this computer without asking you.";
/// The answer that ends the question for good on this computer.
pub const NOT_NOW: &str = "Not now";

/// What the page's one button says: it opens the review.
pub fn open_label(turn: Turn) -> &'static str {
    match turn {
        Turn::On => "Turn on\u{2026}",
        Turn::Off => "Turn off\u{2026}",
    }
}

/// What the review's button says: it turns approval on or off.
pub fn press_label(turn: Turn) -> &'static str {
    match turn {
        Turn::On => "Turn on",
        Turn::Off => "Turn off",
    }
}

pub fn review_title(turn: Turn) -> &'static str {
    match turn {
        Turn::On => "Turn on settings protection?",
        Turn::Off => "Turn off settings protection?",
    }
}

/// What the review says before its list.
pub fn review_about(turn: Turn) -> &'static str {
    match turn {
        Turn::On => {
            "What is set today stays as it is. From then on, changes wait for your approval."
        }
        Turn::Off => {
            "Any program on this computer, and any command of a Fonso, can then change \
             CortexKit\u{2019}s settings without asking you."
        }
    }
}

pub const DIFFERENCES_HEADING: &str = "What differs from Setup’s installation";
pub const SETTINGS_HEADING: &str = "Settings from files";
pub const NO_SETTINGS: &str = "No settings come from files.";
pub const NO_DIFFERENCES: &str = "These settings match what Setup installs.";
pub const SHOW_ALL: &str = "Show details";
pub const HIDE_ALL: &str = "Hide details";

pub fn routine_count(count: usize) -> String {
    match count {
        1 => "1 other difference from Setup.".into(),
        n => format!("{n} other differences from Setup."),
    }
}
/// Over the other settings, at the review's end. Before anything was approved,
/// the plan names every setting that has a value.
pub const DEFAULTS_HEADING: &str = "Settings at their defaults";
pub const DEFAULTS_ABOUT: &str = "These values count as approved, too.";
pub const PROGRAMS_HEADING: &str = "Programs";
pub const CHANGES_HEADING: &str = "These changes then count at once:";
pub const NO_CHANGES: &str = "Nothing changes in your settings.";
pub const READING: &str = "Reading your settings\u{2026}";
pub const CANCEL: &str = "Cancel";
/// Above a list that was read again because the last one no longer held.
pub const CHANGED: &str = "Something changed since you opened this, so the list was read again. \
     Please look at it once more. Nothing was turned on or off.";
/// The same after the service had let the unanswered review go.
pub const EXPIRED: &str = "This review was open for too long, so the list was read again. Please \
     look at it once more. Nothing was turned on or off.";
const DECLINED: &str = concat!(
    computer_check::verify_its_you!(did_not_complete),
    ". Nothing was changed."
);
const SAVED_KEY: &str = "A saved key";
const HIDDEN_VALUE: &str = "A hidden value";

fn no_reply(turn: Turn) -> &'static str {
    match turn {
        Turn::On => "The answer didn\u{2019}t arrive. Settings protection is still off.",
        Turn::Off => "The answer didn\u{2019}t arrive. Settings protection is still on.",
    }
}

/// Over the files that keep a review from being made.
pub fn unreadable_heading(turn: Turn) -> &'static str {
    match turn {
        Turn::On => {
            "Settings protection can\u{2019}t be turned on while a settings file can\u{2019}t be read."
        }
        Turn::Off => {
            "Settings protection can\u{2019}t be turned off while a settings file can\u{2019}t be read."
        }
    }
}

/// Whether this Subconscious keeps updates working while approval is on:
/// the first version that answers `config.program_check` without modules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Served {
    Yes,
    No,
    /// The question got no answer, so what was known before holds.
    Unknown,
}

/// The answers of one read: the three questions the page asks together.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub served: Served,
    pub status: Result<ApprovalStatus, String>,
    /// Whether this computer can ask "Verify it's you". None when the service
    /// doesn't say: the press itself then tells.
    pub prompt: Option<OperatorPrompt>,
    /// Whether turning the protection on does no harm with this service
    /// (`lifecycle::SETTINGS_PROTECTION`).
    pub can_turn_on: bool,
}

/// The calls the page makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// `config.program_check` without modules, `config.status` and
    /// `server.describe`.
    Read { serial: u64 },
    /// `config.stamp` or `config.unstamp`: the review of turning approval on
    /// or off. It changes nothing.
    Plan { review: u64, turn: Turn },
    /// `config.apply` of the plan the person pressed for. Sent once.
    Apply { digest: String },
    /// `config.plan_discard` of a review the person closed.
    Discard(String),
}

/// How `config.stamp` or `config.unstamp` answered.
#[derive(Clone, Debug, PartialEq)]
pub enum Planned {
    Plan(Box<PlanView>),
    /// A settings file can't be read, in the service's words.
    Unreadable(String),
    Failed(String),
}

pub fn planned(result: Result<PlanView, &CallError>) -> Planned {
    match result {
        Ok(plan) => Planned::Plan(Box::new(plan)),
        Err(error @ CallError::Module(body)) if body.code == "path_invalid" => {
            Planned::Unreadable(said(error))
        }
        Err(error) => Planned::Failed(said(error)),
    }
}

/// How `config.apply` answered the press.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Done,
    /// The person said no to this computer's check, or didn't answer it.
    Declined,
    /// A settings file changed after the review was read.
    Changed,
    /// The service no longer holds the review.
    Expired,
    /// Only a refusal of this app's own change can establish this.
    NeedsRelease(String),
    Failed(String),
    /// The reply never came, so whether it was done is unknown.
    Lost,
}

pub fn apply_answer(result: Result<(), &CallError>) -> Answer {
    match result {
        Ok(()) => Answer::Done,
        Err(CallError::Module(body))
            if body
                .detail
                .as_ref()
                .and_then(|d| d.get("reason"))
                .and_then(serde_json::Value::as_str)
                == Some("app_not_released") =>
        {
            let message = body.message.trim();
            Answer::NeedsRelease(
                if message.is_empty() {
                    NEEDS_RELEASE
                } else {
                    message
                }
                .to_owned(),
            )
        }
        Err(CallError::Module(body)) => match body.code.as_str() {
            "approval_declined" | "operator_declined" => Answer::Declined,
            "plan_stale" | "config_changed_since_review" => Answer::Changed,
            "plan_expired" | "plan_unknown" | "unknown_plan" => Answer::Expired,
            _ => Answer::Failed(said(&CallError::Module(body.clone()))),
        },
        Err(error) if maybe_sent(error) => Answer::Lost,
        Err(error) => Answer::Failed(said(error)),
    }
}

/// What the open review holds.
#[derive(Clone, Debug, PartialEq)]
enum Shows {
    Reading,
    Plan(Box<PlanView>),
    Unreadable(String),
    Failed(String),
}

#[derive(Clone, Debug)]
struct Review {
    id: u64,
    expanded: bool,
    levels: Option<Box<Levels>>,
    turn: Turn,
    shows: Shows,
    /// Why the list was read again, above it.
    notice: Option<&'static str>,
    /// How the last press went, when it changed nothing.
    trouble: Option<Trouble>,
    /// The trouble is new, and the list may be scrolled away from it.
    trouble_unseen: bool,
    /// The person closed the dialog while the press was out: the review is
    /// kept until the answer, and shows again when it is opened.
    closed: bool,
}

/// Why a press changed nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub words: String,
    /// Whether it is a fault, drawn in the danger colour. The person's own
    /// "no" is none.
    pub fault: bool,
}

#[derive(Clone, Debug)]
struct Sent {
    digest: String,
    turn: Turn,
    /// Once the reply was lost: the serial of the last read begun before.
    /// Nothing else may be pressed until a read begun later says how
    /// approval stands.
    lost_after: Option<u64>,
}

/// How approval stands, as the last read found it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    On,
    Off,
    NotKnown,
}

/// The page's state: one for the whole app.
#[derive(Clone, Debug, Default)]
pub struct Approval {
    served: bool,
    /// Whether a read has said Yes or No for `served`: None at start, or
    /// after only an Unknown answer, so nothing is known yet.
    served_known: bool,
    status: Option<Result<ApprovalStatus, String>>,
    prompt: Option<OperatorPrompt>,
    can_turn_on: bool,
    /// `missing_approval_surfaces` describes all the ways to approve, not
    /// the running copy. Remember only an explicit refusal, for this run.
    needs_release: bool,
    due: bool,
    reading: Option<u64>,
    serial: u64,
    review: Option<Review>,
    sent: Option<Sent>,
    /// The person answered the offer with "Not now", now or on an earlier
    /// day.
    not_now: bool,
}

impl Approval {
    /// Whether the page is listed.
    pub fn listed(&self) -> bool {
        self.served
    }

    /// Whether the service has said once whether protection is served here.
    /// Until it has, `listed` being false says nothing of a later answer.
    pub fn served_known(&self) -> bool {
        self.served_known
    }

    pub fn standing(&self) -> Standing {
        match &self.status {
            Some(Ok(status)) => match status.on {
                Some(true) => Standing::On,
                Some(false) => Standing::Off,
                None => Standing::NotKnown,
            },
            _ => Standing::NotKnown,
        }
    }

    /// Whether to offer the protection: it was never turned on or off on this
    /// computer, "Verify it's you" works here, and the person hasn't said
    /// "Not now". A person who turned it off has answered already.
    pub fn invites(&self) -> bool {
        self.undecided()
            && self.listed()
            && self.says_instead().is_none()
            && self.standing() == Standing::Off
            && self
                .prompt
                .as_ref()
                .is_some_and(|prompt| prompt.state == OperatorPromptState::Ready)
    }

    /// Whether the offer may still have to be made, so that how approval
    /// stands is worth reading while Settings is out of sight too.
    pub fn undecided(&self) -> bool {
        !self.not_now
            && match &self.status {
                Some(Ok(status)) => status.never_changed,
                Some(Err(_)) | None => true,
            }
    }

    /// The person's "Not now". Returns whether it is new, and so to be saved.
    pub fn decline_invite(&mut self) -> bool {
        !std::mem::replace(&mut self.not_now, true)
    }

    /// The words beside the page's title: "Off", "On", or "On since 24
    /// December 2026" where the service says since when. None while it isn't
    /// known.
    pub fn standing_words(&self, zone: Zone) -> Option<String> {
        match self.standing() {
            Standing::On => {
                let since = self
                    .status
                    .iter()
                    .flatten()
                    .find_map(|status| zone.at(status.since_ms?));
                Some(since.map_or_else(
                    || ON.to_owned(),
                    |at| format!("{ON} since {}", at.format("%-d %B %Y")),
                ))
            }
            Standing::Off => Some(OFF.to_owned()),
            Standing::NotKnown => None,
        }
    }

    /// Reads again. Returns whether a read wasn't already due.
    pub fn recheck(&mut self) -> bool {
        !std::mem::replace(&mut self.due, true)
    }

    pub fn reading(&self) -> bool {
        self.due || self.reading.is_some()
    }

    /// Whether a lost answer waits for the read that settles it.
    pub fn unsettled(&self) -> bool {
        self.sent
            .as_ref()
            .is_some_and(|sent| sent.lost_after.is_some())
    }

    /// Starts the read that is due, if none is under way.
    pub fn begin_read(&mut self) -> Option<Request> {
        if !self.due || self.reading.is_some() {
            return None;
        }
        self.due = false;
        let serial = self.next();
        self.reading = Some(serial);
        Some(Request::Read { serial })
    }

    fn next(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    /// Takes the answers of read `serial`; those of an older read are
    /// dropped.
    pub fn read_answered(&mut self, serial: u64, read: Read) -> bool {
        if self.reading != Some(serial) {
            return false;
        }
        self.reading = None;
        match read.served {
            Served::Yes => {
                self.served = true;
                self.served_known = true;
            }
            Served::No => {
                self.served = false;
                self.served_known = true;
            }
            Served::Unknown => {}
        }
        self.status = Some(read.status);
        self.prompt = read.prompt;
        self.can_turn_on = read.can_turn_on;
        let standing = self.standing();
        if standing == Standing::NotKnown {
            // A lost answer stays unsettled: only the person's Try again
            // reads once more.
            return true;
        }
        let settles = self
            .sent
            .as_ref()
            .and_then(|sent| sent.lost_after)
            .is_some_and(|after| serial > after);
        let sent = settles.then(|| self.sent.take()).flatten();
        if self.sent.is_none()
            && let Some(review) = &mut self.review
        {
            if standing == wanted(review.turn) || review.closed {
                // It stands as the person asked, whoever did it.
                self.review = None;
            } else if let Some(sent) = sent {
                review.trouble = Some(Trouble {
                    words: no_reply(sent.turn).into(),
                    fault: true,
                });
                review.trouble_unseen = true;
            }
        }
        true
    }

    /// What the page says in the place of its button: where the service is too
    /// old to turn the protection on without harm, and where it refuses this
    /// Alfonso, which isn't a released one.
    pub fn says_instead(&self) -> Option<&'static str> {
        match self.standing() {
            Standing::Off if !self.can_turn_on => Some(TOO_OLD),
            Standing::Off | Standing::On => self.needs_release.then_some(NEEDS_RELEASE),
            Standing::NotKnown => None,
        }
    }

    /// Why this computer can't ask "Verify it's you", in the service's
    /// sentence, which names the remedy. A state this app doesn't know shows
    /// its sentence too.
    pub fn prompt_says(&self) -> Option<&str> {
        self.prompt
            .as_ref()
            .filter(|prompt| prompt.state != OperatorPromptState::Ready)
            .map(|prompt| prompt.message.as_str())
    }

    /// The page and the service description arrive independently. A new
    /// description must not put a setup button under an unrelated refusal.
    pub fn prompt_matches(&self, current: Option<&OperatorPrompt>) -> bool {
        self.prompt.is_some() && self.prompt.as_ref() == current
    }

    /// Whether this computer is known not to be able to ask. Turning
    /// approval on there would lock the person out of their own settings.
    fn cant_ask(&self) -> bool {
        self.prompt.as_ref().is_some_and(|prompt| {
            matches!(
                prompt.state,
                OperatorPromptState::SetupRequired
                    | OperatorPromptState::PasswordMissing
                    | OperatorPromptState::NotPossible
            )
        })
    }

    /// Which way the page's button turns approval, and whether it takes a
    /// press now. None while it isn't known how approval stands, and where
    /// [`Self::says_instead`] stands in its place.
    pub fn offer(&self) -> Option<(Turn, bool)> {
        if self.says_instead().is_some() {
            return None;
        }
        match self.standing() {
            Standing::Off => Some((Turn::On, !self.cant_ask())),
            Standing::On => Some((Turn::Off, true)),
            Standing::NotKnown => None,
        }
    }

    /// Opens the review of turning approval `turn`, and gives the call that
    /// makes it. One whose press is still out shows again as it is.
    pub fn open(&mut self, turn: Turn) -> Option<Request> {
        if self.offer() != Some((turn, true)) {
            return None;
        }
        if let Some(review) = &mut self.review {
            if self.sent.is_some() || review.turn == turn {
                review.closed = false;
                return None;
            }
            self.review = None;
        }
        let id = self.next();
        self.review = Some(Review {
            id,
            expanded: false,
            levels: None,
            turn,
            shows: Shows::Reading,
            notice: None,
            trouble: None,
            trouble_unseen: false,
            closed: false,
        });
        Some(Request::Plan { review: id, turn })
    }

    /// Whether a review shows.
    pub fn review_open(&self) -> bool {
        self.review.as_ref().is_some_and(|review| !review.closed)
    }

    /// The person closed the review. One whose press is out goes on: the
    /// computer's own check isn't stopped by closing the dialog. An unsent
    /// plan is given back.
    pub fn close(&mut self) -> Option<Request> {
        if self.sent.is_some() {
            if let Some(review) = &mut self.review {
                review.closed = true;
            }
            return None;
        }
        match self.review.take()?.shows {
            Shows::Plan(plan) => Some(Request::Discard(plan.digest)),
            _ => None,
        }
    }

    /// Reads the open review's list again, after it couldn't be read or came
    /// with refusals, or how approval stands after a lost answer. A plan that
    /// a refusal keeps from being applied is given back first.
    pub fn again(&mut self) -> Vec<Request> {
        if self.standing() == Standing::NotKnown {
            self.recheck();
            return Vec::new();
        }
        let refused = match self.review.as_ref().map(|review| &review.shows) {
            Some(Shows::Unreadable(_) | Shows::Failed(_)) => None,
            Some(Shows::Plan(plan)) if !plan.can_apply() => {
                Some(Request::Discard(plan.digest.clone()))
            }
            _ => return Vec::new(),
        };
        refused.into_iter().chain(self.plan_again(None)).collect()
    }

    fn plan_again(&mut self, notice: Option<&'static str>) -> Option<Request> {
        let id = self.next();
        let review = self.review.as_mut()?;
        // The next plan has an id of its own, so an answer to the last one
        // can't take its place.
        review.id = id;
        review.shows = Shows::Reading;
        review.notice = notice;
        review.trouble = None;
        Some(Request::Plan {
            review: id,
            turn: review.turn,
        })
    }

    /// Takes the plan for review `id`. A plan for a review that has closed
    /// is given back.
    pub fn planned(&mut self, id: u64, answer: Planned) -> Option<Request> {
        self.planned_with_levels(id, answer, None)
    }

    pub fn planned_with_levels(
        &mut self,
        id: u64,
        answer: Planned,
        levels: Option<Box<Levels>>,
    ) -> Option<Request> {
        let Some(review) = self
            .review
            .as_mut()
            .filter(|review| review.id == id && review.shows == Shows::Reading)
        else {
            return match answer {
                Planned::Plan(plan) => Some(Request::Discard(plan.digest)),
                _ => None,
            };
        };
        review.expanded = false;
        review.levels = levels;
        review.shows = match answer {
            // Never another plan under these words: its digest is what the
            // press approves. A capture that leaves out parts that don't run
            // is no plan to turn protection on or off either.
            Planned::Plan(plan)
                if !turns(&plan, review.turn)
                    || plan.nothing_to_approve
                    || !plan.waiting_modules.is_empty() =>
            {
                crate::log_line!("settings: a plan that doesn't turn approval on or off");
                Shows::Failed(crate::wire::settings::lifecycle::UNREADABLE.into())
            }
            Planned::Plan(plan) => Shows::Plan(plan),
            Planned::Unreadable(why) => Shows::Unreadable(why),
            Planned::Failed(why) => Shows::Failed(why),
        };
        None
    }

    /// Expanding the review uses the same plan. It never requests another one.
    pub fn toggle_list(&mut self) -> bool {
        let Some(review) = self.review.as_mut() else {
            return false;
        };
        if review.closed || review.turn != Turn::On || !matches!(review.shows, Shows::Plan(_)) {
            return false;
        }
        review.expanded = !review.expanded;
        true
    }

    /// What a press of the review's button authorizes at the input gate:
    /// applying exactly the plan shown.
    pub fn operation(&self) -> Option<Operation> {
        let review = self.review.as_ref().filter(|review| !review.closed)?;
        let Shows::Plan(plan) = &review.shows else {
            return None;
        };
        if self.sent.is_some()
            || !plan.can_apply()
            || plan.nothing_to_approve
            || !plan.waiting_modules.is_empty()
            || self.offer() != Some((review.turn, true))
        {
            return None;
        }
        Some(Operation {
            kind: "config.apply",
            target: plan.digest.clone(),
            choice: press_label(review.turn).into(),
        })
    }

    /// Records the press, once the input gate let it through for exactly
    /// `operation`, and gives the one call to send.
    pub fn send(&mut self, operation: &Operation) -> Option<Request> {
        if self.operation().as_ref() != Some(operation) {
            return None;
        }
        let review = self.review.as_mut()?;
        review.trouble = None;
        review.notice = None;
        self.sent = Some(Sent {
            digest: operation.target.clone(),
            turn: review.turn,
            lost_after: None,
        });
        Some(Request::Apply {
            digest: operation.target.clone(),
        })
    }

    /// Whether the press is out and its answer may still come.
    pub fn sending(&self) -> bool {
        self.sent
            .as_ref()
            .is_some_and(|sent| sent.lost_after.is_none())
    }

    /// Takes the answer to the press for `digest`. After a changed or
    /// expired review it gives the call that reads the list again; the press
    /// is the person's to make once more.
    pub fn answered(&mut self, digest: &str, answer: Answer) -> Option<Request> {
        let sent = self
            .sent
            .as_ref()
            .filter(|sent| sent.digest == digest && sent.lost_after.is_none())?;
        let turn = sent.turn;
        if matches!(answer, Answer::NeedsRelease(_)) {
            self.needs_release = true;
        }
        if answer == Answer::Lost {
            let after = self.serial;
            self.sent.as_mut()?.lost_after = Some(after);
            self.recheck();
            return None;
        }
        self.sent = None;
        // A read under way may have been answered before the press took
        // effect.
        if answer == Answer::Done {
            self.reading = None;
            self.recheck();
            self.review = None;
            self.status = Some(Ok(ApprovalStatus {
                on: Some(turn == Turn::On),
                ..ApprovalStatus::default()
            }));
            return None;
        }
        let review = self.review.as_mut()?;
        if review.closed {
            self.review = None;
            return None;
        }
        match answer {
            Answer::Changed => self.plan_again(Some(CHANGED)),
            Answer::Expired => self.plan_again(Some(EXPIRED)),
            Answer::Declined => {
                review.trouble = Some(Trouble {
                    words: DECLINED.into(),
                    fault: false,
                });
                review.trouble_unseen = true;
                None
            }
            Answer::Failed(why) | Answer::NeedsRelease(why) => {
                review.trouble = Some(Trouble {
                    words: why,
                    fault: true,
                });
                review.trouble_unseen = true;
                None
            }
            Answer::Done | Answer::Lost => None,
        }
    }

    /// Whether how the last press went is news that has to be scrolled to.
    pub fn trouble_unseen(&self) -> bool {
        self.review
            .as_ref()
            .is_some_and(|review| review.trouble_unseen)
    }

    pub fn trouble_shown(&mut self) {
        if let Some(review) = &mut self.review {
            review.trouble_unseen = false;
        }
    }

    /// The rows of "Waiting for you": one for every changed setting together,
    /// because one approval covers them all, then one for each program file
    /// that isn't the approved one, by its module's name.
    pub fn waiting(
        &self,
        files: &Waiting,
        state: &SettingsState,
        names: &ModuleNames,
    ) -> Vec<WaitingRow> {
        let Some(Ok(status)) = &self.status else {
            return Vec::new();
        };
        if status.on != Some(true) {
            return Vec::new();
        }
        let mut modules: Vec<String> = files.modules_in_order();
        // One setting counts once, also when the change and an update's note
        // both name it, and whether or not its module's page shows it.
        let mut settings: BTreeSet<(&str, &str)> = files
            .change()
            .into_iter()
            .flat_map(|change| &change.plan.fields)
            .map(|field| (field.module_id.as_str(), field.path.as_str()))
            .collect();
        for (module, notes) in &status.notes {
            let before = settings.len();
            settings.extend(
                notes
                    .iter()
                    .filter(|note| note.kind() == NoteKind::Waiting)
                    .map(|note| (module.as_str(), note.path.as_str())),
            );
            if settings.len() > before && !modules.contains(module) {
                modules.push(module.clone());
            }
        }
        // Only a plan with changes to review offers its settings row: when
        // only parts that don't run have changes, there is nothing to approve.
        let nothing_to_approve = files
            .change()
            .is_some_and(|change| change.plan.nothing_to_approve);
        let reviewed_programs = files.change().and_then(|change| change.program_title());
        let changed = (!nothing_to_approve && (!modules.is_empty() || reviewed_programs.is_some()))
            .then(|| {
                let named: Vec<String> = modules
                    .iter()
                    .map(|module| file_change::module_name(state, names, module))
                    .collect();
                let by = files
                    .change()
                    .and_then(|change| file_change::by(&change.origin.authors));
                let review = files.change().is_some();
                WaitingRow {
                    waits: Waits::Settings,
                    title: reviewed_programs.map(str::to_owned).unwrap_or_else(|| {
                        match settings.len() {
                            0 => file_change::A_FILE.to_owned(),
                            1 => "1 setting changed".to_owned(),
                            n => format!("{n} settings changed"),
                        }
                    }),
                    about: by
                        .into_iter()
                        .chain([named.join(", ")])
                        .collect::<Vec<_>>()
                        .join(" \u{b7} "),
                    no_card: status
                        .no_card_code
                        .filter(|_| review)
                        .map(file_change::no_card_sentence),
                    review,
                }
            });
        // A plan made outside the app may have an identifier but no list of
        // files to review. Show that it is waiting without offering Review.
        let changed = changed.or_else(|| {
            let count = status.waiting_without_card?;
            if nothing_to_approve || !files.project_files().is_empty() {
                return None;
            }
            Some(WaitingRow {
                waits: Waits::Settings,
                title: match count {
                    1 => "1 change to settings is waiting".into(),
                    n => format!("{n} changes to settings are waiting"),
                },
                about: NO_CARD.into(),
                no_card: None,
                review: false,
            })
        });
        let mut programs: Vec<WaitingRow> = status
            .waiting_programs
            .iter()
            .filter(|program| {
                !files
                    .change()
                    .is_some_and(|change| change.covers_program(&program.module_id))
            })
            .map(|program| {
                let name = file_change::module_name(state, names, &program.module_id);
                let replaced = program.needs_approval();
                WaitingRow {
                    waits: Waits::Program(program.module_id.clone()),
                    title: if replaced {
                        format!("{name} was replaced")
                    } else {
                        name
                    },
                    about: if replaced {
                        NOT_A_RELEASE.to_owned()
                    } else {
                        // Such as a version that was withdrawn: the service's
                        // sentence names the remedy, which is no approval.
                        program.message.clone()
                    },
                    no_card: None,
                    review: replaced,
                }
            })
            .collect();
        programs.sort_by_cached_key(|row| row.title.to_lowercase());
        changed.into_iter().chain(programs).collect()
    }

    /// The service's sentences for the parts that don't run whose changed
    /// settings the waiting plan leaves out (`waiting_modules`). Shown under
    /// the changes that can be approved; they wait for those parts to run
    /// again and are never part of an approval made here.
    pub fn waiting_parts<'a>(&self, files: &'a Waiting) -> Vec<&'a str> {
        let Some(Ok(status)) = &self.status else {
            return Vec::new();
        };
        if status.on != Some(true) {
            return Vec::new();
        }
        files
            .change()
            .map(|change| {
                change
                    .plan
                    .waiting_modules
                    .iter()
                    .map(|part| part.message.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The open review's words and buttons.
    pub fn view(
        &self,
        state: &SettingsState,
        names: &ModuleNames,
        project_name: &dyn Fn(&str) -> Option<String>,
    ) -> Option<ReviewView> {
        let review = self.review.as_ref().filter(|review| !review.closed)?;
        let turn = review.turn;
        let mut view = ReviewView {
            turn,
            notice: review.notice,
            body: ReviewBody::Reading,
            trouble: review.trouble.clone(),
            waiting: self.sending(),
            again: false,
            operation: self.operation(),
        };
        if self.standing() == Standing::NotKnown && !self.sending() {
            // Nothing is turned on or off without knowing how it stands. The
            // list comes back once a read has said so.
            if !self.reading() {
                view.body = ReviewBody::Says(NOT_KNOWN.into());
                view.again = true;
            }
            return Some(view);
        }
        match &review.shows {
            Shows::Reading => {}
            Shows::Failed(why) => {
                view.body = ReviewBody::Says(why.clone());
                view.again = true;
            }
            Shows::Unreadable(why) => {
                let files = self.unreadable(state, names);
                view.body = ReviewBody::Unreadable(if files.is_empty() {
                    vec![why.clone()]
                } else {
                    files
                });
                view.again = true;
            }
            Shows::Plan(plan) if !plan.can_apply() => {
                view.body = ReviewBody::Unreadable(
                    plan.refusals
                        .iter()
                        .map(|refusal| {
                            let name = file_change::module_name(state, names, &refusal.module_id);
                            format!("{name}: {}", refusal.message)
                        })
                        .collect(),
                );
                view.again = true;
            }
            Shows::Plan(plan) => {
                view.body = match turn {
                    Turn::On => {
                        let compared = installation(plan);
                        let level = compared
                            .level
                            .map(|level| format!("Safety level: {}", level.name()));
                        let expanded = compared.compared.then_some(review.expanded);
                        let compact = expanded == Some(false);
                        // Most reviews never open the complete list. In particular,
                        // do not format every default for a single exception.
                        let fields = if compact {
                            Vec::new()
                        } else {
                            fields_with_hidden(plan)
                        };
                        let (releases, programs) = if compact {
                            (None, Vec::new())
                        } else {
                            approved_programs(plan, state, names)
                        };
                        let listed = |defaults| {
                            let at_default = |field: &&ChangedField| {
                                field.new_source.as_deref() == Some("default")
                            };
                            let fields =
                                fields.iter().filter(|field| at_default(field) == defaults);
                            approved_settings(fields, state, names, project_name)
                        };
                        let settings = listed(false);
                        ReviewBody::Approves {
                            level,
                            expanded,
                            differences: setup_differences(
                                compared,
                                &settings,
                                state,
                                names,
                                plan,
                                review.levels.as_deref(),
                            ),
                            settings,
                            defaults: listed(true),
                            releases,
                            programs,
                        }
                    }
                    Turn::Off => ReviewBody::Changes(file_change::waiting_groups(
                        &fields_with_hidden(plan),
                        state,
                        names,
                        project_name,
                    )),
                };
            }
        }
        Some(view)
    }

    /// The settings files that can't be read now, each by its module's name,
    /// its path where the service gives it, and why.
    fn unreadable(&self, state: &SettingsState, names: &ModuleNames) -> Vec<String> {
        let listed = state
            .modules
            .as_ref()
            .and_then(|modules| modules.as_ref().ok())
            .into_iter()
            .flat_map(|modules| &modules.modules)
            .filter_map(|row| Some((row.module_id.as_str(), row.file_error.as_ref()?)));
        let status = self
            .status
            .iter()
            .flatten()
            .flat_map(|status| &status.unreadable)
            .map(|file| (file.module_id.as_str(), &file.error));
        let mut lines: Vec<String> = Vec::new();
        for (module, error) in listed.chain(status) {
            let name = file_change::module_name(state, names, module);
            let line = match &error.path {
                Some(path) => format!("{name}, {path}: {}", error.message),
                None => format!("{name}: {}", error.message),
            };
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
        lines
    }
}

fn wanted(turn: Turn) -> Standing {
    match turn {
        Turn::On => Standing::On,
        Turn::Off => Standing::Off,
    }
}

/// What a row of "Waiting for you" is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Waits {
    /// Every changed setting, in all modules.
    Settings,
    /// A program file of this module.
    Program(String),
}

/// One row of "Waiting for you".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingRow {
    pub waits: Waits,
    pub title: String,
    pub about: String,
    pub no_card: Option<&'static str>,
    /// Whether the row has a button that leads to its review.
    pub review: bool,
}

/// What the review dialog shows.
#[derive(Clone, Debug, PartialEq)]
pub struct ReviewView {
    pub turn: Turn,
    pub notice: Option<&'static str>,
    pub body: ReviewBody,
    pub trouble: Option<Trouble>,
    /// Whether the press waits for the person at the computer's check.
    pub waiting: bool,
    /// Whether the button reads again instead of turning approval on or off.
    pub again: bool,
    /// What a press of the button authorizes; none while it can't act.
    pub operation: Option<Operation>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ReviewBody {
    Reading,
    /// Why there is no list.
    Says(String),
    /// The files that can't be read, one line each.
    Unreadable(Vec<String>),
    /// What counts as approved once it is on.
    Approves {
        level: Option<String>,
        /// None when Setup could not compare this plan. Keep the list open.
        expanded: Option<bool>,
        differences: Vec<SetupDifference>,
        /// Settings with an explicit source, including ones set to the default.
        settings: Vec<ApprovedGroup>,
        /// The settings that have their defaults.
        defaults: Vec<ApprovedGroup>,
        /// The one line for all programs from CortexKit releases.
        releases: Option<String>,
        /// Every other program, by name.
        programs: Vec<ApprovedProgram>,
    },
    /// What changes once it is off.
    Changes(Vec<Group>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupDifference {
    pub message: String,
    pub file: Option<String>,
    /// Only known routine differences may be folded away.
    pub routine: bool,
}

/// A separate safety read may already describe a later edit. Don't explain
/// one value using a sentence about another, or mix in a project's override.
fn protection_line<'a>(
    levels: &'a Levels,
    plan: &PlanView,
    module: &str,
    path: &str,
) -> Option<&'a str> {
    let mut same = levels
        .entries
        .iter()
        .filter(|row| row.module_id == module && row.path == path);
    let row = same.next()?;
    let open = row.at(SafetyLevel::Open)?;
    let mut fields = plan
        .fields
        .iter()
        .filter(|field| field.module_id == module && field.path == path);
    let field = fields.next()?;
    (same.next().is_none()
        && fields.next().is_none()
        && field.project_id.is_none()
        && !row.current.is_null()
        && row.current == open.value
        && field.new.as_ref() == Some(&row.current)
        && !open.line.trim().is_empty())
    .then_some(open.line.as_str())
}

fn setup_differences(
    comparison: Installation,
    settings: &[ApprovedGroup],
    state: &SettingsState,
    names: &ModuleNames,
    plan: &PlanView,
    levels: Option<&Levels>,
) -> Vec<SetupDifference> {
    let shown: BTreeSet<_> = settings
        .iter()
        .flat_map(|group| {
            group
                .rows
                .iter()
                .map(|setting| (group.module_id.as_str(), setting.path.as_str()))
        })
        .collect();
    // A warning about less protection already explains the difference. Only
    // combine rows for the same file, module and setting, in either order.
    let warned: BTreeSet<_> = comparison
        .differences
        .iter()
        .filter(|row| row.code == "looser_than_balanced")
        .filter_map(|row| {
            Some((
                row.module_id.as_deref()?,
                row.setting.as_deref()?,
                row.file.as_deref(),
            ))
        })
        .collect();
    comparison
        .differences
        .iter()
        .filter(|difference| {
            // The setting below already shows the change. Other codes explain
            // why a setting matters, not just that its value differs.
            !(difference.code == "setting_changed"
                && difference
                    .module_id
                    .as_deref()
                    .zip(difference.setting.as_deref())
                    .is_some_and(|key| shown.contains(&key) || warned.contains(&(key.0, key.1, difference.file.as_deref()))))
        })
        .map(|difference| {
            let module = difference.module_id.as_deref().unwrap_or("daemon");
            let name = if module == "daemon" { "CortexKit".to_owned() } else { file_change::module_name(state, names, module) };
            let path = difference.setting.as_deref().unwrap_or_default();
            let label = match (module, path) {
                ("daemon", "/settings_changes") => "Confirmation for settings changes".to_owned(),
                ("daemon", "/port") => "Port".to_owned(),
                ("daemon", "/proxy") => "Proxy".to_owned(),
                (_, "") => "Settings".to_owned(),
                _ => state.schemas.get(module).and_then(|schema| schema.as_ref().ok())
                    .and_then(|schema| change_label(schema, path)).unwrap_or_else(|| path.to_owned()),
            };
            let message = match difference.code.as_str() {
                "arguments" => format!("{name} starts with different options than Setup uses."),
                "setting_changed" | "service_setting" => format!("{name}: {label} differs from what Setup installs."),
                "looser_than_balanced" => match levels.and_then(|levels| protection_line(levels,plan,module,path)) {
                    Some(line) => format!("{name}: {line} This gives less protection than Balanced."),
                    None => format!("{name}: {label} gives less protection than Balanced."),
                },
                "environment" => format!("{name} uses different environment variables than Setup specifies."),
                "launch_setting" => format!("{name}: {label} differs from the startup setting in Setup."),
                "other_program" | "not_a_release" => format!("{name}: CortexKit cannot verify this program against a release."),
                "unknown_module" => format!("{name} is not part of the standard installation."),
                "vault_key_path" => format!("{name} uses a different location for the vault key."),
                "declaration_missing" | "project_settings" => difference.message.clone(),
                _ => format!("{name}: check {label} in the full list. This version can’t explain the difference."),
            };
            let routine = matches!(difference.code.as_str(), "environment" | "arguments" | "launch_setting" | "service_setting" | "setting_changed");
            SetupDifference { message, file: difference.file.clone(), routine }
        })
        .collect()
}

/// Settings of one module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovedGroup {
    pub module_id: String,
    pub name: String,
    pub icon: Option<String>,
    pub rows: Vec<ApprovedSetting>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovedSetting {
    pub path: String,
    /// The setting's title, or its path where the schema gives none.
    pub label: String,
    /// The value it has. Of a saved key only that it is one.
    pub value: String,
    /// Whether `value` keeps the file's own spelling and is shown in code
    /// letters.
    pub code: bool,
    /// The one project the value is for.
    pub place: Option<String>,
}

/// A program that counts as approved though the service doesn't say that it
/// comes from a CortexKit release, by its module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovedProgram {
    pub module_id: String,
    pub name: String,
    pub icon: Option<String>,
    /// Where the file is, where the service says it.
    pub path: Option<String>,
    /// Who signed the file, where the service says it.
    pub signer: Option<SignerLine>,
}

/// Who signed a program file, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignerLine {
    pub words: String,
    /// Whether the words are a warning: the file isn't the one that was
    /// signed.
    pub warns: bool,
}

fn signer_line(signer: &Signer) -> Option<SignerLine> {
    let (words, warns) = match signer {
        Signer::Signed { name } => (format!("Signed by {name}"), false),
        Signer::Unsigned => ("Not signed".to_owned(), false),
        Signer::Invalid => (
            "The signature doesn\u{2019}t fit this file".to_owned(),
            true,
        ),
        Signer::NotChecked => return None,
    };
    Some(SignerLine { words, warns })
}

fn approved_settings<'a>(
    fields: impl Iterator<Item = &'a ChangedField>,
    state: &SettingsState,
    names: &ModuleNames,
    project_name: &dyn Fn(&str) -> Option<String>,
) -> Vec<ApprovedGroup> {
    let mut groups: Vec<ApprovedGroup> = Vec::new();
    for field in fields {
        let module = &field.module_id;
        let at = groups
            .iter()
            .position(|group| group.module_id == *module)
            .unwrap_or_else(|| {
                groups.push(ApprovedGroup {
                    module_id: module.clone(),
                    name: file_change::module_name(state, names, module),
                    icon: names.icon_name(module).map(str::to_owned),
                    rows: Vec::new(),
                });
                groups.len() - 1
            });
        let schema = state
            .schemas
            .get(module)
            .and_then(|schema| schema.as_ref().ok());
        let known = schema.and_then(|schema| super::editing::known_field(schema, &field.path));
        let (value, code) = match (
            module.as_str(),
            field.path.as_str(),
            field.new.as_ref().and_then(Value::as_str),
        ) {
            ("daemon", "/settings_changes", Some("no_prompt")) => (
                "Don’t ask for confirmation when settings change".to_owned(),
                false,
            ),
            ("cerebellum", "/computer_use/takeover_approval", Some("timed")) => (
                "Allow mouse use in one app for 30 minutes per approval".to_owned(),
                false,
            ),
            ("entorhinal", "/agent_requests", Some("ask_allow_always")) => (
                "Ask about project and package requests and offer “Always allow”".to_owned(),
                false,
            ),
            _ => approved_value(field.new.as_ref(), known),
        };
        groups[at].rows.push(ApprovedSetting {
            path: field.path.clone(),
            label: schema
                .and_then(|schema| change_label(schema, &field.path))
                .unwrap_or_else(|| field.path.clone()),
            value,
            code,
            place: field
                .project_id
                .as_deref()
                .map(|project| file_change::only_in(project_name(project))),
        });
    }
    groups.sort_by_cached_key(|group| group.name.to_lowercase());
    groups
}

/// A value as its module's page says it, such as "On" for a switch. One the
/// page would only count, such as a list, is given whole: the person approves
/// it here.
fn approved_value(value: Option<&Value>, field: Option<&Field>) -> (String, bool) {
    let said = match value {
        Some(_) if hidden_sides(None, value)[1].is_some() => {
            let key = field
                .is_some_and(|field| forms::form(field, forms::Position::Row) == forms::Form::Key);
            if key { SAVED_KEY } else { HIDDEN_VALUE }.to_owned()
        }
        Some(value) => {
            return page_words(value, field)
                .unwrap_or_else(|| (text_of(&file_change::veiled(value)), false));
        }
        None => super::NOT_SET.to_owned(),
    };
    (said, false)
}

/// The value of a switch, a menu or a number as its module's page says it,
/// and whether it is shown in code letters. None for any other setting, whose
/// value is shown whole.
///
/// A choice its module gives no title keeps its spelling, as code. The page
/// makes a word of its letters there, but what the person approves here must
/// be the very value the file holds.
pub(super) fn page_words(value: &Value, field: Option<&Field>) -> Option<(String, bool)> {
    use forms::{Form, Scalar};
    let field = field?;
    match (forms::form(field, forms::Position::Row), value) {
        (Form::Scalar(Scalar::Menu), Value::String(raw)) => {
            let at = field.choices.iter().position(|choice| choice == value);
            let title = at.and_then(|at| field.choice_titles.get(at)?.clone());
            Some(title.map_or_else(|| (raw.clone(), true), |title| (title, false)))
        }
        (Form::Scalar(Scalar::Switch | Scalar::Menu | Scalar::Number), _) => {
            Some((super::rows::spoken_value(field, Some(value)), false))
        }
        _ => None,
    }
}

/// The line for the programs from CortexKit releases, and each other one.
fn approved_programs(
    plan: &PlanView,
    state: &SettingsState,
    names: &ModuleNames,
) -> (Option<String>, Vec<ApprovedProgram>) {
    let (releases, others): (Vec<_>, Vec<_>) = programs(plan)
        .into_iter()
        .partition(|program| program.origin == Origin::Release);
    let releases = match releases.len() {
        0 => None,
        1 => Some("1 program from a CortexKit release".to_owned()),
        n => Some(format!("{n} programs from CortexKit releases")),
    };
    let mut others: Vec<ApprovedProgram> = others
        .into_iter()
        .map(|program| ApprovedProgram {
            name: file_change::module_name(state, names, &program.module_id),
            icon: names.icon_name(&program.module_id).map(str::to_owned),
            signer: program.signer.as_ref().and_then(signer_line),
            module_id: program.module_id,
            path: program.path,
        })
        .collect();
    others.sort_by_cached_key(|program| program.name.to_lowercase());
    (releases, others)
}

#[cfg(test)]
mod tests;
