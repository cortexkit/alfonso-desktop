//! Choosing a new Alfonso's creature on an import's project page: Change…
//! beside Another avatar, or a press on the creature, opens the creature
//! picker the details of an Alfonso change its avatar with, under that
//! Alfonso's card. Use this avatar puts the candidate on the card and
//! Cancel leaves it as it was; nothing is sent until Import. While the
//! picker is open the page's Next is off, so the review never shows a
//! creature the person hasn't taken.

use alfonso_core::panes::details_dialog as rules;
use alfonso_core::panes::import049::ChatRef;
use rune::{KeyEvent, LiveRegion, Mods, Tx};

use super::{change_alfonso, opened, opened_mut};
use crate::creatures::avatar_kind;
use crate::dialog::avatar_picker::{self as shared, Actions, Choosing, Keys};
use crate::state::{App, Which, WindowId};

/// The keys of the picker's parts on a project's page. One picker is open
/// at a time, so the keys name no card.
pub(in crate::dialog) const KEYS: Keys = Keys {
    prefix: "import049-picker",
    randomize: "import049-picker-randomize",
    cancel: "import049-picker-cancel",
    use_it: "import049-picker-use",
};

pub(super) const ACTIONS: Actions = Actions {
    pick,
    randomize,
    recall,
    cancel,
    use_it,
};

/// The key of Change… on the card at `at`.
pub(crate) fn change_key(at: usize) -> String {
    format!("import049-change-avatar-{at}")
}

/// The picker open on the page, with the chat whose Alfonso it chooses for.
pub(super) fn choosing(s: &App, which: impl Which) -> Option<(&ChatRef, &Choosing)> {
    opened(s, which)?
        .choosing
        .as_ref()
        .map(|(chat, choosing)| (chat, &**choosing))
}

fn choosing_mut(s: &mut App, which: impl Which) -> Option<&mut Choosing> {
    opened_mut(s, which)?
        .choosing
        .as_mut()
        .map(|(_, choosing)| &mut **choosing)
}

/// Change…, or a press on the creature: the picker over the Alfonso
/// continuing `chat`, under its card, the keyboard on its type.
pub(super) fn open(s: &mut App, chat: &ChatRef, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(present) = opened(s, which).and_then(|opened| {
        opened
            .setup
            .projects
            .iter()
            .flat_map(|project| &project.alfonsos)
            .find(|one| one.chat == *chat)
            .map(|one| one.avatar.clone())
    }) else {
        return;
    };
    let Some(choosing) = Choosing::open(&present) else {
        return;
    };
    let first = choosing.first();
    let Some(opened) = opened_mut(s, which) else {
        return;
    };
    opened.choosing = Some((chat.clone(), Box::new(choosing)));
    s.wake_for_poll();
    crate::ui::focus_when_shown(tx, KEYS.tile(first));
    KEYS.reveal(tx);
    tx.instant();
}

fn pick(s: &mut App, at: usize, tx: &mut Tx) {
    if choosing_mut(s, tx.window_key()).is_some_and(|choosing| choosing.picker.pick(at)) {
        changed(s, tx);
    }
}

fn randomize(s: &mut App, tx: &mut Tx) {
    if choosing_mut(s, tx.window_key()).is_some_and(Choosing::randomize) {
        changed(s, tx);
    }
}

fn recall(s: &mut App, at: usize, tx: &mut Tx) {
    if choosing_mut(s, tx.window_key()).is_some_and(|choosing| choosing.picker.recall(at)) {
        changed(s, tx);
    }
}

/// The candidate changed: a screen reader hears its type, and its
/// pictures are drawn.
fn changed(s: &mut App, tx: &mut Tx) {
    KEYS.reveal(tx);
    if let Some(kind) = choosing(s, tx.window_key())
        .and_then(|(_, choosing)| avatar_kind(&choosing.picker.candidate().wire))
    {
        tx.announce(
            format!("{}: {}", rules::AVATAR, kind.label),
            LiveRegion::Polite,
        );
    }
    s.wake_for_poll();
    tx.instant();
}

/// Cancel, or Esc: the card keeps the creature it had.
fn cancel(s: &mut App, tx: &mut Tx) {
    close(s, tx, false);
}

/// Use this avatar: the candidate goes on the card. Nothing is sent.
fn use_it(s: &mut App, tx: &mut Tx) {
    close(s, tx, true);
}

fn close(s: &mut App, tx: &mut Tx, take: bool) {
    let which = s.windows.id_of(tx.window_key());
    let Some((chat, choosing)) = opened_mut(s, which).and_then(|opened| opened.choosing.take())
    else {
        return;
    };
    if take && let Some(avatar) = choosing.chosen() {
        change_alfonso(s, which, &chat, |alfonso, _| {
            alfonso.avatar = avatar;
            true
        });
    }
    let at = opened(s, which).and_then(|opened| {
        let super::Stage::Project(page) = opened.stage else {
            return None;
        };
        opened
            .setup
            .projects
            .get(page)?
            .alfonsos
            .iter()
            .position(|one| one.chat == chat)
    });
    if let Some(at) = at {
        crate::ui::focus_when_shown(tx, change_key(at));
    }
    tx.instant();
}

/// The picker's keys while it is open: Esc is Cancel, and Left, Right and
/// R act on it while it holds the keyboard. Returns whether the key was
/// the picker's.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    if choosing(s, which).is_none() || ev.mods != Mods::default() {
        return false;
    }
    if ev.key == rune::Key::Escape {
        cancel(s, tx);
        return true;
    }
    if !KEYS.holds(tx.focused()) {
        return false;
    }
    shared::key(
        s,
        ev,
        tx,
        |s, by| choosing(s, which).and_then(|(_, choosing)| choosing.picker.step(by)),
        &KEYS,
        ACTIONS,
    )
}

/// Takes the picker's pictures drawn since and starts those it shows now.
/// Returns whether a picture arrived.
pub(super) fn refresh(s: &mut App, which: WindowId) -> bool {
    let Some(update) =
        choosing(s, which).and_then(|(_, picker)| picker.update(s.creatures.drawn_scale()))
    else {
        return false;
    };
    let wake = s.poll_waker();
    choosing_mut(s, which).is_some_and(|picker| update(picker, wake))
}

/// Opens the picker under the first Alfonso's card of the page shown, in a
/// scene, its pictures drawn at once, as a picture keeps only its first
/// frames.
pub(crate) fn scene(s: &mut App) {
    let which = s.windows.first_id();
    let Some(opened) = opened_mut(s, which) else {
        return;
    };
    let super::Stage::Project(page) = opened.stage else {
        return;
    };
    let Some(first) = opened
        .setup
        .projects
        .get(page)
        .and_then(|project| project.alfonsos.first())
    else {
        return;
    };
    let chat = first.chat.clone();
    let Some(mut choosing) = Choosing::open(&first.avatar) else {
        return;
    };
    choosing.draw_now(2.);
    opened.choosing = Some((chat, Box::new(choosing)));
}
