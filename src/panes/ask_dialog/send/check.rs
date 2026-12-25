//! The dialog's own sends when the press may not be the person's own: an
//! answer (an option's label or the person's own words), a question to
//! the Fonso, a dismissal, and a form's answers, each sent for the first
//! time or again after no answer came back. A press is held as the dialog
//! showed it: the dialog it was made in, the question as asked and listed
//! on the computer and link the dialog answers on, the Fonso it goes to,
//! and what the send carries, by the revisions of its fields and of what
//! goes with their words. The press goes through
//! [`screen_reader::perform`], which passes the input gate once and first
//! asks the computer to confirm a screen reader's press or a key with no
//! physical key behind it; the send goes only while the dialog still
//! offers exactly what was pressed.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use alfonso_core::gate::{Operation, Press};
use alfonso_core::panes::ask_dialog::asks_differently;
use rune::Tx;

use super::super::filed::{Filed, digest, edition};
use super::super::{ANSWER, ASKED, Dialog, field_revision};
use super::{can_act, with_notes};
use crate::source::screen_reader::{self, Target};
use crate::state::{App, Which, WindowId};

/// The dialog's sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::panes::ask_dialog) enum Kind {
    Answer,
    Question,
    /// The question above the box, which wasn't taken yet, once more.
    QuestionAgain,
    Dismiss,
    Form,
}

impl Kind {
    /// The name the gate logs a press on it under.
    fn control(self) -> &'static str {
        match self {
            Kind::Answer => "ask-answer",
            Kind::Question | Kind::QuestionAgain => "ask-clarify",
            Kind::Dismiss => "ask-dismiss",
            Kind::Form => "ask-form",
        }
    }

    /// What the computer check shows. None names the question or quotes
    /// what is sent.
    fn summary(self) -> &'static str {
        match self {
            Kind::Answer => "Send the selected answer",
            Kind::Question | Kind::QuestionAgain => "Send a message about this question",
            Kind::Dismiss => "Dismiss the selected question",
            Kind::Form => "Send the answers to this form",
        }
    }

    /// The field whose photos, form picks and kept send go with it; none
    /// for a dismissal, which carries nothing, and for the question above
    /// the box, which goes as it first went.
    fn field(self) -> Option<&'static str> {
        match self {
            Kind::Answer | Kind::Form => Some(ANSWER),
            Kind::Question => Some(ASKED),
            Kind::QuestionAgain | Kind::Dismiss => None,
        }
    }

    /// The notes that go with ask `id`'s answer, as [`with_notes::digest`]
    /// tells them apart; none for the sends that take none along.
    fn notes(self, s: &App, id: &str) -> Option<u64> {
        matches!(self, Kind::Answer | Kind::Form)
            .then(|| with_notes::digest(s, id))
            .flatten()
    }

    /// The number [`super::super::State::edits`] holds for what goes with
    /// the words of ask `id`'s send. For the question above the box, one that
    /// changes with the question and with what its button offers: a press on
    /// Try now doesn't stand for Send again.
    fn edits(self, s: &App, id: &str) -> u64 {
        if self == Kind::QuestionAgain {
            let question = s.panes.ask_dialog.sent_questions.get(id);
            let mut hasher = DefaultHasher::new();
            question
                .map(|question| (question.at(), question.offers()))
                .hash(&mut hasher);
            return hasher.finish();
        }
        self.field()
            .map_or(0, |field| s.panes.ask_dialog.edited_at(id, field))
    }
}

