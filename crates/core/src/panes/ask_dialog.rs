//! What the ask dialog shows a person reading an ask, without a window.
//!
//! An ask is a question one of the person's Alfonsos put to them. Its dialog
//! has a header (who asks, the question, when it was asked), then two
//! columns: on the left how to answer (numbered options, a field for an
//! answer in the person's own words, or a form of several questions), on the
//! right what the agent says about the ask (context, why it matters, scope,
//! what happens without an answer, attached files and links), the thread of
//! questions the person asked about it with the agent's replies, and a field
//! to ask more. A window too narrow for two columns stacks them, the answer
//! first. An ask that has already closed opens read only, with how it ended
//! in place of the ways to answer.
//!
//! The rules of what a reader sees are here: the sections and their
//! captions, each line's words, which marks show, how wide the columns are,
//! and every screen-reader label. A front end keeps what needs its own UI
//! framework: the elements and their look, the text fields and what is typed
//! in them, focus, keys, and the calls that send. What a send says, when
//! it may go, and what its reply does to the dialog are [`answer`]'s.

use crate::clock::Zone;
use serde_json::Value;

pub mod answer;
pub mod approval;
/// What the person was writing to a question when it closed.
pub mod closed_draft;
/// Names and quotes in the ask's writing fields.
pub mod composer;
pub mod file_news;
/// The person's unsent notes on the question's documents, which go with the
/// answer.
pub mod notes_with_answer;
pub mod photos;
/// Which files of the waiting asks are read before the person opens one.
pub mod read_ahead;
pub mod strip;
pub mod ticks;
pub mod unsent;

pub use ticks::Ticks;

use crate::model::{
    Agent, Ask, AskKind, AskOption, Attached, Attachment, Choice, Closing, Form, Question,
    QuestionKind, ThreadEntry, ago_phrase, left_phrase,
};
use crate::wire::artifacts::{self, Kind};

// ---------------------------------------------------------------------------
// How wide the dialog is, and its columns.

/// The narrowest a centred dialog may be made, in points.
pub const NARROWEST: f32 = 560.;
/// The widest a centred dialog may be made, in points.
pub const WIDEST: f32 = 2400.;
/// How far one press of the keys that widen or narrow a dialog moves it.
pub const WIDTH_STEP: f32 = 80.;

/// A shortcut that changes the width of a centred dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidthKey {
    /// Make the dialog wider.
    Widen,
    /// Make the dialog narrower.
    Narrow,
    /// Use the default width again.
    Reset,
}

impl WidthKey {
    /// Recognizes the width shortcuts when the platform shortcut modifier is held.
    pub fn from_key(key: &str, shortcut: bool, alt: bool) -> Option<Self> {
        if !shortcut || alt {
            return None;
        }
        match key {
            "=" | "+" => Some(Self::Widen),
            "-" => Some(Self::Narrow),
            "0" => Some(Self::Reset),
            _ => None,
        }
    }

    /// The new choice, stepping from the width actually drawn in the window.
    pub fn choice(self, drawn: f32) -> Option<f32> {
        match self {
            Self::Widen => Some(bounded(drawn + WIDTH_STEP)),
            Self::Narrow => Some(bounded(drawn - WIDTH_STEP)),
            Self::Reset => None,
        }
    }
}

/// A side of a centred dialog that the person can drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// The edge on the left.
    Left,
    /// The edge on the right.
    Right,
}

impl Edge {
    /// The width after the pointer travels `dx` points. Both edges move so the
    /// dialog stays centred.
    pub fn width(self, start: f32, dx: f32) -> f32 {
        let sign = if self == Self::Left { -1. } else { 1. };
        start + 2. * sign * dx
    }

    /// Records an edge press as a drag, or requests the default on a double click.
    pub fn drag(self, clicks: usize, x: f32, width: f32) -> Option<EdgeDrag> {
        (clicks < 2).then_some(EdgeDrag {
            edge: self,
            from_x: x,
            from: width,
        })
    }
}

/// Where an edge drag began and how wide the dialog was at the press.
#[derive(Clone, Copy, Debug)]
pub struct EdgeDrag {
    edge: Edge,
    from_x: f32,
    from: f32,
}

impl EdgeDrag {
    /// The width at the pointer's new horizontal position.
    pub fn width_at(self, x: f32) -> f32 {
        self.edge.width(self.from, x - self.from_x)
    }
}

/// Whether a width choice is still moving or is ready to remember.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidthChange {
    /// An intermediate width during a drag.
    Drag,
    /// The final width after an edge release, reset, or key press.
    Commit,
}

impl WidthChange {
    /// Only the final choice should be written to the settings file.
    pub fn saves(self) -> bool {
        self == Self::Commit
    }
}

/// Keeps a chosen width within the range a centred dialog supports.
pub fn bounded(width: f32) -> f32 {
    width.clamp(NARROWEST, WIDEST)
}

/// Fits a dialog's chosen width (`width`, or `default` until the person
/// chose one) inside a window `viewport` points wide, with 32 points on
/// either side.
pub fn width_in(width: Option<f32>, default: f32, viewport: f32) -> f32 {
    fit_centered(bounded(width.unwrap_or(default)), viewport)
}

/// Fits a centred surface that has already chosen its own width range.
pub fn fit_centered(width: f32, viewport: f32) -> f32 {
    width.min(viewport - 64.).max(320.)
}

/// The file, in Alfonso's configuration folder, that keeps how wide the
/// person made the ask dialog and how its columns share that width.
pub const LAYOUT_FILE: &str = "ask-dialog.json";

/// The width the dialog opens at until the person changes it.
pub const WIDTH: f32 = 980.;

/// The least and most of the columns' width the right one may take, so
/// neither column can be dragged out of sight.
pub const RIGHT_LEAST: f32 = 0.3;
pub const RIGHT_MOST: f32 = 0.75;

/// How far one press of the share keys moves the columns.
pub const SHARE_STEP: f32 = 0.05;

/// How wide the person made the ask dialog, and how its two columns share
/// that width, so a long attached document can be read at a comfortable
/// width. Each is none until the person changes it from its default.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AskLayout {
    /// The dialog's width in points.
    pub width: Option<f32>,
    /// The share of the columns' width the right column takes, from 0 to 1.
    pub right: Option<f32>,
    /// The width in points of an approval, which opens in a sheet of its
    /// own rather than the two columns. It is kept apart from `width`
    /// because an approval often carries code and is made wide to read it,
    /// which must not widen every ordinary ask. A file saved before it
    /// existed reads it as none.
    #[serde(default)]
    pub approval: Option<f32>,
}

impl AskLayout {
    /// The dialog's width in a window `viewport` points wide: the width
    /// chosen, kept 32 points in from each edge of the window.
    pub fn width_in(&self, viewport: f32) -> f32 {
        width_in(self.width, WIDTH, viewport)
    }

    /// The share of the columns' width the right one takes.
    pub fn right_share(&self) -> f32 {
        self.right.unwrap_or(0.5).clamp(RIGHT_LEAST, RIGHT_MOST)
    }

    /// This layout with the width set to `width`, kept within its bounds.
    pub fn with_width(self, width: f32) -> Self {
        AskLayout {
            width: Some(bounded(width)),
            ..self
        }
    }

    /// This layout with the right column's share set to `share`, kept
    /// within its bounds.
    pub fn with_right(self, share: f32) -> Self {
        AskLayout {
            right: Some(share.clamp(RIGHT_LEAST, RIGHT_MOST)),
            ..self
        }
    }

    /// This layout with the approval sheet's width set to `width`, kept
    /// within the bounds of every centred dialog.
    pub fn with_approval(self, width: f32) -> Self {
        AskLayout {
            approval: Some(bounded(width)),
            ..self
        }
    }

    /// The approval sheet's width in a window `viewport` points wide, for a
    /// sheet whose own width is `least`. Until the person chooses a width
    /// the sheet keeps its own. A chosen width is fitted to the window as
    /// the ask dialog's is ([`width_in`]), but never below `least`, so
    /// making the sheet narrower never squeezes it below how it was drawn
    /// before it could be resized.
    pub fn approval_width_in(&self, least: f32, viewport: f32) -> f32 {
        self.approval.map_or(least, |width| {
            width_in(Some(width), least, viewport).max(least)
        })
    }
}

/// The narrowest dialog that still holds two columns. How wide the dialog
/// is, and how its columns share that, the person sets ([`AskLayout`]).
pub const TWO_COLUMNS: f32 = 760.;

/// What the dialog's surface adds around its content: its padding of 16
/// points and its border of 1 point on each side.
pub const SURFACE: f32 = 34.;

/// The space between the two columns.
pub const BETWEEN: f32 = 20.;

/// The footer's height and the space above it.
pub const FOOTER: f32 = 56.;

/// Whether a dialog `width` points wide shows its answer and its details in
/// two columns side by side, rather than one column holding both.
pub fn two_columns(width: f32) -> bool {
    width >= TWO_COLUMNS
}

/// The two columns' widths in a dialog `width` points wide, sharing what is
/// left after the surface and the space between them as `layout` says.
pub fn column_widths(width: f32, layout: AskLayout) -> (f32, f32) {
    let columns = width - SURFACE - BETWEEN;
    let right = (columns * layout.right_share()).round();
    (columns - right, right)
}

/// How tall the columns may grow in a window `height` points high: what the
/// window leaves under the header and above the footer. They scroll within
/// it.
pub fn columns_height(height: f32) -> f32 {
    let tallest = (height * 0.86 - 110.).max(240.);
    (tallest - FOOTER).max(200.)
}

