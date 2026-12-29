//! The step before a new recovery key, for a person whose other computers
//! already share one: use the same key here, or make a second one all the
//! same. It stands before the first step of the dialog that makes a key, or,
//! where only the vault's answer to Continue names the shared key, between
//! that answer and the words. What it offers and says is core's
//! ([`alfonso_core::sign_ins::recovery::one_key`]).
//!
//! It sends nothing for "Use the same key", which opens the dialog that takes
//! an existing key. Leaving it does nothing either: a key the vault prepared
//! is stored only once it is confirmed, and ends by itself after ten minutes.

use alfonso_core::sign_ins::key_import::Target;
use alfonso_core::sign_ins::recovery::one_key::{self as rules, Second};
use alfonso_core::sign_ins::recovery::{Ids, Intent, Step, prepare_operation};
use alfonso_core::sign_ins::recovery_choice::Way;
use alfonso_core::wire::recovery::Prepared;
use rune::{Cursor, Tx, col};

use super::recovery_key::{WIDTH, allowed, button, para};
use super::{BODY_TAB, Dialog, Foot, Frame, Ground, Head, Weight, foot_action};
use crate::panes::sign_ins::recovery as page;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{S12, S16};

pub(crate) const USE_THEIRS: &str = "recovery-use-theirs";
pub(crate) const MAKE_SECOND: &str = "recovery-make-second";

pub struct Opened {
    target: Target,
    asked: Asked,
    /// The page the window showed when the step opened. The step goes with it.
    view: String,
}

/// What the person asked for before the step came.
pub(crate) enum Asked {
    /// A new key, before anything went to the vault.
    ForAKey(Intent),
    /// A new key that the vault has prepared.
    Prepared {
        intent: Intent,
        /// How a first key is to be kept; none for one that replaces a key.
        way: Option<Way>,
        /// The vault's answer, words and all. It is dropped, which wipes the
        /// words, once its time is over.
        key: Option<Prepared>,
    },
}

/// The key to offer before a new one is made, which `prepared` may name, or
/// none: when no key is shared, and once the person chose a second key.
pub(crate) fn offered(s: &App, prepared: Option<&Prepared>) -> Option<Target> {
    let page = &s.panes.sign_ins.recovery;
    rules::offered(page.known.status.as_ref(), prepared)
        .filter(|target| page.second.as_ref() != Some(&target.expect_id))
}

pub(crate) fn open(s: &mut App, which: impl Which, target: Target, asked: Asked) {
    let view = s.view_of(which).id.clone();
    s.open_dialog(
        which,
        Dialog::RecoveryOneKey(Box::new(Opened {
            target,
            asked,
            view,
        })),
    );
}

pub(crate) fn opened(s: &App, window: WindowId) -> Option<&Opened> {
    if !s.windows.has(window) {
        return None;
    }
    match s.windows.get(window).dialog.as_ref()? {
        Dialog::RecoveryOneKey(opened) => Some(opened),
        _ => None,
    }
}

fn opened_mut(s: &mut App, window: WindowId) -> Option<&mut Opened> {
    if !s.windows.has(window) {
        return None;
    }
    match s.windows.get_mut(window).dialog.as_mut()? {
        Dialog::RecoveryOneKey(opened) => Some(opened),
        _ => None,
    }
}

impl Opened {
    /// How a second key goes on at `now`.
    fn second(&self, now: i64) -> Second {
        match &self.asked {
            Asked::ForAKey(_) => Second::FromTheStart,
            Asked::Prepared { key: None, .. } => Second::Anew,
            Asked::Prepared { key: Some(key), .. } => rules::second(Some(&Ids::of(key)), now),
        }
    }

    /// Whether "Make a second key" needs a fresh check by the vault rather
    /// than the one the person already completed for the prepared key.
    fn checks(&self, now: i64) -> bool {
        self.second(now) == Second::Anew
    }
}

