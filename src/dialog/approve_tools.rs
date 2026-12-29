//! Approve tools: the dialog Review all… opens in the Catalog's tool area,
//! which approves many of one connection's held tools with one press and one
//! verification by this computer. What it lists, what is ticked and what a
//! press asks for are core's
//! (`alfonso_core::panes::connections::tools::approve_all`); the call and
//! the tool lists are `source::connection_tools`'s; `draw` draws it.
//!
//! The dialog acts on one connection, so one window at most holds it
//! ([`super::one_holder`]). Approve is an ordinary press through the input
//! gate and goes out once, as one operation naming every ticked tool. The
//! button is drawn anew at every change to the rows and their ticks, and a
//! row at every change to what it shows, so a press begun before a change
//! ends on nothing.
//!
//! The dialog can be closed while the approval is out. The approval can't
//! be taken back, so its answer still comes: the tool area's rows wait for
//! it and for the list read after it, and a tool the refusal names says why
//! on its own row.

use std::sync::atomic::{AtomicU64, Ordering};

use alfonso_core::panes::connections::tools::approve_all::{Followed, Line, Place, Review, Step};
use alfonso_core::panes::connections::tools::shared::Stamp;
use alfonso_core::panes::connections::tools::target::Target;
use alfonso_core::wire::connections::tools::Refused;
use rune::{Key, KeyEvent, Mods, Tx};

use super::Dialog;
use super::one_holder::{By, Handed, Held};
use crate::shown::Shown;
use crate::source::connection_tools as source;
use crate::state::{App, Which, WindowId};

mod draw;
pub(super) use draw::draw;
pub(crate) mod sample;

/// The list of tools, which holds the keyboard as one stop.
pub(crate) const LIST: &str = "approve-tools-list";
/// Closes the dialog and sends nothing.
pub(crate) const CANCEL: &str = "approve-tools-cancel";
/// Approves the ticked tools.
pub(crate) const APPROVE: &str = "approve-tools-approve";

/// Counts the openings of this session, so a press drawn for one opening
/// never acts on another.
static OPENINGS: AtomicU64 = AtomicU64::new(0);

/// The dialog as one window holds it.
pub struct Opened {
    opening: u64,
    review: Review,
    /// The plugin's title or the added server's name.
    owner: String,
    /// The tools were approved, or the list or connection it belongs to is
    /// gone: it closes at its window's next poll.
    over: bool,
    /// The list holds the keyboard, so the line reached is marked.
    list_keys: bool,
    /// The Review all… that opened it, and that button's pane, for the
    /// keyboard to go back to.
    opener: String,
    pane: u64,
    /// The place of the line in sight when the dialog is first drawn: the
    /// one the keyboard stands on, which can be far down in a dialog that
    /// moved here from another window.
    first_sight: Option<String>,
}

impl Opened {
    pub(super) fn holds_changes(&self) -> bool {
        !self.over && self.review.picked()
    }
}

impl Opened {
    fn new(review: Review, owner: &str, opener: String, pane: u64) -> Self {
        Self {
            opening: OPENINGS.fetch_add(1, Ordering::Relaxed),
            first_sight: here(&review),
            review,
            owner: owner.to_owned(),
            over: false,
            list_keys: false,
            opener,
            pane,
        }
    }

    /// The connection the dialog acts on, which one window at most shows.
    pub(super) fn held(&self) -> Held {
        Held::ApproveTools(self.review.target().connection_id.clone())
    }

    /// Whether the dialog has nothing left to do.
    pub(super) fn over(&self) -> bool {
        self.over
    }

    /// Where the keyboard goes once the dialog closes: back to Review all…
    /// while it can be pressed, else to its pane.
    pub(super) fn return_focus(&self, s: &App) -> String {
        let opens = !self.over
            && Review::open(
                &Shown::peek(&s.data.connection_tools).shared,
                self.review.target(),
            )
            .is_some();
        if opens {
            self.opener.clone()
        } else {
            crate::holder::pane_key(self.pane)
        }
    }

    #[cfg(test)]
    pub(crate) fn review(&self) -> &Review {
        &self.review
    }
}

/// The dialog on top of the window `which`, if it is one.
pub(crate) fn top(s: &App, which: impl Which) -> Option<&Opened> {
    match Shown::peek(&s.windows.get(which).dialog) {
        Some(Dialog::ApproveTools(opened)) => Some(opened),
        _ => None,
    }
}

/// The key of the part a press ticks on the line of `place` in the dialog on
/// top of the window `which`.
#[cfg(test)]
pub(crate) fn line_key_of(s: &App, which: impl Which, place: &Place) -> Option<String> {
    Some(draw::line_key(&id_of(s, which, place)?))
}