/// How far down the dialog, as a share of its height, the asking Alfonso's
/// wash behind the header has faded to the dialog's ground, before it is
/// drawn: below the header, with no column under it.
pub const WASH_BEFORE_DRAWN: f32 = 0.08;

/// Where the wash reaches the plain ground, halfway between the head's
/// bottom (measured from the surface top) and the padded columns. The
/// columns' scroll fades are drawn in the plain ground's colour.
pub fn wash_end(header_end: f32, height: f32) -> f32 {
    let end = header_end + 8.;
    (end / height.max(end)).clamp(0., 1.)
}

/// The standalone approval keeps the wash offset of its own sheet.
pub fn approval_wash_end(header_height: f32, height: f32) -> f32 {
    wash_end(17. + header_height, height)
}

// ---------------------------------------------------------------------------
// The header.

/// The asking Alfonso's name, or its id when the fleet doesn't know it.
pub fn asker_name(ask: &Ask, agent: Option<&Agent>) -> String {
    agent.map_or_else(|| ask.agent.clone(), |agent| agent.name.clone())
}

/// The header's words beside the asking Alfonso's creature: "Nova asks", or
/// "Nova asked" for an ask that has closed.
pub fn asker_line(name: &str, closed: bool) -> String {
    if closed {
        format!("{name} asked")
    } else {
        format!("{name} asks")
    }
}

/// The line under the question: when it was asked and, for an ask that
/// lapses, how long is left. An approval says so in its place. Empty for a
/// closed ask, whose dialog says when and how it closed instead.
pub fn asked_when(ask: &Ask, closed: bool, now: i64) -> String {
    match (ask.kind, ask.expires) {
        _ if closed => String::new(),
        (AskKind::Approval, Some(expires)) => {
            format!("Approval \u{b7} {}", left_phrase(expires, now))
        }
        (AskKind::Approval, None) => "Approval".to_string(),
        (AskKind::Ask, Some(expires)) => format!(
            "Asked {} \u{b7} {}",
            ago_phrase(now, ask.at),
            left_phrase(expires, now)
        ),
        (AskKind::Ask, None) => format!("Asked {}", ago_phrase(now, ask.at)),
    }
}

// ---------------------------------------------------------------------------
// The sections and their captions.

/// The caption over how to answer an ask that is not a form.
pub fn answer_caption(kind: AskKind) -> &'static str {
    if kind == AskKind::Approval {
        "Your decision"
    } else {
        "Your answer"
    }
}

/// The caption over a form's questions.
pub const FORM_CAPTION: &str = "Your answers";
/// The caption over the photos the person adds to a form's answers.
pub const FORM_PHOTOS_CAPTION: &str = "Photos with your answers";
/// The caption over an answer already given with photos, while the ask
/// still waits on the agent taking it.
pub const SAVED_ANSWER_CAPTION: &str = "Answer";
/// The caption over the files and links the agent attached.
pub const ATTACHMENTS_CAPTION: &str = "Attachments";
/// The caption over the thread of the person's questions about the ask and
/// the agent's replies.
pub const THREAD_CAPTION: &str = "Clarification";
/// The caption over how a closed ask ended.
pub const OUTCOME_CAPTION: &str = "Outcome";

/// The caption over the field for asking the asking Alfonso, named `name`,
/// a question about the ask.
pub fn question_caption(name: &str) -> String {
    format!("Ask {name} a question")
}

/// The line under the field for a question, so the person knows asking
/// isn't answering.
pub const QUESTION_NOTE: &str =
    "This asks for more information. It doesn\u{2019}t answer or close the ask.";

/// What the field for a question shows while empty.
pub const QUESTION_PLACEHOLDER: &str = "Ask for clarification";

/// Whether the dialog offers a field for asking the agent a question: an
/// ordinary ask that still waits on the person.
pub fn takes_questions(ask: &Ask, closed: bool, over: bool) -> bool {
    ask.kind == AskKind::Ask && !closed && !over
}

/// Whether the dialog offers a field for an answer in the person's own
/// words: an ordinary ask that is not a form. An approval offers only its
/// options.
pub fn takes_own_words(ask: &Ask) -> bool {
    ask.kind == AskKind::Ask && ask.form.is_none()
}

/// What the field for an answer in the person's own words shows while
/// empty: the only way to answer an ask with no options, and the other way
/// beside them.
pub fn own_words_placeholder(ask: &Ask) -> &'static str {
    if ask.options.is_empty() {
        "Type your answer"
    } else {
        "Or answer in your own words"
    }
}

/// One passage of what the agent says about its ask, in its own section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passage {
    /// A short name for the passage, unique within the dialog, for a front
    /// end's element ids.
    pub key: &'static str,
    /// The section's caption.
    pub caption: &'static str,
    /// The agent's words, as Markdown.
    pub text: String,
}

/// What the agent says about its ask, in the order the details column shows
/// it: context, why it matters, scope, and what happens if the person
/// doesn't answer, each only when the agent said it. A closed ask leaves out
/// the last, which no longer applies. While another Fonso has the ask
/// ([`Closing::WithFonso`]) it stays, and says who may not answer.
pub fn passages(ask: &Ask, closed: bool) -> Vec<Passage> {
    let mut passages = Vec::new();
    let mut passage = |key: &'static str, caption: &'static str, text: Option<&String>| {
        if let Some(text) = text.filter(|t| !t.trim().is_empty()) {
            passages.push(Passage {
                key,
                caption,
                text: text.clone(),
            });
        }
    };
    passage("context", "Context", ask.context.as_ref());
    passage("why", "Why it matters", ask.why.as_ref());
    passage("scope", "Scope", ask.scope.as_ref());
    if !closed {
        passage(
            "default",
            "If you don\u{2019}t answer",
            ask.default.as_ref(),
        );
    }
    passages
}

/// [`passages`] of an ask that another Fonso has. The sections are the same as for
/// the person's own, so none of them moves when that Fonso passes it on to them.
pub fn passages_with_fonso(ask: &Ask) -> Vec<Passage> {
    let mut passages = passages(ask, false);
    for passage in &mut passages {
        if passage.key == "default" {
            passage.caption = "If it isn\u{2019}t answered";
        }
    }
    passages
}

pub use crate::model::asks_differently;

/// Whether the ways to answer are drawn as usable: the ask still waits on
/// the person (it is not `over` and not `closed`), and no answer is on its
/// way. A question to the agent on its way (`sending_question`) leaves them
/// as they were: dimming the options for the fraction of a second it takes
/// made the dialog flash.
pub fn looks_live(over: bool, closed: bool, sending: bool, sending_question: bool) -> bool {
    !over && !closed && (!sending || sending_question)
}

// ---------------------------------------------------------------------------
// The footer.

/// What the footer says once a waiting ask left every list of asks while
/// its dialog was open.
pub const NO_LONGER_WAITING: &str = "This ask is no longer waiting: it was answered or ended.";

/// What the footer says once the asking Alfonso, `name`, changed the ask at
/// `at` while its dialog was open, adding that its changed form questions
/// are marked when `marked`. A dialog left open overnight names the day of
/// the change ([`crate::model::written_at`]), `now` telling today apart.
pub fn changed_note(name: &str, at: i64, marked: bool, now: i64, zone: Zone) -> String {
    let marked = if marked {
        " Its changed questions are marked."
    } else {
        ""
    };
    format!(
        "{name} changed this ask at {}.{marked}",
        crate::model::written_at(at, now, zone)
    )
}

/// What the footer says while an answer by a picked option is on its way.
pub const SENDING_ANSWER: &str = "Sending your answer\u{2026}";

/// The words, and the spoken label, of the control that dismisses an ask:
/// ends it with no answer. A first press arms it, and its words then ask
/// for the second.
pub fn dismiss_label(armed: bool) -> &'static str {
    if armed {
        "Press again to dismiss"
    } else {
        "Dismiss this ask"
    }
}

/// What resting the pointer on the dismiss control says.
pub const DISMISS_TIP: &str = "Ends the ask without an answer \u{b7} d, then again";

/// Whether the footer offers to dismiss `ask`: an ordinary ask whose ways
/// to answer are drawn as usable ([`looks_live`]).
pub fn offers_dismiss(ask: &Ask, looks_live: bool) -> bool {
    ask.kind == AskKind::Ask && looks_live
}

// ---------------------------------------------------------------------------
// Keeping a question for later.

/// The words and spoken label of the control that keeps a question for
/// later, both beside Dismiss and in the note step, where it sends.
pub const KEEP_FOR_LATER: &str = "Park for later";

/// What resting the pointer on Park for later says.
pub const KEEP_TIP: &str = "Parks the question to answer later, with an optional note \u{b7} k";
pub mod reopen;

/// What the foot's hint calls Return while the note has the keyboard.
pub const KEEP_HINT: &str = "Park";

/// The words and spoken label of the control that stops keeping a question
/// for later, and what resting the pointer on it says.
pub const STOP_KEEPING: &str = "Unpark";
pub const STOP_KEEPING_TIP: &str = "Counts the question as waiting on you again \u{b7} k";

/// The words and spoken label of the control that leaves the note step
/// without keeping the question.
pub const CANCEL_KEEPING: &str = "Cancel";

/// The caption over the note, and what a screen reader calls its field.
pub const KEEP_CAPTION: &str = "Park for later";
pub const KEEP_NOTE_LABEL: &str = "A note for later";

/// The line under the note, which says what keeping does: `name` is the
/// Alfonso that asked.
pub fn keep_help(name: &str) -> String {
    format!(
        "A note for later, if you want one. Parking it stops the reminders to {name}. The \
         question stays open, and you can still answer it."
    )
}

