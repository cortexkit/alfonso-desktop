//! The steps around a private persona's writes: the review of a new
//! version (Save new version), the confirmation that deletes one kept
//! version and names the computer it is kept on, what still uses a copy
//! whose deletion was refused, and where a pressed save or deletion stands
//! until its outcome is known.
//!
//! Every write goes out once, through the core opening's reservation and
//! the input gate, with the operation core names for it
//! (`alfonso_core::panes::persona_editor::save::operation`). A save writes
//! through the editor's own opening; a deletion, opened from a Catalog
//! card, through an opening of its own. A lost answer gets one receipt
//! lookup shared by the steps waiting for that write, and one more after
//! each reconnection. Check again only reads, and nothing sends the write
//! again ([`source`]).
//!
//! The review is drawn by [`review`], the confirmation and what still uses
//! the copy by [`delete`]; the steps of a pressed write here.

mod delete;
mod review;
mod saved;
pub(crate) mod source;
#[cfg(test)]
tests_in! { persona: mod tests; }

use std::sync::atomic::{AtomicU64, Ordering};

use alfonso_core::panes::persona_authoring::{
    ComputerId, NotEligible, NotReserved, Opening, OpeningToken, Reservation, WriteTicket,
};
use alfonso_core::panes::persona_editor::save::{self as rules, Asked, InUse, Review, Stage};
use alfonso_core::panes::persona_editor::{Start, delete_title};
use alfonso_core::wire::persona_authoring::private::{FlatDraft, RequestKey};
use alfonso_core::wire::persona_authoring::{ExactVersion, SlotReference};
use rune::{El, TextStyle, Tx, col, row, text};

use super::persona_editor::{self as editor, ACTION_KEY};
use super::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Hint};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::{REGULAR, SEMIBOLD};

#[cfg(test)]
pub(crate) use delete::delete_as_drawn;
pub(crate) use delete::{delete_scene, open_delete, used_scene};
#[cfg(test)]
pub(crate) use review::save_as_drawn;
pub(crate) use review::{changes_scene, open_review};
pub(in crate::dialog) use saved::scene as saved_scene;

/// The widths of the steps. A save's steps stand over the editor, and a dialog
/// over another gives up 24 points on each side (`dialog::stack`), so they are
/// drawn that much wider.
const OVER_ANOTHER: f32 = 48.;
const REVIEW_WIDTH: f32 = 574. + OVER_ANOTHER;
const DELETE_WIDTH: f32 = 484.;
const IN_USE_WIDTH: f32 = 510.;
/// The widest a foot button grows.
const BUTTON_MAX: f32 = 240.;
/// The room around a step's words, and the type of its parts.
const INSET: f32 = 22.;
const LINE_SIZE: f32 = 13.;
const LINE: TextStyle = TextStyle::new(LINE_SIZE, REGULAR).lh(20.);
const STRONG_SIZE: f32 = 14.;
const STRONG: TextStyle = TextStyle::new(STRONG_SIZE, SEMIBOLD).lh(18.);

/// The count of steps this run of the app opened, so that no two share a
/// serial: a press or an answer meant for one never reaches another.
static SERIALS: AtomicU64 = AtomicU64::new(0);

/// One step around a write, open over the editor or the Catalog.
pub struct Opened {
    serial: u64,
    /// The core opening the step writes through: the editor's under it for
    /// a save, or `own` for a deletion.
    token: OpeningToken,
    /// A deletion's own core opening, bound to the computer and connection
    /// the Catalog's card was drawn from. None for a save.
    own: Option<Box<Opening>>,
    /// The kept version a deletion deletes. None for a save.
    slot: Option<SlotReference>,
    /// The persona's title, and the name of the computer it is kept on.
    title: String,
    computer: Option<String>,
    /// The control the keyboard goes back to when a step opened straight
    /// from the Catalog closes.
    pub(crate) return_focus: Option<String>,
    /// What the editor held, in the shape the write carries it, when the
    /// review was opened or Create or Save copy was pressed. None for a
    /// deletion, or when a part of it wasn't known.
    carried: Option<Carried>,
    saved_slot: Option<SlotReference>,
    view: View,
}

/// What a step shows.
pub(super) enum View {
    /// The review of a new version, with the reservation it made: what
    /// Save new version sends. None once spent, or when none could be made.
    Review {
        review: Review,
        reservation: Option<Reservation>,
        problem: Option<String>,
    },
    /// The confirmation of one kept version. Its effect comes from the
    /// opening's own list, never the older list behind the dialog.
    Confirm {
        slot: SlotReference,
        original: Option<String>,
        problem: Option<String>,
    },
    /// What still uses the copy whose deletion was refused.
    InUse(InUse),
    /// A pressed write, from the moment it went out. `persona` is what the
    /// words call it; `earlier` marks a write to the computer from before
    /// this step, whose outcome Check again is settling.
    Write {
        asked: Asked,
        persona: String,
        stage: Stage,
        earlier: bool,
    },
    /// Nothing was sent, and why. Check again is offered only for the
    /// earlier unresolved write that blocked the press.
    Blocked {
        asked: Asked,
        said: String,
        check: Option<WriteTicket>,
    },
    Saved(saved::Page),
}

