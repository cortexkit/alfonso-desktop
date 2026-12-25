//! What deciding where each Alfonso is read from costs a poll on the busy
//! fleet: nothing without a link to be had, and nothing while what the
//! decisions depend on is unchanged.

use std::time::Instant;

use rune::Runtime;

use super::{agent_case, live_page, queue};
use crate::shown::Shown;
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

/// Prints what a poll's call costs on the busy fleet with no link to be
/// had, and what the same work cost before it was skipped.
#[test]
#[ignore = "prints microseconds a call; run with --release --ignored --nocapture"]
fn rebind_cost_on_the_busy_fleet() {
    let (mut rt, _link) = live_page("Focus");
    const CALLS: u32 = 1_000;
    let mut report = String::new();
    rt.update(|s, _| {
        let live = Shown::quiet(&mut s.live).as_mut().unwrap();
        let started = Instant::now();
        for _ in 0..CALLS {
            live.rebind_now(&mut s.data);
        }
        let every_time = started.elapsed().as_secs_f64() * 1e6 / f64::from(CALLS);
        let started = Instant::now();
        for _ in 0..CALLS {
            live.rebind(&mut s.data);
        }
        let gated = started.elapsed().as_secs_f64() * 1e6 / f64::from(CALLS);
        report = format!(
            "REBIND agents={} worked out every call: {every_time:.2} us; as a poll calls it: {gated:.3} us",
            s.data.residences.rows.len()
        );
    });
    println!("{report}");
}
