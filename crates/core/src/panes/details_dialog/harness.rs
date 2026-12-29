//! The Harness row of an Alfonso's details dialog: the harness (the program
//! its chat runs in) and the model it runs on, choosing another harness to
//! move it to, the move's steps while it runs, and how it ended. Also the one
//! line a move puts at the end of the chat and in the rail. Prefrontal runs
//! the move itself ([`crate::wire::harness_switch`]); every press here
//! authorises exactly one of its operations, once.

use std::sync::Arc;

use crate::clock::Zone;
use crate::gate::Operation;
use crate::model::{harness_name, number, until_phrase};
use crate::module_names;
use crate::panes::paid_fold::{self, Fold, Line};
use crate::phrases::and_list;
use crate::wire::agent_details::{Failure, Request};
use crate::wire::harness_switch::{
    self as wire, ANTIGRAVITY, CLAUDE_CODE, Figures, FleetSwitch, History, MODEL_RUNNER, ModelRef,
    OPENCODE, PI, StartFailure, Started, State, StepName, StepState, Switch, Target,
    TargetsFailure,
};
use crate::wire::head_model::{Billing, Choices, EmptyReason, Selection};
use crate::wire::model_names::Names;

pub const HARNESS: &str = "Harness";
pub const MOVE: &str = "Move to another harness…";
pub const MODEL: &str = "Model";
pub const MODEL_NOW: &str = "its model now";
pub const STOP: &str = "Stop the move";
pub const HARNESS_HINT: &str = "Harness";
pub const MODEL_HINT: &str = "Model";
pub const NOT_STOPPABLE: &str =
    "The move can\u{2019}t be stopped any more. It finishes on its own.";
pub const DIDNT_FINISH: &str = "Didn\u{2019}t finish";
pub const WAITING: &str = "Waiting";
/// The model picker's own words while routing's list is read or empty.
pub const READING_MODELS: &str = "Reading the models it may use…";

/// Whether a move can start from the harness an Alfonso runs on, by the
/// app's own rule for a Prefrontal older than its list of move targets: only
/// OpenCode and Claude Code can, since a move off Model Runner isn't built.
pub fn can_move_from(harness: &str) -> bool {
    matches!(harness, OPENCODE | CLAUDE_CODE)
}

/// The words for one target that can't be picked, under its name.
pub const NOT_SUPPORTED: &str = "Moving there isn\u{2019}t supported yet.";
pub const NOT_HERE: &str = "Not available on this computer right now.";
pub const NOT_NOW: &str = "Not available right now.";
/// The words under the Harness row when no harness is offered.
pub const MOVE_NOT_SUPPORTED: &str = "Moving to another harness isn\u{2019}t supported yet.";
pub const MOVE_NOT_NOW: &str = "Moving to another harness isn\u{2019}t available right now.";
/// The choice's own words while Prefrontal's list of targets is read, and
/// when it couldn't be.
pub const READING_TARGETS: &str = "Reading where it can move\u{2026}";
pub const TARGETS_FAILED: &str = "Where it can move can\u{2019}t be read right now.";
pub const READ_AGAIN: &str = "Read again";

/// A harness a move can go to, as its tile names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    pub harness: String,
    /// The runner routing lists its models under.
    pub runner: String,
    /// Its name, as Prefrontal gives it.
    pub title: String,
    /// What its models are, under its name; none for a harness this app
    /// doesn't know.
    pub line: Option<&'static str>,
    /// Why a move can't go there, in the app's words, in place of the line;
    /// none for a harness that can be picked.
    pub refusal: Option<String>,
    /// How the chat's history goes along, as far as Prefrontal says.
    pub history: Option<History>,
    /// What the person reads before starting this move, in Prefrontal's
    /// words. The start says that it was shown.
    pub notice: Option<String>,
}

impl Tile {
    pub fn name(&self) -> String {
        self.title.clone()
    }

    pub fn offered(&self) -> bool {
        self.refusal.is_none()
    }

    /// The line under its name: why it can't be picked, or its models.
    pub fn under(&self) -> Option<&str> {
        self.refusal.as_deref().or(self.line)
    }
}

/// What a known harness's models are.
fn models_line(harness: &str) -> Option<&'static str> {
    match harness {
        OPENCODE | PI => Some("Models from many providers"),
        CLAUDE_CODE => Some("Anthropic models"),
        ANTIGRAVITY => Some("Gemini and Claude models"),
        MODEL_RUNNER => Some("Every model"),
        _ => None,
    }
}

/// The harnesses an Alfonso on `from` can move to by the app's own rule,
/// for a Prefrontal older than its list: never its own, and none when a
/// move can't start from there.
pub fn fixed_tiles(from: &str) -> Vec<Tile> {
    if !can_move_from(from) {
        return Vec::new();
    }
    [OPENCODE, CLAUDE_CODE, MODEL_RUNNER]
        .into_iter()
        .filter(|harness| *harness != from)
        .filter_map(|harness| {
            Some(Tile {
                harness: harness.into(),
                runner: wire::choices_runner(harness)?.into(),
                title: harness_name(harness),
                line: models_line(harness),
                refusal: None,
                history: None,
                notice: None,
            })
        })
        .collect()
}

/// The refusal of a chat's first move that leaves its older messages in
/// place, when the page pressed didn't show what Prefrontal says about it.
const NOTICE_REQUIRED: &str = "switch_notice_required";

/// The code for the harness the Alfonso runs on now, which is never drawn.
const SAME_HARNESS: &str = "same_harness";

/// The refusals of a chat whose older messages already stay where they were
/// written, so that it can't be copied whole any more.
fn sealed_refusal(code: &str) -> bool {
    matches!(
        code,
        "sealed_history_source_unsupported"
            | "sealed_history_destination_unsupported"
            | "sealed_history_parts_unreadable"
            | "sealed_history_compaction_unsupported"
    )
}

/// Why the Alfonso `name` can't move to `target`, in one plain sentence;
/// none when it can. A code this app doesn't know reads as not available
/// now, and so does a way for the history to go along that it couldn't
/// explain.
pub fn target_refusal(target: &Target, name: &str) -> Option<String> {
    if target.offered {
        return matches!(target.history, Some(History::Other(_))).then(|| NOT_NOW.into());
    }
    Some(match target.reason.as_deref() {
        Some("sealed_history_source_unsupported") => {
            format!("{name}\u{2019}s harness can\u{2019}t pass on its older messages yet.")
        }
        Some("sealed_history_destination_unsupported") => {
            format!("It can\u{2019}t take over {name}\u{2019}s older messages yet.")
        }
        Some("sealed_history_parts_unreadable") => {
            format!("It can\u{2019}t open {name}\u{2019}s older messages.")
        }
        Some("sealed_history_compaction_unsupported") => {
            format!("{name}\u{2019}s memory can\u{2019}t follow its older messages there yet.")
        }
        Some("harness_unsupported") => NOT_SUPPORTED.into(),
        Some("move_unavailable") => missing_words(&target.missing).map_or_else(
            || NOT_HERE.into(),
            |missing| format!("{NOT_HERE} {missing}"),
        ),
        _ => NOT_NOW.into(),
    })
}

