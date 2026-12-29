//! What answering an ask sends, and what the dialog keeps and shows around
//! a send, without a window.
//!
//! An answer speaks for the person to an agent that will act on it, and it
//! can't be taken back. So the rules here are careful ones: an option or a
//! dismissal takes two presses, the first only readying it ([`Armed`],
//! [`readies`]); each send names to the input gate exactly the operation the
//! person saw ([`answering`] and the others); a form is sent only once every
//! question can be ([`form_answers`]); and a send that left with no answer
//! coming back is kept, so that only the person's next press sends it again,
//! byte for byte ([`ask_request`], [`ask_failed`]).
//!
//! A front end keeps its text fields, timers and calls, describes what its
//! fields hold as [`Entered`], and holds the dialog's [`Exchange`], which
//! the rules here change as sends start and replies land.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::Value;

use crate::attachments::Staged;
use crate::gate::{Operation, Press};
use crate::model::{Form, Question, QuestionKind, ThreadEntry};
use crate::wire::Op;
use crate::wire::asks::{PhotoSend, Refused};
use crate::wire::outbox::Upload;

use super::looks_live;

// ---------------------------------------------------------------------------
// Two presses.

/// How long a first press on an option or on Dismiss waits for the second.
pub const ARMED_FOR: Duration = Duration::from_secs(4);

/// What a first press readied, waiting for a second press on it within
/// [`ARMED_FOR`]: an option, by its place among the ask's options, or
/// Dismiss.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Armed {
    Option(usize),
    Dismiss,
}

/// Whether `press` on an option or on Dismiss may do anything at all: it
/// must be a press that counts, in a dialog that can act ([`Exchange::can_act`]).
pub fn counts(press: Press, can_act: bool) -> bool {
    press != Press::Refused && can_act
}

/// Whether a press on `what` only readies it, with `armed` readied now: a
/// press on anything but what is readied readies it; a second press on what
/// is readied acts.
pub fn readies(armed: Option<Armed>, what: Armed) -> bool {
    armed != Some(what)
}

// ---------------------------------------------------------------------------
// What the input gate is told each send does.

/// The operation of answering ask `id` with `choice`, an option's label or
/// the person's own words, as the person sees it.
pub fn answering(id: &str, choice: &str) -> Operation {
    Operation {
        kind: "ask.answer",
        target: id.to_string(),
        choice: choice.to_string(),
    }
}

/// The operation of answering form `id` with `answers`, a value per question
/// id; its choice is the answers as JSON, so the gate's record says exactly
/// what was sent.
pub fn answering_form(id: &str, answers: &serde_json::Map<String, Value>) -> Operation {
    Operation {
        kind: "ask.answer",
        target: id.to_string(),
        choice: serde_json::to_string(answers).unwrap_or_default(),
    }
}

/// The operation of asking the agent `text` about ask `id`.
pub fn asking(id: &str, text: &str) -> Operation {
    Operation {
        kind: "ask.clarify",
        target: id.to_string(),
        choice: text.to_string(),
    }
}

/// The operation of ending ask `id` with no answer.
pub fn dismissing(id: &str) -> Operation {
    Operation {
        kind: "ask.dismiss",
        target: id.to_string(),
        choice: String::new(),
    }
}

/// The operation of keeping question `id` for later, or of stopping, as the
/// person saw it: keeping names the note going with it, the very words
/// shown in its field, so a press authorizes that note and no other.
pub fn keeping(id: &str, keep: &crate::wire::ask_keep::Keep) -> Operation {
    use crate::wire::ask_keep::Keep;
    match keep {
        Keep::Keep { note } => Operation {
            kind: "ask.keep_for_later",
            target: id.to_string(),
            choice: note.clone().unwrap_or_default(),
        },
        Keep::Stop => Operation {
            kind: "ask.stop_keeping",
            target: id.to_string(),
            choice: String::new(),
        },
    }
}