/// One press on a send, as the dialog showed it then.
pub(in crate::panes::ask_dialog) struct Pressed {
    kind: Kind,
    /// The dialog the press was made in ([`super::super::Opened`]).
    opening: u64,
    /// The ask as the dialog took it then ([`super::super::Opened`]).
    taken_as: u64,
    /// The question, where it is answered, and how it was asked and listed.
    filed: Filed,
    /// The edition its computer listed it under then ([`edition`]); none
    /// in the design sample. A question listed again under the same id
    /// that asks something else, even with the same revision, or that comes
    /// back to what it asked, has another.
    edition: Option<u64>,
    /// The Fonso the dialog answers.
    agent: String,
    /// What goes with the words: photos, a form's picks, a kept send.
    edits: u64,
    /// The revision of each field whose words go; none when they come from
    /// a send kept from before.
    fields: Vec<(String, Option<u64>)>,
    /// The option pressed, by its place and label.
    option: Option<(usize, String)>,
    /// The revision of the form as asked.
    form: Option<u64>,
    /// The notes on the question's documents that go before an answer
    /// ([`with_notes::digest`]); none when none go.
    notes: Option<u64>,
}

impl Pressed {
    /// The service checks its own revision, not the local edition used to
    /// detect a stale press.
    pub(super) fn revision(&self) -> Option<u64> {
        self.filed.revision()
    }

    /// A press on `kind` in the window `which` now, whose words come from
    /// `fields`, and which answers with option `option` when it names one.
    /// None when the dialog doesn't show that option, or a live window's
    /// question isn't listed, with its edition, where the dialog answers
    /// it.
    pub(in crate::panes::ask_dialog) fn of(
        s: &App,
        which: impl Which,
        kind: Kind,
        fields: &[String],
        option: Option<usize>,
    ) -> Option<Self> {
        let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
            return None;
        };
        let option = match option {
            Some(at) => Some((at, opened.taken.options.get(at)?.label.clone())),
            None => None,
        };
        let filed = Filed::of(s, opened)?;
        let edition = filed.edition(&s.data);
        // A live question with no edition isn't listed where the press
        // would send: nothing goes.
        if edition.is_none() && !s.sample() {
            return None;
        }
        Some(Self {
            kind,
            opening: opened.serial,
            taken_as: opened.taken_as,
            filed,
            edition,
            agent: opened.taken.agent.clone(),
            edits: kind.edits(s, &opened.id),
            fields: fields
                .iter()
                .map(|field| (field.clone(), field_revision(s, &opened.id, field)))
                .collect(),
            option,
            form: opened.taken.form.as_ref().map(|form| form.revision),
            notes: kind.notes(s, &opened.id),
        })
    }

    /// Whether the window `owner` still offers the send as pressed: the
    /// same dialog can act on the same question, for the same Fonso, with
    /// the same option and form, the question is listed in the same
    /// edition and asks what it asked, and nothing the send would carry
    /// changed, an edit undone or a pick changed and changed back included.
    fn holds(&self, s: &App, owner: WindowId) -> bool {
        let Some(window) = s.windows.find(owner) else {
            return false;
        };
        let Some(Dialog::Ask(opened)) = &*window.dialog else {
            return false;
        };
        let id = &self.filed.id;
        opened.serial == self.opening
            && opened.taken_as == self.taken_as
            && opened.taken.agent == self.agent
            && opened.taken.form.as_ref().map(|form| form.revision) == self.form
            && self.option.as_ref().is_none_or(|(at, label)| {
                opened
                    .taken
                    .options
                    .get(*at)
                    .is_some_and(|option| option.label == *label)
            })
            && can_act(s, owner)
            && self.filed.holds(s, opened)
            // The agent's edit can reach the model a poll before the dialog
            // takes it.
            && s.model
                .asks
                .iter()
                .find(|ask| ask.id == *id)
                .is_some_and(|ask| !asks_differently(&opened.taken, ask))
            && self.filed.edition(&s.data) == self.edition
            && self.kind.edits(s, id) == self.edits
            && self.kind.notes(s, id) == self.notes
            && self
                .fields
                .iter()
                .all(|(field, revision)| field_revision(s, id, field) == *revision)
    }
}