/// Why no move of the Alfonso `name` can start, under the Harness row, from
/// the reason of the first harness Prefrontal refuses. It names the whole
/// move, since every harness is refused.
fn move_refusal(target: &Target, name: &str) -> String {
    match target.reason.as_deref() {
        Some("sealed_history_source_unsupported") => {
            format!("{name}\u{2019}s harness can\u{2019}t pass on its older messages yet.")
        }
        Some(code) if sealed_refusal(code) => {
            format!("{MOVE_NOT_NOW} {name}\u{2019}s older messages can\u{2019}t go along yet.")
        }
        Some("harness_unsupported") => MOVE_NOT_SUPPORTED.into(),
        Some("move_unavailable") => missing_words(&target.missing).map_or_else(
            || MOVE_NOT_NOW.into(),
            |missing| format!("{MOVE_NOT_NOW} {missing}"),
        ),
        _ => MOVE_NOT_NOW.into(),
    }
}

/// "OpenCode isn't", "OpenCode and Claude Code aren't": what of `names` isn't
/// ready for a move. None when there are no names.
fn not_ready<T: AsRef<str>>(names: &[T]) -> Option<String> {
    let verb = if names.len() == 1 {
        "isn\u{2019}t"
    } else {
        "aren\u{2019}t"
    };
    (!names.is_empty()).then(|| format!("{} {verb}", and_list(names)))
}

/// "Model Runner isn't ready for it.": the modules a move still needs, by
/// the names the app gives them. An id the app doesn't know is left out,
/// and none is named twice.
fn missing_words(ids: &[String]) -> Option<String> {
    let mut names: Vec<String> = Vec::new();
    for id in ids {
        let name = module_names::plain(id).map(str::to_owned).or_else(|| {
            matches!(id.as_str(), OPENCODE | CLAUDE_CODE | MODEL_RUNNER).then(|| harness_name(id))
        });
        if let Some(name) = name
            && !names.contains(&name)
        {
            names.push(name);
        }
    }
    Some(format!("{} ready for it.", not_ready(&names)?))
}

/// What the details know of where a move may go.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Targets {
    /// Prefrontal's list isn't read yet, or is on its way.
    #[default]
    Reading,
    /// Prefrontal's list, in its order.
    Served(Vec<Target>),
    /// Prefrontal is older than its list: the app's own fixed tiles and
    /// rule stand in, as before the list.
    Older,
    /// The read failed for another reason. Read again reads it once more;
    /// nothing stands in for it meanwhile.
    Failed,
}

impl Targets {
    /// The tiles the choice draws for the Alfonso `name` on `from`:
    /// Prefrontal's targets but its own harness, the fixed tiles for an
    /// older Prefrontal, and none while the list is read or couldn't be.
    pub fn tiles(&self, from: &str, name: &str) -> Vec<Tile> {
        match self {
            Self::Served(targets) => targets
                .iter()
                .filter(|target| target.reason.as_deref() != Some(SAME_HARNESS))
                .map(|target| Tile {
                    harness: target.harness.clone(),
                    runner: target.runner_module.clone(),
                    title: target.title.clone(),
                    line: models_line(&target.harness),
                    refusal: target_refusal(target, name),
                    history: target.history.clone(),
                    notice: target.notice.clone(),
                })
                .collect(),
            Self::Older => fixed_tiles(from),
            Self::Reading | Self::Failed => Vec::new(),
        }
    }

    /// Whether the Harness row shows for an Alfonso on `from` with no move
    /// followed: when Prefrontal lists any harness but its own; else by the
    /// app's own rule, while the list is read, couldn't be, or isn't given.
    pub fn shows(&self, from: &str) -> bool {
        match self {
            Self::Served(targets) => targets
                .iter()
                .any(|target| target.reason.as_deref() != Some(SAME_HARNESS)),
            _ => can_move_from(from),
        }
    }

    /// Whether "Move to another harness…" can be pressed for an Alfonso on
    /// `from`: when Prefrontal offers a harness; else by the app's own rule,
    /// while the list is read, couldn't be, or isn't given.
    pub fn movable(&self, from: &str) -> bool {
        match self {
            Self::Served(targets) => targets.iter().any(|target| {
                target.reason.as_deref() != Some(SAME_HARNESS)
                    && target_refusal(target, "").is_none()
            }),
            _ => can_move_from(from),
        }
    }

    /// Why "Move to another harness…" can't be pressed, when Prefrontal
    /// lists harnesses and offers none: the first one's reason, worded for
    /// the whole move of the Alfonso `name` rather than for that one harness.
    pub fn blocked(&self, from: &str, name: &str) -> Option<String> {
        let Self::Served(targets) = self else {
            return None;
        };
        if self.movable(from) {
            return None;
        }
        targets
            .iter()
            .find(|target| target.reason.as_deref() != Some(SAME_HARNESS))
            .map(|target| move_refusal(target, name))
    }

    /// The line in place of the tiles while the list is read or couldn't
    /// be, and whether it reads as a failure.
    pub fn notice(&self) -> Option<(&'static str, bool)> {
        match self {
            Self::Reading => Some((READING_TARGETS, false)),
            Self::Failed => Some((TARGETS_FAILED, true)),
            Self::Served(_) | Self::Older => None,
        }
    }
}

/// Prefrontal's list of move targets for one opening of the details: read
/// as they open, again when the Alfonso is read through another binding,
/// on Read again after a failure, and when a start is refused because the
/// list held is out of date. Never followed.
#[derive(Debug)]
pub struct TargetsRead {
    targets: Targets,
    due: bool,
}

impl Default for TargetsRead {
    fn default() -> Self {
        Self {
            targets: Targets::Reading,
            due: true,
        }
    }
}

impl TargetsRead {
    pub fn targets(&self) -> &Targets {
        &self.targets
    }

    pub fn due(&self) -> bool {
        self.due
    }

    /// Whether a read is to be sent now; it is sent once.
    pub fn start(&mut self) -> bool {
        std::mem::take(&mut self.due)
    }

    /// Takes Prefrontal's answer; true when what shows changed. A code this
    /// app doesn't know is logged, since its words say only "not now".
    pub fn finish(&mut self, result: Result<Vec<Target>, TargetsFailure>) -> bool {
        let next = match result {
            Ok(targets) => {
                for target in &targets {
                    if let Some(code) = target.reason.as_deref()
                        && !target.offered
                        && !matches!(
                            code,
                            SAME_HARNESS | "harness_unsupported" | "move_unavailable"
                        )
                        && !sealed_refusal(code)
                    {
                        log_line!("harness move: {} isn't offered: {code}", target.harness);
                    }
                    if let Some(History::Other(kind)) = &target.history {
                        log_line!(
                            "harness move: {} moves history in a way this app doesn't know: {kind}",
                            target.harness
                        );
                    }
                }
                Targets::Served(targets)
            }
            Err(TargetsFailure::NotOffered) => Targets::Older,
            Err(TargetsFailure::Failed) => Targets::Failed,
        };
        if self.targets == next {
            return false;
        }
        self.targets = next;
        true
    }

    /// Queues one more read after `refused`, the refusal of a start, when it
    /// says that the list held is out of date: the notice of a first move
    /// was missing on the page, or the older messages can't go there after
    /// all. The list keeps showing until the answer is here.
    pub fn outdated(&mut self, refused: &StartFailure) {
        if let StartFailure::Other(Failure::Refused(code)) = refused
            && (code == NOTICE_REQUIRED || sealed_refusal(code))
        {
            self.due = true;
        }
    }

