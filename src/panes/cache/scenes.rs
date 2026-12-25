//! Disconnected cache drawings from the pinned stopped steps, and from a long
//! chat whose stored steps are made up.

use alfonso_core::wire::{
    residence::Residence,
    steps::{
        FeedState,
        history::{self, Refusal, Session},
    },
};
use serde_json::{Value, json};

use crate::state::App;
use crate::views::Component;

/// The live fleet with Spending Tracker's pinned stopped steps as the
/// focused Alfonso's steps, joined to its home session as any live
/// Alfonso's steps are. `adjust` may change the rows before they are read.
/// Returns the Alfonso's id.
pub(crate) fn fleet_with_estimates(s: &mut App, adjust: impl FnOnce(&mut [Value])) -> String {
    use alfonso_core::wire::{decode, steps::Event};

    crate::live_fleet_scene(s);
    let agent = s.windows.scene().focus.as_str().to_owned();
    let home = s.data.residences.rows[&agent]
        .residence
        .as_ref()
        .and_then(|home| home.session.clone())
        .expect("the focused Fonso has a home session");
    let mut read: Value = serde_json::from_str(include_str!(
        "../../../fixtures/usage-steps-estimated-v1/reply-feed-read.json"
    ))
    .expect("pinned stopped steps");
    let rows = read["result"]["rows"]
        .as_array_mut()
        .expect("pinned stopped step rows");
    for row in rows.iter_mut() {
        row["session"] = json!(home);
    }
    adjust(rows);
    let reply = decode(read.to_string().as_bytes()).expect("pinned stopped steps");
    s.data.steps.apply(Event::Reply(reply));
    *s.model = crate::source::model(&s.data, s.model.now);
    agent
}

/// [`fleet_with_estimates`] in the focused Alfonso's own Cache pane.
pub(crate) fn alfonso_estimated(s: &mut App) {
    let agent = fleet_with_estimates(s, |_| {});
    s.show_pane_alone(agent, Component::Cache);
}

/// Three requests in one open turn, with the same counts before and after the
/// provider's speed report.
pub(crate) fn step_speed(s: &mut App, reported: bool) {
    let agent = fleet_with_estimates(s, |rows| {
        for row in rows.iter_mut() {
            row["run_id"] = json!("one-turn");
            row["service_tier_applied"] = json!("fast");
        }
        if reported {
            rows[0]["service_tier_served"] = json!("fast");
            rows[1]["service_tier_served"] = json!("standard");
        }
    });
    let first = s.model.turns(&agent)[0].turn;
    s.windows
        .scene_mut()
        .panes
        .cache
        .picked
        .insert(agent.clone(), first);
    s.show_pane_alone(agent, Component::Cache);
}

pub(crate) fn narrow_step_speed(s: &mut App) {
    use crate::views::{Axis, Child, Extent, Node};

    step_speed(s, true);
    s.set_shown_root(Node::Split {
        axis: Axis::Row,
        children: vec![Child {
            node: s.windows.scene().view.root.clone(),
            size: Extent::Px(390. + 2. * crate::shell::PANE_INSET),
        }],
    });
}

/// [`fleet_with_estimates`] on the Fleet page's cards.
pub(crate) fn fleet_estimated(s: &mut App) {
    let agent = fleet_with_estimates(s, |_| {});
    s.show_pane_alone(agent, Component::Fleet);
}

/// How many requests the made-up chat has, and how many of them the first
/// read gives.
pub(crate) const REQUESTS: i64 = 1_400;
const NEWEST: i64 = 1_000;

