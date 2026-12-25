//! How long the "Working" line at the end of an Alfonso's chat says it has
//! worked, replayed through the window's own chat filling over Occipital's
//! recorded newest page `phone-reader-reply-method-v5/14-newest-page-turn-ends`.
//! In it the last turn began with the person's message `m13`, written at
//! 13,000 ms, and ended with the reply `m16`, written at 16,000 ms, which
//! the reader lists among its turn ends.

use alfonso_core::model::AgentState;
use alfonso_core::wire::outbox;
use alfonso_core::wire::residence::Activity;
use alfonso_core::wire::transcript::{Key, Update, page};

use crate::chat::fold::lasted;

const RECORDED: &[u8] =
    include_bytes!("../../fixtures/phone-reader-reply-method-v5/14-newest-page-turn-ends.json");

const A_STARTED: i64 = 13_000;
const SENT: i64 = 30_000;
const B_STARTED: i64 = SENT + 5_000;
const NOW: i64 = SENT + 10_000;

#[test]
fn the_working_line_counts_from_the_send_then_the_new_turn_never_the_ended_one() {
    crate::chat::pane::Opens::all_at_once();
    let mut rt = crate::screen_tests::window();
    let s = &mut rt.state;
    s.clock.pin_sample_at(NOW);
    let agent = s.model.agents[0].id.clone();
    let key: Key = ("broca".into(), "ses-reply-method".into());
    let home = serde_json::json!({
        "agentId": agent, "activity": "idle",
        "residence": {"harness": key.0, "session": key.1, "state": "active"}
    });
    s.data
        .residences
        .rows
        .insert(agent.clone(), serde_json::from_value(home).unwrap());
    s.data
        .transcripts
        .apply_test(&key, Update::Page(page(RECORDED).unwrap()));
    // The fleet row hasn't caught up with the turn's end: it still says
    // the Alfonso works, since the turn that ended began.
    let fleet = |s: &mut crate::state::App, state, since| {
        let row = s.model.agents.iter_mut().find(|a| a.id == agent).unwrap();
        (row.state, row.since) = (state, since);
    };
    fleet(s, AgentState::Working, A_STARTED);
    // The person sends the next message, and the chat's reader says at
    // once that a turn runs.
    let sent = outbox::new_sent(
        &agent,
        &key,
        "Next".into(),
        Vec::new(),
        SENT,
        false,
        &s.data.transcripts,
    );
    s.data.outbox.sent.push(sent);
    s.data
        .transcripts
        .apply_test(&key, Update::Activity(Activity::Busy));
    s.sync_home_chat_for_test(&agent);
    assert!(
        s.chats[&agent].shows_elapsed(&lasted(NOW - SENT)),
        "before the runner reports the new turn, the line counts from the send, not from {}",
        lasted(NOW - A_STARTED)
    );
    // The runner reports the new turn.
    fleet(s, AgentState::Working, B_STARTED);
    s.sync_home_chat_for_test(&agent);
    assert!(
        s.chats[&agent].shows_elapsed(&lasted(NOW - B_STARTED)),
        "the line counts from the new turn's start"
    );
}