    /// Read again, after a read that failed; true when a read is queued.
    pub fn read_again(&mut self) -> bool {
        if self.targets != Targets::Failed {
            return false;
        }
        *self = Self::default();
        true
    }
}

/// A model as the person reads it: the catalog's name when this app holds
/// it, else the app's own reading of the id ("Claude Opus 5.5").
pub fn model_words(model: &ModelRef, names: &Names) -> String {
    crate::panes::model_dialog::chat_model(Some(&selection(model)), None, "", names)
        .map_or_else(|| model.model.clone(), |named| named.words)
}

/// The catalog id [`model_words`] looks `model`'s name up by, made by the
/// same rule as a chat's model line for every provider; none for a model
/// with no id, which no catalog names.
pub fn catalog_id(model: &ModelRef) -> Option<String> {
    crate::panes::model_dialog::chat_model_id(Some(&selection(model)), None, "")
}

/// `model` as a chat's selection, with no effort or speed of its own.
fn selection(model: &ModelRef) -> Selection {
    Selection {
        provider: model.provider.clone(),
        model: model.model.clone(),
        variant: None,
        service_tier: None,
    }
}

/// What the move does, as the person confirms it.
pub fn sentence(name: &str, harness: &str, model: &str) -> String {
    titled_sentence(name, harness, &harness_name(harness), model)
}

/// What a move does that leaves the older messages where they were written.
/// It takes seconds, and the old chat can still be read, so it says nothing
/// of a way back.
fn sealed_sentence(name: &str, title: &str, model: &str) -> String {
    format!(
        "{name} pauses for a few seconds while the messages in use move to a new chat on {title} \
         with {model}. The older ones stay readable in this chat, and its memory goes with it. \
         Messages you send meanwhile wait and arrive afterwards."
    )
}

/// The same for a move that copies the whole chat, naming the harness by
/// `title`, as Prefrontal's list names it.
///
/// Such a move carries the whole history, so that an Alfonso never loses what
/// it was told by changing its harness, and the words are the same for every
/// pair. Only the last sentence differs: no runner exports a whole chat off
/// Model Runner or Antigravity, so a move there can't be undone by a second
/// one.
fn titled_sentence(name: &str, harness: &str, title: &str, model: &str) -> String {
    let last = if harness == MODEL_RUNNER || harness == ANTIGRAVITY {
        format!("It can\u{2019}t move off {title} yet.")
    } else {
        "A second move brings it back.".to_owned()
    };
    format!(
        "{name} pauses while its whole history moves to a new chat on {title} with {model}. Its \
         memory goes with it. Then it carries on there. Messages you send meanwhile wait and \
         arrive afterwards. {last}"
    )
}

/// Prefrontal's refusal of a start, or no answer, in the app's own words.
/// Prefrontal's message is logged where the reply is read, never shown.
pub fn start_refusal(failure: &StartFailure, name: &str, harness: &str, model: &str) -> String {
    let code = match failure {
        StartFailure::FonsoMoving => {
            return crate::panes::change_move::words(
                name,
                &crate::wire::change_move::Refusal::Moving,
                None,
            );
        }
        StartFailure::MoveUnavailable { modules, retryable } => {
            if let Some(words) = unavailable_words(modules, *retryable) {
                return words;
            }
            "move_unavailable"
        }
        StartFailure::Other(Failure::Refused(code)) => code,
        StartFailure::Other(Failure::CannotAsk) => crate::wire::projects::PRESENCE_UNAVAILABLE,
        StartFailure::Other(Failure::Unanswered) => return super::UNANSWERED.into(),
        StartFailure::Other(Failure::Unsent) => return super::NOT_SENT.into(),
    };
    let harness = harness_name(harness);
    match code {
        "agent_moving" => {
            format!("{name} is moving to another computer. Try again once it\u{2019}s there.")
        }
        "agent_archived" => format!("{name} is archived."),
        NOTICE_REQUIRED => {
            "There\u{2019}s something to read before this move. It shows here in a moment.".into()
        }
        "sealed_history_source_unsupported" => {
            format!("{name}\u{2019}s harness can\u{2019}t pass on its older messages yet.")
        }
        "sealed_history_destination_unsupported" => {
            format!("{harness} can\u{2019}t take over {name}\u{2019}s older messages yet.")
        }
        "sealed_history_parts_unreadable" => {
            format!("{harness} can\u{2019}t open {name}\u{2019}s older messages.")
        }
        "sealed_history_compaction_unsupported" => format!(
            "{name}\u{2019}s memory can\u{2019}t follow its older messages to {harness} yet."
        ),
        "switch_in_progress" => format!("{name} is already moving to another harness."),
        "same_harness" => format!("{name} already runs on {harness}."),
        // Named by the target: other targets in the same list may be
        // offered, so "another harness" would read as if none were.
        "harness_unsupported" => format!("{name} can\u{2019}t move to {harness} from here."),
        "model_not_served" => format!("{harness} doesn\u{2019}t offer {model}."),
        "move_unavailable" => {
            "Moving to another harness isn\u{2019}t ready on this computer yet.".into()
        }
        "move_check_unavailable" => {
            "The move couldn\u{2019}t be checked just now. Try again in a moment.".into()
        }
        "store_unavailable" => {
            "The computer couldn\u{2019}t start the move just now. Try again in a moment.".into()
        }
        "agent_unknown" => format!("{name} isn\u{2019}t on this computer."),
        _ => "The move couldn\u{2019}t start.".into(),
    }
}

fn unavailable_words(modules: &[String], retryable: bool) -> Option<String> {
    let mut names = Vec::new();
    for module in modules {
        let name = module_names::label(module);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let subject = not_ready(&names)?;
    let retry = if retryable {
        " Try again in a moment."
    } else {
        ""
    };
    Some(format!(
        "The move can\u{2019}t start: {subject} ready for it on this computer.{retry}"
    ))
}

/// A model routing serves on a harness, and how routing says its use is paid
/// for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub model: ModelRef,
    pub billing: Billing,
}

impl Offered {
    /// Whether routing marks it as paid for by the token rather than by the
    /// account's plan. A model routing doesn't mark is listed among the
    /// plan's models, though nothing says a plan covers it.
    pub fn paid(&self) -> bool {
        self.billing == Billing::PayPerToken
    }
}

/// Routing's list as a [`Listing`] holds it, in routing's order.
pub fn offered(choices: Choices) -> Vec<Offered> {
    choices
        .models
        .into_iter()
        .map(|choice| Offered {
            billing: choice.billing,
            model: ModelRef {
                provider: choice.provider,
                model: choice.model,
            },
        })
        .collect()
}

/// The words that mark a model routing bills by the token.
pub const PAY_PER_TOKEN: &str = "Pay per token";

/// A model as a list of routing's offers names it: its name, and a detail
/// that tells it apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Label {
    pub name: String,
    /// The provider's name when another model in the same list reads the
    /// same, then "Pay per token" when routing bills it that way, joined by
    /// " · "; none when neither applies. When routing doesn't say how a
    /// model is billed, no billing words are shown for it.
    pub detail: Option<String>,
}

