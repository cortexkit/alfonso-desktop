//! Disconnected conversation scenes with made-up messages.

use alfonso_core::panes::conversation::Wake;
use alfonso_core::wire::peers::{Failure, Message, Page, Refusal, Urgency};
use rune::Tx;

use super::{active_quiet, open};
use crate::state::App;

pub(crate) const OWN: &str = "Clio";
pub(crate) const OTHER: &str = "Abel";
pub(crate) const TARGET: &str = "second";
pub(crate) const FALLBACK: &str =
    "The swatch is ready. Try putting the darker shade beside the brightest one.";

#[derive(Clone, Copy)]
pub(crate) enum Scene {
    Ringed,
    Middle,
    Missing,
    Refused,
    One,
    Long,
}

pub(crate) fn message(id: &str, from: &str, body: &str, at: i64, reply: Option<&str>) -> Message {
    Message {
        id: id.into(),
        from_agent_id: from.into(),
        to_agent_id: if from == OWN { OTHER } else { OWN }.into(),
        body: body.into(),
        urgency: Urgency::Medium,
        sent_at: at,
        read: false,
        read_at: None,
        reply_to_id: reply.map(str::to_owned),
    }
}

pub(crate) fn show(s: &mut App, scene: Scene) {
    s.windows.scene_mut().gate.look_only();
    let now = s.model.now;
    let wake_age = if matches!(scene, Scene::Middle) {
        120_000
    } else {
        180_000
    };
    let wake = Wake {
        line: alfonso_core::panes::words::woke_line(
            OWN,
            &alfonso_core::panes::conversation::time_words(now - wake_age, s.zone()),
            sentences::Language::English,
        ),
    };
    let at = match scene {
        Scene::Middle => "third",
        Scene::Missing => "missing",
        Scene::One => "only",
        _ => TARGET,
    };
    if matches!(scene, Scene::Long) {
        for agent in s
            .model
            .agents
            .iter_mut()
            .filter(|a| matches!(a.id.as_str(), OWN | OTHER))
        {
            agent.name = format!("{}VeryLongAlfonsoNameWithoutBreaks", agent.name.repeat(10));
        }
    }
    open(
        s,
        OTHER,
        OWN,
        Some(at),
        Some(wake),
        Some(FALLBACK),
        &mut Tx::default(),
    );
    let opened = active_quiet(s, s.windows.first_id()).unwrap();
    opened.picture = true;
    let thread = &mut opened.thread;
    let refusal = Failure::Refused(Refusal {
        code: "operator_carrier_required".into(),
        message: "An operator app is required".into(),
    });
    if matches!(scene, Scene::Refused | Scene::Long) {
        let reason = if matches!(scene, Scene::Long) {
            Failure::Transport(format!(
                "The answer stopped at {}.",
                "VeryLongUnbrokenWord".repeat(12)
            ))
        } else {
            refusal
        };
        thread.complete(Err(reason));
        return;
    }
    let mut held = vec![
        message(
            "fourth",
            OWN,
            "The ink sample is in the little box. I'll leave the paint dry overnight.",
            now - 60_000,
            Some(TARGET),
        ),
        message(
            "third",
            OTHER,
            "Here are the numbers from the first two swatches.\n\n| Colour | Coats |\n| --- | ---: |\n| Moss | 2 |\n| Oat | 1 |\n\n```text\nLet the first coat dry before brushing on the second.\n```",
            now - 120_000,
            None,
        ),
        message(TARGET, OTHER, FALLBACK, now - 180_000, Some("first")),
        message(
            "first",
            OWN,
            "Could you make **two swatches** so we can see how the two colours sit together?",
            now - 240_000,
            None,
        ),
    ];
    match scene {
        Scene::Ringed => {
            held[2].urgency = Urgency::High;
        }
        Scene::Middle => {
            held.remove(0);
        }
        Scene::Missing => {
            thread.complete(Err(Failure::Refused(Refusal {
                code: "not_found".into(),
                message: "The message is missing".into(),
            })));
            held.retain(|message| message.id != TARGET);
        }
        Scene::One => {
            held = vec![message(
                "only",
                OTHER,
                "The inks are ready for the next test.",
                now - 180_000,
                None,
            )];
        }
        _ => {}
    }
    thread.complete(Ok(Page {
        messages: held,
        next: matches!(scene, Scene::Middle).then(|| "older".into()),
        newer: matches!(scene, Scene::Middle).then(|| "later".into()),
    }));
}