/// What the question's card says once the person keeps it for later, with
/// their note when they wrote one.
pub fn kept_line(kept: &crate::model::KeptForLater) -> String {
    match &kept.note {
        Some(note) => format!("Parked for later \u{b7} {note}"),
        None => "Parked for later".into(),
    }
}

/// Whether the footer offers to keep `ask` for later: an ordinary ask whose
/// ways to answer are drawn as usable, and that isn't kept already.
pub fn offers_keep(ask: &Ask, looks_live: bool) -> bool {
    offers_dismiss(ask, looks_live) && ask.kept.is_none()
}

/// Whether the footer offers to stop keeping `ask`: one the person kept.
pub fn offers_stop_keeping(ask: &Ask, looks_live: bool) -> bool {
    offers_dismiss(ask, looks_live) && ask.kept.is_some()
}

/// Whether the footer holds the button that sends a form's answers: a form
/// that still waits on the person.
pub fn offers_send_answers(ask: &Ask, closed: bool) -> bool {
    ask.form.is_some() && !closed
}

/// The words and spoken label of the button that sends a form's answers.
pub const SEND_ANSWERS: &str = "Send answers";

/// What that button says instead until the form's last question was in sight:
/// how many questions are still below the edge.
pub fn more_questions(left: usize) -> String {
    match left {
        1 => "1 more question".into(),
        left => format!("{left} more questions"),
    }
}

/// What resting the pointer on it says then.
pub const READ_ON_TIP: &str = "Read to the last question to send your answers";

/// What the form's keys do then, in the foot.
pub const NEXT_QUESTIONS: &str = "Next questions";

/// What resting the pointer on the button that sends a form's answers
/// says, with the keys for moving through the form. `mac` names the Command
/// key as macOS draws it; elsewhere the key is Ctrl.
pub fn send_answers_tip(mac: bool) -> String {
    let send = if mac {
        "\u{2318}\u{21b5}"
    } else {
        "Ctrl+Enter"
    };
    format!(
        "Send answers \u{b7} {send}. \u{2191}\u{2193} moves between questions, \
         \u{2190}\u{2192} between options, Space picks."
    )
}

type Hint = (&'static [&'static str], &'static str);

/// What in the ask takes Return and Esc, if anything.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FootFocus {
    Surface,
    Answer {
        ready: bool,
    },
    Question {
        ready: bool,
    },
    FormField,
    /// The note of a question being parked for later.
    KeepNote,
    Other,
}

/// The parts of the open ask that change which shortcuts work.
pub struct FootKeys<'a> {
    pub ask: &'a Ask,
    pub closed: bool,
    /// A press can send now: the ask still waits and nothing is on its way.
    pub can_answer: bool,
    /// The ways to answer are drawn as usable ([`looks_live`]), so their
    /// keys show. A question on its way to the agent leaves them drawn as
    /// they were, so it leaves their keys too, though for that moment a
    /// press of one sends nothing.
    pub looks_live: bool,
    pub armed: Option<answer::Armed>,
    pub can_go_back: bool,
    pub focus: FootFocus,
    pub expanded_files: bool,
    pub names_open: bool,
    pub note_escape: Option<&'static str>,
    pub note_writing: bool,
    /// The note step of keeping the question for later is open: Esc, from
    /// the note or from the dialog itself, leaves that step before it would
    /// close the dialog with the note written.
    pub keeping: bool,
    pub reading: Option<usize>,
    /// Which keys of the reader's find bar (Cmd+F, Ctrl+F) work in the file
    /// shown beside the ask: none when no file shows or it can't be searched.
    pub find: super::document::find::Hints,
}

/// The shortcuts shown in the foot, and what Esc does before closing the ask.
pub fn foot_keys(state: FootKeys<'_>) -> (Vec<Hint>, &'static str) {
    const NUMBERS: &[&str] = &["1", "1–2", "1–3", "1–4", "1–5", "1–6", "1–7", "1–8", "1–9"];
    const SEND_FORM: &[&str] = if cfg!(target_os = "macos") {
        &["⌘Return"]
    } else {
        &["Ctrl+Enter"]
    };
    let mut hints: Vec<Hint> = Vec::new();
    let surface = state.focus == FootFocus::Surface;
    let form = state.ask.form.is_some();
    if surface && state.looks_live && !form && !state.ask.options.is_empty() {
        let count = state.ask.options.len().min(NUMBERS.len());
        let words = if matches!(state.armed, Some(answer::Armed::Option(at)) if at < count) {
            "Pick or confirm"
        } else {
            "Pick an option"
        };
        hints.push((&NUMBERS[count - 1..count], words));
    }
    if !state.closed && !state.names_open {
        let enter = match state.focus {
            // Photos still being prepared don't take the keys away: the
            // hints stay as they are, and a press that has to wait for the
            // photos says so (`photos::Wait`).
            FootFocus::Answer { ready: true } if state.looks_live => Some("Send answer"),
            FootFocus::Question { ready: true } if state.can_answer => Some("Send question"),
            FootFocus::Surface if takes_own_words(state.ask) => Some("Go to answer"),
            FootFocus::KeepNote => Some(KEEP_HINT),
            _ => None,
        };
        if let Some(words) = enter {
            hints.push((&["Return"], words));
        }
        // While the note has the keyboard, Return keeps the question and the
        // form's own keys rest.
        if form && state.looks_live && !state.note_writing && state.focus != FootFocus::KeepNote {
            hints.push((SEND_FORM, SEND_ANSWERS));
        }
    }
    // The file beside the ask has no foot of its own, so the ask's foot says
    // how to step to the ask's other files, how to find in this one, and
    // what the find field's keys do once it is open.
    if surface && super::document::attachment_steps(state.ask, state.reading).is_some() {
        hints.push((&["←", "→"], OTHER_FILES));
    }
    hints.extend(state.find.find());
    hints.extend(state.find.field().into_iter().flatten());
    if state.can_go_back {
        hints.push((&crate::history::HISTORY_HINT.0[..1], "Back"));
    }
    // Keys reach the file's notes and its find field before the ask, so
    // while the find field has the keyboard Esc closes it first, unless a
    // note takes Esc before that.
    let escape = if state.find == super::document::find::Hints::Field {
        state
            .note_escape
            .unwrap_or(super::document::find::CLOSE_LABEL)
    } else if state.expanded_files {
        "Fold files"
    } else if state.names_open {
        "Close names"
    } else if state.focus == FootFocus::KeepNote || (state.keeping && surface) {
        CANCEL_KEEPING
    } else if matches!(
        state.focus,
        FootFocus::Answer { .. } | FootFocus::Question { .. } | FootFocus::FormField
    ) {
        "Leave field"
    } else if let Some(action) = state.note_escape {
        action
    } else if surface && state.reading.is_some() {
        super::document::BACK_TO_DETAILS
    } else {
        CLOSE
    };
    (hints, escape)
}

/// The hint in the dialog's foot, the bar of key hints along its bottom, for
/// the arrows while one of several attached files is open.
pub const OTHER_FILES: &str = "Other files";

/// The spoken label of the button that sends an answer in the person's own
/// words.
pub const SEND_ANSWER: &str = "Send answer";

/// The tip of that button, while `going` is what of the person's notes goes
/// with the answer.
pub fn send_answer_tip(going: crate::wire::notes::Waiting, key: &str) -> String {
    let send = notes_with_answer::with_notes("Send your answer", going);
    format!("{send} \u{b7} {key}")
}

/// The spoken label and the tip of the button that sends a question to the
/// agent.
pub const SEND_QUESTION: &str = "Send question";
pub fn send_question_tip(key: &str) -> String {
    format!("Send the question \u{b7} {key}. q reaches this field.")
}

// ---------------------------------------------------------------------------
// An ask's options.

/// The number key that picks option `index`, counted from 0, as its chip
/// shows it.
pub fn option_number(index: usize) -> String {
    (index + 1).to_string()
}

/// The option a number key picks, counted from 0: the digits 1 to 9.
pub fn option_by_key(key: &str) -> Option<usize> {
    match key.parse::<usize>() {
        Ok(digit @ 1..=9) if key.len() == 1 => Some(digit - 1),
        _ => None,
    }
}

/// What an answer that allows something says once a first press readied it.
pub const PRESS_AGAIN_TO_ALLOW: &str = "Press again to allow";

/// The note at the end of an option's row: a line asking for the second
/// press while a first press has `armed` it, else "Recommended" when the
/// agent recommends it, else none.
pub fn option_tag(option: &AskOption, armed: bool) -> Option<&'static str> {
    if armed {
        Some(if option.grant {
            PRESS_AGAIN_TO_ALLOW
        } else {
            "Press again to answer"
        })
    } else if option.rec {
        Some("Recommended")
    } else {
        None
    }
}

/// The quiet note at the end of an ask option's row: "Recommended" when the
/// agent recommends it. It does not change when a first press readies the
/// option, so the option's words wrap the same before and after the press.
pub fn option_note(option: &AskOption) -> Option<&'static str> {
    option.rec.then_some(RECOMMENDED)
}

/// What a readied option asks for: the second press.
pub fn readied_tag(option: &AskOption) -> &'static str {
    option_tag(option, true).expect("a readied option has a tag")
}

// ---------------------------------------------------------------------------
// A form.

/// What marks a form option the agent recommends.
pub const RECOMMENDED: &str = "Recommended";

/// The row after a choice question's options for an answer in the person's
/// own words: its spoken label, and what its field shows while empty.
pub const OWN_WORDS: &str = "Answer in your own words";

/// What a form question shows in place of a field when this app can't
/// answer its kind.
pub const UNANSWERABLE: &str = "This app can\u{2019}t answer this kind of question, so the \
                                agent\u{2019}s recommendation is used.";

