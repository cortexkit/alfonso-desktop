//! A confirmed archive takes the place of the conversation and message box.

use alfonso_core::model::{Agent, Mood, Place};
use alfonso_core::panes::archive as rules;
use rune::{El, Tx, col, row, text};

use crate::dialog::{Weight, foot_action};
use crate::source::archive_fleet::local_file;
use crate::state::{App, InWindow};
use crate::ui::scale::{HISTORY_NOTE, HISTORY_TITLE, S4, S8, S12, S16};
use crate::views::NodeView as _;

pub(crate) fn fleet_key(pane: u64) -> String {
    format!("chat-archive-fleet-{pane}")
}

pub(crate) fn bring_key(pane: u64) -> String {
    format!("chat-archive-bring-{pane}")
}

pub(crate) fn copy_key(pane: u64) -> String {
    format!("chat-archive-copy-{pane}")
}

fn file_here<'a>(s: &'a App, place: &Place) -> Option<&'a alfonso_core::wire::archive::File> {
    local_file(s, place.archive_id.as_deref()?)
}

fn draft(s: &App, agent: &str) -> Option<String> {
    let words = s.composer(agent)?.draft.message();
    (!words.is_empty()).then_some(words)
}

pub(super) fn main_key(s: &App, pane: u64, place: &Place) -> String {
    file_here(s, place).map_or_else(|| fleet_key(pane), |_| bring_key(pane))
}

pub(crate) fn tab_key(s: &App, pane: u64, back: bool, tx: &mut Tx) -> bool {
    let Some((_, agent)) = s.view_of(tx.window_key()).root.pane_subject(pane) else {
        return false;
    };
    let Some(place) = s.data.archived_place(agent) else {
        return false;
    };
    let keys: Vec<_> = (draft(s, agent).is_some().then(|| copy_key(pane)))
        .into_iter()
        .chain([fleet_key(pane)])
        .chain(file_here(s, place).map(|_| bring_key(pane)))
        .collect();
    let at = keys
        .iter()
        .position(|key| tx.focused() == Some(key.as_str()));
    let next = match at {
        Some(at) if back => at.checked_sub(1),
        Some(at) => Some(at + 1),
        None => (!back).then_some(0),
    };
    let Some(key) = next.and_then(|at| keys.get(at)) else {
        return false;
    };
    crate::ui::focus_when_shown(tx, key.clone());
    true
}

pub(super) fn draw(s: &InWindow, pane: u64, agent: &Agent, place: &Place) -> El {
    let p = &s.palette;
    let place = place.named(&s.data.machines());
    let file = file_here(s, &place);
    let line = rules::archived_since(
        file.map(|file| file.created_at),
        place.archived_on_name.as_deref(),
        s.fleet_model().now,
        s.zone(),
    );
    let title = rules::archived_title(&agent.name);
    let copy = draft(s, &agent.id).map(|words| {
        let copied = words.clone();
        let id = agent.id.clone();
        row()
            .w_full()
            .min_w(0.)
            .gap(S8)
            .center_y()
            .child(
                text(words)
                    .font(HISTORY_NOTE)
                    .color(p.ink_3)
                    .min_w(0.)
                    .grow(1.)
                    .shrink()
                    .wrap_anywhere()
                    .max_lines(4),
            )
            .child(
                crate::ui::action::compact(s, "Copy", None, true, move |s, tx| {
                    if s.data.archived_place(&id).is_some() {
                        crate::panes::document::copy_text(s, copied.clone(), tx);
                    }
                })
                .key(copy_key(pane))
                .press_on_return(),
            )
    });
    let id = agent.id.clone();
    let show = foot_action(
        s,
        "chat-archive-fleet",
        rules::SHOW_IN_FLEET,
        if file.is_some() {
            Weight::Plain
        } else {
            Weight::Primary
        },
    )
    .into_control()
    .key(fleet_key(pane))
    .focusable(true)
    .press_on_return()
    .on_press(move |s: &mut App, tx: &mut Tx| {
        crate::panes::fleet::archived::open_fonso(s, &id, tx)
    });
    let bring = file.map(|file| {
        let file = file.archive_id.clone();
        let id = agent.id.clone();
        foot_action(s, "chat-archive-bring", rules::BRING_BACK, Weight::Primary)
            .into_control()
            .key(bring_key(pane))
            .focusable(true)
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| {
                if s.data
                    .archived_place(&id)
                    .and_then(|place| place.archive_id.as_deref())
                    == Some(file.as_str())
                {
                    crate::dialog::restore::open_card(s, &file, tx);
                }
            })
    });
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .center()
        .padding(S16)
        .child(
            col()
                .key(format!("chat-archived-{pane}"))
                .w_full()
                .max_w(440.)
                .min_w(0.)
                .items_center()
                .gap(S12)
                .child(
                    crate::ui::avatar_for(s, agent, Mood::Sleepy, s.fleet_model().source, 46.)
                        .a11y_hidden(),
                )
                .child(
                    col()
                        .w_full()
                        .min_w(0.)
                        .items_center()
                        .gap(S4)
                        .child(
                            text(&title)
                                .role("heading")
                                .label(&title)
                                .font(HISTORY_TITLE)
                                .color(p.ink)
                                .min_w(0.)
                                .max_w(440.)
                                .wrap_anywhere(),
                        )
                        .children(line.map(|line| {
                            text(&line)
                                .role("label")
                                .label(&line)
                                .font(HISTORY_NOTE)
                                .color(p.ink_3)
                                .min_w(0.)
                                .max_w(440.)
                                .wrap_anywhere()
                        })),
                )
                .children(copy)
                .child(
                    row()
                        .w_full()
                        .justify_center()
                        .flex_wrap()
                        .gaps(S8, S8)
                        .child(show)
                        .children(bring),
                ),
        )
}
