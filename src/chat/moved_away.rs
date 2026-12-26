//! What stands in place of the message box while a Fonso lives on another
//! computer and its chat can't be reached there: where it is, and the way to
//! connect to that computer (`alfonso_core::panes::moved_away`). The words
//! typed before stay as the chat's draft, and are in the box when it is back.

use alfonso_core::model::Agent;
use alfonso_core::panes::moved_away as rules;
use rune::{El, TextStyle, Tx, col, row, text};

use super::composer::words_key;
use super::draw::Tones;
use crate::source::moved_away::MovedAway;
use crate::state::{App, InWindow, Which};
use crate::ui::MEDIUM;
use crate::ui::scale::{S2, S12, TEXT};
use crate::views::{Component, NodeView as _};

/// The least height of the message box: one line of words over its row of
/// controls. The notice is as high as the box last was, so that nothing over
/// it moves, and this high where the box hasn't been drawn.
pub(crate) const BOX_LEAST: f32 = 95.5;
/// The box's own corners and the room at its sides.
const RADIUS: f32 = 16.;
const INSET: f32 = 14.;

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
            && s.data.moved_away(&agent).is_some()
        {
            crate::ui::focus_when_shown(tx, keyboard_key(s, pane, &agent));
        }
        return;
    }
    let Some(focused) = tx.focused().map(str::to_owned) else {
        return;
    };
    for (pane, component) in s.view_of(window).root.panes() {
        if component == Component::Chat
            && focused == button_key(pane)
            && let Some(agent) = agent_of(s, window, pane)
            && !s
                .data
                .moved_away(&agent)
                .is_some_and(MovedAway::offers_computers)
        {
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
        Some(row) => crate::panes::computers::open_on(s, &row, tx),
        None => s.open_view_keyed(crate::views::COMPUTERS_PLACE, tx),
    }
}

/// The notice, `least` points high where the box it stands for was that high.
pub(super) fn notice(
    s: &InWindow,
    pane: u64,
    agent: &Agent,
    away: &MovedAway,
    least: Option<f32>,
    c: &Tones,
) -> El {
    let (title, line) = (away.title(&agent.name), away.line());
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
        .label(format!("{title} {line}"))
        .grow(1.)
        .shrink()
        .min_w(0.)
        .gap(S2)
        .child(words(title, TextStyle::new(TEXT.size, MEDIUM), c.ink))
        .child(words(line, TEXT, c.ink_3));
    let button = away.offers_computers().then(|| {
        let id = agent.id.clone();
        crate::ui::action::compact(s, rules::OPEN_COMPUTERS, None, true, move |s, tx| {
            open_computers(s, &id, tx);
        })
        .key(button_key(pane))
    });
    row()
        .key(notice_key(pane))
        .w_full()
        .min_h(least.unwrap_or(BOX_LEAST).max(BOX_LEAST))
        .center_y()
        .gap(S12)
        .px(INSET)
        .py(S12)
        .radius(RADIUS)
        .fill(c.surface)
        .border(1., c.line_strong)
        .border_layout()
        .child(said)
        .children(button)
}
