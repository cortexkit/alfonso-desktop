//! The card of a voice call that ended, and the bubbles its page shows what
//! was said in.

use std::sync::Arc;

use alfonso_core::history::CallReading;
use alfonso_core::model::Agent;
use rune::{El, Tx, col, row, text};

use super::{
    Around, BODY, REPLY_INSET, SMALL, Tones, card, lifted, own_bubble, reply_bubble, weight,
};
use crate::chat::arrival::pressable;
use crate::chat::items::CallCard;
use crate::icons;
use crate::state::{App, InWindow};
use crate::ui::scale::{CONTROL_LARGE, RADIUS_PANEL, S2, S10, S12, pill};
use crate::ui::{SEMIBOLD, icon};

/// The key of the card, by which the chat's keyboard ring knows it, too.
pub(in crate::chat) fn key(call: &CallCard) -> String {
    format!("voice-call-{}", call.id)
}

/// A handset, how long the call was, and under it when it began. A press opens
/// what was said. Where nothing was kept the card says so and is only words.
pub(super) fn draw(call: &CallCard, a: &Around) -> El {
    let c = a.c;
    let handset = row()
        .size(CONTROL_LARGE, CONTROL_LARGE)
        .center()
        .radius(pill(CONTROL_LARGE))
        .fill(c.hover)
        .child(icon(&icons::PHONE, 16., c.ink_2))
        .a11y_hidden();
    let title = text(call.title.clone())
        .font(weight(BODY, SEMIBOLD))
        .color(c.ink);
    let under = text(call.under.clone()).font(SMALL).color(c.ink_3);
    let words = col()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .gap(S2)
        .children([title, under].map(|line| line.min_w(0.).wrap()));
    let whole = card(row(), c)
        .key(key(call))
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S12)
        .radius(RADIUS_PANEL)
        .px(S12)
        .py(S10)
        .child(handset)
        .child(words);
    if !call.opens() {
        return whole.role("group").label(call.label());
    }
    let agent = a.agent.map(|agent| agent.id.as_str());
    let whole = whole
        .hover(c.hover)
        .child(icon(&icons::CHEVRON_RIGHT, 14., c.ink_3).a11y_hidden());
    pressable(
        a.ring(whole, key(call)),
        call.label(),
        press(call, a.pane, agent),
    )
}

/// Opens the page with everything that was said, over the chat of `agent` in
/// `pane`.
pub(in crate::chat) fn press(
    call: &CallCard,
    pane: u64,
    agent: Option<&str>,
) -> impl Fn(&mut App, &mut Tx) + 'static {
    let call = Arc::new(call.clone());
    let agent = agent.map(str::to_owned);
    move |s, tx| {
        let reading = CallReading {
            pane,
            agent: agent.clone(),
            call: call.clone(),
            return_to: tx.focused().map(str::to_owned),
        };
        crate::dialog::call_words::open(s, reading, tx);
    }
}

/// One thing the person said on a call, as wide a chat's column as `width`,
/// in the bubble their messages have there. The words are shown as they were
/// spoken: nothing in them is formatting or a link.
pub(crate) fn person_said(words: &str, width: f32, s: &InWindow) -> El {
    let c = &Tones::of(&s.palette);
    let bubble = lifted(own_bubble(width), c)
        .fill(c.bubble)
        .child(spoken(words, BODY, s, c));
    col().w_full().items_end().child(bubble)
}

/// One thing the Fonso's voice said, in the bubble its replies have.
pub(crate) fn fonso_said(words: &str, agent: Option<&Agent>, s: &InWindow) -> El {
    let c = &Tones::of(&s.palette);
    lifted(reply_bubble(agent, REPLY_INSET, s), c).child(spoken(words, BODY.lh(20.), s, c))
}

fn spoken(words: &str, font: rune::TextStyle, s: &InWindow, c: &Tones) -> El {
    text(words.to_owned())
        .font(font)
        .color(c.ink)
        .wrap_anywhere()
        .min_w(0.)
        .selectable(!s.window().gate.looks_only())
}