/// The key of the button at the end of the heading of `label`.
#[cfg(test)]
pub(crate) fn all_key_of(label: alfonso_core::wire::connections::tools::Label) -> &'static str {
    draw::all_key(label)
}

/// The key of the arrow on the line of `place`.
#[cfg(test)]
pub(crate) fn arrow_key_of(s: &App, which: impl Which, place: &Place) -> Option<String> {
    Some(draw::arrow_key(&id_of(s, which, place)?))
}

#[cfg(test)]
fn id_of(s: &App, which: impl Which, place: &Place) -> Option<String> {
    let review = &top(s, which)?.review;
    let mut lines = review.lines().into_iter();
    let line = lines.find(|&line| review.place(line) == *place)?;
    Some(draw::line_id(review, line))
}

/// Changes the dialog on top of the window `which` by `change`, drawing it
/// again only when that says something shown changed.
fn edit(s: &mut App, which: impl Which, change: impl FnOnce(&mut Opened) -> bool) -> bool {
    let mut changed = false;
    Shown::apply(&mut s.windows.get_mut(which).dialog, |dialog| {
        if let Some(Dialog::ApproveTools(opened)) = dialog {
            changed = change(opened);
        }
        changed
    });
    changed
}

/// Changes every open dialog of this kind, in each window, on top or under
/// another. True when something shown changed.
fn each(s: &mut App, mut change: impl FnMut(&App, WindowId, &mut Opened) -> bool) -> bool {
    let mut any = false;
    for window in s.windows.ids() {
        let state = s.windows.get(window);
        let ours = |dialog: &Dialog| matches!(dialog, Dialog::ApproveTools(_));
        if Shown::peek(&state.dialog).as_ref().is_some_and(ours) {
            // Taken out while it changes, so `change` can read the app.
            let mut held = Shown::quiet(&mut s.windows.get_mut(window).dialog).take();
            let changed = match &mut held {
                Some(Dialog::ApproveTools(opened)) => change(s, window, opened),
                _ => false,
            };
            Shown::apply(&mut s.windows.get_mut(window).dialog, |dialog| {
                *dialog = held;
                changed
            });
            any |= changed;
        }
        for at in 0..Shown::peek(&s.windows.get(window).covered_dialogs).len() {
            if !ours(&Shown::peek(&s.windows.get(window).covered_dialogs)[at].0) {
                continue;
            }
            let mut covered =
                std::mem::take(Shown::quiet(&mut s.windows.get_mut(window).covered_dialogs));
            let changed = match &mut covered[at].0 {
                Dialog::ApproveTools(opened) => change(s, window, opened),
                _ => false,
            };
            Shown::apply(&mut s.windows.get_mut(window).covered_dialogs, |held| {
                *held = covered;
                changed
            });
            any |= changed;
        }
    }
    any
}

/// The place the list keeps for `line`, by which it is scrolled into sight.
fn slot(review: &Review, line: Line) -> String {
    draw::slot_key(&draw::line_id(review, line))
}

/// [`slot`] for the line the keyboard stands on.
fn here(review: &Review) -> Option<String> {
    let lines = review.lines();
    Some(slot(review, lines[review.at(&lines)?]))
}

/// Opens the dialog for `target`, whose tools belong to `owner`, from the
/// press `tx` handles on `opener` in the pane `pane`. Another window holding
/// it is brought forward instead. Nothing opens while the list isn't known
/// to be current or one of its tools is being changed.
pub(crate) fn open(
    s: &mut App,
    target: &Target,
    owner: &str,
    opener: String,
    pane: u64,
    tx: &mut Tx,
) {
    if tx.key_repeat() {
        return;
    }
    let held = Held::ApproveTools(target.connection_id.clone());
    let window = match s.hand_over(&held, By::Press(tx)) {
        Handed::Here(window) => {
            let shared = &Shown::peek(&s.data.connection_tools).shared;
            let Some(review) = Review::open(shared, target) else {
                return;
            };
            let opened = Opened::new(review, owner, opener, pane);
            s.place_dialog(window, Dialog::ApproveTools(Box::new(opened)));
            window
        }
        // It comes as it stood, and closes to this window's button.
        Handed::Moved(window, dialog) => {
            s.place_dialog(window, dialog);
            edit(s, window, |opened| {
                opened.opening = OPENINGS.fetch_add(1, Ordering::Relaxed);
                opened.opener = opener;
                opened.pane = pane;
                opened.first_sight = here(&opened.review);
                true
            });
            window
        }
        Handed::There(_) => return,
    };
    // To the list, not to a button: a stray Return approves nothing.
    crate::ui::focus_when_shown(tx, LIST);
    debug_assert!(top(s, window).is_some());
    tx.instant();
}