/// Closes a step whose page was left, and wipes the words of a prepared key
/// whose ten minutes are over. Returns whether a dialog changed.
pub(crate) fn update(s: &mut App) -> bool {
    let now = page::shown_now(s);
    let mut changed = false;
    for window in s.windows.ids() {
        let Some(opened) = opened(s, window) else {
            continue;
        };
        if opened.view != s.view_of(window).id {
            s.close_dialog(window);
            changed = true;
            continue;
        }
        let over = opened.second(now) == Second::Anew;
        if over
            && matches!(&opened.asked, Asked::Prepared { key: Some(_), .. })
            && let Some(opened) = opened_mut(s, window)
            && let Asked::Prepared { key, .. } = &mut opened.asked
        {
            *key = None;
            changed = true;
        }
    }
    changed
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let now = page::shown_now(s);
    let ready = !opened.checks(now) || page::check_ready(s, now);
    let mut foot = Foot::new([]);
    foot.cancel = true;
    foot.actions.push(
        foot_action(s, MAKE_SECOND, rules::MAKE_SECOND, Weight::Plain).bind(|el| {
            el.focusable(ready)
                .disabled(!ready)
                .tab_index(BODY_TAB)
                .press_on_return()
                .cursor(if ready {
                    Cursor::Pointer
                } else {
                    Cursor::Default
                })
                .on_press(second_pressed)
        }),
    );
    foot.actions.push(button(
        s,
        USE_THEIRS,
        rules::USE_THEIRS,
        true,
        theirs_pressed,
    ));
    Frame {
        width: WIDTH,
        label: rules::TITLE.into(),
        ground: Ground::Flat(s.palette.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, rules::TITLE),
        body: col()
            .w_full()
            .min_w(0.)
            .padding(S16)
            .gap(S12)
            .child(para(s, &rules::text(&opened.target.expect_id))),
        foot,
    }
}

/// "Use the same key": the dialog that takes an existing key takes the step's
/// place, and a prepared key goes with the step. Nothing is sent.
fn theirs_pressed(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() {
        return;
    }
    let Some(target) = opened(s, window).map(|opened| opened.target.clone()) else {
        return;
    };
    super::recovery_import::open(s, window, target);
    tx.instant();
}

/// "Make a second key": on to a key of this computer's own, as without the
/// step. Only what goes to the vault passes the input gate: a new key where
/// the prepared one's time is over, and the passkey file's part of the chain
/// that Continue began.
fn second_pressed(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() {
        return;
    }
    let now = page::now(s);
    let Some(opened) = opened(s, window) else {
        return;
    };
    let second = opened.second(now);
    if opened.checks(now) && !page::check_ready(s, now) {
        return;
    }
    if let Asked::Prepared { intent, way, .. } = &opened.asked {
        let sends = second == Second::Anew || *way == Some(Way::Passkey);
        let operation = way.map_or_else(
            || prepare_operation(intent.replaces()),
            Way::prepare_operation,
        );
        if sends && !allowed(s, MAKE_SECOND, Some(operation), tx) {
            return;
        }
    }
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let id = opened.target.expect_id.clone();
    let asked = std::mem::replace(&mut opened.asked, Asked::ForAKey(Intent::Create));
    page::chose_second(s, id);
    match asked {
        Asked::ForAKey(intent) => super::recovery_key::open(s, window, Step::intro(intent)),
        Asked::Prepared { intent, way, key } => {
            let key = key.filter(|_| second == Second::Prepared);
            match (way, key) {
                (Some(way), Some(key)) => super::recovery_choice::resume(s, window, way, key, tx),
                (Some(way), None) => super::recovery_choice::prepare(s, window, way, tx),
                (None, Some(key)) => super::recovery_key::resume(s, window, intent, key),
                (None, None) => super::recovery_key::prepare(s, window, intent, tx),
            }
        }
    }
    tx.instant();
}
