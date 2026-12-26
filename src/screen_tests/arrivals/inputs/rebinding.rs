//! What deciding where each Alfonso is read from costs a poll on the busy
//! fleet: nothing without a link to be had, and nothing while what the
//! decisions depend on is unchanged.

use rune::Runtime;

use super::{agent_case, live_page, queue};
use crate::source::reach::fake::Recorder;
use crate::state::App;

const WORKSHOP: &str = "workshop-fingerprint";
const WORKSHOP_BOX: &str = "0123456789abcdef0123456789abcdef";

/// One poll of the window, as a frame makes it.
fn poll(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        s.poll(tx);
    });
}

/// 50 polls with nothing arriving, then 50 each after an arrival that
/// changes nothing the decisions depend on. Returns how many times the
/// decisions and the chats' owners were worked out.
fn quiet_polls(rt: &mut Runtime<App>) -> (usize, usize) {
    rt.update(|s, _| {
        s.data.take_rebind_runs();
    });
    for _ in 0..50 {
        poll(rt);
    }
    for _ in 0..50 {
        queue(rt, |_| {});
        poll(rt);
    }
    let mut runs = (0, 0);
    rt.update(|s, _| runs = s.data.take_rebind_runs());
    runs
}

#[test]
fn without_a_link_to_be_had_a_poll_decides_nothing() {
    let (mut rt, _link) = live_page("Focus");
    // Not even once while the window connected and settled.
    let mut setup = (usize::MAX, usize::MAX);
    rt.update(|s, _| setup = s.data.take_rebind_runs());
    assert_eq!(setup, (0, 0));
    assert_eq!(quiet_polls(&mut rt), (0, 0));
}

#[test]
fn an_opening_account_attributes_chats_before_links_arrive() {
    use crate::source::links::account::Joined;

    let (mut rt, _link) = live_page("Focus");
    let agent = agent_case(&rt);
    let chat = super::chat_key(&agent);
    rt.update(|s, _| s.data.links.account.set_state(Joined::NotYet, vec![]));
    poll(&mut rt);

    let mut runs = (0, 0);
    rt.update(|s, _| runs = s.data.take_rebind_runs());
    assert_eq!(runs, (1, 1));
    assert_eq!(rt.state.data.chat_agent(&chat), Some(agent.as_str()));
    assert_eq!(quiet_polls(&mut rt), (0, 0));
}

#[test]
fn losing_the_account_rebinds_waiting_alfonsos_once() {
    use crate::source::{links::account::Joined, reach::Away};

    let (mut rt, _link) = live_page("Focus");
    let agent = agent_case(&rt);
    let place = crate::source::reach::tests::elsewhere(&agent, WORKSHOP_BOX, "Workshop");
    queue(&mut rt, move |data| {
        data.places.by_agent.insert(place.agent_id.clone(), place);
        data.links.account.set_state(
            Joined::Yes,
            vec![alfonso_fed::PairedComputer {
                fingerprint: WORKSHOP.into(),
                box_id: Some(WORKSHOP_BOX.into()),
            }],
        );
    });
    assert_eq!(rt.state.data.away(&agent), Some(Away::Waiting));
    rt.update(|s, _| {
        s.data.take_rebind_runs();
        s.data.links.account.set_state(Joined::No, vec![]);
    });
    poll(&mut rt);

    assert_eq!(rt.state.data.away(&agent), None);
    let mut runs = (0, 0);
    rt.update(|s, _| runs = s.data.take_rebind_runs());
    assert_eq!(runs, (1, 1));
    assert_eq!(quiet_polls(&mut rt), (0, 0));
}

#[test]
fn with_links_a_poll_decides_again_only_after_an_input_changed() {
    let (mut rt, _link) = live_page("Focus");
    let workshop = Recorder::new();
    let link = workshop.link();
    rt.update(move |s, _| {
        s.data
            .links
            .stand_in(&[(WORKSHOP, WORKSHOP_BOX)], [(WORKSHOP.into(), Some(link))]);
    });
    poll(&mut rt);
    assert_eq!(quiet_polls(&mut rt), (0, 0));
    let agent = agent_case(&rt);
    let place = crate::source::reach::tests::elsewhere(&agent, WORKSHOP_BOX, "Workshop");
    queue(&mut rt, move |data| {
        data.places.by_agent.insert(place.agent_id.clone(), place);
    });
    for _ in 0..5 {
        poll(&mut rt);
    }
    let mut runs = (0, 0);
    rt.update(|s, _| runs = s.data.take_rebind_runs());
    assert_eq!(runs, (1, 1));
    assert!(rt.state.data.elsewhere(&agent));
}
