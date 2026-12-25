//! Sample threads showing the ticks after the time on the person's own
//! entries: a question on its way, one Prefrontal holds, one that reached
//! the asking Alfonso's chat, the same after the Alfonso replied, and one
//! whose answer was lost.

use alfonso_core::model::ThreadEntry;

use super::{ASKED, Dialog, open, scenes};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("ask-ticks-sending", |s| show(s, Picture::Sending)),
    ("ask-ticks-sent", |s| show(s, Picture::Sent)),
    ("ask-ticks-reached", |s| show(s, Picture::Reached)),
    ("ask-ticks-replied", |s| show(s, Picture::Replied)),
    ("ask-ticks-failed", |s| show(s, Picture::Failed)),
    ("ask-ticks-long", |s| show(s, Picture::Long)),
];

#[derive(Clone, Copy, PartialEq)]
enum Picture {
    Sending,
    Sent,
    Reached,
    Replied,
    Failed,
    /// Reached, from an Alfonso with a long unbroken name, which the words
    /// on its ticks carry.
    Long,
}

const ASKED_ABOUT: &str = "The turn by the old wall still isn\u{2019}t on the map. Can you add it before the guides print their copies?";

fn show(s: &mut App, picture: Picture) {
    if !s.sample() {
        return;
    }
    let now = s.model.now;
    let mut ask = scenes::long_ask(s, 0);
    ask.thread.truncate(1);
    ask.thread[0] = ThreadEntry {
        who: "agent".into(),
        text: "The revised map marks both turns and the steep stretch before the observatory."
            .into(),
        at_ms: now - 180_000,
        attachments: Vec::new(),
        delivered_ms: None,
    };
    let asked = ThreadEntry {
        who: "user".into(),
        text: ASKED_ABOUT.into(),
        at_ms: now - 120_000,
        attachments: Vec::new(),
        delivered_ms: None,
    };
    match picture {
        Picture::Sending | Picture::Failed => {}
        Picture::Sent => ask.thread.push(asked.clone()),
        Picture::Reached | Picture::Replied | Picture::Long => ask.thread.push(ThreadEntry {
            delivered_ms: Some(now - 60_000),
            ..asked.clone()
        }),
    }
    if picture == Picture::Replied {
        ask.thread.push(ThreadEntry {
            who: "agent".into(),
            text: "Added. The wall turn has its own arrow now, and the printed copy is in the attachments.".into(),
            at_ms: now,
            attachments: Vec::new(),
            delivered_ms: None,
        });
    }
    if picture == Picture::Long
        && let Some(agent) = s.model.agents.iter_mut().find(|row| row.id == ask.agent)
    {
        agent.name = "CartographerAndOpenDayCoordinator".repeat(4);
    }
    let id = ask.id.clone();
    let length = ask.thread.len();
    s.model.asks.push(ask);
    open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
    match picture {
        Picture::Sending => {
            let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog else {
                return;
            };
            opened.pending = Some((ASKED_ABOUT.into(), length, asked.at_ms));
            opened.exchange.start(false);
            opened.follow_send.set(true);
        }
        Picture::Failed => {
            let window = s.windows.first_id();
            super::field_editor(s, window, &id, ASKED)
                .after
                .insert(ASKED_ABOUT);
            super::publish_field(s, window, &id, ASKED);
            let lost = super::unsent_scenes::lost();
            super::unsent_scenes::came_back_with(s, &id, asked.at_ms, &lost);
        }
        _ => {}
    }
}
