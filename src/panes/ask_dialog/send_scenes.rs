//! Pictures of an ask with a form and a thread at each moment of a
//! question sent from it: written with a quote, on its way in the thread,
//! held by Prefrontal, and in the asking Alfonso's chat. The agent's
//! reply in the thread carries a file, and both the form's answers and the
//! question take photos, so each picture shows the paperclips and the chip
//! that a send must leave in place. Nothing is sent: each picture sets the
//! dialog as the send would leave it.

use alfonso_core::drafts::Draft;
use alfonso_core::model::{Photo, ThreadEntry};
use alfonso_core::wire::Op;
use alfonso_core::wire::asks::{self, PhotoSend};

use super::{ASKED, Dialog};
use crate::dialog::one_holder::By;
use crate::source::{AskReply, AskSend};
use crate::state::App;
use crate::{AskScene, ask_scene};

pub(crate) const SCENES: &[crate::Scene] = &[
    ("ask-send-written", |s| show(s, Moment::Written)),
    ("ask-send-on-its-way", |s| show(s, Moment::OnItsWay)),
    ("ask-send-stored", |s| show(s, Moment::Stored)),
    ("ask-send-delivered", |s| show(s, Moment::Delivered)),
];

#[derive(Clone, Copy, PartialEq)]
enum Moment {
    /// The question written in its box, with a quote, before Return.
    Written,
    /// Sent, and on its way to Prefrontal.
    OnItsWay,
    /// Prefrontal's reply landed: the thread as Prefrontal stores it, which
    /// names no entry's files.
    Stored,
    /// The asking Alfonso's chat has it.
    Delivered,
}

/// The file the agent's reply in the thread carries.
pub(super) const AGENT_FILE: &str = "Pickup times design";
/// The words of the agent's reply the question quotes.
pub(super) const QUOTE: &str = "Printed by the kitchen with the cake";
/// The question's own words after the quote.
pub(super) const ASKED_WORDS: &str = "Which slip shows it?";

/// A question of the person's, and the agent's reply to it carrying a file.
pub(super) fn thread(now: i64) -> Vec<ThreadEntry> {
    vec![
        ThreadEntry {
            who: "user".into(),
            text: "Where is the design kept?".into(),
            at_ms: now - 5 * 60_000,
            attachments: Vec::new(),
            delivered_ms: Some(now - 5 * 60_000),
        },
        ThreadEntry {
            who: "agent".into(),
            text: format!("{QUOTE}. The design is attached."),
            at_ms: now - 4 * 60_000,
            attachments: vec![Photo {
                artifact_id: "artifact-pickup-times".into(),
                title: AGENT_FILE.into(),
                mime: Some("text/markdown".into()),
                byte_count: Some(2048),
                width: None,
                height: None,
            }],
            delivered_ms: None,
        },
    ]
}

/// Opens the sample's form ask taking photos, with [`thread`] for its
/// thread, and returns its id.
pub(super) fn open_form(s: &mut App) -> Option<String> {
    ask_scene(s, AskScene::Form);
    let Some(Dialog::Ask(opened)) = &*s.windows.scene().dialog else {
        return None;
    };
    let id = opened.id.clone();
    let now = s.model.now;
    let ask = s.model.asks.iter_mut().find(|ask| ask.id == id)?;
    ask.answer_photos = true;
    ask.thread = thread(now);
    // The dialog takes what it can do from the ask as it opens.
    s.close_dialog(s.windows.first_id());
    super::open(s, By::Itself(s.windows.first_id()), &id);
    Some(id)
}

fn show(s: &mut App, moment: Moment) {
    if !s.sample() {
        return;
    }
    let Some(id) = open_form(s) else {
        return;
    };
    let window = s.windows.first_id();
    let draft = super::field_editor(s, window, &id, ASKED);
    draft.add(QUOTE);
    draft.after.insert(ASKED_WORDS);
    super::publish_field(s, window, &id, ASKED);
    if moment == Moment::Written {
        return;
    }
    let text = s
        .panes
        .ask_dialog
        .composer(&id, ASKED)
        .map_or_else(String::new, Draft::message);
    let now = s.model.now;
    let asked = ThreadEntry {
        who: "user".into(),
        text: text.clone(),
        at_ms: now - 30_000,
        attachments: Vec::new(),
        delivered_ms: None,
    };
    if moment == Moment::Delivered {
        if let Some(sent) = super::field_revision(s, &id, ASKED) {
            super::consume_field(s, &id, ASKED, sent);
        }
        if let Some(ask) = s.model.asks.iter_mut().find(|ask| ask.id == id) {
            ask.thread.push(ThreadEntry {
                delivered_ms: Some(now - 20_000),
                ..asked
            });
        }
        return;
    }
    let length = thread(now).len();
    super::send::start_question(s, &id, length, asked.at_ms);
    let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog else {
        return;
    };
    opened.pending = Some((text.clone(), length, asked.at_ms));
    opened.exchange.start(false);
    opened.follow_send.set(true);
    if moment == Moment::Stored {
        // Prefrontal's reply, which the dialog lands as it polls.
        let mut stored: Vec<ThreadEntry> = thread(now)
            .into_iter()
            .map(|entry| ThreadEntry {
                attachments: Vec::new(),
                ..entry
            })
            .collect();
        let at = asked.at_ms;
        stored.push(asked);
        s.data.ask_replies.push(AskReply {
            sent: AskSend {
                ask: id.clone(),
                edition: None,
                field: Some(ASKED),
                question: true,
                closes: false,
            },
            send: PhotoSend::new(
                Op::CoreAskClarify,
                asks::clarify_params(&id, &text, at),
                Vec::new(),
            ),
            result: Ok(Some(stored)),
        });
    }
}