pub fn keeping_at(
    id: &str,
    keep: &crate::wire::ask_keep::Keep,
    revision: Option<u64>,
) -> Operation {
    let mut operation = keeping(id, keep);
    if let Some(revision) = revision {
        operation.choice = serde_json::json!([revision, operation.choice]).to_string();
    }
    operation
}

// ---------------------------------------------------------------------------
// A form's answers.

/// The longest answers Prefrontal takes to a form's short-text and long-text
/// questions, in characters.
pub const TEXT_MAX: usize = 200;
pub const LONG_TEXT_MAX: usize = 2000;

/// The most characters Prefrontal takes for an answer in the person's own
/// words.
pub const OWN_MAX: usize = 200;

/// What the footer says when a form can't be sent as it stands.
pub const FIX_MARKED: &str = "Fix the answers marked above to send.";

/// What a single-choice answer picks: one of the question's options, by id,
/// or the person's own words in the field under them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Option(String),
    Own,
}

/// What one form question's field holds, as a front end reads it from its
/// own controls: what is picked and what is typed. A choice question also
/// holds a field for an answer in the person's own words, which Prefrontal
/// takes as `{"own": text}` in an option id's place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entered {
    /// A single choice: the pick, and what its own-words field holds.
    Choice(Option<Pick>, String),
    /// A multiple choice: the options picked, by id, and what its own-words
    /// field holds, which joins them while it holds text.
    Choices(Vec<String>, String),
    /// A short or long text question: what its field holds.
    Text(String),
    /// A number question: what its field holds, as typed.
    Number(String),
    /// A question this app cannot answer; Prefrontal takes its
    /// recommendation.
    Unknown,
}

/// What `question`'s field holds when the form opens: the agent's
/// recommendation, and no words of the person's own.
pub fn first_entered(question: &Question) -> Entered {
    let value = super::recommended_text(question);
    match &question.kind {
        QuestionKind::Single(options) => Entered::Choice(
            super::recommended_pick(question, options).map(Pick::Option),
            String::new(),
        ),
        QuestionKind::Multi(options) => {
            Entered::Choices(super::recommended_picks(question, options), String::new())
        }
        QuestionKind::Text | QuestionKind::LongText => Entered::Text(value),
        QuestionKind::Number { .. } => Entered::Number(value),
        QuestionKind::Unknown(_) => Entered::Unknown,
    }
}

/// A reopened form starts a fresh round without taking the recommendations
/// for the person. The dialog may still put their unsent draft back.
pub fn unpicked(question: &Question) -> Entered {
    match question.kind {
        QuestionKind::Single(_) => Entered::Choice(None, String::new()),
        QuestionKind::Multi(_) => Entered::Choices(Vec::new(), String::new()),
        QuestionKind::Text | QuestionKind::LongText => Entered::Text(String::new()),
        QuestionKind::Number { .. } => Entered::Number(String::new()),
        QuestionKind::Unknown(_) => Entered::Unknown,
    }
}

/// Toggles option `id` among a multiple choice's `picked`: picked once more
/// it leaves them.
pub fn toggle(picked: &mut Vec<String>, id: String) {
    match picked.iter().position(|p| *p == id) {
        Some(at) => {
            picked.remove(at);
        }
        None => picked.push(id),
    }
}

impl Entered {
    /// Picks option `id` of a single choice, or toggles it in a multiple
    /// choice. Returns whether the field is a choice at all.
    pub fn choose(&mut self, id: String) -> bool {
        match self {
            Entered::Choice(picked, _) => *picked = Some(Pick::Option(id)),
            Entered::Choices(picked, _) => toggle(picked, id),
            _ => return false,
        }
        true
    }

    /// Picks the own words of a single choice; a multiple choice takes them
    /// by their field holding text. Returns whether the field is a choice.
    pub fn choose_own(&mut self) -> bool {
        match self {
            Entered::Choice(picked, _) => *picked = Some(Pick::Own),
            Entered::Choices(..) => {}
            _ => return false,
        }
        true
    }

