//! The Questions row of a Fonso's details: what the Fonso does when a
//! question goes unanswered, as a single exact number from 0 to 1 of its
//! own, or following Settings. The row shows only while the configuration
//! read (the same one Made of counts) says the service supports the number
//! and gives a valid one or none; otherwise nothing is drawn and nothing
//! can be changed.
//!
//! Change… opens the editor in the row's place. Its box, the shared slider
//! with its stops ([`crate::ui::level`]), and Inherit from Settings
//! only stage a change; Save alone sends it, once per press, through the
//! input gate, against the read the press was drawn over
//! ([`crate::source::agent_dialogs::details::questions`]).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use alfonso_core::panes::autonomy_level::{Change, Draft, Level};
use alfonso_core::wire::agent_configuration::{Autonomy, Refused, configure_autonomy};
use alfonso_core::wire::agent_details::Request;
use alfonso_core::wire::outbox;
use rune::{El, Key, Mods, TextEdit, Tx, col, el, row, text_input};

use super::draw::{base_row, button, caption, line, wrap};
use super::{Opened, opened, opened_mut};
use crate::dialog::Weight;
use crate::source::agent_dialogs::details::questions::{self as source, Place, Saved};
use crate::source::agent_dialogs::persona_config::{self as configurations, ReadStamp};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::Painted;
use crate::ui::level::{self, Edit};
use crate::ui::scale::{BODY, CONTROL_LARGE, RADIUS_CONTROL, S8, S10, S12, S16, TEXT};

pub(crate) const ROW: &str = "details-questions-row";
pub(crate) const CHANGE: &str = "details-questions-change";
pub(crate) const FIELD: &str = "details-questions-field";
pub(crate) const INHERIT: &str = "details-questions-inherit";
pub(crate) const CANCEL: &str = "details-questions-cancel";
pub(crate) const SAVE: &str = "details-questions-save";
/// What the slider and its stops are keyed under.
pub(crate) const LEVEL: &str = "details-questions-level";
pub(crate) const INVALID_NOTE: &str = "details-questions-invalid";
pub(crate) const NOTICE: &str = "details-questions-notice";

const CAPTION: &str = "Questions";
const LABEL: &str = "If you don\u{2019}t answer";
const DESCRIPTION: &str = "At 0, the Fonso always waits. Higher values let it use the default sooner for decisions that are easy to undo. Actions marked as potentially damaging always wait for your answer.";
const INVALID: &str = "Use a number from 0 to 1.";
/// How wide the box for the number is.
const BOX_WIDTH: f32 = 84.;
/// How far every row of the details stands in from the dialog's edges.
const ROW_INSET: f32 = 20.;

/// The row's state in one opening of the details.
#[derive(Default)]
pub(crate) struct Questions {
    editor: Option<Editor>,
    /// Counts each time the editor opened, so nothing drawn for an earlier
    /// one acts on a later one.
    openings: u64,
    attempts: Attempts,
    /// The Save button last drawn and the revision of its binding.
    button: RefCell<(Weak<Painted<Option<Drawn>>>, u64)>,
}

