//! The one quiet line a move to another harness puts above the chat's
//! message box while the move runs, waits or is stuck: "Moving to Claude
//! Code: Summarizing its history · 340 of 880". Core words it
//! (`details_dialog::harness::chat_line`) from the move the window follows
//! for this Alfonso, which it does only while the chat is in sight.

use alfonso_core::model::Agent;
use alfonso_core::panes::details_dialog::harness::{Tone, chat_line};
use rune::{El, TextStyle, el, row, text};
use rune_kit::Loader;

use super::draw::Tones;
use crate::icons;
use crate::state::App;
use crate::ui::icon;
use crate::ui::scale::{self, S2, S4, S8};

/// The chat's own small type, as its run lines use it.
const SMALL: TextStyle = scale::TEXT;

pub(crate) const KEY: &str = "chat-harness-move";

pub(super) fn line(s: &App, agent: &Agent, c: &Tones) -> Option<El> {
    let record = s.data.moves.record(&agent.id)?;
    let line = chat_line(record, &agent.name, s.model.now, s.zone())?;
    let (sign, ink) = match line.tone {
        Tone::Quiet => (
            Loader::new().size(12.).color(c.ink_3).build(&s.kit),
            c.ink_3,
        ),
        Tone::Waiting => (icon(&icons::CLOCK, 13., c.warn), c.warn_ink),
        Tone::Failed => (icon(&icons::CIRCLE_ALERT, 13., c.danger), c.danger),
    };
    Some(
        row()
            .key(KEY)
            .w_full()
            .min_w(0.)
            .gap(S8)
            .px(S4)
            .pb(S8)
            .items_start()
            .child(el().pt(S2).child(sign))
            .child(
                text(line.words)
                    .font(SMALL)
                    .color(ink)
                    .wrap_anywhere()
                    .min_w(0.)
                    .shrink()
                    .grow(1.),
            ),
    )
}