/// The dialog a picture shows, over the scene's window, with `change` done
/// to its review. It goes through the same checks as a press, and gives the
/// scene no way to send anything.
pub(crate) fn open_for_scene(
    s: &mut App,
    target: &Target,
    owner: &str,
    change: impl FnOnce(&mut Review),
) {
    let shared = &Shown::peek(&s.data.connection_tools).shared;
    let mut review = Review::open(shared, target).expect("the scene's tools can be approved");
    change(&mut review);
    let opened = Opened::new(review, owner, String::new(), 0);
    s.open_dialog(None, Dialog::ApproveTools(Box::new(opened)));
}

/// Has the dialog a picture shows wait for this computer, as it does once an
/// approval went out. Nothing is sent.
pub(crate) fn wait_for_scene(s: &mut App) {
    let shared = &Shown::peek(&s.data.connection_tools).shared;
    let batch = top(s, None)
        .and_then(|opened| opened.review.check(shared, opened.review.revision()))
        .expect("the scene's ticks can be approved");
    let sent = source::batch_going(s, &batch).expect("no other approval is out");
    edit(s, None, |opened| {
        opened.review.went(sent);
        true
    });
}

/// Follows the tool lists in every window: a row that changed says so, and
/// a dialog whose list or connection is gone, or whose window shows other
/// tools now, closes. True when what a dialog shows changed.
pub(crate) fn follow(s: &mut App) -> bool {
    let changed = each(s, |s, window, opened| {
        if opened.over {
            return false;
        }
        let shows = crate::panes::catalog::tools::shows(s, window, opened.review.target());
        let shared = &Shown::peek(&s.data.connection_tools).shared;
        match opened.review.follow(shared) {
            Followed::Same if shows => false,
            Followed::Changed if shows => true,
            _ => {
                opened.over = true;
                true
            }
        }
    });
    if changed {
        // The window closes an over dialog in its own poll.
        s.wake_for_poll();
    }
    changed
}

/// The approval stamped `sent` came to `result`: the dialog that waits for
/// it closes, or stays with its ticks and says why.
pub(crate) fn answered(s: &mut App, sent: Stamp, result: &Result<(), Refused>) -> bool {
    let changed = each(s, |_, _, opened| {
        if !opened.review.sent(sent) {
            return false;
        }
        match result {
            Ok(()) => opened.over = true,
            Err(refused) => opened.review.refused(refused),
        }
        true
    });
    if changed {
        s.wake_for_poll();
    }
    changed
}

// ---- Presses

/// A press on Approve, drawn for the opening `opening` at the review's
/// revision `revision`: while everything shown still stands and the input
/// gate lets the press through, the approval goes out once.
fn press(s: &mut App, opening: u64, revision: u64, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = top(s, window).filter(|opened| opened.opening == opening && !opened.over)
    else {
        return;
    };
    if !crate::panes::catalog::tools::shows(s, window, opened.review.target()) {
        return;
    }
    // Checked before the gate, which uses up the press's one authorisation.
    let shared = &Shown::peek(&s.data.connection_tools).shared;
    let Some(batch) = opened.review.check(shared, revision) else {
        return;
    };
    if !s.allows(APPROVE, &batch.operation(), tx) {
        return;
    }
    let Some(sent) = source::batch_going(s, &batch) else {
        return;
    };
    edit(s, window, |opened| {
        opened.review.went(sent);
        true
    });
    source::approve(s, batch, sent);
    // The button can't be pressed now, so the keyboard waits in the list.
    crate::ui::focus(tx, LIST);
    tx.instant();
}

/// A press on the line of `place`: ticks or unticks it, and brings the
/// keyboard there.
fn tick(s: &mut App, opening: u64, place: &Place, tx: &mut Tx) {
    at(s, opening, place, tx, |review| review.toggle(place));
}

/// A press on the button at the end of a group's heading: ticks or unticks
/// the whole group, as a press on its box does. The keyboard stays where it
/// is, on the button when a key pressed it.
fn tick_all(s: &mut App, opening: u64, place: &Place, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let changed = edit(s, tx.window_key(), |opened| {
        opened.opening == opening && opened.review.toggle(place)
    });
    if changed {
        tx.instant();
    }
}

/// A press on the arrow of the tool `tool`: opens or closes its description.
fn show(s: &mut App, opening: u64, tool: &str, tx: &mut Tx) {
    let place = Place::Tool(tool.to_owned());
    at(s, opening, &place, tx, |review| review.show(tool, None));
}