    /// Records that the own-words field now holds text, or not: text picks
    /// it for a single choice.
    pub fn typed_own(&mut self, typed: bool) {
        if typed && let Entered::Choice(picked, _) = self {
            *picked = Some(Pick::Own);
        }
    }

    /// What the person typed in this field: the own words of a choice, or
    /// a text or number field's text.
    pub fn typed(&self) -> Option<&str> {
        match self {
            Entered::Choice(_, text)
            | Entered::Choices(_, text)
            | Entered::Text(text)
            | Entered::Number(text) => Some(text),
            Entered::Unknown => None,
        }
    }

    /// The field's text, to be changed by what the person types.
    pub fn typed_mut(&mut self) -> Option<&mut String> {
        match self {
            Entered::Choice(_, text)
            | Entered::Choices(_, text)
            | Entered::Text(text)
            | Entered::Number(text) => Some(text),
            Entered::Unknown => None,
        }
    }

    /// What a field shaped like this one holds once a kept send's `value`
    /// for its question is put back into it, for editing that send: the
    /// pick or picks it named, and its words. None for a question this app
    /// can't answer.
    pub fn from_kept(&self, value: &Value) -> Option<Entered> {
        Some(match self {
            Entered::Text(_) => Entered::Text(value.as_str().unwrap_or_default().to_string()),
            Entered::Number(_) => Entered::Number(value.to_string()),
            Entered::Choice(..) => Entered::Choice(
                value
                    .as_str()
                    .map(|id| Pick::Option(id.to_string()))
                    .or_else(|| value.get("own").map(|_| Pick::Own)),
                value["own"].as_str().unwrap_or_default().to_string(),
            ),
            Entered::Choices(..) => {
                let picks = value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
                let own = value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find_map(|value| value.get("own").and_then(Value::as_str))
                    .unwrap_or_default();
                Entered::Choices(picks, own.to_string())
            }
            Entered::Unknown => return None,
        })
    }
}

/// An answer in the person's own words, as Prefrontal takes it in a choice's
/// place: the text trimmed, 1 to [`OWN_MAX`] characters.
pub fn own_answer(typed: &str) -> Result<Value, String> {
    let text = typed.trim();
    let length = text.chars().count();
    if length == 0 {
        return Err("Write your answer in your own words, or pick an option.".into());
    }
    if length > OWN_MAX {
        return Err(format!(
            "At most {OWN_MAX} characters in your own words; this has {length}."
        ));
    }
    Ok(serde_json::json!({ "own": text }))
}

/// What the person's answer to `question`, as its field holds it, sends: a
/// value, nothing for a question this app does not answer, or why it cannot
/// be sent.
pub fn value_of(question: &Question, entered: &Entered) -> Result<Option<Value>, String> {
    match (&question.kind, entered) {
        (QuestionKind::Single(_), Entered::Choice(picked, own)) => match picked {
            Some(Pick::Option(id)) => Ok(Some(Value::String(id.clone()))),
            Some(Pick::Own) => own_answer(own).map(Some),
            None => Err("Pick one of the options, or answer in your own words.".into()),
        },
        (QuestionKind::Multi(_), Entered::Choices(picked, own)) => {
            let mut values: Vec<Value> = picked.iter().cloned().map(Value::String).collect();
            if !own.trim().is_empty() {
                values.push(own_answer(own)?);
            }
            Ok(Some(Value::Array(values)))
        }
        (QuestionKind::Text | QuestionKind::LongText, Entered::Text(text)) => {
            let max = if question.kind == QuestionKind::Text {
                TEXT_MAX
            } else {
                LONG_TEXT_MAX
            };
            let length = text.chars().count();
            if length > max {
                return Err(format!(
                    "At most {} characters; this has {}.",
                    crate::model::number(max as f64),
                    length
                ));
            }
            Ok(Some(Value::String(text.clone())))
        }
        (
            QuestionKind::Number {
                min,
                max,
                integer,
                step,
                ..
            },
            Entered::Number(text),
        ) => number_value(text.trim(), *min, *max, *integer, *step).map(Some),
        _ => Ok(None),
    }
}

