//! A pending job belongs to a chat, not a particular transcript message.
//! Show it at the live end only, without adding it to saved history.

use alfonso_core::panes::ask_dialog::approval::media;
use rune::{Cursor, El, Tx, col, row, text};

use super::draw::Around;
use super::rows::APART;
use crate::dialog::one_holder::By;
use crate::icons;
use crate::shown::ShownBy;
use crate::source::media_approvals::Link;
use crate::state::App;
use crate::ui::{
    icon,
    scale::{ACTION_LABEL, BODY, CONTROL_SMALL, RADIUS_PANEL, S6, S8, S10, S12, S16, TITLE},
};
use crate::views::NodeView;

pub(super) fn waiting(a: &Around<'_>) -> Option<El> {
    let agent = &a.agent?.id;
    // The clock is read without following the model: another Fonso's
    // activity moves it too, and must not draw this chat again. A request
    // that runs out leaves the approvals list, which does.
    let now = ShownBy::peek(&a.s.model).now;
    let links = a.s.data.media_links(agent, now);
    if links.is_empty() {
        return None;
    }
    Some(
        col()
            .w_full()
            .min_w(0.)
            .pt(APART)
            .gap(S8)
            .children(links.into_iter().map(|link| card(a, agent, link))),
    )
}

fn card(a: &Around<'_>, agent: &str, link: Link) -> El {
    let c = a.c;
    let pane = a.pane;
    let who = agent.to_owned();
    let window = a.s.id();
    let words = format!(
        "{} · {}",
        media::kind(&link.request.kind),
        link.request.model
    );
    let glyph = match link.request.kind.as_str() {
        "image" => &icons::IMAGE,
        "transcription" => &icons::FILE_TEXT,
        _ => &icons::PLAY,
    };
    let view = row()
        .key(link.button(pane, agent))
        .role("button")
        .label(format!("View request: {words}"))
        .focusable(true)
        .keyboard_focus_only()
        .press_on_return()
        .preserve_focus_on_press(true)
        .cursor(Cursor::Pointer)
        .min_h(CONTROL_SMALL)
        .center_y()
        .px(S6)
        .hover_fill(c.hover)
        .child(text("View request").font(ACTION_LABEL).color(c.link_ink))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let which = tx.window_key();
            if window != s.windows.id_of(which)
                || s.windows.get(which).dialog.is_some()
                || s.view_of(which)
                    .root
                    .pane_subject(pane)
                    .is_none_or(|(_, id)| id != who)
            {
                return;
            }
            let now = if s.live.is_some() {
                s.app_clock_ms()
            } else {
                s.model.now
            };
            if s.data.media_links(&who, now).contains(&link) {
                crate::panes::ask_dialog::open(s, By::Press(tx), &link.request.card);
            }
        });
    let state = text("Waiting for your approval")
        .font(BODY)
        .color(c.ink)
        .min_w(0.)
        .wrap_anywhere();
    let action = if a.width < 340. {
        col().gap(S6).child(state).child(view)
    } else {
        row()
            .w_full()
            .gap(S8)
            .center_y()
            .child(state.grow(1.))
            .child(view)
    };
    row()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .py(S12)
        .px(S16)
        .radius(RADIUS_PANEL)
        .fill(c.sunken)
        .border(1., c.line)
        .child(icon(glyph, S16, c.ink))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S6)
                .child(text(words).font(TITLE).color(c.ink).wrap_anywhere())
                .child(action),
        )
}
