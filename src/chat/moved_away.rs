//! What stands in place of the message box while a Fonso lives on another
//! computer and its chat can't be reached there: where it is, and the way to
//! connect to that computer (`alfonso_core::panes::moved_away`). The words
//! typed before stay as the chat's draft, and are in the box when it is back.

use alfonso_core::model::Agent;
use alfonso_core::panes::moved_away::Why;
use rune::{El, TextStyle, Tx, col, row, text};

use super::composer::words_key;
use super::draw::Tones;
use crate::source::moved_away::MovedAway;
use crate::state::{App, InWindow, Which};
use crate::ui::MEDIUM;
use crate::ui::scale::{S2, S8, S12, TEXT};
use crate::views::{Component, NodeView as _};

/// The message box's own corners, and the room around the words.
const RADIUS: f32 = 16.;
pub(crate) const INSET: f32 = 14.;

pub(crate) fn notice_key(pane: u64) -> String {
    format!("chat-moved-away-{pane}")
}

pub(crate) fn button_key(pane: u64) -> String {
    format!("chat-moved-away-computers-{pane}")
}

/// Where the keyboard goes for writing to `agent` in pane `pane`: the message
/// box, or while the notice stands there, its button. Without a button the
/// pane has the keyboard, for the keys of the chat's list.
pub(crate) fn keyboard_key(s: &App, pane: u64, agent: &str) -> String {
    if let Some(place) = s.data.archived_place(agent) {
        return super::archived::main_key(s, pane, place);
    }
    match s.data.moved_away(agent) {
        None => words_key(pane, agent),
        Some(away) if away.offers_computers() => button_key(pane),
        Some(_) => crate::holder::pane_key(pane),
    }
}

/// Hands the keyboard on when the box it was in went, or the notice's button
/// did, in the window `tx` runs in.
pub(crate) fn keep_keyboard(s: &App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if let Some((pane, _)) = super::shortcuts::typing_in(s, tx) {
        if let Some(agent) = agent_of(s, window, pane)
            && (s.data.archived_place(&agent).is_some() || s.data.moved_away(&agent).is_some())
        {
            crate::ui::focus_when_shown(tx, keyboard_key(s, pane, &agent));
        }
        return;
    }
    let Some(focused) = tx.focused().map(str::to_owned) else {
        return;
    };
    for (pane, component) in s.view_of(window).root.panes() {
        if component != Component::Chat {
            continue;
        }
        let Some(agent) = agent_of(s, window, pane) else {
            continue;
        };
        let archived = s.data.archived_place(&agent);
        let left_archive = archived.is_none()
            && [
                super::archived::fleet_key(pane),
                super::archived::bring_key(pane),
                super::archived::copy_key(pane),
            ]
            .contains(&focused);
        let lost_bring = focused == super::archived::bring_key(pane)
            && archived.is_some_and(|place| super::archived::main_key(s, pane, place) != focused);
        let left_away = focused == button_key(pane)
            && !s
                .data
                .moved_away(&agent)
                .is_some_and(MovedAway::offers_computers);
        if left_archive || lost_bring || left_away {
            crate::ui::focus_when_shown(tx, keyboard_key(s, pane, &agent));
        }
    }
}

fn agent_of(s: &App, window: impl Which, pane: u64) -> Option<String> {
    let (_, agent) = s.view_of(window).root.pane_subject(pane)?;
    Some(agent.to_owned())
}

/// Opens Computers at the row of the computer the Fonso lives on, or at its
/// top where nothing says which row that is.
fn open_computers(s: &mut App, agent: &str, tx: &mut Tx) {
    let Some(away) = s
        .data
        .moved_away(agent)
        .filter(|away| away.offers_computers())
    else {
        return;
    };
    match away.row.clone() {
        Some(row) if away.why == Why::PairingEnded => {
            crate::panes::computers::open_pair_again(s, &row, tx)
        }
        Some(row) => crate::panes::computers::open_on(s, &row, tx),
        None => s.open_view_keyed(crate::views::COMPUTERS_PLACE, tx),
    }
}

/// The notice, as high as its words need. Where the button doesn't fit beside
/// them, it goes under them, so that a narrow pane doesn't squeeze them.
pub(super) fn notice(s: &InWindow, pane: u64, agent: &Agent, away: &MovedAway, c: &Tones) -> El {
    let title = (away.why != Why::PairingEnded).then(|| away.title(&agent.name));
    let line = away.line();
    let words = |words: String, style: TextStyle, color| {
        text(words)
            .font(style)
            .color(color)
            .min_w(0.)
            .wrap_anywhere()
            .a11y_hidden()
    };
    let said = col()
        .role("status")
        .label(
            title
                .as_ref()
                .map_or_else(|| line.clone(), |title| format!("{title} {line}")),
        )
        .shrink()
        .min_w(0.)
        .gap(S2)
        .children(title.map(|title| words(title, TextStyle::new(TEXT.size, MEDIUM), c.ink)))
        .child(words(line, TEXT, c.ink_3));
    let button = away.offers_computers().then(|| {
        let id = agent.id.clone();
        crate::ui::action::compact(s, &away.button(), None, true, move |s, tx| {
            open_computers(s, &id, tx);
        })
        .key(button_key(pane))
    });
    row()
        .key(notice_key(pane))
        .w_full()
        .flex_wrap()
        .gaps(S8, S12)
        .justify_between()
        .center_y()
        .padding(INSET)
        .radius(RADIUS)
        .fill(c.surface)
        .border(1., c.line_strong)
        .border_layout()
        .child(said)
        .children(button)
}