impl Label {
    /// The model inside a sentence: "GPT-6 Luna (OpenAI Platform · Pay per
    /// token)", or just its name when it has no detail.
    pub fn in_sentence(&self) -> String {
        match &self.detail {
            Some(detail) => format!("{} ({detail})", self.name),
            None => self.name.clone(),
        }
    }

    /// What a screen reader says of it, the name and then the detail.
    pub fn spoken(&self) -> String {
        match &self.detail {
            Some(detail) => format!("{}, {}", self.name, detail.replace(" \u{b7} ", ", ")),
            None => self.name.clone(),
        }
    }
}

/// Joins the parts of a model's detail as every list draws them.
fn detail(provider: Option<String>, billing: Billing) -> Option<String> {
    let billing = (billing == Billing::PayPerToken).then(|| PAY_PER_TOKEN.to_owned());
    match (provider, billing) {
        (Some(provider), Some(billing)) => Some(format!("{provider} \u{b7} {billing}")),
        (provider, billing) => provider.or(billing),
    }
}

/// Every model of `models` as the lists name it, in its order. Names are
/// compared across all of `models`, so pass routing's whole list, never the
/// part a closed heading or a filter shows: a model reads the same however
/// the list is folded. One pass to name and count, one to label.
pub fn labels(models: &[Offered], names: &Names) -> Vec<Label> {
    let words: Vec<String> = models
        .iter()
        .map(|offered| model_words(&offered.model, names))
        .collect();
    let mut seen: std::collections::HashMap<&str, usize> =
        std::collections::HashMap::with_capacity(words.len());
    for name in &words {
        *seen.entry(name.as_str()).or_default() += 1;
    }
    let shared: Vec<bool> = words.iter().map(|name| seen[name.as_str()] > 1).collect();
    models
        .iter()
        .zip(words.iter().zip(shared))
        .map(|(offered, (name, shared))| Label {
            name: name.clone(),
            detail: detail(
                shared.then(|| crate::analytics::provider_name(&offered.model.provider)),
                offered.billing,
            ),
        })
        .collect()
}

/// The model at `at` of `models` as the lists name it, with its name
/// compared across the whole of `models` (see [`labels`]).
pub fn label(models: &[Offered], at: usize, names: &Names) -> Option<Label> {
    let offered = models.get(at)?;
    Some(Label {
        detail: detail(shared_name_provider(models, at, names), offered.billing),
        name: model_words(&offered.model, names),
    })
}

/// The provider of the model at `at` of `models`, when another of them reads
/// the same.
pub fn shared_name_provider(models: &[Offered], at: usize, names: &Names) -> Option<String> {
    let offered = models.get(at)?;
    let name = model_words(&offered.model, names);
    models
        .iter()
        .enumerate()
        .any(|(other, one)| other != at && model_words(&one.model, names) == name)
        .then(|| crate::analytics::provider_name(&offered.model.provider))
}

/// Routing's list for one destination.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Listing {
    #[default]
    Queued,
    InFlight,
    Read(Vec<Offered>, Option<EmptyReason>),
    /// Routing's reason, or why it couldn't be reached.
    Failed(String),
}

#[derive(Debug)]
struct Destination {
    harness: String,
    runner: String,
    list: Arc<Listing>,
    retried: bool,
    pending_since: Option<std::time::Instant>,
}

/// A details dialog reads the model list of each harness a move can go
/// to once it knows them. A pick can retry a failed read once.
#[derive(Debug, Default)]
pub struct DestinationLists {
    lists: Vec<Destination>,
}

impl DestinationLists {
    /// Queues a read of each tile's list that isn't held yet, under the
    /// runner the tile names. Only a tile that can be picked has one.
    pub fn want(&mut self, tiles: &[Tile]) {
        for tile in tiles.iter().filter(|tile| tile.offered()) {
            match self.destination_mut(&tile.harness) {
                Some(to) if to.runner == tile.runner => {}
                Some(to) => {
                    to.runner = tile.runner.clone();
                    to.list = Arc::new(Listing::Queued);
                    to.retried = false;
                    to.pending_since = None;
                }
                None => self.lists.push(Destination {
                    harness: tile.harness.clone(),
                    runner: tile.runner.clone(),
                    list: Arc::new(Listing::Queued),
                    retried: false,
                    pending_since: None,
                }),
            }
        }
    }

    pub fn due(&self) -> bool {
        self.lists.iter().any(|to| *to.list == Listing::Queued)
    }

    /// The lists to read now, each by its harness and the runner routing
    /// lists its models under.
    pub fn start_reads(&mut self) -> impl Iterator<Item = (String, String)> + '_ {
        self.lists.iter_mut().filter_map(|to| {
            if *to.list != Listing::Queued {
                return None;
            }
            to.list = Arc::new(Listing::InFlight);
            Some((to.harness.clone(), to.runner.clone()))
        })
    }

    /// A failed read keeps a list read before, as the model picker does.
    pub fn finish_read(&mut self, harness: &str, result: Result<Choices, String>) -> bool {
        let Some(to) = self.destination_mut(harness) else {
            return false;
        };
        let next = match result {
            Ok(choices) => {
                let reason = choices.empty_reason.clone();
                Listing::Read(offered(choices), reason)
            }
            Err(_) if matches!(*to.list, Listing::Read(..)) => return false,
            Err(reason) => Listing::Failed(reason),
        };
        if *to.list == next {
            return false;
        }
        to.list = Arc::new(next);
        true
    }

    pub fn pending_at(&self, harness: &str) -> Option<std::time::Instant> {
        self.lists
            .iter()
            .find(|to| to.harness == harness)?
            .pending_since
    }

    pub fn retry_pending(&mut self, harness: &str, at: Option<std::time::Instant>) {
        if let Some(to) = self.destination_mut(harness) {
            if at.is_none() && to.pending_since.is_some() {
                to.list = Arc::new(Listing::Queued);
            }
            to.pending_since = at;
        }
    }

    /// Has the lists read again, at `now`, that are empty because routing may
    /// not see some keys. Each stays as it is until its new answer comes.
    pub fn reread_withheld(&mut self, now: std::time::Instant) {
        for to in &mut self.lists {
            if matches!(
                &*to.list,
                Listing::Read(_, Some(EmptyReason::KeysWithheld(_)))
            ) {
                to.pending_since = Some(now);
            }
        }
    }

    fn destination_mut(&mut self, harness: &str) -> Option<&mut Destination> {
        self.lists.iter_mut().find(|to| to.harness == harness)
    }

    fn pick(&mut self, harness: &str) -> Option<Arc<Listing>> {
        let to = self.destination_mut(harness)?;
        if !to.retried && matches!(*to.list, Listing::Failed(_)) {
            to.retried = true;
            to.list = Arc::new(Listing::Queued);
        }
        Some(Arc::clone(&to.list))
    }

    fn list(&self, harness: &str) -> Option<Arc<Listing>> {
        self.lists
            .iter()
            .find(|to| to.harness == harness)
            .map(|to| Arc::clone(&to.list))
    }
}

/// One model row of the open choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelRow {
    pub at: usize,
    pub name: String,
    /// The provider's name, then "Pay per token" when routing bills the
    /// model that way. On the model it runs now, "its model now" instead of
    /// the provider, then the detail every list gives the model (see
    /// [`Label`]).
    pub side: String,
    pub picked: bool,
}