/// The caption over the answers a form's earlier rounds were given.
pub const EARLIER_CAPTION: &str = "EARLIER ANSWERS";

/// What follows an earlier answer that took the agent's recommendation.
pub const EARLIER_RECOMMENDED: &str = "\u{b7} Recommended";

/// The note a form question carries once its Alfonso, `name`, changed it
/// while the dialog was open, until the person answers it.
pub fn changed_question(name: &str) -> String {
    format!("{name} changed this question.")
}

/// The option ids the agent recommends for `question`: one for a single
/// choice, any number for a multiple choice, none for another kind.
pub fn recommended_ids(question: &Question) -> Vec<String> {
    match &question.recommended {
        Some(Value::String(id)) => vec![id.clone()],
        Some(Value::Array(ids)) => ids
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

/// The option of `options` a single choice question starts at: the one the
/// agent recommends, when it is among them.
pub fn recommended_pick(question: &Question, options: &[Choice]) -> Option<String> {
    question
        .recommended
        .as_ref()
        .and_then(Value::as_str)
        .filter(|id| options.iter().any(|o| o.id == *id))
        .map(str::to_string)
}

/// The options of `options` a multiple choice question starts with: those
/// the agent recommends that are among them.
pub fn recommended_picks(question: &Question, options: &[Choice]) -> Vec<String> {
    question
        .recommended
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|id| options.iter().any(|o| o.id == *id))
        .map(str::to_string)
        .collect()
}

/// What a text or number question's field starts with: the agent's
/// recommendation, as a person writes it, or nothing.
pub fn recommended_text(question: &Question) -> String {
    let recommended = question.recommended.as_ref();
    match question.kind {
        QuestionKind::Number { .. } => recommended
            .and_then(Value::as_f64)
            .map(number_text)
            .unwrap_or_default(),
        _ => recommended.and_then(Value::as_str).unwrap_or("").into(),
    }
}

/// How many lines a question's text field shows: the fewest, and the most
/// it grows to as text is written. A long text question's field starts
/// three lines high; every other is one line.
pub fn field_lines(kind: &QuestionKind) -> (usize, usize) {
    match kind {
        QuestionKind::LongText => (3, 8),
        _ => (1, 1),
    }
}

/// The range a number question takes, in words beside its field: "5 to
/// 60", or "5 to 60, in steps of 5".
pub fn number_range(min: f64, max: f64, step: Option<f64>) -> String {
    match step {
        Some(step) => format!(
            "{} to {}, in steps of {}",
            number_text(min),
            number_text(max),
            number_text(step)
        ),
        None => format!("{} to {}", number_text(min), number_text(max)),
    }
}

/// A number as a person writes it: no decimals on a whole number.
pub fn number_text(value: f64) -> String {
    if value.fract() == 0. && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// An earlier round's answer in words: option labels for a choice. A choice
/// may also be answered in the person's own words, which Prefrontal stores as
/// `{"own": text}` in place of an option id; that reads as the text, quoted.
pub fn answered_text(question: &Question, value: &Value) -> String {
    let label = |id: &str, options: &[Choice]| {
        options
            .iter()
            .find(|o| o.id == id)
            .map_or_else(|| id.to_string(), |o| o.label.clone())
    };
    let choice = |value: &Value, options: &[Choice]| match value {
        Value::String(id) => Some(label(id, options)),
        Value::Object(own) => own
            .get("own")
            .and_then(Value::as_str)
            .map(|text| format!("\u{201c}{text}\u{201d}")),
        _ => None,
    };
    if let QuestionKind::Single(options) = &question.kind
        && let Some(text) = choice(value, options)
    {
        return text;
    }
    match (&question.kind, value) {
        (QuestionKind::Multi(options), Value::Array(ids)) => {
            let labels: Vec<String> = ids
                .iter()
                .filter_map(|value| choice(value, options))
                .collect();
            if labels.is_empty() {
                "None".into()
            } else {
                labels.join(", ")
            }
        }
        (
            QuestionKind::Number {
                unit: Some(unit), ..
            },
            Value::Number(n),
        ) => {
            format!("{} {unit}", number_text(n.as_f64().unwrap_or_default()))
        }
        (_, Value::String(text)) if text.is_empty() => "(empty)".into(),
        (_, Value::String(text)) => text.clone(),
        (_, other) => other.to_string(),
    }
}

/// One answer a form's earlier round was given: its question, with the
/// answer under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EarlierAnswer {
    /// The question's title, as asked.
    pub title: String,
    /// The answer in words ([`answered_text`]).
    pub answer: String,
    /// The person left the question out and Prefrontal took the agent's
    /// recommendation; the line then ends in [`EARLIER_RECOMMENDED`].
    pub recommended: bool,
}

/// The answers `form`'s earlier rounds were given, in their order.
pub fn earlier_answers(form: &Form) -> Vec<EarlierAnswer> {
    form.earlier
        .iter()
        .map(|(question, answered)| EarlierAnswer {
            title: question.title.clone(),
            answer: answered_text(question, &answered.value),
            recommended: answered.recommended,
        })
        .collect()
}

/// Which form question the up and down keys reach from `cursor` among
/// `count`: the next one down, or up with `down` false, stopping at either
/// end.
pub fn next_question(cursor: usize, count: usize, down: bool) -> usize {
    if count == 0 {
        return cursor;
    }
    if down {
        (cursor + 1).min(count - 1)
    } else {
        cursor.saturating_sub(1)
    }
}

/// Which row of a choice question with `options` options the left and
/// right keys reach from `at`: the next one right, or left with `right`
/// false, stopping at either end. The row for the person's own words comes
/// after the options. A question with no options has no rows to reach.
pub fn next_option(at: usize, options: usize, right: bool) -> usize {
    let rows = match options {
        0 => return at,
        options => options + 1,
    };
    if right {
        (at + 1).min(rows - 1)
    } else {
        at.saturating_sub(1)
    }
}

// ---------------------------------------------------------------------------
// The thread.

/// Where the dialog first opens, before the reader moves it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpeningPosition {
    /// Start at the top of the column.
    Top,
    /// Show this thread entry, by its index in the ask's thread.
    Entry(usize),
    /// Show the end of the thread.
    End,
}

/// Choose the opening from the thread as first drawn. `named` is the entry
/// identified by a chat card, if any, and `seen` is the timestamp this
/// computer last recorded. The front end keeps the resulting position and
/// clamps an entry to the end if there is not enough content below it.
pub fn opening_position(
    ask: &Ask,
    closed: bool,
    seen: Option<i64>,
    named: Option<usize>,
) -> OpeningPosition {
    // The question and facts must be the first thing the person reads
    // before making an approval decision, even when opened from chat.
    if ask.kind == AskKind::Approval || ask.vault.is_some() {
        return OpeningPosition::Top;
    }
    if let Some(at) = named.filter(|&at| at < ask.thread.len()) {
        return OpeningPosition::Entry(at);
    }
    if closed || ask.thread.is_empty() {
        return OpeningPosition::Top;
    }
    (0..ask.thread.len())
        .find(|&at| new_at(&ask.thread, at, closed, seen))
        .map_or(OpeningPosition::End, OpeningPosition::Entry)
}

/// The spoken labels for the controls pinned above a scrolled ask.
pub const OUT_OF_SIGHT: &str = "Out of sight above";
pub const BACK_TO_QUESTION: &str = "Back to the question";

/// The pinned question's first line, without the formatting marks.
pub fn question_first_line(question: &str) -> String {
    super::notices_panel::words_with_lines(question)
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// Whether `entry` of an ask's thread is the person's own, drawn on the
/// right as in a chat; the agent's stand on the left.
pub fn is_mine(entry: &ThreadEntry) -> bool {
    entry.who == "user"
}

/// Who wrote `entry`, as its bubble names them: "You", or the asking
/// Alfonso's `name`.
pub fn writer<'a>(entry: &ThreadEntry, name: &'a str) -> &'a str {
    if is_mine(entry) { YOU } else { name }
}

/// When `entry` was written, as its bubble says it: the time alone today,
/// with its day before that ([`crate::model::written_at`]). A thread has no
/// line naming each day, and an ask can wait for weeks, so a bare time
/// would not say which day each entry was written.
pub fn written_at(entry: &ThreadEntry, now: i64, zone: Zone) -> String {
    crate::model::written_at(entry.at_ms, now, zone)
}

/// Whether `entry` is marked new: an agent's reply written after the time
/// of the newest entry that was on screen when the ask was last open on
/// this computer (`seen`, none if it never was). A closed ask marks
/// nothing. This is the test of one entry by its time; [`new_at`] is the
/// whole rule for an entry in its thread.
pub fn is_new(entry: &ThreadEntry, closed: bool, seen: Option<i64>) -> bool {
    !closed && !is_mine(entry) && seen.is_none_or(|seen| entry.at_ms > seen)
}

/// Whether entry `at` of `thread` is marked new: [`is_new`], with nothing of
/// the person's own after it. A reply the person has written under is one
/// they have read, on this computer or another, so it loses its mark the
/// moment they send, and a question still on its way counts when the caller
/// puts it at the thread's end.
pub fn new_at(thread: &[ThreadEntry], at: usize, closed: bool, seen: Option<i64>) -> bool {
    is_new(&thread[at], closed, seen) && !thread[at + 1..].iter().any(is_mine)
}

/// The mark on a reply that is new to this computer.
pub const NEW: &str = "New";

/// What the person's own entries are called in their bubbles.
pub const YOU: &str = "You";

