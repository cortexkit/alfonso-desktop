//! What a Fonso does when a question goes unanswered, on the About page of
//! its details: a single exact number from 0 to 1 of its own, or following
//! Settings. Its card shows only while the configuration read, the one the
//! pages of abilities, skills and tools show too, says the service supports
//! the number and gives a valid one or none; otherwise nothing is drawn and
//! nothing can be changed.
//!
//! The card is laid out as the row for the same number in Settings: its words,
//! the box for the number, and the slider with its stops under them
//! ([`crate::ui::level`]). The box, the slider and following Settings only
//! stage a change; Save alone sends it, once per press, through the input gate,
//! against the read the press was drawn over
//! ([`crate::source::agent_dialogs::details::questions`]).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use alfonso_core::panes::autonomy_level::{Change, Draft, Level};
use alfonso_core::panes::settings::autonomy as settings;
use alfonso_core::wire::agent_configuration::{Autonomy, Refused, configure_autonomy};
use alfonso_core::wire::agent_details::Request;
use alfonso_core::wire::outbox;
use alfonso_core::wire::settings::DraftKey;
use rune::{El, Key, Mods, TextEdit, Tx, WakeKey, text_input};

use super::draw::{button, feedback_action, line, wrap};
use super::{Opened, opened, opened_mut};
use crate::dialog::{Dialog, Weight};
use crate::source::agent_dialogs::details::questions::{self as source, Place, Saved};
use crate::source::agent_dialogs::persona_config::{self as configurations, ReadStamp};
use crate::source::settings_reads::Driver;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{Painted, Waiting};
use crate::ui::level::{self, Edit};
use crate::ui::scale::{BODY, S8, TEXT};

pub(crate) const ROW: &str = "details-questions-row";
pub(crate) const FIELD: &str = "details-questions-field";
pub(crate) const INHERIT: &str = "details-questions-inherit";
pub(crate) const CANCEL: &str = "details-questions-cancel";
pub(crate) const SAVE: &str = "details-questions-save";
/// What the slider and its stops are keyed under.
pub(crate) const LEVEL: &str = "details-questions-level";
pub(crate) const INVALID_NOTE: &str = "details-questions-invalid";
pub(crate) const NOTICE: &str = "details-questions-notice";
/// The number of Settings in the box while no other is chosen.
pub(crate) const FOLLOWED: &str = "details-questions-followed";

mod card;
pub(super) use card::card_of;

const LABEL: &str = "If you don\u{2019}t answer";
pub(crate) const DESCRIPTION: &str =
    "0 means: always wait. Potentially damaging actions always wait for you.";
pub(crate) const DETAILS: &str =
    "Higher values let the Fonso use the default sooner, for decisions that are easy to undo.";
const INVALID: &str = "Use a number from 0 to 1.";
const WAKE: WakeKey = WakeKey::new(0x4445_5451_5545_5354);

/// The card's state in one opening of the details.
#[derive(Default)]
pub(crate) struct Questions {
    editor: Option<Editor>,
    /// Counts each time the editor opened, so nothing drawn for an earlier
    /// one acts on a later one.
    openings: u64,
    attempts: Attempts,
    save_face: Option<SaveFace>,
    /// The Save button last drawn and the revision of its binding.
    button: RefCell<(Weak<Painted<Option<Drawn>>>, u64)>,
}

struct SaveFace {
    editor: u64,
    revision: u64,
    notice: Option<String>,
    feedback: Waiting,
}

impl Questions {
    fn waiting_face(&self) -> Option<&SaveFace> {
        self.save_face.as_ref().filter(|face| {
            self.attempts.sending.is_some()
                && self
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.holds() && editor.number == face.editor)
        })
    }

    /// Whether the editor holds a change, or a pointer holds the knob.
    pub(super) fn editing(&self) -> bool {
        self.editor.as_ref().is_some_and(Editor::holds)
    }

    /// Whether the editor holds a change that stays without a pointer on the
    /// knob.
    pub(super) fn changed(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|editor| editor.draft() != Draft::Untouched)
    }

    /// Once Save is on its way, only a new edit can still be lost by closing.
    pub(super) fn unsent(&self) -> bool {
        self.changed()
            && !(self.attempts.sending.is_some()
                && self
                    .attempts
                    .last
                    .as_ref()
                    .zip(self.editor.as_ref())
                    .is_some_and(|(sent, editor)| {
                        (sent.editor, sent.version) == (editor.number, editor.version)
                            && editor.field.text == editor.own_text
                    }))
    }
}