impl ModelRow {
    /// The name, then each part of the side, as a screen reader says them.
    pub fn spoken(&self) -> String {
        format!("{}, {}", self.name, self.side.replace(" \u{b7} ", ", "))
    }
}

/// The open choice of where to move an Alfonso: a harness tile, then a model
/// routing serves there, and the one press that starts the move.
#[derive(Debug)]
pub struct Chooser {
    tiles: Vec<Tile>,
    tile: Option<usize>,
    current: Option<ModelRef>,
    // Share only the picked list. The open dialog keeps every destination.
    list: Option<Arc<Listing>>,
    picked: Option<usize>,
    /// Whether the models paid per use show, and whether the arrow keys
    /// stand on their heading.
    fold: Fold,
    sending: bool,
    /// The start on its way repeats one that may have arrived.
    uncertain: bool,
    failure: Option<(StartFailure, String, ModelRef)>,
}

impl Chooser {
    /// The choice among `tiles` for an Alfonso that runs `current` now, with
    /// the first harness that can be picked picked. It opens with no tiles
    /// while Prefrontal's list is read; [`Self::retarget`] gives them.
    pub fn new(tiles: Vec<Tile>, current: Option<ModelRef>, lists: &mut DestinationLists) -> Self {
        let mut chooser = Self {
            tiles: Vec::new(),
            tile: None,
            current,
            list: None,
            picked: None,
            fold: Fold::default(),
            sending: false,
            uncertain: false,
            failure: None,
        };
        chooser.retarget(tiles, lists);
        chooser
    }

    /// Takes the tiles Prefrontal's list gives now, keeping the harness
    /// picked while it can still be picked; true when the tiles changed.
    /// A choice whose start is on its way keeps what it was sent with.
    pub fn retarget(&mut self, tiles: Vec<Tile>, lists: &mut DestinationLists) -> bool {
        if self.sending || tiles == self.tiles {
            return false;
        }
        let held = self.tile().map(|tile| tile.harness.clone());
        self.tiles = tiles;
        let offered = |tile: &Tile| tile.offered();
        self.tile = held
            .and_then(|harness| {
                self.tiles
                    .iter()
                    .position(|tile| tile.harness == harness && tile.offered())
            })
            .or_else(|| self.tiles.iter().position(offered));
        self.failure = None;
        self.list = match self.tile {
            Some(at) => lists.pick(&self.tiles[at].harness),
            None => None,
        };
        self.start_list();
        true
    }

    pub fn tiles(&self) -> &[Tile] {
        &self.tiles
    }

    /// One reason can explain the whole choice when every program is refused
    /// for the same reason. A lone refusal belongs with its program.
    pub fn common_refusal(&self) -> Option<&str> {
        let [first, rest @ ..] = self.tiles.as_slice() else {
            return None;
        };
        let reason = first.refusal.as_deref()?;
        (!rest.is_empty()
            && rest
                .iter()
                .all(|tile| tile.refusal.as_deref() == Some(reason)))
        .then_some(reason)
    }

    /// The harness picked; none while no tile can be picked.
    pub fn tile(&self) -> Option<&Tile> {
        self.tiles.get(self.tile?)
    }

    pub fn tile_at(&self) -> Option<usize> {
        self.tile
    }

    /// Picks the tile at `at`, which must be one that can be picked; true
    /// when the pick changed.
    pub fn pick_tile(&mut self, at: usize, lists: &mut DestinationLists) -> bool {
        if self.sending || Some(at) == self.tile || !self.tiles.get(at).is_some_and(Tile::offered) {
            return false;
        }
        self.tile = Some(at);
        self.failure = None;
        self.list = lists.pick(&self.tiles[at].harness);
        self.start_list();
        true
    }

    /// ← and → step to the next tile that can be picked that way, passing
    /// over the dimmed ones and stopping at either end.
    pub fn step_tile(&mut self, by: isize, lists: &mut DestinationLists) -> bool {
        let Some(from) = self.tile else {
            return false;
        };
        let next = if by < 0 {
            (0..from).rev().find(|&at| self.tiles[at].offered())
        } else {
            (from + 1..self.tiles.len()).find(|&at| self.tiles[at].offered())
        };
        next.is_some_and(|at| self.pick_tile(at, lists))
    }

    /// If routing answers while its tile is picked, show the new list.
    pub fn list_changed(&mut self, harness: &str, lists: &DestinationLists) {
        if self.tile().is_some_and(|tile| tile.harness == harness) {
            self.list = lists.list(harness);
            self.start_list();
        }
    }

    /// Starts the picked destination's list on its first pick, with the
    /// models paid per use closed unless that pick is one of them.
    fn start_list(&mut self) {
        self.picked = self.first_pick();
        let paid = self.offered().is_some_and(Offered::paid);
        self.fold.reset(paid);
    }

    fn models(&self) -> &[Offered] {
        match self.list.as_deref() {
            Some(Listing::Read(models, _)) => models,
            _ => &[],
        }
    }

    /// The model it runs now when the destination offers it, else the first
    /// the list shows.
    fn first_pick(&self) -> Option<usize> {
        let models = self.models();
        self.current
            .as_ref()
            .and_then(|now| models.iter().position(|offered| offered.model == *now))
            .or_else(|| paid_fold::first(models.len(), |at| models[at].paid()))
    }

    /// The picked model's index in the destination list.
    pub fn picked_model_at(&self) -> Option<usize> {
        self.picked
    }

    /// The notice in place of the list, and whether it reads as a failure.
    pub fn notice(&self) -> Option<(&str, bool)> {
        match self.list.as_deref() {
            None | Some(Listing::Queued | Listing::InFlight) => Some((READING_MODELS, false)),
            Some(Listing::Failed(reason)) => Some((reason, true)),
            Some(Listing::Read(..)) => None,
        }
    }

    pub fn empty_models(
        &self,
        computer: Option<&str>,
    ) -> Option<crate::panes::empty_models::Notice> {
        let Listing::Read(models, reason) = self.list.as_deref()? else {
            return None;
        };
        let tile = self.tile()?;
        models.is_empty().then(|| {
            crate::panes::empty_models::notice(
                &harness_name(&tile.harness),
                reason.clone().unwrap_or(EmptyReason::NoLoginFits),
                computer,
            )
        })
    }

    /// The list's lines by each model's place: the plan's models, then the
    /// heading over those paid per use (see [`paid_fold`]).
    fn lines(&self) -> Vec<Line> {
        let models = self.models();
        let places: Vec<usize> = (0..models.len()).collect();
        self.fold.lines(&places, |at| models[at].paid())
    }