/// Sends what `pressed` holds on `press`, which the control's own key
/// counted once, as `operation` through the input gate, and then runs
/// `commit`. The person's own pointer or physical key sends at once; any
/// other press asks the computer check first and sends once that is
/// confirmed, while the dialog still offers exactly what was pressed.
/// Opening the check sends, changes and marks nothing.
pub(in crate::panes::ask_dialog) fn perform(
    s: &mut App,
    tx: &mut Tx,
    pressed: Pressed,
    press: Press,
    operation: Operation,
    commit: impl FnOnce(&mut App, &mut Tx) + 'static,
) {
    let kind = pressed.kind;
    let summary = if pressed.notes.is_some() {
        "Send the answer and the notes on its documents"
    } else {
        kind.summary()
    };
    let pressed = Rc::new(pressed);
    let (current, arrival) = (pressed.clone(), pressed);
    screen_reader::perform(
        s,
        tx,
        kind.control(),
        summary.into(),
        press,
        Target::new(
            move |s, owner| current.holds(s, owner).then(|| operation.clone()),
            move |data, _| {
                arrival.filed.arrived(data) && arrival.filed.edition(data) == arrival.edition
            },
        ),
        commit,
    );
}

/// What a send's control was drawn for, by numbers alone: the dialog and
/// the ask as it took it, where the question is answered and for whom
/// ([`digest`]), the edition its computer lists it under ([`edition`]),
/// the option, what goes with the words, the revision of each field whose
/// words go, and the notes that go before an answer.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(in crate::panes::ask_dialog) struct Drawn {
    kind: Kind,
    opening: u64,
    taken_as: u64,
    filed: u64,
    edition: Option<u64>,
    /// The option the control answers with, by its place, its id and label.
    option: Option<(usize, u64)>,
    edits: u64,
    fields: Vec<Option<u64>>,
    notes: Option<u64>,
}

impl Drawn {
    /// What `kind`'s control in the window `which` is drawn for now, its
    /// words coming from `fields`, or for an option's card, from option
    /// `option`.
    pub(in crate::panes::ask_dialog) fn of(
        s: &App,
        which: impl Which,
        kind: Kind,
        fields: &[String],
        option: Option<usize>,
    ) -> Option<Self> {
        let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
            return None;
        };
        let id = &opened.id;
        let option = option.map(|at| {
            let mut hasher = DefaultHasher::new();
            opened
                .taken
                .options
                .get(at)
                .map(|option| (&option.id, &option.label))
                .hash(&mut hasher);
            (at, hasher.finish())
        });
        Some(Self {
            kind,
            opening: opened.serial,
            taken_as: opened.taken_as,
            filed: digest(s, opened),
            edition: edition(s, opened),
            option,
            edits: kind.edits(s, id),
            fields: fields
                .iter()
                .map(|field| field_revision(s, id, field))
                .collect(),
            notes: kind.notes(s, id),
        })
    }

    /// The key of the element the control `control` is drawn in. Rune
    /// hands a pointer's release to whatever handler stands at the place
    /// the press began, so a redraw between the two would let the press
    /// act on what was drawn after it. The control keeps its own key, which
    /// the keyboard's focus follows; the element around it takes a new one
    /// whenever what the control sends changes, and a press begun before
    /// that finds nothing to release on.
    pub(in crate::panes::ask_dialog) fn parent(this: Option<&Self>, control: &str) -> String {
        let mut hasher = DefaultHasher::new();
        (this, control).hash(&mut hasher);
        format!("{control}-for-{:x}", hasher.finish())
    }

    /// Whether `kind`'s control in the window `which` would be drawn for
    /// `drawn` now: a press on a control drawn before a change that no
    /// redraw has shown yet does nothing.
    pub(in crate::panes::ask_dialog) fn still(
        drawn: Option<&Self>,
        s: &App,
        which: impl Which,
        (kind, fields, option): (Kind, &[String], Option<usize>),
    ) -> bool {
        Self::of(s, which, kind, fields, option).as_ref() == drawn
    }
}