/// Opens with the first move of the slider, or once the box has the keyboard.
struct Editor {
    number: u64,
    /// Where the Fonso was shown from, over which connection, when the
    /// editor opened. A change is offered only while that still holds: a
    /// draft never follows the Fonso to another computer or connection.
    bound: (Holder, ReadStamp),
    field: TextEdit,
    /// The text the editor itself last put in the box. Anything else there
    /// was typed.
    own_text: String,
    /// A choice made other than by typing: none yet, a number from the
    /// slider, or to follow Settings.
    chosen: Draft,
    /// The exact number the slider shows, or `None` while it rests at its
    /// lower end only for drawing.
    anchor: Option<Level>,
    /// Where a pointer holds the knob, until it lets go.
    preview: Option<Level>,
    /// Counts every edit, so a press drawn before one, even one undone
    /// since, does nothing.
    version: u64,
}

impl Editor {
    fn holds(&self) -> bool {
        self.preview.is_some() || self.draft() != Draft::Untouched
    }

    /// Whether what it holds is `saved` already, so that there is nothing to
    /// save or to cancel. Text that is no number is not.
    fn settled(&self, saved: Option<Autonomy>) -> bool {
        self.preview.is_none()
            && match (self.draft(), saved) {
                (Draft::Untouched, _) => true,
                (draft, Some(saved)) => draft
                    .change()
                    .is_some_and(|change| change_is(change, saved)),
                (_, None) => false,
            }
    }

    fn draft(&self) -> Draft {
        if self.field.text != self.own_text {
            Draft::Text(self.field.text.clone())
        } else {
            self.chosen.clone()
        }
    }

    fn set(&mut self, level: Level) {
        self.put(Draft::Text(level.to_string()), Some(level));
    }

    fn inherit(&mut self) {
        self.put(Draft::Inherit, None);
    }

    fn put(&mut self, chosen: Draft, anchor: Option<Level>) {
        let text = match &chosen {
            Draft::Text(text) => text.clone(),
            Draft::Untouched | Draft::Inherit => String::new(),
        };
        self.field = TextEdit::new(text.clone());
        self.field.anchor = text.len();
        self.field.focus = text.len();
        self.own_text = text;
        self.chosen = chosen;
        self.anchor = anchor;
        self.preview = None;
        self.version += 1;
    }
}

/// Whether `change` leaves the saved choice as it is.
fn change_is(change: Change, saved: Autonomy) -> bool {
    match (change, saved) {
        (Change::Inherit, Autonomy::Inherited) => true,
        (Change::Set(level), Autonomy::Override(saved)) => level == saved,
        _ => false,
    }
}

/// The computer a change would go to, without the offers' receipt: a fresh
/// observation of the same offers keeps the editor, though a press drawn
/// before it does nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Holder {
    Here,
    Paired {
        computer: String,
        binding: u64,
        link: u64,
    },
}

impl Holder {
    fn of(place: &Place) -> Self {
        match place {
            Place::Here => Self::Here,
            Place::Paired(at) => Self::Paired {
                computer: at.computer.clone(),
                binding: at.binding,
                link: at.link,
            },
        }
    }
}

/// What a change may be made over now: the saved choice, the current
/// watched read it was read in, and where the change would go.
struct Writable {
    saved: Autonomy,
    stamp: ReadStamp,
    place: Place,
}

/// What the configuration read says, while it says the service supports
/// the number: inheriting, or a number of the Fonso's own.
fn shown(s: &App, agent: &str) -> Option<Autonomy> {
    let autonomy = s.data.configurations.of(agent)?.read.as_ref()?.autonomy;
    (autonomy != Autonomy::Unavailable).then_some(autonomy)
}