    /// The list as it is drawn: each model shown, and the heading over
    /// those paid per use. Names are told apart across the whole list,
    /// shown or folded away.
    pub fn rows(&self, names: &Names) -> Vec<Line<ModelRow>> {
        let models = self.models();
        let mut labels = labels(models, names);
        self.lines()
            .into_iter()
            .map(|line| match line {
                Line::Heading(heading) => Line::Heading(heading),
                Line::Model(at) => {
                    let offered = &models[at];
                    let label = std::mem::take(&mut labels[at]);
                    let side = if self.current.as_ref() == Some(&offered.model) {
                        label.detail.map_or_else(
                            || MODEL_NOW.into(),
                            |detail| format!("{MODEL_NOW} \u{b7} {detail}"),
                        )
                    } else {
                        // Keep the provider visible even when billing is unknown.
                        detail(
                            Some(crate::analytics::provider_name(&offered.model.provider)),
                            offered.billing,
                        )
                        .unwrap_or_default()
                    };
                    Line::Model(ModelRow {
                        at,
                        name: label.name,
                        side,
                        picked: self.picked == Some(at),
                    })
                }
            })
            .collect()
    }

    /// ↑ and ↓ step through the models shown and the heading over those paid
    /// per use, stopping at either end. The line reached, when it is another:
    /// a model, which is then picked, or the heading.
    pub fn step_model(&mut self, by: isize) -> Option<Line> {
        if self.sending {
            return None;
        }
        let lines = self.lines();
        let line = self.fold.step(&lines, self.picked, by)?;
        if let Line::Model(at) = line {
            self.pick_model(at);
        }
        Some(line)
    }

    /// Whether the arrow keys stand on the heading over the models paid per
    /// use.
    pub fn on_heading(&self) -> bool {
        self.fold.held()
            && self
                .lines()
                .iter()
                .any(|line| matches!(line, Line::Heading(_)))
    }

    /// A press on the heading opens or closes the models paid per use.
    pub fn press_heading(&mut self) {
        self.fold.press();
    }

    /// → opens the models paid per use and ← closes them; true when that
    /// changed anything.
    pub fn open_paid(&mut self, open: bool) -> bool {
        self.fold.set_open(open)
    }

    pub fn pick_model(&mut self, at: usize) -> bool {
        let Some(paid) = self.models().get(at).map(Offered::paid) else {
            return false;
        };
        if self.sending {
            return false;
        }
        let held = self.fold.held();
        self.fold.picked(paid);
        if self.picked == Some(at) {
            return held;
        }
        self.picked = Some(at);
        self.failure = None;
        true
    }

    fn offered(&self) -> Option<&Offered> {
        self.models().get(self.picked?)
    }

    /// The model picked for the move.
    pub fn model(&self) -> Option<&ModelRef> {
        self.offered().map(|offered| &offered.model)
    }

    /// What the move does, once a model is picked, naming the model as its
    /// row does.
    pub fn sentence(&self, name: &str, names: &Names) -> Option<String> {
        let label = self.label(names)?;
        let tile = self.tile()?;
        let model = label.in_sentence();
        Some(if tile.history == Some(History::Sealed) {
            sealed_sentence(name, &tile.title, &model)
        } else {
            titled_sentence(name, &tile.harness, &tile.title, &model)
        })
    }

    /// What Prefrontal has the person read before this move, under the
    /// sentence, once a model is picked. [`Self::request`] says it was shown.
    pub fn to_read(&self) -> Option<&str> {
        self.model()?;
        self.tile()?.notice.as_deref()
    }

    /// The model picked, as the list names it.
    pub fn label(&self, names: &Names) -> Option<Label> {
        label(self.models(), self.picked?, names)
    }

    /// "Move to Claude Code"; none while no harness can be picked.
    pub fn button(&self) -> Option<String> {
        self.tile().map(|tile| format!("Move to {}", tile.name()))
    }

    pub fn can_start(&self) -> bool {
        !self.sending && self.model().is_some()
    }

    pub fn sending(&self) -> bool {
        self.sending
    }

    /// The start the press on the button authorises: this harness and this
    /// model, for this Alfonso.
    pub fn request(&self, agent: &str) -> Option<(Operation, Request)> {
        if !self.can_start() {
            return None;
        }
        let req = wire::start(
            agent,
            &self.tile()?.harness,
            self.model()?,
            self.to_read().is_some(),
        );
        Some((req.operation(), req))
    }

    pub fn start(&mut self) {
        let same = |(failure, harness, model): &(StartFailure, String, ModelRef)| {
            *failure == StartFailure::Other(Failure::Unanswered)
                && self.tile().is_some_and(|tile| tile.harness == *harness)
                && self.model() == Some(model)
        };
        self.uncertain = self.failure.as_ref().is_some_and(same);
        self.sending = true;
        self.failure = None;
    }

    /// Takes Prefrontal's answer; the new move's id when it started. A
    /// refusal keeps the choice open, under the words for it.
    pub fn finish(&mut self, result: Result<Started, StartFailure>) -> Option<String> {
        self.sending = false;
        match result {
            Ok(started) => Some(started.switch_id),
            Err(failure) => {
                let model = self.model().cloned()?;
                let harness = self.tile()?.harness.clone();
                self.failure = Some((failure.after(self.uncertain), harness, model));
                None
            }
        }
    }

    /// The catalog ids of the models the open choice names: every model of
    /// the picked harness's list, in routing's order, folded away or not,
    /// since [`labels`] compares names across the whole list; then the
    /// model a refused start names under the sentence, when the list no
    /// longer holds it. Nothing for a harness not picked.
    pub fn catalog_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .models()
            .iter()
            .filter_map(|offered| catalog_id(&offered.model))
            .collect();
        if let Some((_, _, model)) = &self.failure
            && let Some(id) = catalog_id(model)
            && !ids.contains(&id)
        {
            ids.push(id);
        }
        ids
    }

    /// The refusal under the sentence, in the app's words.
    pub fn note(&self, name: &str, names: &Names) -> Option<String> {
        let (failure, harness, model) = self.failure.as_ref()?;
        Some(start_refusal(
            failure,
            name,
            harness,
            &model_words(model, names),
        ))
    }

    pub fn cannot_ask(&self) -> bool {
        matches!(
            &self.failure,
            Some((StartFailure::Other(Failure::CannotAsk), ..))
        )
    }

    pub fn clear_cannot_ask(&mut self) -> bool {
        if !self.cannot_ask() {
            return false;
        }
        self.failure = None;
        true
    }
}

/// The mark beside a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Done,
    Running,
    Waiting,
    NotStarted,
    Failed,
}

/// The colour a step's figures, note and bar take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Quiet,
    Waiting,
    Failed,
}

/// One step of a move, as the dialog lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepLine {
    pub words: String,
    pub mark: Mark,
    /// Progress or failure beside the step, or a wait notice below it.
    pub note: Option<String>,
    /// Why the step waits, in a sentence of its own under the note.
    pub why: Option<String>,
    pub tone: Tone,
    /// The bar of a step that counts messages, while it runs or waits.
    pub bar: Option<Figures>,
}

impl StepLine {
    /// What a screen reader says for the step, its state included.
    pub fn spoken(&self) -> String {
        let state = match self.mark {
            Mark::Done => "done",
            Mark::Running => "under way",
            Mark::Waiting => "waiting",
            Mark::NotStarted => "not started",
            Mark::Failed => "didn\u{2019}t finish",
        };
        let mut said = match &self.note {
            Some(note) if self.mark != Mark::Failed => format!("{}, {state}, {note}", self.words),
            _ => format!("{}, {state}", self.words),
        };
        if let Some(why) = &self.why {
            said += &format!(". {why}");
        }
        said
    }
}