/// `text` as a number a question from `min` to `max` takes, whole when
/// `integer`, and on a step of `step` from `min` when it has one.
pub fn number_value(
    text: &str,
    min: f64,
    max: f64,
    integer: bool,
    step: Option<f64>,
) -> Result<Value, String> {
    let value: f64 = text.parse().map_err(|_| "Enter a number.".to_string())?;
    if !value.is_finite() {
        return Err("Enter a number.".into());
    }
    if value < min || value > max {
        return Err(format!(
            "Enter a number from {} to {}.",
            super::number_text(min),
            super::number_text(max)
        ));
    }
    if integer && value.fract() != 0. {
        return Err("Use a whole number.".into());
    }
    if let Some(step) = step.filter(|s| *s > 0.) {
        let steps = (value - min) / step;
        if (steps - steps.round()).abs() > 1e-9 {
            return Err(format!(
                "Use a step of {} from {}.",
                super::number_text(step),
                super::number_text(min)
            ));
        }
    }
    Ok(serde_json::json!(value).as_f64().map_or(Value::Null, |v| {
        if integer {
            serde_json::json!(v as i64)
        } else {
            serde_json::json!(v)
        }
    }))
}

/// The form's answers as Prefrontal takes them, from `entered`, one per
/// question of `form` in order; or why each question that can't be sent as
/// it stands can't, by question id. No form has no answers.
pub fn form_answers(
    form: Option<&Form>,
    entered: &[Entered],
) -> Result<serde_json::Map<String, Value>, HashMap<String, String>> {
    let Some(form) = form else {
        return Ok(serde_json::Map::new());
    };
    let mut answers = serde_json::Map::new();
    let mut wrong = HashMap::new();
    for (question, entered) in form.questions.iter().zip(entered) {
        match value_of(question, entered) {
            Ok(Some(value)) => {
                answers.insert(question.id.clone(), value);
            }
            Ok(None) => {}
            Err(reason) => {
                wrong.insert(question.id.clone(), reason);
            }
        }
    }
    if wrong.is_empty() {
        Ok(answers)
    } else {
        Err(wrong)
    }
}

// ---------------------------------------------------------------------------
// An agent's edit of an open form.

/// Where a question of the form as the agent now asks it takes its field
/// from, when the agent changed the form while the person was answering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carry {
    /// The question didn't change: it keeps the field of the question at
    /// this place in the form as it was, with what the person entered.
    Kept(usize),
    /// The question changed or is new: it starts at the agent's
    /// recommendation and is marked until answered. The person's own words
    /// under the same question as it was, at this place, move to it.
    Changed(Option<usize>),
}

/// For each question of `current`, the form as the agent now asks it, where
/// its field comes from: the form shown before (`before`), of whose fields
/// `held` are held. Each field is taken once: a second question naming a
/// field already taken finds it gone.
pub fn carry_over(before: Option<&Form>, held: usize, current: &Form) -> Vec<Carry> {
    current
        .questions
        .iter()
        .map(|question| {
            let same =
                before.and_then(|before| before.questions.iter().position(|q| q == question));
            if let Some(at) = same.filter(|at| *at < held) {
                return Carry::Kept(at);
            }
            Carry::Changed(
                before.and_then(|before| before.questions.iter().position(|q| q.id == question.id)),
            )
        })
        .collect()
}

/// Moves the person's own words from `was`, a question's field before the
/// agent changed it, into `into`, the changed question's field, when both
/// take own words; a single choice whose own words were picked keeps them
/// picked. Returns whether anything moved.
pub fn move_own_words(was: &Entered, into: &mut Entered) -> bool {
    let (words, picked_own) = match was {
        Entered::Choice(pick, own) => (own, *pick == Some(Pick::Own)),
        Entered::Choices(_, own) | Entered::Text(own) => (own, false),
        _ => return false,
    };
    if words.trim().is_empty() {
        return false;
    }
    let into = match into {
        Entered::Choice(pick, own) => {
            if picked_own {
                *pick = Some(Pick::Own);
            }
            own
        }
        Entered::Choices(_, own) | Entered::Text(own) => own,
        _ => return false,
    };
    *into = words.clone();
    true
}