/// Where the level stands in Settings that holds for the Fonso whose details
/// the window `which` shows as pages, while it follows Settings and works on
/// this computer. Another computer's settings aren't read here.
pub(crate) fn followed(s: &App, which: WindowId) -> Option<DraftKey> {
    let window = s.windows.get(which);
    // Also under a question that covers them: they are still in sight.
    let opened = window
        .dialog
        .as_ref()
        .into_iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::Details(opened) => Some(opened),
            _ => None,
        })?;
    follows_here(s, opened).then(|| settings::followed(opened.original.project_id.as_deref()))
}

fn follows_here(s: &App, opened: &Opened) -> bool {
    super::local_agent(s, opened.agent()) && shown(s, opened.agent()) == Some(Autonomy::Inherited)
}

/// That level, once it is read; none while nobody can say.
fn from_settings(s: &App, opened: &Opened) -> Option<Level> {
    if !follows_here(s, opened) {
        return None;
    }
    let key = settings::followed(opened.original.project_id.as_deref());
    settings::standing(&s.data.settings, Driver::level_reads(&s.data), &key)
}

/// Whether the Fonso's number may change now: its read supports it, that
/// read landed after its watch last started and is still current, and its
/// computer can take the change (for a paired one, while it shares the
/// read, the watch and the change).
fn writable(s: &App, agent: &str) -> Option<Writable> {
    let saved = shown(s, agent)?;
    let stamp = configurations::current(s, agent).filter(|stamp| stamp.watch.is_some())?;
    let place = source::place(&s.data, agent)?;
    Some(Writable {
        saved,
        stamp,
        place,
    })
}

/// Everything one press on Save would send now: a press acts only while this is
/// still exactly what the editor would send.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Drawn {
    opening: String,
    window: WindowId,
    editor: u64,
    version: u64,
    change: Change,
    stamp: ReadStamp,
    place: Place,
}

fn drawn(s: &App, opened: &Opened, window: WindowId) -> Option<Drawn> {
    let questions = &opened.questions;
    let editor = questions.editor.as_ref()?;
    if editor.preview.is_some() || questions.attempts.sending.is_some() {
        return None;
    }
    let change = editor.draft().change()?;
    let now = writable(s, opened.agent())?;
    if Holder::of(&now.place) != editor.bound.0 || !now.stamp.same_connection(editor.bound.1) {
        return None;
    }
    (!change_is(change, now.saved)).then(|| Drawn {
        opening: opened.opening.clone(),
        window,
        editor: editor.number,
        version: editor.version,
        change,
        stamp: now.stamp,
        place: now.place,
    })
}

/// The attempts to send the change, and how the last one ended.
#[derive(Default)]
struct Attempts {
    last: Option<Attempt>,
    /// The number of the attempt on its way.
    sending: Option<u64>,
    failure: Option<Refused>,
}

struct Attempt {
    editor: u64,
    /// The editor's edit count when the press was drawn: a later edit,
    /// even one made while this attempt was on its way, is not what it sent.
    version: u64,
    change: Change,
    stamp: ReadStamp,
    holder: Holder,
    request: Request,
}

impl Attempts {
    /// The request for `drawn`. Trying the same change again, against the
    /// same revision of the same Fonso over the same connection, sends the
    /// same request under the same key, so the service can tell a retry
    /// from a new change. Any other change gets a new key.
    fn request(&self, agent: &str, drawn: &Drawn) -> Request {
        match &self.last {
            Some(last)
                if last.change == drawn.change
                    && last.stamp.revision == drawn.stamp.revision
                    && last.stamp.same_connection(drawn.stamp)
                    && last.holder == Holder::of(&drawn.place) =>
            {
                last.request.clone()
            }
            _ => configure_autonomy(agent, drawn.change, drawn.stamp.revision, &outbox::new_id()),
        }
    }

    fn start(&mut self, drawn: &Drawn, request: Request, attempt: u64) {
        self.last = Some(Attempt {
            editor: drawn.editor,
            version: drawn.version,
            change: drawn.change,
            stamp: drawn.stamp,
            holder: Holder::of(&drawn.place),
            request,
        });
        self.sending = Some(attempt);
        self.failure = None;
    }