/// Made up: what Spending Tracker answers about the requests `cursors` of
/// `session`, the last of which was made at `now`. Every fourteen or so are
/// one turn; the prompt grows, is reduced now and then, and its cache is
/// lost at times.
pub(crate) fn made_up_reply(
    session: &Session,
    cursors: std::ops::Range<i64>,
    total: i64,
    now: i64,
    earlier: bool,
) -> Vec<u8> {
    let steps: Vec<_> = cursors
        .map(|n| {
            let prompt = 42_000 + (n * 1_733) % 164_000;
            let (verdict, read) = match n % 97 {
                0 => ("bust", prompt / 9),
                41 => ("warning", prompt * 7 / 10),
                _ => ("stable", prompt - 1_900 - n % 13 * 210),
            };
            json!({
                "cursor": n, "step_ref": format!("made-up-{n}"),
                "run_id": format!("run-{}", (n + n / 9) / 14),
                "occurred_at_ms": now - (total - 1 - n) * 412_000 - 60_000,
                "prompt": prompt, "cache_read": read, "input": prompt - read,
                "output": 640, "verdict": verdict, "prompt_dropped": false,
                "retention": null, "model": "a-model", "finish": "completed",
            })
        })
        .collect();
    let result = json!({
        "harness": session.harness, "session": session.session,
        "earlier_steps": earlier, "undated_steps": 0, "steps": steps,
    });
    serde_json::to_vec(&json!({"result": result})).expect("made-up steps")
}

/// The focused Alfonso of the live fleet, at home in the made-up chat on
/// `harness`, with its newest requests read. Returns its id and the chat.
pub(crate) fn long_chat(s: &mut App, harness: &str, total: i64) -> (String, Session) {
    crate::live_fleet_scene(s);
    // The recorded fleet is of the first minutes of 1970, before which no
    // request can have been made. This is an evening of December 2026.
    *s.model = crate::source::model(&s.data, 1_798_135_200_000);
    let agent = s.windows.scene().focus.as_str().to_owned();
    let home = json!({
        "agentId": agent, "activity": "idle",
        "residence": {"harness": harness, "session": "ses_made_up", "state": "active"}
    });
    let home: Residence = serde_json::from_value(home).expect("a made-up home");
    s.data.residences.rows.insert(agent.clone(), home);
    s.data.steps.state = FeedState::Live;
    let session = Session::for_chat(harness, "ses_made_up").expect("a stored harness");
    let read = s.data.stored_steps.begin(agent.clone(), session.clone());
    let from = (total - NEWEST).max(0);
    let body = made_up_reply(&session, from..total, total, s.model.now, from > 0);
    s.data
        .stored_steps
        .finish(read.expect("the first read"), history::decode(&body));
    drawn_from(s);
    s.show_pane_alone(agent.clone(), Component::Cache);
    (agent, session)
}

/// Builds the model anew from what was read.
pub(crate) fn drawn_from(s: &mut App) {
    *s.model = crate::source::model(&s.data, s.model.now);
}

/// Reads all of the made-up chat before its newest requests, or is refused.
fn read_older(s: &mut App, agent: &str, session: &Session, answered: bool) {
    let read = s.data.stored_steps.begin_older(agent);
    let answer = if answered {
        let first = REQUESTS - NEWEST;
        history::decode(&made_up_reply(
            session,
            0..first,
            REQUESTS,
            s.model.now,
            false,
        ))
    } else {
        Err(Refusal::Failed("made up".into()))
    };
    s.data
        .stored_steps
        .finish(read.expect("older requests"), answer);
    drawn_from(s);
}

/// A long chat with older requests to read, which a drawing reads none of:
/// scrolled down, it says that it reads them.
pub(crate) fn history_reading(s: &mut App) {
    long_chat(s, "pi", REQUESTS);
}

/// The same chat read back to its first request.
pub(crate) fn history_first(s: &mut App) {
    let (agent, session) = long_chat(s, "pi", REQUESTS);
    read_older(s, &agent, &session, true);
}

/// The same chat, whose older requests couldn't be read.
pub(crate) fn history_failed(s: &mut App) {
    let (agent, session) = long_chat(s, "pi", REQUESTS);
    read_older(s, &agent, &session, false);
}

/// The same chat on Model Runner, read back to its first request.
pub(crate) fn history_runner(s: &mut App) {
    let (agent, session) = long_chat(s, "broca", REQUESTS);
    read_older(s, &agent, &session, true);
}