/// One entry of an ask's thread as its bubble shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadLine {
    /// The person's own, on the right.
    pub mine: bool,
    /// Who wrote it ([`writer`]).
    pub who: String,
    /// What they wrote, as Markdown.
    pub text: String,
    /// When ([`written_at`]).
    pub at: String,
    /// Marked [`NEW`] ([`new_at`]).
    pub new: bool,
    /// On the person's own entry, the ticks after its time and what they
    /// say ([`Ticks::said`]); none on the agent's.
    pub ticks: Option<(Ticks, String)>,
}

/// Entry `at` of `ask`'s thread as its bubble shows it, for an ask whose
/// Alfonso is called `name`. `seen` is the time of the newest entry on
/// screen when the ask was last open on this computer; `now` tells today's
/// entries from older ones ([`written_at`]).
pub fn thread_line(
    ask: &Ask,
    at: usize,
    name: &str,
    closed: bool,
    seen: Option<i64>,
    now: i64,
    zone: Zone,
) -> ThreadLine {
    let entry = &ask.thread[at];
    ThreadLine {
        mine: is_mine(entry),
        who: writer(entry, name).to_string(),
        text: entry.text.clone(),
        at: written_at(entry, now, zone),
        new: new_at(&ask.thread, at, closed, seen),
        ticks: ticks::of(entry).map(|ticks| (ticks, ticks.said(name, now, zone))),
    }
}

/// The person's question on its way, `words`, sent at `sent_ms`, as its
/// bubble shows it after the thread until the thread holds it: with the time
/// it was sent and one tick.
pub fn sending_line(words: &str, sent_ms: i64, name: &str, now: i64, zone: Zone) -> ThreadLine {
    ThreadLine {
        mine: true,
        who: YOU.into(),
        text: words.into(),
        at: crate::model::written_at(sent_ms, now, zone),
        new: false,
        ticks: Some((Ticks::Sending, Ticks::Sending.said(name, now, zone))),
    }
}

/// The person's question `words`, first sent at `sent_ms`, that Prefrontal
/// hasn't taken, as its bubble shows it: with the time it was first sent and
/// no ticks. A line under the bubble says how it stands
/// ([`unsent::Unsent::line`]).
pub fn unsent_line(words: &str, sent_ms: i64, name: &str, now: i64, zone: Zone) -> ThreadLine {
    ThreadLine {
        ticks: None,
        ..sending_line(words, sent_ms, name, now, zone)
    }
}

/// The person's question Prefrontal recorded, `words`, sent at `sent_ms`,
/// as its bubble shows it after the thread until the thread holds it: with
/// the time it was sent and the green tick of a question Prefrontal holds.
pub fn recorded_line(words: &str, sent_ms: i64, name: &str, now: i64, zone: Zone) -> ThreadLine {
    ThreadLine {
        ticks: Some((Ticks::Sent, Ticks::Sent.said(name, now, zone))),
        ..sending_line(words, sent_ms, name, now, zone)
    }
}

/// `ask`'s thread in order, oldest first, as its bubbles show it
/// ([`thread_line`]).
pub fn thread(
    ask: &Ask,
    name: &str,
    closed: bool,
    seen: Option<i64>,
    now: i64,
    zone: Zone,
) -> Vec<ThreadLine> {
    (0..ask.thread.len())
        .map(|at| thread_line(ask, at, name, closed, seen, now, zone))
        .collect()
}

// ---------------------------------------------------------------------------
// Attachments.

/// A file attachment's type and size, in the words the Artifacts list uses:
/// "Markdown · 28 KB" rather than "text/markdown". Without a type, the
/// title's extension decides it, as it does for an artifact.
pub fn file_detail(mime: Option<&str>, bytes: Option<u64>, title: &str) -> String {
    let kind = artifacts::kind_for("file", mime.unwrap_or_default(), title);
    artifacts::kind_detail(kind, bytes)
}

/// What a link attachment is called: the agent's title, unless that is
/// empty or only a number, as agents title issue links ("5"). Then a GitHub
/// issue or pull request reads as its repository and number
/// ("order-emails #5"), and any other link as its address.
pub fn link_title(title: &str, url: &str) -> String {
    let title = title.trim();
    if !title.is_empty() && !title.chars().all(|c| c.is_ascii_digit() || c == '#') {
        return title.to_string();
    }
    let address = url
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    let parts: Vec<&str> = address.trim_end_matches('/').split('/').collect();
    match parts.as_slice() {
        ["github.com", _owner, repo, "issues" | "pull", number, ..]
            if number.chars().all(|c| c.is_ascii_digit()) =>
        {
            format!("{repo} #{number}")
        }
        _ => address.to_string(),
    }
}

const REVISED: &str = "Revised";

/// The mark on a file the agent replaced since it first attached it:
/// "Revised", or "Revised since you opened it" when the version this
/// computer last opened (`last_opened`, by its artifact id) is one of the
/// file's earlier versions. Only a recorded earlier version counts as an
/// unseen revision; an unrelated file previously at the same attachment
/// place does not. None for a link, or a file never replaced.
pub fn revision_mark(attachment: &Attachment, last_opened: Option<&str>) -> Option<&'static str> {
    let Attached::File {
        artifact, earlier, ..
    } = &attachment.what
    else {
        return None;
    };
    if earlier.is_empty() {
        return None;
    }
    let unseen = last_opened
        .is_some_and(|last| last != artifact && earlier.iter().any(|v| v.artifact == last));
    Some(if unseen {
        "Revised since you opened it"
    } else {
        REVISED
    })
}

/// The mark [`revision_mark`] gives a file whose newest version this
/// computer has not opened, which stands out from a plain "Revised".
pub fn revision_unseen(mark: &str) -> bool {
    mark != REVISED
}

/// One attachment as its row in the details shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentRow {
    /// What kind of file or link it is, for its tile.
    pub kind: Kind,
    /// Its name: the agent's title, a link's name ([`link_title`]), or a
    /// file's type when the agent gave it no title.
    pub title: String,
    /// The line under the name: a file's type and size ([`file_detail`]),
    /// or a link's address, with the current version’s date when available.
    pub detail: String,
    /// A replaced file's mark ([`revision_mark`]).
    pub revised: Option<&'static str>,
    /// A link's address, which a press opens in the browser. None for a
    /// file, which a press shows beside the question.
    pub link: Option<String>,
    /// What a screen reader says for the row: for a file, that a press
    /// shows it, with its mark.
    pub label: String,
}

/// What a screen reader says for a file attachment's row, which a press
/// shows beside the question: its title, with its revision mark `revised`.
pub fn attachment_label(attachment: &Attachment, revised: Option<&str>) -> String {
    match revised {
        Some(mark) => format!("Show {} · {mark}", attachment.title),
        None => format!("Show {}", attachment.title),
    }
}

/// `attachment`'s row. `last_opened` is the artifact id of the version of
/// it this computer last opened, if any.
pub fn attachment_row(
    attachment: &Attachment,
    last_opened: Option<&str>,
    zone: Zone,
) -> AttachmentRow {
    let revised = revision_mark(attachment, last_opened);
    let (kind, detail) = match &attachment.what {
        Attached::File { mime, bytes, .. } => (
            artifacts::kind_for(
                "file",
                mime.as_deref().unwrap_or_default(),
                &attachment.title,
            ),
            file_detail(mime.as_deref(), *bytes, &attachment.title),
        ),
        Attached::Link { url, .. } => (
            Kind::Link,
            url.trim_start_matches("https://")
                .trim_start_matches("http://")
                .to_string(),
        ),
    };
    let title = match &attachment.what {
        Attached::Link { url, .. } => link_title(&attachment.title, url),
        Attached::File { .. } if attachment.title.trim().is_empty() => detail.clone(),
        Attached::File { .. } => attachment.title.clone(),
    };
    let (link, label) = match &attachment.what {
        Attached::Link { url, .. } => (Some(url.clone()), title.clone()),
        Attached::File { .. } => (None, attachment_label(attachment, revised)),
    };
    // Editing a question does not change when a file was attached. Never
    // substitute the question's timestamp or the previous file's date.
    let at = match &attachment.what {
        Attached::File { attached_at_ms, .. } | Attached::Link { attached_at_ms, .. } => {
            *attached_at_ms
        }
    };
    let (detail, label) = if let Some(date) = at.and_then(|ms| zone.at(ms)) {
        let when = date.format("%-d %b %Y, %H:%M");
        let detail = if link.is_some() {
            format!("{when} · {detail}")
        } else {
            format!("{detail} · {when}")
        };
        (detail, format!("{label} · Attached {when}"))
    } else {
        (detail, label)
    };
    AttachmentRow {
        kind,
        title,
        detail,
        revised,
        link,
        label,
    }
}

// ---------------------------------------------------------------------------
// A closed ask.

/// What a closed ask's dialog says while the rest of the ask is read, when
/// it couldn't be, and when prefrontal no longer keeps it.
pub const READING_REST: &str = "Reading the rest of this ask\u{2026}";
pub const UNREAD: &str = "Couldn\u{2019}t read the rest of this ask: ";
pub const PRUNED: &str = concat!(
    crate::module_name!(PREFRONTAL),
    " keeps closed asks for 30 days, so only what the list says is shown."
);

/// What a closed ask's dialog says when the rest of it couldn't be read
/// because the app has no connection to read it through.
pub fn unread_without_link() -> String {
    format!("{UNREAD}{}.", crate::wire::reconnect::NO_LINK_REASON)
}

/// How a closed ask ended, by the mark its outcome's first line carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutcomeMark {
    /// The person answered: a check in the asking Alfonso's colour.
    Answered,
    /// The person dismissed it: a cross.
    Dismissed,
    /// It was cancelled before the person answered: a cross.
    Cancelled,
    /// Its time ran out and the agent went ahead, or another Fonso still has it: a
    /// clock.
    Proceeded,
}