    /// Takes the answer to the attempt on its way, and only that one. Says
    /// which editor a success came from, and at which of its edits.
    fn finish(&mut self, saved: Saved) -> Option<Result<(u64, u64), ()>> {
        let last = self.last.as_ref()?;
        if self.sending != Some(saved.attempt) || last.request != saved.request {
            return None;
        }
        let sent = (last.editor, last.version);
        self.sending = None;
        self.failure = saved.result.as_ref().err().cloned();
        Some(saved.result.map(|_| sent).map_err(drop))
    }

    /// Why the last attempt failed, while the editor still holds its change
    /// and the read held is still at the revision it was made against.
    fn failure(&self, change: Option<Change>, revision: Option<u64>) -> Option<&Refused> {
        let last = self.last.as_ref()?;
        (Some(last.change) == change && Some(last.stamp.revision) == revision)
            .then_some(self.failure.as_ref())
            .flatten()
    }
}

/// Opens the editor without moving the keyboard. Says whether it opened.
fn start(s: &mut App, window: WindowId) -> bool {
    let Some(opened) = opened(s, window).filter(|opened| opened.questions.editor.is_none()) else {
        return false;
    };
    let Some(now) = writable(s, opened.agent()) else {
        return false;
    };
    // The box starts with the saved number, unchanged, or empty while the
    // Fonso follows Settings; neither is a change until the person makes one.
    let anchor = match now.saved {
        Autonomy::Override(level) => Some(level),
        _ => None,
    };
    let text = anchor.map(|level| level.to_string()).unwrap_or_default();
    let mut field = TextEdit::new(text.clone());
    field.anchor = text.len();
    field.focus = text.len();
    let opened = opened_mut(s, window).expect("the details are open");
    let questions = &mut opened.questions;
    questions.openings += 1;
    questions.editor = Some(Editor {
        number: questions.openings,
        bound: (Holder::of(&now.place), now.stamp),
        field,
        own_text: text,
        chosen: Draft::Untouched,
        anchor,
        preview: None,
        version: 0,
    });
    true
}

/// Cancel or Escape: the editor closes and nothing changes.
pub(super) fn cancel(s: &mut App, window: WindowId, tx: &mut Tx) -> bool {
    let editor = opened(s, window).and_then(|opened| opened.questions.editor.as_ref());
    // An Escape in the box leaves the box first, whether anything was typed.
    if !editor.is_some_and(|editor| editor.holds() || editor.field.focused) {
        return false;
    }
    if let Some(opened) = opened_mut(s, window) {
        opened.questions.editor = None;
    }
    crate::ui::focus_when_shown(tx, level::slider_key(LEVEL));
    tx.instant();
    true
}

/// What the slider did, in the editor that opened as `number`.
fn edit(s: &mut App, window: WindowId, number: u64, edit: Edit, tx: &mut Tx) {
    let Some(editor) = opened(s, window)
        .and_then(|opened| opened.questions.editor.as_ref())
        .filter(|editor| editor.number == number)
    else {
        return;
    };
    // A release that no preview came before is a click on the knob that
    // never moved it: the exact number stays.
    let still = match edit {
        Edit::Release(_) | Edit::Cancel => editor.preview.is_none(),
        Edit::Preview(level) => editor.preview == Some(level),
        _ => false,
    };
    if still {
        return;
    }
    let anchor = editor.anchor;
    let Some(editor) = opened_mut(s, window).and_then(|opened| opened.questions.editor.as_mut())
    else {
        return;
    };
    match edit {
        Edit::Preview(level) => editor.preview = Some(level),
        // Escape or a lost pointer: back to exactly what the editor held,
        // typed text or a choice to follow Settings included.
        Edit::Cancel => editor.preview = None,
        Edit::Release(level) | Edit::Limit(level) | Edit::Set(level) => editor.set(level),
        Edit::Step { up, far } => match anchor {
            Some(at) => editor.set(at.step(up, far)),
            // From the lower end drawn for no number, the first step goes up;
            // there is nothing below to go down to.
            None if up => editor.set(Level::MIN.step(true, far)),
            None => return,
        },
    }
    tx.instant();
}