// ---------------------------------------------------------------------------
// A send kept for a retry.

/// What a kept send says while it waits for the person: it may have arrived,
/// and sending again sends exactly it.
pub const MAY_HAVE_ARRIVED: &str = "The earlier send may still have arrived.";
pub const RETRY_DRAFT: &str =
    "The earlier send may still have arrived. Send again to retry this same draft.";
pub const RETRY_ANSWERS: &str =
    "The earlier send may still have arrived. Send again to retry these same answers.";

/// The control that lets the person edit a kept send instead, and what a
/// screen reader calls it.
pub const EDIT_INSTEAD: &str = "Edit instead";
pub const EDIT_INSTEAD_LABEL: &str = "Edit instead. The earlier send may still have arrived.";

/// What a screen reader calls a kept send's card, which sends it again, for
/// the dialog's field `field` ("answer").
pub fn retry_label(field: &str) -> String {
    format!("Retry sending your {field}")
}

/// What is said when an answer or a dismissal finds no link to Subconscious:
/// for one whose words are kept to send again, and for one that isn't kept.
pub const NO_LINK_KEPT: &str = "The send could not reach CortexKit. Your draft is kept.";
pub const NO_LINK: &str = crate::wire::reconnect::THERE_IS_NO_LINK;

const NOT_SENT: &str = "Your answer wasn\u{2019}t sent.";

/// What a question says when it is opened again after its answer wasn't
/// taken: the person closed it while the answer was on its way, and hears
/// of it only now.
pub fn not_sent(reason: &str) -> String {
    format!("{NOT_SENT} {reason}")
}

/// The reason in `failure`, what a dialog says after a send that wasn't
/// taken, without the sentence [`not_sent`] puts before it. The reason
/// decides whether the words are drawn as a warning or as an error.
pub fn reason(failure: &str) -> &str {
    failure
        .strip_prefix(NOT_SENT)
        .map_or(failure, str::trim_start)
}

/// The answer a kept send carries, an option's label or the person's own
/// words. The press on its card sends exactly it again, whatever was typed
/// since.
pub fn kept_answer(kept: Option<&PhotoSend>) -> Option<&str> {
    kept.and_then(|send| send.params["answer"].as_str())
}

/// Whether a press on the option `label` takes the place of the send that is
/// `kept`. The options stand beside a kept answer, and one that says something
/// else is a change of mind: the option goes, and the kept answer never again.
/// If the kept one did arrive, the question is answered, and this one is
/// refused. The option that was kept goes again as it was.
pub fn replaces_kept(kept: Option<&PhotoSend>, label: &str) -> bool {
    kept_answer(kept).is_some_and(|kept| kept.trim() != label.trim())
}

/// The question to the agent a send carries.
pub fn question_of(send: &PhotoSend) -> Option<&str> {
    send.params["requestText"].as_str()
}

/// When a question was first sent, as its send carries it: every later try
/// sends that time, which is the time Prefrontal gives its thread entry.
pub fn question_at(send: &PhotoSend) -> Option<i64> {
    send.params["atMs"].as_i64()
}

/// The form answers a kept send carries, which win over what the form's
/// fields hold.
pub fn kept_answers(kept: Option<&PhotoSend>) -> Option<serde_json::Map<String, Value>> {
    kept.and_then(|send| send.params["answers"].as_object())
        .cloned()
}

/// The request a send goes as: `kept`, unchanged, when a send is kept for a
/// retry; otherwise `params` as `op` with the `staged` photos, resuming each
/// unchanged file's upload from `uploads`.
pub fn ask_request(
    kept: Option<&PhotoSend>,
    staged: &[Staged],
    uploads: &[(Staged, Upload)],
    op: Op,
    params: Value,
) -> PhotoSend {
    if let Some(frozen) = kept {
        return frozen.clone();
    }
    let mut send = PhotoSend::new(op, params, staged.to_vec());
    for (file, progress) in send.files.iter().zip(&mut send.uploads) {
        if let Some((_, earlier)) = uploads
            .iter()
            .find(|(held, _)| std::sync::Arc::ptr_eq(&held.bytes, &file.bytes))
        {
            *progress = earlier.clone();
        }
    }
    send
}