/// One line of a closed ask's outcome after its first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutcomeLine {
    /// Something the person recorded, or the agent went ahead with, under
    /// a small label. `key` is unique within the outcome, for a front end's
    /// element ids.
    Labelled {
        key: String,
        label: String,
        text: String,
    },
    /// A quiet sentence about how it stands.
    Quiet { key: &'static str, text: String },
    /// The photos the person sent with the answer, drawn as their pictures.
    Photos,
}

/// How a closed ask ended, as the Alfonso phone app shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub mark: OutcomeMark,
    /// The first line: the outcome and how long ago, "Answered · 3d".
    pub head: String,
    pub lines: Vec<OutcomeLine>,
}

/// How `ask` ended by `closing`, at `now`: the outcome and when, then what
/// the person recorded (the answer, each form question's answer with its
/// question, or a dismissal's note), or what happened instead, with an
/// answer's photos and whether the agent has the answer yet.
///
/// An ask that another Fonso had when it ended names that Fonso.
pub fn outcome(ask: &Ask, closing: &Closing, now: i64) -> Outcome {
    let fonso = ask.recipient.as_ref();
    let (mark, head, at) = match closing {
        Closing::Answered { at, .. } => (OutcomeMark::Answered, "Answered", *at),
        Closing::WithFonso => (OutcomeMark::Proceeded, "Waits for an answer", 0),
        Closing::Dismissed { at, .. } => (OutcomeMark::Dismissed, "Dismissed", *at),
        Closing::Cancelled { at, .. } => (OutcomeMark::Cancelled, "Cancelled", *at),
        Closing::Proceeded { at, .. } => {
            (OutcomeMark::Proceeded, "Proceeded without an answer", *at)
        }
    };
    let head = match (closing, fonso) {
        (Closing::Answered { .. }, Some(fonso)) => fonso.answered(sentences::Language::English),
        (Closing::WithFonso, Some(fonso)) => fonso.waits(sentences::Language::English),
        _ => head.to_owned(),
    };
    let labelled = |key: &str, label: &str, text: &str| OutcomeLine::Labelled {
        key: key.to_string(),
        label: label.to_string(),
        text: text.to_string(),
    };
    let mut lines = Vec::new();
    match closing {
        Closing::Answered { delivered, .. } => {
            match ask.form.as_ref().filter(|form| !form.earlier.is_empty()) {
                // A form's answers stay with their questions.
                Some(form) => {
                    for (question, answered) in &form.earlier {
                        let mut text = answered_text(question, &answered.value);
                        if answered.recommended {
                            text.push_str(" (the recommendation, left as it was)");
                        }
                        lines.push(labelled(&question.id, &question.title, &text));
                    }
                }
                None => lines.extend(
                    ask.answer
                        .as_deref()
                        .map(|answer| labelled("answer", "Answer", answer)),
                ),
            }
            if !ask.answer_attachments.is_empty() {
                lines.push(OutcomeLine::Photos);
            }
            if !delivered {
                lines.push(OutcomeLine::Quiet {
                    key: "delivering",
                    text: "Delivering to the Fonso.".into(),
                });
            }
        }
        Closing::Dismissed { note, .. } => {
            lines.extend(note.as_deref().map(|note| labelled("note", "Note", note)));
        }
        Closing::Cancelled { cause, .. } => lines.push(OutcomeLine::Quiet {
            key: "cancelled",
            text: {
                let answered = fonso.map_or("you answered".into(), |fonso| {
                    fonso.answered(sentences::Language::English)
                });
                match cause.as_deref() {
                    Some("execution_completed") => {
                        format!("The work it was for ended before {answered}.")
                    }
                    _ => format!("It was cancelled before {answered}."),
                }
            },
        }),
        Closing::WithFonso => {}
        Closing::Proceeded { with, .. } => {
            lines.extend(
                with.as_deref()
                    .map(|with| labelled("default", "Went ahead with", with)),
            );
        }
    }
    Outcome {
        mark,
        // A row made before the ask's own read lands knows no time (0), and
        // an age counted from 1970 would say thousands of days.
        head: if at > 0 {
            format!("{head} \u{b7} {}", ago_phrase(now, at))
        } else {
            head
        },
        lines,
    }
}