impl Opened {
    fn new(token: OpeningToken, title: &str, computer: Option<String>, view: View) -> Self {
        Self {
            serial: SERIALS.fetch_add(1, Ordering::Relaxed) + 1,
            token,
            own: None,
            slot: None,
            title: title.to_owned(),
            computer,
            return_focus: None,
            carried: None,
            saved_slot: None,
            view,
        }
    }

    #[cfg(test)]
    pub(crate) fn serial(&self) -> u64 {
        self.serial
    }

    /// The computer the step writes to.
    fn computer_id(&self, s: &App, window: WindowId) -> Option<ComputerId> {
        match &self.own {
            Some(opening) => Some(opening.binding().computer),
            None => editor_of(s, window, self.token).map(|editor| editor.entry.computer.clone()),
        }
    }

    /// Whether the step is a deletion's, standing over the Catalog rather
    /// than the editor.
    fn deletes(&self) -> bool {
        self.own.is_some()
    }

    fn title_words(&self, deletion: Option<&rules::Deletion>) -> String {
        match &self.view {
            View::Review { .. } => rules::review_title(&self.title),
            View::Confirm { .. } => deletion.map_or_else(
                || delete_title(&self.title),
                |review| review.title(&self.title),
            ),
            View::InUse(_) => rules::in_use_title(&self.title),
            View::Saved(page) => page.heading(&self.title),
            View::Write { asked, .. } | View::Blocked { asked, .. } => {
                if self.deletes() {
                    delete_title(&self.title)
                } else {
                    asked.title(&self.title)
                }
            }
        }
    }

    fn width(&self) -> f32 {
        match &self.view {
            View::Confirm { .. } => DELETE_WIDTH,
            View::InUse(_) => IN_USE_WIDTH,
            View::Saved(_) => editor::WIDTH,
            _ if self.deletes() => DELETE_WIDTH,
            _ => REVIEW_WIDTH,
        }
    }
}

pub(super) fn key(serial: u64, part: &str) -> String {
    format!("persona-save-{serial}-{part}")
}

/// A fresh key for a new write. A receipt lookup uses the original key.
fn fresh_key() -> RequestKey {
    RequestKey::new(&alfonso_core::wire::outbox::new_id()).expect("a new id is never empty")
}

/// The step `serial` open on top of window `window`, while that window is
/// open: an answer can come after its window has closed.
fn dialog_mut(s: &mut App, window: WindowId, serial: u64) -> Option<&mut Opened> {
    match s.windows.find_mut(window)?.dialog.as_mut() {
        Some(Dialog::PersonaSave(opened)) if opened.serial == serial => Some(&mut **opened),
        _ => None,
    }
}

fn dialog_of(s: &App, window: WindowId, serial: u64) -> Option<&Opened> {
    match s.windows.find(window)?.dialog.as_ref() {
        Some(Dialog::PersonaSave(opened)) if opened.serial == serial => Some(&**opened),
        _ => None,
    }
}

/// The editor of opening `token` in window `window`, on top or under a step.
fn editor_of(s: &App, window: WindowId, token: OpeningToken) -> Option<&editor::Opened> {
    let window = s.windows.find(window)?;
    window
        .dialog
        .iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .find_map(|dialog| match dialog {
            Dialog::PersonaEditor(opened) if opened.token() == token => Some(&**opened),
            _ => None,
        })
}

/// What a write from the editor carries, kept on its step so that the
/// editor can be found still holding exactly that before the write goes out
/// and when its receipt lands.
#[derive(Clone, Debug, PartialEq)]
enum Carried {
    /// A new persona, or a new version of the one edited: every part of
    /// it, as a flat draft, and the newer version of its base an edit took.
    Draft {
        flat: Box<FlatDraft>,
        taken_base: Option<ExactVersion>,
    },
    /// A copy: the name typed, and the revisions of all its
    /// parts, which move with every change to one of them.
    Copy { title: String, revisions: [u64; 4] },
}