/// Inherit from Settings: stages following Settings, sending nothing.
fn inherit(s: &mut App, window: WindowId, number: u64, tx: &mut Tx) {
    if let Some(editor) = opened_mut(s, window)
        .and_then(|opened| opened.questions.editor.as_mut())
        .filter(|editor| editor.number == number)
    {
        editor.inherit();
        tx.instant();
    }
}

/// Lets go of an editor that holds no change: the box opened it when it got the
/// keyboard, or the person went back to what is saved. While the box still has
/// the keyboard it stays, over what is saved and offered now, so that no change
/// starts from an older number or for another computer. Looks first, and writes
/// only when there is something to do.
pub(super) fn settle_idle(s: &mut App, window: WindowId) -> bool {
    let Some(opened) = opened(s, window) else {
        return false;
    };
    let questions = &opened.questions;
    let Some(editor) = questions.editor.as_ref().filter(|editor| {
        questions.attempts.sending.is_none()
            && editor.field.text == editor.own_text
            && editor.settled(shown(s, opened.agent()))
    }) else {
        return false;
    };
    let focused = editor.field.focused;
    let now = writable(s, opened.agent());
    let stands = now.as_ref().is_some_and(|now| {
        let saved = match now.saved {
            Autonomy::Override(level) => Some(level),
            _ => None,
        };
        saved == editor.anchor
            && Holder::of(&now.place) == editor.bound.0
            && now.stamp.same_connection(editor.bound.1)
    });
    // Without a current read there is nothing to go on from yet; the next one
    // is looked at when it lands.
    if focused && (stands || now.is_none()) {
        return false;
    }
    let goes_on = focused;
    let opened = opened_mut(s, window).expect("the details are open");
    opened.questions.editor = None;
    if goes_on
        && start(s, window)
        && let Some(editor) =
            opened_mut(s, window).and_then(|opened| opened.questions.editor.as_mut())
    {
        editor.field.focused = true;
    }
    true
}

/// Counts what the person typed in the box as an edit of its own, so a
/// press drawn before it does nothing. Looks first, and writes only when
/// the box holds something new.
pub(super) fn settle_typing(s: &mut App, window: WindowId) -> bool {
    let typed = opened(s, window)
        .and_then(|opened| opened.questions.editor.as_ref())
        .is_some_and(|editor| editor.field.text != editor.own_text);
    if !typed {
        return false;
    }
    let Some(editor) = opened_mut(s, window).and_then(|opened| opened.questions.editor.as_mut())
    else {
        return false;
    };
    let text = editor.field.text.clone();
    if let Some(level) = Level::parse_text(&text) {
        editor.anchor = Some(level);
    }
    editor.own_text = text.clone();
    editor.chosen = Draft::Text(text);
    editor.version += 1;
    true
}

