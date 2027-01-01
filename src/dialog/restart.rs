//! The question before Alfonso restarts into a version that waits, which
//! Restart Alfonso… on Settings' Updates page opens. Restarting closes
//! every window, so the question says what that costs, and names anything
//! that would be lost. Later, Escape and the close button leave everything
//! as it is.
//!
//! Restart is one press through the input gate
//! ([`Operation::restart_alfonso`]) and runs one command
//! (`source/app_update.rs`). The app closes only on that command's answer
//! `started`; any other answer is said here, and the app stays open.

use std::time::Instant;

use alfonso_core::app_update::{self as rules, Said};
use alfonso_core::gate::{DWELL, Operation};
use rune::{Color, El, Tx, col, text};

use super::one_holder::Held;
use super::{Dialog, Foot, FootAction, Frame, Ground, Head};
use crate::shown::Shown;
use crate::source::app_update;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{QUESTION, S4, S16};

pub(crate) mod scenes;

/// The dialog's two buttons.
pub(crate) const LEAVE: &str = "restart-later";
pub(crate) const RESTART: &str = "restart-alfonso";
/// What stands in place of the question after an answer.
pub(crate) const SAID: &str = "restart-said";

pub struct Opened {
    /// The version that waits, as the row it was opened from named it.
    version: String,
    /// Tells one opening of the dialog from the next.
    opening: u64,
    since: Instant,
    stage: Stage,
}

#[derive(Debug, PartialEq, Eq)]
enum Stage {
    Asking,
    /// Restart was pressed, and its answer is awaited.
    Restarting,
    Said(Said),
}

/// Opens the question for the version the facts say waits, over the window
/// `tx` runs in. Where another window asks already, that one comes forward.
pub(crate) fn open(s: &mut App, tx: &mut Tx) {
    let Some(version) = Shown::peek(&s.data.updates)
        .as_ref()
        .and_then(|source| source.facts.restarts_into())
        .map(str::to_owned)
    else {
        return;
    };
    if s.forward_to_holder(&Held::RestartAlfonso, tx) {
        return;
    }
    let opening = Shown::quiet(&mut s.app_update).next_opening();
    s.open_over_page(
        tx.window_key(),
        Dialog::RestartAlfonso(Box::new(Opened {
            version,
            opening,
            since: crate::gate::now(s),
            stage: Stage::Asking,
        })),
    );
    tx.instant();
}

/// Whether `dialog` is the question's `opening`, awaiting its answer.
fn awaiting(dialog: &Dialog, opening: u64) -> bool {
    matches!(
        dialog,
        Dialog::RestartAlfonso(opened)
            if opened.opening == opening && opened.stage == Stage::Restarting
    )
}

/// Whether the question's `opening` still stands over `window`, also under
/// another dialog, and awaits its answer.
pub(crate) fn awaits(s: &App, window: WindowId, opening: u64) -> bool {
    s.windows.has(window) && {
        let state = s.windows.get(window);
        Shown::peek(&state.dialog)
            .iter()
            .chain(state.covered_dialogs.iter().map(|(under, _)| under))
            .any(|dialog| awaiting(dialog, opening))
    }
}

/// The answer the question's `opening` over `window` awaited says that
/// nothing waits any more: the question closes. Under another dialog it
/// asks again instead, and closes once it is on top and the report agrees.
pub(crate) fn withdraw(s: &mut App, window: WindowId, opening: u64) {
    let on_top = Shown::peek(&s.windows.get(window).dialog)
        .as_ref()
        .is_some_and(|dialog| awaiting(dialog, opening));
    if on_top {
        s.close_dialog(window);
    } else {
        set_stage(s, window, opening, Stage::Asking);
    }
}

/// Says in the question's `opening` over `window` what its answer came to.
pub(crate) fn say(s: &mut App, window: WindowId, opening: u64, said: Said) {
    set_stage(s, window, opening, Stage::Said(said));
}

fn set_stage(s: &mut App, window: WindowId, opening: u64, stage: Stage) {
    let Some(state) = s.windows.find_mut(window) else {
        return;
    };
    let on_top = matches!(Shown::peek(&state.dialog), Some(Dialog::RestartAlfonso(_)));
    let dialog = if on_top {
        state.dialog.as_mut()
    } else {
        state
            .covered_dialogs
            .iter_mut()
            .map(|(under, _)| under)
            .find(|under| matches!(under, Dialog::RestartAlfonso(_)))
    };
    if let Some(Dialog::RestartAlfonso(opened)) = dialog
        && opened.opening == opening
    {
        opened.stage = stage;
    }
}