/// The spoken label of the button in a dialog's corner that closes it.
pub const CLOSE: &str = "Close";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_width_a_long_reading_asks_for_gives_way_in_a_narrow_window() {
        use crate::panes::words::{Body, Words};
        let line = "Text that keeps going until the line no longer fits on a compact card. ";
        let long = Body::Text(Words::whole(format!(
            "{}\n{}",
            line.repeat(3),
            "More.\n".repeat(59)
        )));
        let width = long.preferred_width();
        assert_eq!(fit_centered(width, 900.), 720.);
        assert_eq!(fit_centered(width, 640.), 576.);
    }

    fn an_ask() -> Ask {
        let model = crate::model::Model::sample(0);
        let ask = model.asks.iter().find(|q| q.kind == AskKind::Ask);
        ask.expect("the sample has an ask").clone()
    }

    fn keys_for(ask: &Ask) -> FootKeys<'_> {
        FootKeys {
            ask,
            closed: false,
            can_answer: true,
            looks_live: true,
            armed: None,
            can_go_back: true,
            focus: FootFocus::Surface,
            expanded_files: false,
            names_open: false,
            note_escape: None,
            note_writing: false,
            keeping: false,
            reading: None,
            find: crate::panes::document::find::Hints::Unavailable,
        }
    }

    /// While the person writes the note to keep a question with, Return
    /// keeps it and Esc leaves the note step, from the note or from the
    /// dialog itself; the form's send chord rests. In another field, Esc
    /// still leaves that field.
    #[test]
    fn the_note_step_takes_return_and_esc() {
        let ask = an_ask();
        let words = |keys: FootKeys<'_>| {
            let (hints, escape) = foot_keys(keys);
            (hints.iter().map(|hint| hint.1).collect::<Vec<_>>(), escape)
        };
        let (hints, escape) = words(FootKeys {
            focus: FootFocus::KeepNote,
            keeping: true,
            ..keys_for(&ask)
        });
        assert!(hints.contains(&KEEP_HINT), "{hints:?}");
        assert!(!hints.contains(&"Pick an option"), "{hints:?}");
        assert_eq!(escape, CANCEL_KEEPING);
        let (_, escape) = words(FootKeys {
            keeping: true,
            ..keys_for(&ask)
        });
        assert_eq!(escape, CANCEL_KEEPING);
        let (_, escape) = words(FootKeys {
            focus: FootFocus::Answer { ready: false },
            keeping: true,
            ..keys_for(&ask)
        });
        assert_eq!(escape, "Leave field");
        assert_eq!(words(keys_for(&ask)).1, CLOSE);
    }

    #[test]
    fn ask_foot_offers_find_in_the_file_beside_it_and_closes_find_first() {
        use crate::panes::document::find::{CLOSE_LABEL, Hints};
        let ask = an_ask();
        let words = |keys: FootKeys<'_>| {
            let (hints, escape) = foot_keys(keys);
            (hints.iter().map(|hint| hint.1).collect::<Vec<_>>(), escape)
        };
        let reading = |find| FootKeys {
            reading: Some(0),
            find,
            ..keys_for(&ask)
        };
        // A picture or a comparison beside the ask can't be searched.
        assert!(!words(reading(Hints::Unavailable)).0.contains(&"Find"));
        let (hints, escape) = words(reading(Hints::Reader));
        assert!(hints.contains(&"Find"));
        assert_eq!(escape, crate::panes::document::BACK_TO_DETAILS);
        let open = || FootKeys {
            focus: FootFocus::Other,
            ..reading(Hints::Field)
        };
        let (hints, escape) = words(open());
        assert!(hints.contains(&"Next") && hints.contains(&"Previous"));
        assert!(!hints.contains(&"Find"));
        assert_eq!(escape, CLOSE_LABEL);
        // An open note takes Esc before the find field does.
        let (_, escape) = words(FootKeys {
            note_escape: Some("Keep draft"),
            note_writing: true,
            ..open()
        });
        assert_eq!(escape, "Keep draft");
    }

    #[test]
    fn ask_foot_keys_follow_options_arming_and_answer_availability() {
        let mut ask = an_ask();
        ask.form = None;
        ask.options.resize(4, ask.options[0].clone());
        let back = (&crate::history::HISTORY_HINT.0[..1], "Back");
        let own = (&["Return"][..], "Go to answer");
        for (armed, number_words) in [
            (None, "Pick an option"),
            (Some(answer::Armed::Option(0)), "Pick or confirm"),
            (Some(answer::Armed::Dismiss), "Pick an option"),
        ] {
            assert_eq!(
                foot_keys(FootKeys {
                    armed,
                    ..keys_for(&ask)
                }),
                (vec![(&["1–4"][..], number_words), own, back], CLOSE),
            );
        }
        // An answer on its way and a finished ask can still reach an unsent
        // field, but the numbers can't answer them.
        assert_eq!(
            foot_keys(FootKeys {
                can_answer: false,
                looks_live: false,
                ..keys_for(&ask)
            }),
            (vec![own, back], CLOSE),
        );
        assert_eq!(
            foot_keys(FootKeys {
                closed: true,
                can_answer: false,
                looks_live: false,
                ..keys_for(&ask)
            }),
            (vec![back], CLOSE),
        );
        // A question to the agent on its way leaves the options drawn as
        // they were, and their numbers in the foot with them.
        assert_eq!(
            foot_keys(FootKeys {
                can_answer: false,
                ..keys_for(&ask)
            }),
            (vec![(&["1–4"][..], "Pick an option"), own, back], CLOSE),
        );
        ask.options.clear();
        assert_eq!(foot_keys(keys_for(&ask)), (vec![own, back], CLOSE));
    }

    #[test]
    fn ask_foot_forms_hint_the_send_chord_only_while_it_works() {
        let mut ask = an_ask();
        ask.form = Some(Form {
            revision: 1,
            questions: Vec::new(),
            earlier: Vec::new(),
        });
        let key = if cfg!(target_os = "macos") {
            "⌘Return"
        } else {
            "Ctrl+Enter"
        };
        let back = (&crate::history::HISTORY_HINT.0[..1], "Back");
        assert_eq!(
            foot_keys(keys_for(&ask)).0,
            vec![(&[key][..], SEND_ANSWERS), back]
        );
        assert_eq!(
            foot_keys(FootKeys {
                focus: FootFocus::FormField,
                ..keys_for(&ask)
            }),
            (vec![(&[key][..], SEND_ANSWERS), back], "Leave field"),
        );
        assert_eq!(
            foot_keys(FootKeys {
                can_answer: false,
                looks_live: false,
                ..keys_for(&ask)
            })
            .0,
            vec![back]
        );
        // A question on its way keeps the chord, as it keeps the button
        // drawn, but Return in its emptied box has nothing to send, and
        // what is written there meanwhile waits until the first has gone.
        let question = FootKeys {
            can_answer: false,
            focus: FootFocus::Question { ready: true },
            ..keys_for(&ask)
        };
        assert_eq!(
            foot_keys(question).0,
            vec![(&[key][..], SEND_ANSWERS), back]
        );
    }

    #[test]
    fn ask_foot_escape_names_the_first_layer_to_give_way() {
        let ask = an_ask();
        let with_document = || FootKeys {
            reading: Some(0),
            ..keys_for(&ask)
        };
        assert_eq!(
            foot_keys(with_document()).1,
            super::super::document::BACK_TO_DETAILS
        );
        let with_note = || FootKeys {
            note_escape: Some("Keep draft"),
            note_writing: true,
            ..with_document()
        };
        assert_eq!(foot_keys(with_note()).1, "Keep draft");
        let with_field = || FootKeys {
            focus: FootFocus::Question { ready: true },
            ..with_note()
        };
        assert_eq!(foot_keys(with_field()).1, "Leave field");
        assert_eq!(
            foot_keys(FootKeys {
                names_open: true,
                ..with_field()
            })
            .1,
            "Close names"
        );
        assert_eq!(
            foot_keys(FootKeys {
                expanded_files: true,
                names_open: true,
                ..with_field()
            })
            .1,
            "Fold files",
        );
        assert_eq!(
            foot_keys(FootKeys {
                focus: FootFocus::Answer { ready: true },
                can_go_back: false,
                ..keys_for(&ask)
            }),
            (vec![(&["Return"][..], "Send answer")], "Leave field"),
        );
    }

    fn with_conversation() -> Ask {
        let mut ask = an_ask();
        ask.thread = [("agent", 10), ("user", 20), ("agent", 30), ("agent", 40)]
            .into_iter()
            .map(|(who, at_ms)| ThreadEntry {
                who: who.into(),
                text: format!("{who} at {at_ms}"),
                at_ms,
                attachments: Vec::new(),
                delivered_ms: None,
            })
            .collect();
        ask
    }

    #[test]
    fn an_ask_opens_at_the_first_new_reply_or_the_end_when_all_are_seen() {
        let ask = with_conversation();
        let open = |seen| opening_position(&ask, false, seen, None);
        // The person wrote under the first reply, so it is not new even on
        // a computer that never opened the ask.
        assert_eq!(open(None), OpeningPosition::Entry(2));
        assert_eq!(open(Some(10)), OpeningPosition::Entry(2));
        assert_eq!(open(Some(40)), OpeningPosition::End);
    }

    #[test]
    fn an_empty_thread_and_a_closed_record_open_at_the_top() {
        let mut ask = with_conversation();
        assert_eq!(
            opening_position(&ask, true, None, None),
            OpeningPosition::Top
        );
        ask.thread.clear();
        assert_eq!(
            opening_position(&ask, false, None, None),
            OpeningPosition::Top
        );
    }

    #[test]
    fn a_named_entry_wins_over_a_new_reply_and_closed_status() {
        let ask = with_conversation();
        for closed in [false, true] {
            assert_eq!(
                opening_position(&ask, closed, None, Some(3)),
                OpeningPosition::Entry(3)
            );
        }
        // An entry the thread does not have names nothing: the ask opens at
        // its first new reply, the one after the person's last words.
        assert_eq!(
            opening_position(&ask, false, None, Some(4)),
            OpeningPosition::Entry(2)
        );
    }

    #[test]
    fn approval_and_vault_cards_start_at_the_top_even_with_a_named_entry() {
        let mut ask = with_conversation();
        ask.kind = AskKind::Approval;
        assert_eq!(
            opening_position(&ask, false, None, Some(3)),
            OpeningPosition::Top
        );
        ask.kind = AskKind::Ask;
        ask.vault = Some(crate::vault_view::VaultView {
            kind: crate::vault_view::VaultKind::SecretUse,
            header: None,
            deadline_ms: None,
            items: Vec::new(),
            flow_version: None,
            problem: None,
        });
        assert_eq!(
            opening_position(&ask, false, None, Some(3)),
            OpeningPosition::Top
        );
    }

    #[test]
    fn the_pinned_question_is_its_first_line_without_markdown() {
        assert_eq!(
            question_first_line(
                "# Send **this** [map](https://example.com) as `PDF`?\nNot this line."
            ),
            "Send this map as PDF?"
        );
    }

    /// How an ask that another Fonso had reads in the dialog, from Agent
    /// Coordination's recordings.
    #[test]
    fn an_ask_that_another_fonso_had_names_that_fonso() {
        let read = |name: &str| {
            let dir = concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/ask-recipient-v1"
            );
            let file = std::fs::read(std::path::Path::new(dir).join(name)).unwrap();
            let sample: Value = serde_json::from_slice(&file).unwrap();
            let body = serde_json::to_vec(&sample["reply"]).unwrap();
            crate::wire::asks::closed(&body).unwrap().unwrap()
        };
        let said = |name| {
            let (ask, closing) = read(name);
            let outcome = outcome(&ask, &closing, 2000 + 3 * 60_000);
            let lines = outcome.lines.into_iter().map(|line| match line {
                OutcomeLine::Labelled { text, .. } | OutcomeLine::Quiet { text, .. } => text,
                OutcomeLine::Photos => "photos".into(),
            });
            (outcome.head, lines.collect::<Vec<_>>())
        };
        let (head, lines) = said("get-answered.json");
        assert!(head.starts_with("Ada answered \u{b7} "), "{head}");
        assert_eq!(lines, ["Continue", "Delivering to the Fonso."]);
        let (head, lines) = said("get-ended.json");
        assert!(head.starts_with("Cancelled \u{b7} "), "{head}");
        assert_eq!(lines, ["It was cancelled before Ada answered."]);

        // While Ada has it, every section stands that the person's own has, so that
        // nothing moves if it becomes theirs.
        let (mut ask, closing) = read("get-open.json");
        assert_eq!(closing, Closing::WithFonso);
        ask.default = Some("Wait".into());
        let keys = |passages: Vec<Passage>| passages.into_iter().map(|one| one.key);
        assert!(keys(passages_with_fonso(&ask)).eq(keys(passages(&ask, false))));
        let last = passages_with_fonso(&ask).pop().unwrap();
        assert_eq!(last.caption, "If it isn\u{2019}t answered");
    }

    /// The outcome's first line says how long ago, except for a closing
    /// with no known time, which says only how it ended.
    #[test]
    fn an_outcome_with_no_known_time_names_no_age() {
        let ask = an_ask();
        let head = |at| {
            let closing = Closing::Answered {
                at,
                delivered: true,
            };
            outcome(&ask, &closing, 3 * 86_400_000).head
        };
        assert_eq!(head(86_400_000), "Answered \u{b7} 2d ago");
        assert_eq!(head(0), "Answered");
    }

    #[test]
    fn only_an_ordinary_ask_that_is_still_waiting_takes_questions() {
        let mut ask = an_ask();
        assert!(takes_questions(&ask, false, false));
        assert!(!takes_questions(&ask, true, false));
        assert!(!takes_questions(&ask, false, true));
        ask.kind = AskKind::Approval;
        assert!(!takes_questions(&ask, false, false));
    }

    #[test]
    fn the_details_keep_their_order_and_a_closed_ask_leaves_out_what_no_longer_applies() {
        let mut ask = an_ask();
        ask.context = Some("Background".into());
        ask.why = Some("  ".into());
        ask.scope = Some("Everything".into());
        ask.default = Some("Wait".into());
        let captions = |closed| -> Vec<&str> {
            passages(&ask, closed)
                .iter()
                .map(|passage| passage.caption)
                .collect()
        };
        assert_eq!(
            captions(false),
            ["Context", "Scope", "If you don\u{2019}t answer"],
            "a blank passage shows no section"
        );
        assert_eq!(captions(true), ["Context", "Scope"]);
    }

    #[test]
    fn a_reply_after_what_this_computer_saw_is_new_and_a_closed_ask_marks_none() {
        let mut ask = an_ask();
        let entry = |who: &str, at_ms| ThreadEntry {
            who: who.into(),
            text: format!("{who} at {at_ms}"),
            at_ms,
            attachments: Vec::new(),
            delivered_ms: None,
        };
        ask.thread = vec![entry("user", 10), entry("agent", 20), entry("agent", 30)];
        let marks = |closed, seen| -> Vec<(bool, String, bool)> {
            thread(&ask, "Nova", closed, seen, 60, crate::clock::Zone::Local)
                .into_iter()
                .map(|line| (line.mine, line.who, line.new))
                .collect()
        };
        assert_eq!(
            marks(false, Some(20)),
            [
                (true, "You".into(), false),
                (false, "Nova".into(), false),
                (false, "Nova".into(), true)
            ]
        );
        assert!(
            marks(false, None).iter().skip(1).all(|line| line.2),
            "a reply never seen here is new"
        );
        assert!(marks(true, None).iter().all(|line| !line.2));
        ask.thread.push(entry("user", 40));
        let marked = |seen| {
            thread(&ask, "Nova", false, seen, 60, crate::clock::Zone::Local)
                .iter()
                .any(|line| line.new)
        };
        assert!(
            !marked(None) && !marked(Some(20)),
            "a reply the person wrote under is still marked new"
        );
        ask.thread.push(entry("agent", 50));
        let lines = thread(&ask, "Nova", false, Some(20), 60, crate::clock::Zone::Local);
        assert_eq!(
            lines.iter().map(|line| line.new).collect::<Vec<_>>(),
            [false, false, false, false, true],
            "only the reply after the person's last words is new"
        );
    }

    /// Each of the person's entries carries its own ticks, by its place in
    /// the thread: two entries with the same words and time can stand
    /// differently. The agent's carry none, and the question on its way has
    /// one tick.
    #[test]
    fn each_of_the_persons_entries_shows_its_own_ticks_and_the_agents_none() {
        let mut ask = an_ask();
        let entry = |who: &str, delivered_ms| ThreadEntry {
            who: who.into(),
            text: "Same words".into(),
            at_ms: 0,
            attachments: Vec::new(),
            delivered_ms,
        };
        ask.thread = vec![
            entry("user", None),
            entry("agent", None),
            entry("user", Some(60_000)),
        ];
        let zone = crate::clock::Zone::Utc;
        let lines = thread(&ask, "Nova", false, None, 120_000, zone);
        assert_eq!(
            lines
                .iter()
                .map(|line| line.ticks.clone())
                .collect::<Vec<_>>(),
            [
                Some((Ticks::Sent, "Sent".into())),
                None,
                Some((Ticks::Reached(60_000), "Reached Nova at 00:01".into())),
            ]
        );
        let sending = sending_line("More words", 90_000, "Nova", 120_000, zone);
        assert_eq!(
            (sending.who.as_str(), sending.at.as_str(), sending.ticks),
            (
                "You",
                "00:01",
                Some((Ticks::Sending, "Sending to Nova".into()))
            )
        );
        let recorded = recorded_line("More words", 90_000, "Nova", 120_000, zone);
        assert_eq!(
            (recorded.who.as_str(), recorded.at.as_str(), recorded.ticks),
            ("You", "00:01", Some((Ticks::Sent, "Sent".into())))
        );
    }

    #[test]
    fn a_thread_entry_from_another_day_names_its_day_and_its_year_when_not_this_one() {
        let at = |y, m, d, h, min| {
            chrono::NaiveDate::from_ymd_opt(y, m, d)
                .unwrap()
                .and_hms_opt(h, min, 0)
                .unwrap()
                .and_utc()
                .timestamp_millis()
        };
        let mut ask = an_ask();
        let entry = |who: &str, at_ms| ThreadEntry {
            who: who.into(),
            text: String::new(),
            at_ms,
            attachments: Vec::new(),
            delivered_ms: None,
        };
        ask.thread = vec![
            entry("agent", at(2025, 11, 12, 18, 29)),
            entry("user", at(2026, 11, 13, 20, 8)),
            entry("agent", at(2026, 12, 4, 9, 5)),
        ];
        let now = at(2026, 12, 4, 17, 26);
        let lines = thread(&ask, "Nova", false, None, now, crate::clock::Zone::Utc);
        assert_eq!(
            lines
                .iter()
                .map(|line| line.at.as_str())
                .collect::<Vec<_>>(),
            ["12 Nov 2025 18:29", "13 Nov 20:08", "09:05"]
        );
        assert_eq!(
            changed_note(
                "Nova",
                at(2026, 12, 3, 23, 11),
                false,
                now,
                crate::clock::Zone::Utc
            ),
            "Nova changed this ask at 3 Dec 23:11."
        );
    }

    #[test]
    fn the_width_follows_the_choice_within_the_window_and_its_bounds() {
        let default = AskLayout::default();
        assert_eq!(default.width_in(2000.), WIDTH);
        assert_eq!(default.width_in(900.), 836., "32 points in from each edge");
        let wide = default.with_width(1600.);
        assert_eq!(wide.width_in(2000.), 1600.);
        assert_eq!(wide.width_in(1400.), 1336., "the window caps it");
        assert_eq!(default.with_width(100.).width, Some(NARROWEST));
        assert_eq!(default.with_width(9000.).width, Some(WIDEST));
    }

    #[test]
    fn the_approval_width_is_its_own_and_never_below_the_sheets_width() {
        let default = AskLayout::default();
        assert_eq!(default.approval_width_in(560., 2000.), 560.);
        assert_eq!(
            default.approval_width_in(560., 500.),
            560.,
            "the sheet's own width is the caller's to fit"
        );
        let wide = default.with_approval(1200.);
        assert_eq!(wide.width, None, "an approval leaves the ask's width");
        assert_eq!(wide.width_in(2000.), WIDTH);
        assert_eq!(wide.approval_width_in(560., 2000.), 1200.);
        assert_eq!(
            wide.approval_width_in(600., 1000.),
            936.,
            "the window caps it"
        );
        assert_eq!(
            wide.approval_width_in(600., 620.),
            600.,
            "never below its own"
        );
        let narrow = default.with_approval(100.);
        assert_eq!(narrow.approval, Some(NARROWEST));
        assert_eq!(narrow.approval_width_in(600., 2000.), 600.);
        assert_eq!(default.with_approval(9000.).approval, Some(WIDEST));
        let older: AskLayout = serde_json::from_str(r#"{"width":1100.0,"right":0.6}"#).unwrap();
        assert_eq!(older.approval, None);
        assert_eq!(older.width, Some(1100.));
    }

    #[test]
    fn the_right_column_takes_half_until_moved_and_never_all() {
        let default = AskLayout::default();
        assert_eq!(default.right_share(), 0.5);
        assert_eq!(default.with_right(0.62).right_share(), 0.62);
        assert_eq!(default.with_right(0.99).right_share(), RIGHT_MOST);
        assert_eq!(default.with_right(0.0).right_share(), RIGHT_LEAST);
    }

    #[test]
    fn a_link_titled_only_with_a_number_is_named_from_its_address() {
        let issue = "https://github.com/ada-example/order-emails/issues/5";
        assert_eq!(super::link_title("5", issue), "order-emails #5");
        assert_eq!(super::link_title("#5", issue), "order-emails #5");
        assert_eq!(super::link_title("", issue), "order-emails #5");
        assert_eq!(
            super::link_title("58", "https://github.com/ada-example/words/pull/58/files"),
            "words #58"
        );
        assert_eq!(super::link_title("The issue", issue), "The issue");
        assert_eq!(
            super::link_title("7", "https://example.org/a/7"),
            "example.org/a/7"
        );
    }

    #[test]
    fn a_file_attachment_names_its_type_as_the_artifacts_list_does() {
        assert_eq!(
            file_detail(Some("text/markdown"), Some(27_600), "Design draft"),
            "Markdown \u{b7} 28 KB"
        );
        assert_eq!(file_detail(Some("application/pdf"), None, "Spec"), "PDF");
        assert_eq!(
            file_detail(None, Some(980), "notes.md"),
            "Markdown \u{b7} 980 B"
        );
        // An HTML file opens as a page, by its type or its name.
        assert_eq!(
            file_detail(Some("text/html"), Some(6_900), "All styles side by side"),
            "HTML page \u{b7} 7 KB"
        );
        assert_eq!(file_detail(None, None, "report.htm"), "HTML page");
    }

    #[test]
    fn an_earlier_answer_reads_as_its_option_labels() {
        let options = vec![
            crate::model::Choice {
                id: "ios".into(),
                label: "Ship on iOS".into(),
                detail: None,
            },
            crate::model::Choice {
                id: "mac".into(),
                label: "Ship on Mac".into(),
                detail: None,
            },
        ];
        let question = |kind| Question {
            id: "q".into(),
            title: "Q".into(),
            subtitle: None,
            kind,
            recommended: None,
        };
        assert_eq!(
            answered_text(
                &question(QuestionKind::Multi(options.clone())),
                &serde_json::json!(["mac", "ios"])
            ),
            "Ship on Mac, Ship on iOS"
        );
        // A choice answered in the person's own words reads as those words.
        assert_eq!(
            answered_text(
                &question(QuestionKind::Single(options.clone())),
                &serde_json::json!({"own": "Ship on both"})
            ),
            "\u{201c}Ship on both\u{201d}"
        );
        assert_eq!(
            answered_text(
                &question(QuestionKind::Multi(options.clone())),
                &serde_json::json!(["ios", {"own": "Windows too"}])
            ),
            "Ship on iOS, \u{201c}Windows too\u{201d}"
        );
        assert_eq!(
            answered_text(
                &question(QuestionKind::Multi(options)),
                &serde_json::json!([])
            ),
            "None"
        );
        let minutes = QuestionKind::Number {
            min: 5.,
            max: 60.,
            integer: true,
            step: None,
            unit: Some("minutes".into()),
        };
        assert_eq!(
            answered_text(&question(minutes), &serde_json::json!(15)),
            "15 minutes"
        );
    }
}