/// A pending message or tool can hold up the move even when the Fonso is idle.
fn step_words(step: &wire::Step, name: &str, to: &str) -> String {
    match &step.name {
        StepName::Seal => "Preparing older messages".into(),
        StepName::Hold if step.state == StepState::Waiting => match step.blocker.as_deref() {
            Some("session_moving") => "Waiting for the transfer to another computer",
            Some("compaction_wait") => "Waiting for the history summary",
            Some("tool_call_in_flight") => "Waiting for a tool call",
            Some("turn_in_flight") => "Waiting for a change to the chat",
            Some("run_active") => "Waiting for a run to finish",
            Some("send_queued") => "Waiting for message delivery",
            Some("command_pending") => "Waiting for a command",
            _ => "Waiting to pause the chat",
        }
        .into(),
        StepName::Hold => format!("Pausing {name}"),
        StepName::WrapUp => "Summarizing its history".into(),
        StepName::Translate => "Preparing the new chat".into(),
        StepName::Export => "Collecting the current messages".into(),
        StepName::Import => format!("Bringing its history into {}", harness_name(to)),
        StepName::Check => "Checking its memory can move".into(),
        StepName::MoveMemory => "Moving its memory".into(),
        StepName::CodeHistory => "Copying its undo history".into(),
        StepName::FirstView => "Setting up the new chat".into(),
        StepName::Start => format!("Starting on {}", harness_name(to)),
        StepName::Leave => "Closing the old chat".into(),
        StepName::Other(_) => "One more step".into(),
    }
}

/// "41,000 of 64,000".
fn figures(figures: Figures) -> String {
    format!(
        "{} of {}",
        number(figures.done as f64),
        number(figures.total as f64)
    )
}

/// "Waits until 14:30", or "Waiting" when the step doesn't say until when.
fn waits(until_ms: Option<i64>, now: i64, zone: Zone) -> String {
    until_ms
        .map(|until| until_phrase(until, now, zone))
        .filter(|phrase| !phrase.is_empty())
        .map_or_else(|| WAITING.into(), |phrase| format!("Waits {phrase}"))
}

/// The steps of `record`, in Prefrontal's order, each with its state.
pub fn step_lines(record: &Switch, name: &str, now: i64, zone: Zone) -> Vec<StepLine> {
    let to = record.to.harness.as_str();
    record
        .steps
        .iter()
        .map(|step| {
            let words = step_words(step, name, to);
            let (mark, note, tone) = match &step.state {
                StepState::Done => (Mark::Done, None, Tone::Quiet),
                StepState::Pending => (Mark::NotStarted, None, Tone::Quiet),
                StepState::Failed => (Mark::Failed, Some(DIDNT_FINISH.into()), Tone::Failed),
                // The pause's own words already explain the wait.
                StepState::Waiting if step.name == StepName::Hold => {
                    (Mark::Running, None, Tone::Quiet)
                }
                StepState::Waiting => {
                    let waits = waits(step.until_ms, now, zone);
                    let note = match step.figures {
                        Some(count) => format!("{waits} \u{b7} {}", figures(count)),
                        None => waits,
                    };
                    (Mark::Waiting, Some(note), Tone::Waiting)
                }
                StepState::Running | StepState::Other(_) => {
                    (Mark::Running, step.figures.map(figures), Tone::Quiet)
                }
            };
            let bar = step
                .figures
                .filter(|_| matches!(mark, Mark::Running | Mark::Waiting));
            StepLine {
                words,
                why: step.why.clone().filter(|_| mark == Mark::Waiting),
                mark,
                note,
                tone,
                bar,
            }
        })
        .collect()
}

/// What a press on a move's controls left, for one opening of the dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Presses {
    /// A stop or a try is on its way; its control waits for the answer.
    pub sending: bool,
    /// Prefrontal answered a stop that the move is past the point where a
    /// stop takes effect.
    pub not_stoppable: bool,
    /// A stop that got no answer, or a refusal other than that one.
    pub stop_failed: Option<Failure>,
    /// A try again that Prefrontal refused or didn't answer.
    pub retry_failed: Option<StartFailure>,
    /// The press before the one on its way may have arrived.
    uncertain: bool,
}

impl Presses {
    pub fn cannot_ask(&self) -> bool {
        self.stop_failed == Some(Failure::CannotAsk)
            || self.retry_failed == Some(StartFailure::Other(Failure::CannotAsk))
    }

    pub fn clear_cannot_ask(&mut self) -> bool {
        let changed = self.cannot_ask();
        if self.stop_failed == Some(Failure::CannotAsk) {
            self.stop_failed = None;
        }
        if self.retry_failed == Some(StartFailure::Other(Failure::CannotAsk)) {
            self.retry_failed = None;
        }
        changed
    }

    /// A press goes out: what the last one left is no longer said, but
    /// whether it may have arrived is kept for the answer to this one.
    pub fn send(&mut self) {
        let uncertain = self.stop_failed == Some(Failure::Unanswered)
            || self.retry_failed == Some(StartFailure::Other(Failure::Unanswered));
        *self = Self {
            sending: true,
            uncertain,
            ..Self::default()
        };
    }

    /// Takes the answer to a try again. Its progress shows in the steps,
    /// so only a refusal leaves words.
    pub fn retried(&mut self, result: Result<Started, StartFailure>) {
        self.sending = false;
        self.retry_failed = result.err().map(|failure| failure.after(self.uncertain));
    }
}

/// The control under a move's steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Stop,
    TryAgain,
    /// The sentence in place of Stop once Prefrontal said it is too late.
    NotStoppable,
}

/// What the Harness row shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    /// No move is open: the harness, and the model when known.
    Rest {
        harness: String,
        model: Option<String>,
    },
    /// A move runs, waits or is stuck.
    Moving {
        title: String,
        /// Over the steps while the move is stuck.
        alert: Option<String>,
        steps: Vec<StepLine>,
        action: Option<Action>,
        note: Option<String>,
    },
    /// The move arrived; this shows until the dialog closes.
    Done { title: String, banner: String },
    /// The move stopped before the memory moved; the row's button shows
    /// again under it.
    Stopped {
        title: String,
        first: String,
        second: Option<String>,
    },
}

/// What the Harness row shows for an Alfonso called `name` on `harness`
/// with `model`, and the move followed for it.
pub struct Row<'a> {
    pub name: &'a str,
    pub harness: &'a str,
    pub model: Option<&'a ModelRef>,
    pub record: Option<&'a Switch>,
    /// The harness a press here started a move to, before the move's
    /// first record arrives.
    pub started: Option<&'a str>,
    pub presses: &'a Presses,
    pub names: &'a Names,
    pub now: i64,
    pub zone: Zone,
}