/// Whether the question is over before it was answered: the report no
/// longer says that its version waits. Once Restart is pressed the answer
/// says what became of it.
pub(super) fn over(s: &App, opened: &Opened) -> bool {
    opened.stage == Stage::Asking && !app_update::waits(s, &opened.version)
}

/// A press of Restart on the question's `opening`.
fn press(s: &mut App, opening: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let (version, since) = match &*s.windows.get(window).dialog {
        Some(Dialog::RestartAlfonso(opened))
            if opened.opening == opening && opened.stage != Stage::Restarting =>
        {
            (opened.version.clone(), opened.since)
        }
        _ => return,
    };
    // The button holds the keyboard from the start. The second of two quick
    // Returns on the page was meant for the page, so it restarts nothing.
    if tx.press_point().is_none() && crate::gate::now(s).duration_since(since) < DWELL {
        return;
    }
    if !app_update::waits(s, &version) {
        super::close(s, tx);
        return;
    }
    if !s.allows(RESTART, &Operation::restart_alfonso(&version, opening), tx) {
        return;
    }
    set_stage(s, window, opening, Stage::Restarting);
    app_update::restart(s, window, opening, version);
    // The button takes no press until the answer comes, so the dialog
    // itself holds the keyboard meanwhile.
    crate::ui::focus(tx, super::SURFACE);
    tx.instant();
}

/// Notes a press of Restart in the question over `window` and returns what
/// it was drawn for, for a test of a window it draws no frame of.
#[cfg(test)]
pub(crate) fn press_as_drawn(s: &mut App, window: WindowId) -> (u64, String) {
    let (opening, version) = match &*s.windows.get(window).dialog {
        Some(Dialog::RestartAlfonso(opened)) => (opened.opening, opened.version.clone()),
        _ => panic!("no question is open there"),
    };
    set_stage(s, window, opening, Stage::Restarting);
    (opening, version)
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let (leave, again) = match &opened.stage {
        Stage::Asking | Stage::Restarting => (rules::LATER, true),
        Stage::Said(said) => (rules::CLOSE, said.again),
    };
    let unfinished = crate::unfinished::list(s);
    let mut foot = Foot::new([]);
    foot.escape_action(leave);
    foot.actions
        .push(button(s, LEAVE, leave, Weight::Plain, Some(super::close)));
    if again {
        let opening = opened.opening;
        let act = move |s: &mut App, tx: &mut Tx| press(s, opening, tx);
        let restart = if opened.stage == Stage::Restarting {
            button(
                s,
                RESTART,
                rules::RESTARTING,
                Weight::Primary,
                None::<fn(&mut App, &mut Tx)>,
            )
        } else {
            button(s, RESTART, rules::RESTART, Weight::Primary, Some(act))
        };
        // The person just asked for the restart, so Return goes on with it,
        // but not past a list of what would be lost.
        foot.actions.push(if unfinished.is_empty() {
            restart.bind(|button| button.autofocus())
        } else {
            restart
        });
    }
    let body = col().w_full().padding(S16).gap(S4);
    let body = match &opened.stage {
        Stage::Said(said) => {
            let ink = if said.calm { p.ink_2 } else { p.danger };
            body.child(
                paragraph(said.sentence.clone(), ink)
                    .key(SAID)
                    .wrap_anywhere(),
            )
        }
        Stage::Asking | Stage::Restarting => body.children(
            rules::question(&opened.version, &unfinished)
                .into_iter()
                .map(|line| paragraph(line, p.ink_2)),
        ),
    };
    Frame {
        width: 400.,
        label: rules::TITLE.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head: Head::new(s, rules::TITLE),
        body,
        foot,
    }
}

pub(super) fn paragraph(line: String, ink: Color) -> El {
    text(line).font(QUESTION).color(ink).min_w(0.).wrap()
}

/// One of the foot's buttons. Without `press` it is drawn disabled.
pub(super) fn button(
    s: &App,
    key: &'static str,
    label: &'static str,
    weight: Weight,
    press: Option<impl Fn(&mut App, &mut Tx) + Clone + 'static>,
) -> FootAction {
    let (_, width) = action::draw(&s.palette, label, weight, Size::Form, None, 240.);
    let control = action::button(&s.palette, label, weight, Size::Form, press.is_some())
        .key(key)
        .tab_index(super::BODY_TAB);
    FootAction::fixed(
        match press {
            Some(press) => crate::ui::pressable(control, press),
            None => control,
        },
        width,
    )
}