/// What a write from `editor` would carry now. None when a part of it isn't
/// known: a part missing then and now is never taken for the same.
fn carried_by(editor: &editor::Opened) -> Option<Carried> {
    use alfonso_core::panes::persona_editor::draft::Field;
    match &editor.entry.start {
        Start::ForkCatalog { .. } | Start::ForkPrivate { .. } => {
            let draft = editor.draft();
            Some(Carried::Copy {
                title: draft.text(Field::Title)?.to_owned(),
                revisions: [
                    draft.revision(),
                    editor.lists.revision(),
                    editor.options.revision(),
                    editor.instructions.rules.revision(),
                ],
            })
        }
        Start::New | Start::Edit { .. } => review::flat(editor).ok().map(|flat| Carried::Draft {
            flat: Box::new(flat),
            taken_base: editor.draft().taken_base().cloned(),
        }),
    }
}

/// Whether `editor` still holds exactly what `carried` names. Nothing
/// carried, or nothing known now, is never the same.
fn still_carries(editor: &editor::Opened, carried: Option<&Carried>) -> bool {
    carried.is_some_and(|carried| carried_by(editor).as_ref() == Some(carried))
}

/// Whether the editor under step `opened` still holds exactly what the
/// step's write carries.
fn holds_as_carried(s: &App, window: WindowId, opened: &Opened) -> bool {
    editor_of(s, window, opened.token)
        .is_some_and(|editor| still_carries(editor, opened.carried.as_ref()))
}

/// The view that says why `reason` sent nothing for a write of `title`,
/// offering Check again when the computer waits on an earlier write whose
/// answer was lost. A version refused as not the newest shows that the
/// Catalog's list is out of date: it is read again, so that the next press
/// opens the newest one, as the words say.
fn blocked(
    s: &mut App,
    asked: Asked,
    reason: &NotReserved,
    title: &str,
    computer: Option<&str>,
) -> View {
    if matches!(
        reason,
        NotReserved::NotEligible(NotEligible::NotLatest | NotEligible::OtherVersion)
    ) {
        crate::source::persona_list::reread(s);
    }
    let check = if *reason == NotReserved::Busy {
        let here = ComputerId::new(crate::panes::catalog::personas::HERE);
        crate::shown::Shown::peek(&s.data.persona_list)
            .owner
            .unresolved_ticket(&here)
    } else {
        None
    };
    View::Blocked {
        asked,
        said: rules::not_sent(reason, title, computer),
        check,
    }
}

// --- The editor's main button --------------------------------------------------------

/// The editor's main button was pressed: Create or Save copy sends the
/// save at once, passing the gate; Review changes… opens the review. The
/// press acts only on the editor of opening `token` still open in window
/// `window`.
pub(crate) fn main_pressed(s: &mut App, window: WindowId, token: OpeningToken, tx: &mut Tx) {
    let Some(start) = editor_of(s, window, token).map(|editor| editor.entry.start.clone()) else {
        return;
    };
    match start {
        Start::Edit { .. } => open_review(s, window, token),
        Start::New => review::send_now(s, window, token, Asked::Create, tx),
        Start::ForkCatalog { .. } | Start::ForkPrivate { .. } => {
            review::send_now(s, window, token, Asked::Copy, tx)
        }
    }
}

#[cfg(test)]
pub(crate) fn main_pressed_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    tx: &mut Tx,
) {
    main_pressed(s, window, token, tx);
}

/// Covers the editor of opening `token` with a step showing `view`.
fn cover(s: &mut App, window: WindowId, token: OpeningToken, view: View) -> u64 {
    let (title, computer) = editor_of(s, window, token)
        .map(|editor| (editor_title(editor), editor.computer.clone()))
        .unwrap_or_default();
    let opened = Opened::new(token, &title, computer, view);
    let serial = opened.serial;
    s.cover_with_reader(
        window,
        Dialog::PersonaSave(Box::new(opened)),
        Some(ACTION_KEY.into()),
    );
    serial
}

/// What the steps call the editor's persona: the title typed, or the one
/// it opened on.
fn editor_title(editor: &editor::Opened) -> String {
    use alfonso_core::panes::persona_editor::draft::Field;
    editor
        .draft
        .text(Field::Title)
        .filter(|title| !title.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| match &editor.entry.start {
            Start::New => alfonso_core::panes::persona_editor::NEW_TITLE.into(),
            Start::ForkCatalog { title, .. }
            | Start::ForkPrivate { title, .. }
            | Start::Edit { title, .. } => title.clone(),
        })
}

// --- Check again ----------------------------------------------------------------------

fn check_offer(view: &View) -> Option<&WriteTicket> {
    match view {
        View::Write { stage, .. } => stage.unconfirmed_write(),
        View::Blocked { check, .. } => check.as_ref(),
        _ => None,
    }
}