fn at(
    s: &mut App,
    opening: u64,
    place: &Place,
    tx: &mut Tx,
    change: impl FnOnce(&mut Review) -> bool,
) {
    let changed = edit(s, tx.window_key(), |opened| {
        if opened.opening != opening {
            return false;
        }
        opened.review.go_to(place);
        change(&mut opened.review);
        true
    });
    if changed {
        crate::ui::focus(tx, LIST);
        tx.instant();
    }
}

// ---- Keys

/// The list's keys: the arrows, Home and End walk its groups and tools,
/// Space ticks the one reached, and Right and Left open and close its
/// description. Return is left alone, so it approves only on the button.
fn list_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Tab {
        return tab(s, ev, tx);
    }
    // A heading's button takes its own keys.
    if ev.mods != Mods::default() || tx.focused() != Some(LIST) {
        return false;
    }
    let step = match &ev.key {
        Key::Up => Some(Step::Up),
        Key::Down => Some(Step::Down),
        Key::Home => Some(Step::First),
        Key::End => Some(Step::Last),
        Key::Left | Key::Right => None,
        Key::Text(space) if space == " " => None,
        _ => return false,
    };
    let repeat = tx.key_repeat();
    let mut reached = None;
    let changed = edit(s, tx.window_key(), |opened| {
        let review = &mut opened.review;
        match (step, &ev.key) {
            (Some(step), _) => {
                let before = review.at(&review.lines());
                reached = review.go(step);
                reached != before
            }
            (None, Key::Right) => review.show_here(true),
            (None, Key::Left) => review.show_here(false),
            (None, _) => !repeat && review.toggle_here(),
        }
    });
    if reached.is_some() {
        reveal(s, tx);
    }
    if changed {
        tx.instant();
    }
    true
}

/// Scrolls the line the keyboard stands on into sight.
fn reveal(s: &App, tx: &mut Tx) {
    if let Some(slot) = top(s, tx.window_key()).and_then(|opened| here(&opened.review)) {
        tx.scroll_into_view_in(LIST, slot);
    }
}

/// Tab, or Shift+Tab, while the keyboard is in the list: it stops at each
/// group's box and then at its button, one group after another, and goes on
/// to Cancel. From a tool it goes to its group's button, or back to its
/// group's box. The list builds only the lines near sight, so Rune's own
/// order of what is drawn would miss the far groups.
fn tab(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    enum To {
        Box(usize),
        Button(usize),
    }
    let mods = ev.mods;
    let Some(opened) = top(s, tx.window_key()) else {
        return false;
    };
    let review = &opened.review;
    if mods.cmd || mods.ctrl || mods.alt || mods.logo || review.waiting() {
        return false;
    }
    let groups = review.groups();
    let on_button = groups
        .iter()
        .position(|label| tx.focused() == Some(draw::all_key(*label)));
    let here = review
        .group_here()
        .and_then(|here| groups.iter().position(|label| *label == here))
        .unwrap_or(0);
    let to = match (on_button, mods.shift) {
        (None, false) => To::Button(here),
        (None, true) if !review.on_heading() => To::Box(here),
        // Before the first group: the dialog's Close.
        (None, true) if here == 0 => return false,
        (None, true) => To::Button(here - 1),
        (Some(at), true) => To::Box(at),
        (Some(at), false) if at + 1 < groups.len() => To::Box(at + 1),
        (Some(_), false) => {
            crate::ui::focus(tx, CANCEL);
            return true;
        }
    };
    let (label, focus) = match to {
        To::Box(at) => (groups[at], LIST),
        To::Button(at) => (groups[at], draw::all_key(groups[at])),
    };
    // From a tool to its own group's button the keyboard keeps its line:
    // the heading stays in place over it.
    if !matches!(to, To::Button(at) if at == here) {
        edit(s, tx.window_key(), |opened| {
            opened.review.go_to(&Place::Group(label));
            true
        });
    }
    reveal(s, tx);
    crate::ui::focus_when_shown(tx, focus);
    tx.instant();
    true
}

/// Notes whether the list holds the keyboard, so the line reached is marked
/// only then.
fn list_focus(s: &mut App, focused: bool, tx: &mut Tx) {
    edit(s, tx.window_key(), |opened| {
        std::mem::replace(&mut opened.list_keys, focused) != focused
    });
}

/// The keys no control took: an arrow up or down goes back to the list from
/// wherever the keyboard is in the dialog.
pub(super) fn key(_: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || !matches!(ev.key, Key::Up | Key::Down) {
        return false;
    }
    crate::ui::focus(tx, LIST);
    true
}