/// A press on Save, or Return in the box, drawn for `painted`: sends that
/// change once, while the editor would still send exactly it.
fn press_save(s: &mut App, painted: &Painted<Option<Drawn>>, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let now = opened(s, window).and_then(|opened| drawn(s, opened, window));
    let Some(drawn) = painted
        .action
        .clone()
        .filter(|drawn| painted.painted() && drawn.window == window && now.as_ref() == Some(drawn))
    else {
        alfonso_core::log_line!(
            "details: a press on Questions' Save drawn for another change did nothing"
        );
        return;
    };
    let press = s.press_kind(SAVE, tx);
    let Some(opened) = opened(s, window) else {
        return;
    };
    let agent = opened.agent().to_owned();
    let request = opened.questions.attempts.request(&agent, &drawn);
    // The press authorises exactly this request: its operation, its Fonso
    // and its whole body, key included.
    let exact = alfonso_core::gate::Operation {
        kind: request.op().name(),
        target: request.agent().to_owned(),
        choice: String::from_utf8(request.body()).expect("JSON is UTF-8"),
    };
    let mut operation = s.data.write_place(&agent).operation(None, exact);
    // A change for a paired holder names the link and offers it goes
    // through, as a plugin's switch there does.
    if let Place::Paired(at) = &drawn.place {
        operation.target = format!("{:?}", (&operation.target, at.link, at.offers));
    }
    let (opening, phase) = (opened.opening.clone(), opened.phase);
    let notice = opened
        .questions
        .attempts
        .failure(Some(drawn.change), held_revision(s, &agent))
        .map(|refusal| alfonso_core::panes::persona_config::refusal_words(refusal).into_owned());
    if !s.allows_press(window, SAVE, &operation, press) {
        return;
    }
    let Some(attempt) = source::send(
        s,
        window,
        &agent,
        drawn.stamp,
        &drawn.place,
        request.clone(),
        &opening,
        phase,
    ) else {
        alfonso_core::log_line!(
            "details: Questions' change was not sent: its read or computer changed"
        );
        return;
    };
    let now = crate::gate::now(s);
    if let Some(opened) = opened_mut(s, window) {
        opened.questions.attempts.start(&drawn, request, attempt);
        let feedback = Waiting::start(now);
        feedback.wake(now, WAKE, tx);
        // Disabled Save keeps the same keyed location because it cannot send.
        // A new review needs its own binding even if the change is identical.
        opened.questions.button.get_mut().0 = Weak::new();
        opened.questions.save_face = Some(SaveFace {
            editor: drawn.editor,
            revision: painted.revision,
            notice,
            feedback,
        });
    }
    if !s.data.agent_dialogs.replies.is_empty() {
        tx.wake_after(std::time::Duration::ZERO);
    }
    tx.instant();
}

pub(super) fn poll_feedback(s: &mut App, window: WindowId, tx: &mut Tx) -> bool {
    let Some(opened) = opened(s, window) else {
        tx.cancel_wake(WAKE);
        return false;
    };
    let Some(face) = opened.questions.save_face.as_ref() else {
        return false;
    };
    let now = crate::gate::now(s);
    let pending = opened.shows_about_rows() && opened.questions.waiting_face().is_some();
    let next = if pending {
        face.feedback.advance(now)
    } else {
        Waiting::Ready
    };
    next.wake(now, WAKE, tx);
    if next == face.feedback {
        return false;
    }
    let face = &mut opened_mut(s, window)
        .expect("About is open")
        .questions
        .save_face;
    if next.busy() {
        face.as_mut().expect("a waiting face").feedback = next;
    } else {
        *face = None;
    }
    true
}

/// The answer to one attempt. A success closes the editor it was sent
/// from, whose row then shows what the next read says, but only while the
/// editor still holds exactly the draft that was sent: a choice made since,
/// typed text not yet counted, or a pointer still on the knob stays, to be
/// saved by a fresh press over the newer read. A failure stays in the
/// editor with its reason.
pub(super) fn answered(s: &mut App, window: WindowId, saved: Saved, tx: &mut Tx) -> bool {
    let Some(opened) = opened_mut(s, window) else {
        return false;
    };
    let questions = &mut opened.questions;
    match questions.attempts.finish(saved) {
        None => false,
        Some(Ok((editor, version))) => {
            if questions.editor.as_ref().is_some_and(|open| {
                open.number == editor
                    && open.version == version
                    && open.field.text == open.own_text
                    && open.preview.is_none()
            }) {
                questions.editor = None;
                crate::ui::focus_when_shown(tx, level::slider_key(LEVEL));
            }
            true
        }
        Some(Err(())) => true,
    }
}

/// The keys of the editor's own controls, which keep the arrow keys while
/// they have the keyboard. The box has one line, so Up and Down go on from it
/// to what stands above and below.
pub(super) fn holds_keys(focused: Option<&str>) -> bool {
    focused.is_some_and(|key| [INHERIT, CANCEL, SAVE].contains(&key) || key.starts_with(LEVEL))
}

/// Whether the box takes typing, for the dialog's arrow keys.
pub(super) fn has_change(s: &App, opened: &Opened) -> bool {
    writable(s, opened.agent()).is_some()
}

