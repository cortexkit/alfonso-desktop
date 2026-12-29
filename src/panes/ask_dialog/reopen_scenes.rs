use alfonso_core::model::{Closing, KeptForLater};
use alfonso_core::wire::asks;
use serde_json::Value;

use crate::dialog::one_holder::By;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("ask-open-again-closed", |s| closed(s, false)),
    ("ask-open-again-reopened", |s| open(s, false, false)),
    ("ask-open-again-hired", |s| closed(s, true)),
    ("ask-open-again-parked", |s| open(s, false, true)),
    ("ask-open-again-by-fonso", |s| open(s, true, false)),
];

macro_rules! reply {
    ($name:literal) => {
        serde_json::to_vec(
            &serde_json::from_str::<Value>(include_str!(concat!(
                "../../../fixtures/ask-open-again-v1/",
                $name,
                ".json"
            )))
            .unwrap()["reply"],
        )
        .unwrap()
    };
}

fn backdrop(s: &mut App) -> Option<String> {
    if !s.sample() {
        return None;
    }
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    crate::ask_scene(s, crate::AskScene::Plain);
    s.close_dialog(s.windows.first_id());
    s.model.asks.last().map(|ask| ask.agent.clone())
}

fn closed(s: &mut App, hired: bool) {
    let Some(agent) = backdrop(s) else { return };
    let mut details = alfonso_core::wire::details::details(&reply!("closed-list"))
        .unwrap()
        .0;
    let mut row = details.closed_asks.pop().unwrap();
    let (mut ask, mut closing) = asks::closed(&reply!("get-closed")).unwrap().unwrap();
    if hired {
        row.question = "Should we hire a Fonso to check the coastal readings?".into();
        row.answer = Some("Hire".into());
        row.reopenable = Some(false);
        row.reopen_blocked = Some("hire".into());
        (ask.q, ask.answer) = (row.question.clone(), row.answer.clone());
        ask.reopening.reopenable = row.reopenable;
        ask.reopening.blocked = row.reopen_blocked.clone();
        if let Closing::Answered { delivered, .. } = &mut closing {
            *delivered = true;
        }
    }
    s.model.now = 140_000;
    let id = row.id.clone();
    s.model.closed_asks.insert(agent.clone(), vec![row.clone()]);
    super::open_closed(s, By::Itself(s.windows.first_id()), &agent, &row);
    super::land_closed(s, &id, Ok(Some((ask, closing))));
}

fn open(s: &mut App, by_asker: bool, parked: bool) {
    let Some(agent) = backdrop(s) else { return };
    let reply = if by_asker {
        reply!("get-reopened-by-asker")
    } else {
        reply!("get-reopened")
    };
    let mut ask = asks::open_reply(&reply).unwrap().unwrap().ask;
    ask.agent = agent;
    if parked {
        ask.kept = Some(KeptForLater {
            note: Some("After review".into()),
            at: Some(80_000),
        });
    }
    s.model.now = 140_000;
    let id = ask.id.clone();
    s.model.asks.push(ask);
    super::open(s, By::Itself(s.windows.first_id()), &id);
}