/// What an answer that Prefrontal didn't take leaves kept: its uploads, for
/// a later send to resume, and the send itself (`kept`) when no answer came
/// back, so that only the person's next press sends it again. A question to
/// the agent stays in the thread instead ([`super::unsent`]). A retry that
/// never left cannot settle the previous send's outcome: only a Prefrontal
/// answer, or the person's choice to edit, releases it.
pub fn ask_failed(
    kept: &mut Option<PhotoSend>,
    uploads: &mut Vec<(Staged, Upload)>,
    send: PhotoSend,
    refused: &Refused,
) {
    *uploads = send
        .files
        .iter()
        .cloned()
        .zip(send.uploads.iter().cloned())
        .collect();
    let keep_frozen = refused.maybe_sent || (kept.is_some() && !refused.answered);
    *kept = keep_frozen.then_some(send);
}

/// What a send's reply does to the asks listed.
#[derive(Clone, Debug, PartialEq)]
pub enum Listed {
    /// The ask's thread is now this, which the reply to a question carries.
    Thread(Vec<ThreadEntry>),
    /// The ask leaves every list: answered, dismissed or over.
    Gone,
    Unchanged,
}

/// What a send's reply does to what is kept of the ask's drafts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drafts {
    /// A question was taken: its field's draft is done with.
    ClearField,
    /// This desktop's answer or dismissal was accepted.
    ForgetAsk,
    /// The ask ended elsewhere. Stop retrying, but keep the words the
    /// person wrote and the service did not accept.
    KeepWriting,
    /// Prefrontal didn't take it: [`ask_failed`] says what is kept of an
    /// answer, and a question stays in the thread ([`super::unsent`]).
    Failed,
}

/// What the reply `result` to a send does to the lists and to the drafts:
/// `question` for a question to the agent, which leaves the ask open.
pub fn settles(
    question: bool,
    result: &Result<Option<Vec<ThreadEntry>>, Refused>,
) -> (Listed, Drafts) {
    let listed = match result {
        Ok(Some(thread)) if question => Listed::Thread(thread.clone()),
        Ok(None) if question => Listed::Unchanged,
        Ok(_) => Listed::Gone,
        Err(refused) if refused.closed => Listed::Gone,
        _ => Listed::Unchanged,
    };
    let drafts = match result {
        Ok(_) if question => Drafts::ClearField,
        Ok(_) => Drafts::ForgetAsk,
        Err(refused) if refused.closed => Drafts::KeepWriting,
        Err(_) => Drafts::Failed,
    };
    (listed, drafts)
}

// ---------------------------------------------------------------------------
// How the dialog's sends stand.

/// What a form's Send answers says while they are on their way.
pub const SENDING: &str = "Sending\u{2026}";

/// What a screen reader calls a message box's send button while what it
/// sent is on its way.
pub const SENDING_ANSWER_LABEL: &str = "Sending answer";
pub const SENDING_QUESTION_LABEL: &str = "Sending question";

/// What a question the person takes back to edit goes into its field as:
/// `first`, the question sent, then `then`, what was written in the field
/// since, a blank line apart when both have words.
pub fn joined(first: &str, then: &str) -> String {
    match (first.trim().is_empty(), then.trim().is_empty()) {
        (true, _) => then.to_string(),
        (_, true) => first.to_string(),
        _ => format!("{first}\n\n{then}"),
    }
}