/// What the Save button does as it is drawn now; Return in the box does the
/// same.
type Bound = Rc<Painted<Option<Drawn>>>;

fn bound_save(s: &App, opened: &Opened, window: WindowId) -> Bound {
    let mut button = opened.questions.button.borrow_mut();
    let (last, revision) = &mut *button;
    Painted::bind(
        last,
        revision,
        drawn(s, opened, window),
        alfonso_core::panes::hire::SAVE,
    )
}

/// The box for the number, drawn as the one in Settings. `at` is the number
/// chosen here, `rests` the one that holds instead of it. While `changes` is
/// false it is words and takes no typing.
fn number_box(
    s: &InWindow,
    opened: &Opened,
    at: Option<Level>,
    rests: Option<Level>,
    changes: bool,
    painted: &Bound,
    tab: i32,
) -> El {
    let p = &s.palette;
    let window = s.id();
    let editor = opened.questions.editor.as_ref();
    let drawn_for = editor.map(|editor| editor.number);
    // While a pointer holds the knob, the box shows where.
    let typed_in = editor.filter(|editor| editor.preview.is_none());
    let fresh = TextEdit::new(at.map(|at| at.to_string()).unwrap_or_default());
    let shows = typed_in.map_or(&fresh, |editor| &editor.field);
    let quiet = rests
        .filter(|_| shows.text.is_empty() && !shows.focused)
        .map(|rests| {
            line(rests.to_string(), BODY.size, p.ink_3)
                .key(FOLLOWED)
                .pin(None, None, Some(S8), None)
                .a11y_hidden()
        });
    let invalid = editor.is_some_and(|editor| invalid(&editor.draft()));
    let frame = crate::panes::settings::box_frame(p, BOX_WIDTH, invalid).shrink_by(0.);
    if !changes {
        let number = at
            .or(rests)
            .map(|number| line(number.to_string(), BODY.size, p.ink_2));
        return frame.justify_end().children(number);
    }
    let typed = Rc::clone(painted);
    let input = text_input(shows, BODY)
        .key(FIELD)
        .label(LABEL)
        .single_line()
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .min_w(0.)
        .grow(1.)
        .align(if shows.text.is_empty() {
            rune::Align::Start
        } else {
            rune::Align::End
        })
        .no_focus_ring()
        .tab_index(tab)
        .on_edit(move |s: &mut App| {
            // Drawn before an editor was open, the box opens one.
            if drawn_for.is_none() {
                start(s, window);
            }
            s.editor_or_spare(|s| {
                opened_mut(s, window)
                    .and_then(|opened| opened.questions.editor.as_mut())
                    .filter(|editor| drawn_for.is_none_or(|number| editor.number == number))
                    .map(|editor| &mut editor.field)
            })
        })
        .on_focus_change(move |s: &mut App, focused, _| {
            if !focused
                && let Some(editor) = opened_mut(s, window)
                    .and_then(|opened| opened.questions.editor.as_mut())
                    .filter(|editor| Some(editor.number) == drawn_for)
                && let Some(level) = Level::parse_text(&editor.field.text)
                && editor.field.text.contains(',')
            {
                let already_counted = editor.own_text == editor.field.text;
                crate::ui::number_edit::settle(&mut editor.field, &level.to_string());
                if already_counted {
                    editor.own_text.clone_from(&editor.field.text);
                }
            }
        })
        .on_input_key(move |s: &mut App, ev, tx| {
            if ev.key != Key::Enter || ev.mods != Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                press_save(s, &typed, tx);
            }
            true
        });
    frame.child(input).children(quiet)
}

/// How wide the box for the number is, as in Settings.
const BOX_WIDTH: f32 = 80.;

/// Whether the text in the box is no number from 0 to 1. An empty box is one
/// on its way.
fn invalid(draft: &Draft) -> bool {
    matches!(draft, Draft::Text(text) if !text.is_empty() && draft.change().is_none())
}

/// Cancel and Save under a change that waits, and why the last Save of it
/// failed, which the card places.
struct Parts {
    notice: Option<El>,
    cancel: El,
    save: El,
}

