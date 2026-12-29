//! How long the "Working" line at the end of an Alfonso's chat says it has
//! worked, replayed through the window's own chat filling over Occipital's
//! recorded newest page `phone-reader-reply-method-v5/14-newest-page-turn-ends`.
//! In it the last turn began with the person's message `m13`, written at
//! 13,000 ms, and ended with the reply `m16`, written at 16,000 ms. The chat
//! was heard to rest right after it.

use alfonso_chat::list::screens::Reading;
use alfonso_core::model::AgentState;
use alfonso_core::wire::outbox;
use alfonso_core::wire::transcript::Key;

use rune::Runtime;

use crate::screen_tests::top_of;
use crate::state::App;

const RECORDED: &[u8] =
    include_bytes!("../../fixtures/phone-reader-reply-method-v5/14-newest-page-turn-ends.json");

const A_STARTED: i64 = 13_000;
const A_ENDED: i64 = 16_500;
const SENT: i64 = 30_000;
const B_STARTED: i64 = SENT + 5_000;
const NOW: i64 = SENT + 10_000;

/// Since when the line at the chat's end says that it works.
fn since(rt: &mut Runtime<App>, chat: &Key) -> Option<i64> {
    crate::screen_tests::settle(rt, 3);
    let beside = rt.state.chats_beside.of(&Reading::own(chat));
    beside.expect("the chat is on a screen").since()
}

#[test]
fn the_working_line_counts_from_the_send_then_the_new_turn_never_the_ended_one() {
    let mut rt = crate::screen_tests::window();
    let agent = rt.state.model.agents[0].id.clone();
    let key: Key = ("broca".into(), "ses-reply-method".into());
    // The fleet row hasn't caught up with the turn's end: it still says
    // the Fonso works, since the turn that ended began.
    let fleet = |s: &mut App, since| {
        let row = s.model.agents.iter_mut().find(|a| a.id == agent).unwrap();
        (row.state, row.since) = (AgentState::Working, since);
    };
    rt.update(|s, _| {
        s.clock.pin_sample_at(NOW);
        s.show_alone(agent.clone());
        crate::chat::served::lives_in(s, &agent, &key);
        s.data
            .hold_chat_page(&key, &crate::chat::scenes::reply(RECORDED));
        fleet(s, A_STARTED);
        s.data.hear_samples_at(A_ENDED);
        s.data.chat_works(&key, false);
    });
    crate::screen_tests::settle(&mut rt, 3);
    rt.update(|s, _| {
        // The person sends the next message, and the chat says at once that a turn
        // runs.
        let words = "Next".into();
        let sent = outbox::new_sent(&agent, &key, words, Vec::new(), SENT, false, None);
        s.data.outbox.sent.push(sent);
        s.data.hear_samples_at(SENT);
        s.data.chat_works(&key, true);
    });
    assert_eq!(
        since(&mut rt, &key),
        Some(SENT),
        "before the runner reports the new turn, the line counts from the send"
    );
    assert!(top_of(&rt, "10 s").is_some(), "from the send to now");
    // The runner reports the new turn.
    rt.update(|s, _| fleet(s, B_STARTED));
    assert_eq!(
        since(&mut rt, &key),
        Some(B_STARTED),
        "the line counts from the new turn's start"
    );
    assert!(top_of(&rt, "5 s").is_some(), "from that start to now");
}