impl Questions {
    /// Whether the editor is open, holding what the person may have typed.
    pub(super) fn editing(&self) -> bool {
        self.editor.is_some()
    }
}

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
    let unchanged = match (change, now.saved) {
        (Change::Inherit, Autonomy::Inherited) => true,
        (Change::Set(level), Autonomy::Override(saved)) => level == saved,
        _ => false,
    };
    (!unchanged).then(|| Drawn {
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

/// Change… on the row: opens the editor for where the Fonso is shown from
/// now, holding the saved choice.
fn open(s: &mut App, window: WindowId, tx: &mut Tx) {
    let Some(opened) = opened(s, window).filter(|opened| opened.questions.editor.is_none()) else {
        return;
    };
    let Some(now) = writable(s, opened.agent()) else {
        return;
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
    let opened = opened_mut(s, window).expect("the row is open");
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
    crate::ui::focus_when_shown(tx, FIELD);
    tx.instant();
}

/// Cancel or Escape: the editor closes and nothing changes.
pub(super) fn cancel(s: &mut App, window: WindowId, tx: &mut Tx) -> bool {
    if !opened(s, window).is_some_and(|opened| opened.questions.editor.is_some()) {
        return false;
    }
    if let Some(opened) = opened_mut(s, window) {
        opened.questions.editor = None;
    }
    crate::ui::focus_when_shown(tx, CHANGE);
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
        Edit::Step { up } => match anchor {
            Some(at) => editor.set(at.next_stop(up)),
            // From the lower end drawn for no number, the first step up is
            // the next stop above it; there is nothing below to go down to.
            None if up => editor.set(Level::MIN.next_stop(true)),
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
    if let Some(opened) = opened_mut(s, window) {
        opened.questions.attempts.start(&drawn, request, attempt);
    }
    if !s.data.agent_dialogs.replies.is_empty() {
        tx.wake_after(std::time::Duration::ZERO);
    }
    tx.instant();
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
                crate::ui::focus_when_shown(tx, CHANGE);
            }
            true
        }
        Some(Err(())) => true,
    }
}

/// The keys of the editor's own controls, which keep the arrow keys while
/// they have the keyboard.
pub(super) fn holds_keys(focused: Option<&str>) -> bool {
    focused
        .is_some_and(|key| [FIELD, INHERIT, CANCEL, SAVE].contains(&key) || key.starts_with(LEVEL))
}

/// Whether the row's Change… is drawn, for the dialog's arrow keys.
pub(super) fn has_change(s: &App, opened: &Opened) -> bool {
    opened.questions.editor.is_none() && writable(s, opened.agent()).is_some()
}

/// The row, or the editor in its place; nothing while the read doesn't
/// support the number and no editor is open.
pub(super) fn row_of(s: &InWindow, opened: &Opened, tab: i32) -> Option<El> {
    if let Some(editor) = &opened.questions.editor {
        return Some(editor_row(s, opened, editor, tab));
    }
    let p = &s.palette;
    let window = s.id();
    let saved = shown(s, opened.agent())?;
    let words = match saved {
        Autonomy::Override(level) => format!("{LABEL}: {level}"),
        _ => format!("{LABEL}: {}", level::INHERIT),
    };
    // While the read is out of date, or the computer can't take a change,
    // the row shows the last value read and offers no change.
    let change = writable(s, opened.agent()).is_some();
    Some(
        base_row(
            s,
            ROW,
            CAPTION,
            line(words, BODY.size, p.ink),
            change.then(|| {
                button(
                    s,
                    CHANGE,
                    alfonso_core::panes::hire::CHANGE,
                    Weight::Plain,
                    true,
                    move |s, tx| open(s, window, tx),
                )
                .control
                .tab_index(tab)
            }),
        )
        .min_h(58.),
    )
}

fn editor_row(s: &InWindow, opened: &Opened, editor: &Editor, tab: i32) -> El {
    let p = &s.palette;
    let window = s.id();
    let number = editor.number;
    let questions = &opened.questions;
    let draft = editor.draft();
    let change = draft.change();
    let saved = shown(s, opened.agent());
    let inheriting = change == Some(Change::Inherit)
        || (draft == Draft::Untouched && saved == Some(Autonomy::Inherited));
    let invalid = matches!(&draft, Draft::Text(text) if !text.is_empty() && change.is_none());
    // The Save button binds what it was drawn for; Return in the box acts on
    // the same binding.
    let painted = {
        let mut button = questions.button.borrow_mut();
        let (last, revision) = &mut *button;
        Painted::bind(
            last,
            revision,
            drawn(s, opened, window),
            alfonso_core::panes::hire::SAVE,
        )
    };
    let ready = painted.action.is_some();
    let typed = Rc::clone(&painted);
    // Keep the number on the same baseline as the other Details inputs.
    let style = BODY.lh(BODY.size * crate::panes::LINE_HEIGHT);
    let field = text_input(&editor.field, style)
        .key(FIELD)
        .label(LABEL)
        .single_line()
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .w(BOX_WIDTH)
        .h(CONTROL_LARGE)
        .align_y(rune::Align::Center)
        .px(S10)
        .radius(RADIUS_CONTROL)
        .border(1., if invalid { p.danger } else { p.control_rule })
        .border_layout()
        .focus_visible_within_ring(2., 0., p.picked_rule_strong)
        .tab_index(tab)
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| {
                opened_mut(s, window)
                    .and_then(|opened| opened.questions.editor.as_mut())
                    .filter(|editor| editor.number == number)
                    .map(|editor| &mut editor.field)
            })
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
    let label = if inheriting {
        format!("{LABEL}: {}", level::INHERIT)
    } else {
        LABEL.to_owned()
    };
    // The slider shows the pointer's position while it holds the knob, and
    // otherwise the exact number staged or saved.
    let at = editor.preview.or(editor.anchor);
    let spoken = match &draft {
        Draft::Text(text) if at.is_none() => text.clone(),
        _ => level::INHERIT.to_owned(),
    };
    let slider = level::control(
        s,
        LEVEL,
        LABEL,
        at,
        &spoken,
        true,
        tab,
        move |s: &mut App, change, tx: &mut Tx| edit(s, window, number, change, tx),
    );
    let notice = questions
        .attempts
        .failure(change, held_revision(s, opened.agent()))
        .map(alfonso_core::panes::persona_config::refusal_words);
    let save_rect = painted.rect.clone();
    let save_revision = painted.revision;
    let save = button(
        s,
        SAVE,
        alfonso_core::panes::hire::SAVE,
        Weight::Primary,
        ready,
        move |s, tx| press_save(s, &painted, tx),
    )
    .bind(|el| el.drawn_rect_into(&save_rect).tab_index(tab))
    .for_review(number, save_revision, None, None, ready)
    .control;
    row()
        .key(ROW)
        .w_full()
        .min_w(0.)
        .px(ROW_INSET)
        .py(S12)
        .gap(S16)
        .child(caption(s, CAPTION).mt(S8))
        .child(
            col()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .gap(S8)
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .gap(S8)
                        .center_y()
                        .child(line(label, BODY.size, p.ink).grow(1.))
                        .child(field),
                )
                .children(invalid.then(|| {
                    wrap(INVALID, TEXT.size, p.danger)
                        .key(INVALID_NOTE)
                        .role("status")
                        .label(INVALID)
                }))
                .child(wrap(DESCRIPTION, TEXT.size, p.ink_2))
                .child(slider)
                .children(notice.map(|words| {
                    wrap(words.clone(), TEXT.size, p.danger)
                        .key(NOTICE)
                        .role("status")
                        .label(words.into_owned())
                }))
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .gap(S8)
                        .center_y()
                        .child(
                            button(
                                s,
                                INHERIT,
                                level::INHERIT,
                                Weight::Plain,
                                !inheriting,
                                move |s, tx| inherit(s, window, number, tx),
                            )
                            .control
                            .tab_index(tab),
                        )
                        .child(el().grow(1.))
                        .child(
                            button(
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
                        )
                        .child(save),
                ),
        )
}

/// The revision of the configuration read held for `agent`, kept while a
/// newer read is on its way: a refusal's reason stays until a read at
/// another revision lands.
fn held_revision(s: &App, agent: &str) -> Option<u64> {
    s.data.configurations.of(agent)?.read.as_ref()?.revision
}

#[cfg(test)]
mod tests;