fn parts(s: &InWindow, opened: &Opened, editor: &Editor, painted: Bound, tab: i32) -> Parts {
    let p = &s.palette;
    let window = s.id();
    let number = editor.number;
    let questions = &opened.questions;
    let change = editor.draft().change();
    let ready = painted.action.is_some() || (change.is_some() && configurations::pictured(s));
    let waiting = questions.waiting_face();
    let notice = if let Some(face) = waiting {
        face.notice.as_deref().map(std::borrow::Cow::Borrowed)
    } else {
        questions
            .attempts
            .failure(change, held_revision(s, opened.agent()))
            .map(alfonso_core::panes::persona_config::refusal_words)
    };
    let save_rect = painted.rect.clone();
    let save_revision = waiting.map_or(painted.revision, |face| face.revision);
    let save = feedback_action(
        s,
        SAVE,
        (
            alfonso_core::panes::hire::SAVE,
            alfonso_core::panes::persona_config::SAVING,
        ),
        Weight::Primary,
        ready,
        waiting.map_or(Waiting::Ready, |face| face.feedback),
        move |s, tx| press_save(s, &painted, tx),
    )
    .bind(|el| el.drawn_rect_into(&save_rect).tab_index(tab))
    .for_review(
        number,
        save_revision,
        None,
        None,
        ready || waiting.is_some(),
    )
    .control;
    Parts {
        notice: notice.map(|words| {
            wrap(words.clone(), TEXT.size, p.danger)
                .key(NOTICE)
                .role("status")
                .label(words.into_owned())
                .opacity(if waiting.is_some() { 0.55 } else { 1. })
        }),
        cancel: button(
            s,
            CANCEL,
            alfonso_core::panes::details_dialog::CANCEL,
            Weight::Plain,
            true,
            move |s, tx| {
                cancel(s, window, tx);
            },
        )
        .control
        .tab_index(tab),
        save,
    }
}

/// What a screen reader says the slider is at while it rests at its lower
/// end only because no number is chosen.
fn unset_words(editor: Option<&Editor>) -> String {
    match editor.map(Editor::draft) {
        Some(Draft::Text(text)) => text,
        _ => level::INHERIT.to_owned(),
    }
}

/// The revision of the configuration read held for `agent`, kept while a
/// newer read is on its way: a refusal's reason stays until a read at
/// another revision lands.
fn held_revision(s: &App, agent: &str) -> Option<u64> {
    s.data.configurations.of(agent)?.read.as_ref()?.revision
}

/// Settings as they answer with `level` for the Fonso whose details the
/// window shows, for a picture or a test.
pub(super) fn settings_say(s: &mut App, window: impl crate::state::Which, level: f64) {
    use alfonso_core::panes::settings::levels::{Half, Reads};

    let project = opened(s, window).and_then(|opened| opened.original.project_id.clone());
    let key = settings::followed(project.as_deref());
    let Some(read) = Reads::default().begin(key.clone(), None, &[], 0) else {
        return;
    };
    let show = |half| {
        let target = read.target(half);
        serde_json::from_value(serde_json::json!({
            "module_id": key.module_id,
            "project_id": target.project_id,
            "through": target.through,
            "base_generation": 1,
            "effective": {"autonomy": {"level": level}},
            "sources": {(settings::PATH): "user"},
            "layers": [],
            "stamped": true
        }))
        .expect("the answer is made here")
    };
    let (shown, above) = (show(Half::Shown), show(Half::Above));
    Driver::sample_shows(&mut s.data, &key, shown, above);
}

/// A newly chosen level waiting for Save, for a picture.
pub(super) fn stage_for_scene(s: &mut App, window: impl crate::state::Which, level: Level) {
    if let Some(opened) = opened_mut(s, window) {
        let mut editor = Editor {
            number: 1,
            bound: (Holder::Here, ReadStamp::pictured()),
            field: TextEdit::default(),
            own_text: String::new(),
            chosen: Draft::Untouched,
            anchor: None,
            preview: None,
            version: 0,
        };
        editor.set(level);
        opened.questions.editor = Some(editor);
    }
}

#[cfg(test)]
tests_in! { details: mod tests; }