impl Row<'_> {
    /// "OpenCode · Claude Opus 5.5": the row's title once a move ended.
    fn title(&self, harness: &str, model: Option<&ModelRef>) -> String {
        let harness = harness_name(harness);
        match model.or(self.model) {
            Some(model) => format!("{harness} \u{b7} {}", model_words(model, self.names)),
            None => harness,
        }
    }

    pub fn shown(&self) -> Shown {
        let Some(record) = self.record else {
            if let Some(to) = self.started {
                return Shown::Moving {
                    title: format!("Moving to {}", harness_name(to)),
                    alert: None,
                    steps: Vec::new(),
                    action: None,
                    note: None,
                };
            }
            return Shown::Rest {
                harness: harness_name(self.harness),
                model: self.model.map(|model| model_words(model, self.names)),
            };
        };
        let to = record.to.harness.as_str();
        match &record.state {
            State::Done => Shown::Done {
                title: self.title(to, record.to.model.as_ref()),
                banner: format!("{} now runs on {}.", self.name, harness_name(to)),
            },
            State::Aborted => {
                let from = record.from.as_ref();
                let told = told(record);
                Shown::Stopped {
                    title: self.title(
                        from.map_or(self.harness, |from| from.harness.as_str()),
                        from.and_then(|from| from.model.as_ref()),
                    ),
                    first: told.map_or_else(
                        || format!("The move stopped. {} carries on as before.", self.name),
                        str::to_owned,
                    ),
                    // That sentence says all there is.
                    second: told
                        .is_none()
                        .then(|| stopped_line(record, self.name))
                        .flatten(),
                }
            }
            state => {
                let stuck = *state == State::Stuck;
                let action = if stuck {
                    record.to.model.is_some().then_some(Action::TryAgain)
                } else if self.presses.not_stoppable {
                    Some(Action::NotStoppable)
                } else {
                    record.cancellable.then_some(Action::Stop)
                };
                Shown::Moving {
                    title: format!("Moving to {}", harness_name(to)),
                    alert: stuck.then(|| stuck_words(told(record), self.name)),
                    steps: step_lines(record, self.name, self.now, self.zone),
                    action,
                    note: match &self.presses.retry_failed {
                        Some(failure) => Some(start_refusal(
                            failure,
                            self.name,
                            to,
                            &record
                                .to
                                .model
                                .as_ref()
                                .map_or_else(String::new, |m| model_words(m, self.names)),
                        )),
                        None => self.presses.stop_failed.as_ref().map(|failure| {
                            let words = match failure {
                                Failure::Unsent => super::NOT_SENT,
                                _ => super::UNANSWERED,
                            };
                            words.to_owned()
                        }),
                    },
                }
            }
        }
    }
}

fn told(record: &Switch) -> Option<&str> {
    record.stopped.as_ref()?.told()
}

fn stuck_words(told: Option<&str>, name: &str) -> String {
    let why = told.unwrap_or("The move didn\u{2019}t finish.");
    format!("{why} {name} is paused until it does.")
}

/// What a stopped move's second line adds when its step was given up for
/// making no progress: how long that took, so "later" has a size.
const STALLED: &str = "That made no progress for an hour. Try again later.";

/// The second line of a stopped move: who stopped it, or the step it
/// stopped in, and that the step stalled when it did. None when neither
/// who nor where is known.
pub fn stopped_line(record: &Switch, name: &str) -> Option<String> {
    if record
        .stopped
        .as_ref()
        .is_some_and(|stopped| stopped.code == "cancelled")
    {
        return Some("You stopped the move.".into());
    }
    let step = record.failed()?;
    if matches!(step.name, StepName::Other(_)) {
        return None;
    }
    let words = step_words(step, name, &record.to.harness);
    let mut chars = words.chars();
    let first = chars.next()?.to_lowercase();
    let line = format!("It stopped while {}{}.", first, chars.as_str());
    Some(
        if record.stopped.as_ref().is_some_and(wire::Stopped::stalled) {
            format!("{line} {STALLED}")
        } else {
            line
        },
    )
}

/// The start a press on Try again authorises: the same harness and model
/// again, for a move that is stuck.
pub fn retry(agent: &str, record: &Switch) -> Option<(Operation, Request)> {
    if record.state != State::Stuck {
        return None;
    }
    let req = wire::start(agent, &record.to.harness, record.to.model.as_ref()?, false);
    Some((req.operation(), req))
}

/// The stop a press on Stop the move authorises, while Prefrontal says a
/// stop still takes effect.
pub fn stop(agent: &str, record: &Switch) -> Option<(Operation, Request)> {
    if !record.state.open() || !record.cancellable {
        return None;
    }
    let req = wire::cancel(agent, &record.switch_id);
    Some((req.operation(), req))
}

/// The answer to a stop. True when Prefrontal said the move is past the
/// point where a stop takes effect, which asks for one read of the move.
pub fn stopped(presses: &mut Presses, result: &Result<Option<Switch>, Failure>) -> bool {
    presses.sending = false;
    match result {
        Ok(_) => false,
        Err(Failure::Refused(code)) if code == "switch_not_cancellable" => {
            presses.not_stoppable = true;
            true
        }
        Err(failure) => {
            presses.stop_failed = Some(failure.clone().after(presses.uncertain));
            false
        }
    }
}

/// How the chat's last line looks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatLine {
    pub words: String,
    pub tone: Tone,
}

/// The one quiet line at the end of the chat while a move runs, waits or is
/// stuck: "Moving to Claude Code: Summarizing its history · 340 of 880".
pub fn chat_line(record: &Switch, name: &str, now: i64, zone: Zone) -> Option<ChatLine> {
    if !record.state.open() {
        return None;
    }
    let to = harness_name(&record.to.harness);
    if record.state == State::Stuck {
        return Some(ChatLine {
            words: format!(
                "The move to {to} didn\u{2019}t finish. {name} is paused until it does."
            ),
            tone: Tone::Failed,
        });
    }
    let Some(step) = record.current() else {
        return Some(ChatLine {
            words: format!("Moving to {to}"),
            tone: Tone::Quiet,
        });
    };
    let hold = step.name == StepName::Hold;
    let words = step_words(step, name, &record.to.harness);
    let count = step
        .figures
        .map(|count| format!(" \u{b7} {}", figures(count)))
        .unwrap_or_default();
    let until = step
        .until_ms
        .map(|until| until_phrase(until, now, zone))
        .filter(|phrase| !phrase.is_empty());
    let line = match (&step.state, until) {
        (StepState::Waiting, Some(phrase)) if !hold => ChatLine {
            words: format!("Moving to {to}: {words} waits {phrase}"),
            tone: Tone::Waiting,
        },
        (StepState::Waiting, None) if !hold => ChatLine {
            words: format!("Moving to {to}: {words}{count}"),
            tone: Tone::Waiting,
        },
        _ => ChatLine {
            words: format!("Moving to {to}: {words}{count}"),
            tone: Tone::Quiet,
        },
    };
    Some(line)
}

/// The rail's second line for an Alfonso with an open move, stuck
/// included, from the move's summary on Prefrontal's fleet row alone.
pub fn rail_line(summary: Option<&FleetSwitch>) -> Option<String> {
    let summary = summary.filter(|summary| summary.open())?;
    Some(format!("Moving to {}", harness_name(&summary.to.harness)))
}

/// Which Alfonsos' moves the window follows: the one whose details dialog
/// is open, and each whose chat is in sight while Prefrontal's fleet row
/// says it has an open move.
pub fn followed<'a>(
    details: Option<&'a str>,
    chats: impl IntoIterator<Item = &'a str>,
    open_move: impl Fn(&str) -> bool,
) -> std::collections::BTreeSet<String> {
    details
        .into_iter()
        .chain(chats.into_iter().filter(|agent| open_move(agent)))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod in_place_tests;
#[cfg(test)]
mod tests;
