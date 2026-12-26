//! Sample chats for the keyboard ring; they select a stop but press nothing.

use alfonso_core::panes::chat_ring::Kind;

use super::{cards, running_turn, show};
use crate::{
    chat::{
        items::{Item, MessageFile, Said, User},
        levels::Level,
        pane::Chat,
        sample,
    },
    state::App,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ring {
    Rest,
    Stretch,
    Call,
    Message,
    Arrival,
    Ask,
    Working,
    Thinking,
    Tall,
    File,
}

pub(crate) fn ring(s: &mut App, scene: Ring) {
    let Some(agent) = show(s) else {
        return;
    };
    let sample = sample::named(if scene == Ring::Ask { "asks" } else { "whole" }).unwrap();
    let level = match scene {
        Ring::Call | Ring::Arrival => Level::Everything,
        Ring::Thinking => Level::Work,
        _ => Level::Activity,
    };
    let mut items: Vec<_> = sample.items.into_iter().rev().take(9).collect();
    items.reverse();
    match scene {
        Ring::Arrival => {
            cards::setup(s, &[cards::Card::Question], level);
        }
        _ => {
            match scene {
                Ring::Tall => items.push(Item::Said(Said {
                    id: "tall".into(),
                    markdown: (1..=52)
                        .map(|i| {
                            format!("Paragraph {i}: The observatory log is ready to read.\n\n")
                        })
                        .collect(),
                    rich: None,
                    quote: None,
                    about: None,
                    time: String::new(),
                })),
                Ring::File => items.push(Item::User(User {
                    id: "file-message".into(),
                    text: "I attached the observations.".into(),
                    quote: None,
                    changed_by: Vec::new(),
                    about: None,
                    photos: 0,
                    files: vec![MessageFile {
                        name: "ObservatoryReadingsAndCalibrationReferencesFromTheWesternRidge.csv"
                            .into(),
                        mime: None,
                        bytes: Some(8312),
                        picture: None,
                        width: None,
                        height: None,
                        stored_chat: Some(("pi".into(), "ring-sample".into())),
                        sha256: Some("d".repeat(64)),
                    }],
                    sending: None,
                    time: String::new(),
                })),
                Ring::Working => {
                    running_turn(s, &agent);
                }
                _ => {}
            }
            s.put_chat(
                &agent,
                Chat::new(items, scene == Ring::Working, "2 m 14 s".into(), level),
            );
            s.chat_pick(s.windows.first_id(), &agent, level);
        }
    }
    s.sync_chat_panes(s.windows.first_id());
    *s.windows.scene_mut().status_scene_focus = Some(2);
    let stop = s
        .chat_reader(s.windows.first_id(), 2, &agent)
        .and_then(|chat| {
            chat.last_stop(|kind| {
                matches!(
                    (scene, kind),
                    (Ring::Stretch, Kind::Stretch { .. })
                        | (Ring::Call, Kind::Call { .. })
                        | (Ring::Message | Ring::Tall, Kind::Message)
                        | (Ring::Arrival, Kind::Arrival(_))
                        | (Ring::Ask, Kind::Ask)
                        | (Ring::Working, Kind::Working)
                        | (Ring::Thinking, Kind::Thinking { .. })
                        | (Ring::File, Kind::File)
                )
            })
        })
        .map(str::to_owned);
    if scene != Ring::Rest {
        assert!(stop.is_some(), "the sample should include the ring's stop");
        s.pick_chat_ring(s.windows.first_id(), 2, &agent, stop);
        if let Some(chat) = s.chat_reader(s.windows.first_id(), 2, &agent) {
            chat.reveal_ring_when_laid_out(s, crate::state::SCENE, 2);
        }
    }
}
