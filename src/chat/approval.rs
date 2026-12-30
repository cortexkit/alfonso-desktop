//! A link to the full approval, never an answer control. The message field
//! stays inside the same box and keeps its keyboard focus on arrival.

use std::hash::{DefaultHasher, Hash, Hasher};

use alfonso_core::panes::approvals_panel::{REVIEW, Review};
use rune::{Cursor, El, Key, Mods, Tx, col, row, text};

use crate::dialog::one_holder::By;
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::icon;
use crate::ui::scale::{ACTION_LABEL, S2, S4, S10, S16, TEXT, TITLE};
use crate::views::NodeView;

const HEADER_HEIGHT: f32 = 54.;
const SEAL: f32 = 30.;
const INSIDE_RADIUS: f32 = 15.;

pub(super) fn header(s: &InWindow, pane: u64, agent: &str) -> Option<El> {
    let header = s.agent_model(agent).approval_header()?;
    let p = &s.palette;
    let label = header.spoken_label();
    let mut detail = row().w_full().min_w(0.).center_y().gap(S4);
    let mut has_detail = false;
    if let Some(time) = header.time {
        let ink = if time.soon { p.danger } else { p.ink_2 };
        detail = detail.child(text(time.words).font(ACTION_LABEL).color(ink));
        has_detail = true;
    }
    if let Some(words) = header.more.or(header.target) {
        if has_detail {
            detail = detail.child(text("·").font(TEXT).color(p.ink_2));
        }
        detail = detail.child(
            text(words)
                .font(TEXT)
                .color(p.ink_2)
                .min_w(0.)
                .shrink()
                .truncate(),
        );
        has_detail = true;
    }
    let window = s.id();
    let message = super::composer::words_key(pane, agent);
    Some(
        row()
            .key(key(pane, &header.review))
            .role("button")
            .label(label)
            .focusable(true)
            .keyboard_focus_only()
            .preserve_focus_on_press(true)
            .press_on_return()
            .on_key_preview(move |_: &mut App, ev, tx| {
                if ev.key == Key::Tab && ev.mods == Mods::default() {
                    crate::ui::focus(tx, message.clone());
                    true
                } else {
                    false
                }
            })
            .cursor(Cursor::Pointer)
            .w_full()
            .min_w(0.)
            .h(HEADER_HEIGHT)
            .px(S16)
            .center_y()
            .gap(S10)
            .corners([INSIDE_RADIUS, INSIDE_RADIUS, 0., 0.])
            .fill(p.ask_wash_quiet)
            .hover_fill(p.ask_wash)
            .border_sides([0., 0., 1., 0.], p.ask_rule_quiet)
            .child(
                row()
                    .size(SEAL, SEAL)
                    .radius(SEAL / 2.)
                    .fill(p.ask_rule)
                    .center()
                    .child(icon(&icons::SHIELD_CHECK, 18., p.ask_ink)),
            )
            .child(
                col()
                    .grow(1.)
                    .shrink()
                    .min_w(0.)
                    .child(
                        text(header.title)
                            .font(TITLE)
                            .color(p.ink)
                            .w_full()
                            .truncate(),
                    )
                    .children(has_detail.then_some(detail)),
            )
            .child(
                row()
                    .center_y()
                    .gap(S2)
                    .child(text(REVIEW).font(TITLE).color(p.ask_ink))
                    .child(icon(&icons::CHEVRON_RIGHT, 14., p.ask_ink)),
            )
            .on_press(move |s: &mut App, tx: &mut Tx| {
                if window == s.windows.id_of(tx.window_key()) {
                    open(s, pane, &header.review, tx);
                }
            }),
    )
}

pub(crate) fn key(pane: u64, review: &Review) -> String {
    let mut stamp = DefaultHasher::new();
    review.hash(&mut stamp);
    format!("{KEY_PREFIX}{pane}-{:x}", stamp.finish())
}

const KEY_PREFIX: &str = "chat-approval-";

pub(crate) fn has_focus(tx: &Tx) -> bool {
    tx.focused().is_some_and(|key| key.starts_with(KEY_PREFIX))
}

fn open(s: &mut App, pane: u64, shown: &Review, tx: &mut Tx) {
    let which = tx.window_key();
    if s.windows.get(which).dialog.is_some()
        || s.view_of(which)
            .root
            .pane_subject(pane)
            .is_none_or(|(_, agent)| agent != shown.agent)
        || s.agent_model(&shown.agent)
            .approval_header()
            .is_none_or(|header| header.review != *shown)
    {
        return;
    }
    // The pane can still be showing the preceding model when a withdrawal
    // or a new filing from another computer reaches the approval feed.
    let cards = &s.data.approvals;
    let now = if s.live.is_some() {
        s.app_clock_ms()
    } else {
        s.model.now
    };
    if !shown.is_current(cards, now) || s.data.asks.computer_of(&shown.id).is_some() {
        return;
    }
    let window = s.windows.id_of(which);
    let focus = tx.focused().map(str::to_owned);
    let assistive = tx.assistive_press();
    if crate::panes::ask_dialog::open(s, By::Press(tx), &shown.id) {
        crate::panes::ask_dialog::return_to_chat(s, window, pane, shown, focus, assistive);
    }
}