/// Check again reads only the write shown when the button was drawn.
fn check_again(s: &mut App, window: WindowId, serial: u64, write: &WriteTicket) {
    let Some(opened) = dialog_of(s, window, serial) else {
        return;
    };
    if check_offer(&opened.view) != Some(write)
        || opened.computer_id(s, window).as_ref() != Some(write.computer())
    {
        return;
    }
    let owner = &crate::shown::Shown::peek(&s.data.persona_list).owner;
    if owner.unresolved_ticket(write.computer()).as_ref() != Some(write) {
        return;
    }
    if matches!(opened.view, View::Blocked { .. }) {
        let Some(earlier) = owner.unresolved(write.computer()) else {
            return;
        };
        let (asked, persona) = (Asked::of(earlier), rules::written(earlier));
        let opened = dialog_mut(s, window, serial).expect("still open");
        opened.view = View::Write {
            asked,
            persona,
            stage: Stage::Unknown(write.clone()),
            earlier: true,
        };
    }
    source::check(s, window, serial, write);
}

#[cfg(test)]
pub(crate) fn check_again_as_drawn(s: &mut App, window: WindowId, serial: u64) {
    if let Some(write) = dialog_of(s, window, serial)
        .and_then(|opened| check_offer(&opened.view))
        .cloned()
    {
        check_again(s, window, serial, &write);
    }
}

// --- Drawing ----------------------------------------------------------------------------

pub(super) fn words(said: impl Into<String>, style: TextStyle, ink: rune::Color) -> El {
    text(said.into()).font(style).color(ink).min_w(0.)
}

/// A foot button of step `serial` that runs `act` on a press or Return.
fn button(
    s: &InWindow,
    serial: u64,
    part: &str,
    label: &str,
    weight: Weight,
    enabled: bool,
    act: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> FootAction {
    let p = &s.palette;
    let (_, width) = action::draw(p, label, weight, Size::Form, None, BUTTON_MAX);
    let control = action::button(p, label, weight, Size::Form, enabled)
        .key(key(serial, part))
        .tab_index(BODY_TAB);
    let control = if enabled {
        crate::ui::pressable(control, act)
    } else {
        control
    };
    FootAction::fixed(control, width)
}

/// Close, or Cancel: closes the step as Esc does.
fn close_button(s: &InWindow, serial: u64, label: &str) -> FootAction {
    button(
        s,
        serial,
        "close",
        label,
        Weight::Plain,
        true,
        crate::dialog::close_pressed,
    )
}

/// The body and foot of a pressed write, or of one that couldn't go.
fn outcome(s: &InWindow, opened: &Opened) -> (El, Vec<FootAction>) {
    let p = &s.palette;
    let (window, serial) = (s.id(), opened.serial);
    let computer = opened.computer.as_deref();
    let (said, alert) = match &opened.view {
        View::Write {
            asked,
            persona,
            stage,
            earlier,
        } => {
            let said = match stage {
                Stage::Made | Stage::NotMade if *earlier => rules::earlier_settled(computer),
                stage => stage.words(*asked, persona, computer).unwrap_or_default(),
            };
            let alert = match stage {
                Stage::Refused(_) | Stage::NotSent | Stage::Unknown(_) => true,
                Stage::NotMade => !*earlier,
                Stage::Sent(_) | Stage::Checking(_) | Stage::Made => false,
            };
            (said, alert)
        }
        View::Blocked { said, .. } => (said.clone(), true),
        _ => (String::new(), false),
    };
    let body = col()
        .key(key(serial, "said"))
        .w_full()
        .min_w(0.)
        .gap(INSET)
        .child(words(rules::subject(&opened.title, computer), STRONG, p.ink).wrap_anywhere())
        .child({
            let line = words(said, LINE, if alert { p.danger } else { p.ink })
                .shrink()
                .wrap();
            if alert { line.role("alert") } else { line }
        });
    let mut actions = vec![close_button(s, serial, rules::CLOSE)];
    if let Some(write) = check_offer(&opened.view).cloned() {
        actions.push(button(
            s,
            serial,
            "check-again",
            rules::CHECK_AGAIN,
            Weight::Primary,
            true,
            move |s: &mut App, _: &mut Tx| check_again(s, window, serial, &write),
        ));
    }
    (body, actions)
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let confirmation = delete::review(s, opened);
    let title = opened.title_words(confirmation.as_ref().map(|(_, review)| review));
    let (body, actions) = match &opened.view {
        View::Saved(page) => saved::draw(s, opened, page),
        View::Review { .. } => review::draw(s, opened),
        View::Confirm { .. } | View::InUse(_) => delete::draw(s, opened, confirmation),
        View::Write { .. } | View::Blocked { .. } => {
            let (body, actions) = outcome(s, opened);
            (row().w_full().min_w(0.).padding(INSET).child(body), actions)
        }
    };
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    foot.hide_escape_hint();
    foot.actions = actions;
    Frame {
        width: opened.width(),
        label: title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: false,
        head: Head::new(s, title),
        body,
        foot,
    }
}