/// How the dialog's sends stand, which the dialog holds and the rules here
/// change as a send starts and its reply lands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exchange {
    /// Why the ask can no longer be answered here, once it left every list
    /// or Prefrontal said it is over.
    pub over: Option<String>,
    /// An action is on its way to Prefrontal.
    pub sending: bool,
    /// What is on its way is a question to the agent, not an answer, so the
    /// question's send button shows it rather than the answer's.
    pub sending_question: bool,
    /// Why the last send didn't go, or was turned away.
    pub failure: Option<String>,
    /// Why a form question's answer cannot be sent, by question id: from the
    /// app's own checks, or from Prefrontal's refusal.
    pub marked: HashMap<String, String>,
}

/// How a send's reply lands in the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Landed {
    /// Prefrontal took an answer or a dismissal: the dialog closes, and what
    /// was written in it is done with.
    Closes,
    /// Prefrontal took a question to the agent; the ask stays open.
    QuestionTaken,
    /// Prefrontal didn't take it: [`Exchange::turned_away`] shows why.
    TurnedAway(Refused),
}

/// Why Prefrontal turned a send away, as far as the dialog cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turned {
    /// The ask is over: the dialog says so and offers nothing more.
    pub over: bool,
    /// The ask changed after the person saw it: its current version shows.
    pub revised: bool,
}

impl Exchange {
    /// Whether the dialog can act: the ask still waits (`closed` for one
    /// that had closed before it opened), and nothing is on its way.
    pub fn can_act(&self, closed: bool) -> bool {
        self.over.is_none() && !closed && !self.sending
    }

    /// Whether the controls are drawn as usable ([`looks_live`]).
    pub fn looks_live(&self, closed: bool) -> bool {
        looks_live(
            self.over.is_some(),
            closed,
            self.sending,
            self.sending_question,
        )
    }

    /// A send starts: an answer or a dismissal when `closes`, else a
    /// question to the agent. What the last send said is gone.
    pub fn start(&mut self, closes: bool) {
        self.sending = true;
        self.sending_question = !closes;
        self.failure = None;
        self.marked.clear();
    }

    /// A question that wasn't taken goes again. What the last answer said
    /// stays: the question says how it stands in its own place.
    pub fn question_again(&mut self) {
        self.sending = true;
        self.sending_question = true;
    }

    /// The reply `result` to the send started with `closes` landed.
    pub fn landed(&mut self, result: Result<(), Refused>, closes: bool) -> Landed {
        self.sending = false;
        match result {
            Ok(()) if closes => Landed::Closes,
            Ok(()) => Landed::QuestionTaken,
            Err(refused) => Landed::TurnedAway(refused),
        }
    }

    /// Shows why Prefrontal turned a send away: an ask that is over says so;
    /// any other refusal is shown, with the form questions it marks.
    pub fn turned_away(&mut self, refused: Refused) -> Turned {
        let turned = Turned {
            over: refused.closed,
            revised: refused.revised,
        };
        if refused.closed {
            self.over = Some(refused.reason.clone());
        } else {
            self.failure = Some(refused.reason.clone());
        }
        self.marked = refused.questions.into_iter().collect();
        turned
    }

    /// The ask left every list while the dialog was open and nothing was on
    /// its way: it was answered or ended elsewhere, which `words` say. Returns
    /// whether the dialog now says so.
    pub fn left_lists(&mut self, words: &str) -> bool {
        if self.over.is_none() && !self.sending {
            self.over = Some(words.into());
            return true;
        }
        false
    }

    /// The form can't be sent as it stands: `wrong` marks each question
    /// that can't, with why.
    pub fn form_refused(&mut self, wrong: HashMap<String, String>) {
        self.marked = wrong;
        self.failure = Some(FIX_MARKED.into());
    }

    /// The person chose to edit a kept send rather than send it again: it
    /// may still have arrived, which the dialog goes on saying.
    pub fn editing_kept(&mut self) {
        self.failure = Some(MAY_HAVE_ARRIVED.into());
        self.marked.clear();
    }

    /// The person answered form question `id`: its mark goes.
    pub fn answered(&mut self, id: &str) {
        self.marked.remove(id);
    }
}

pub mod kept_form;

#[cfg(test)]
mod tests;
