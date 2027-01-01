//! A Fonso held on a paired computer: its change goes only through the
//! offers that computer shares with Details, on the session that gave them,
//! and only while it shares the configuration's read, watch and change.
//! Nothing is ever sent to this computer instead.

use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_core::wire::conn::DETAILS_OFFERS;
use alfonso_core::wire::{Link, Op, residence};
use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};

use super::*;
use crate::source::connection::testing::LinkControl;
use crate::source::reach::fake::Recorder;

/// Prefrontal's preliminary recording, replayed by hand through the row on
/// this computer and on the workshop. Its file sits with the Details
/// dialog's other tests.
#[path = "../../tests/questions_replay.rs"]
mod replay;

const WORKSHOP: &str = "workshop-fingerprint";
const WORKSHOP_BOX: &str = "0123456789abcdef0123456789abcdef";
const CONFIGURATION: [Op; 3] = [
    Op::CoreAgentConfiguration,
    Op::CoreAgentConfigurationWatch,
    Op::CoreAgentConfigure,
];

fn offers_without(missing: Op) -> Vec<Op> {
    DETAILS_OFFERS
        .iter()
        .copied()
        .filter(|op| *op != missing)
        .collect()
}

/// Puts `agent` on the workshop, reached through `workshop`'s link.
fn move_to_workshop(s: &mut App, agent: &str, workshop: &Arc<Recorder>) {
    s.data.links.stand_in(
        &[(WORKSHOP, WORKSHOP_BOX)],
        [(WORKSHOP.to_owned(), Some(workshop.link()))],
    );
    s.data.places.by_agent.insert(
        agent.to_owned(),
        crate::source::reach::tests::elsewhere(agent, WORKSHOP_BOX, "Workshop"),
    );
    s.data.decide_for_test(agent);
}

struct Paired {
    rt: Runtime<App>,
    agent: String,
    calls: Calls,
    workshop: Arc<Recorder>,
    _link: LinkControl,
}

impl Paired {
    /// One frame, in which the app takes what the connection's threads
    /// delivered.
    fn frame(&mut self) {
        self.rt.frame(0.);
    }

    /// Frames until `ready` holds: the workshop answers on the
    /// connection's own threads.
    fn until(&mut self, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.frame();
            if ready(&self.rt) {
                return;
            }
            let data = &self.rt.state.data;
            assert!(
                Instant::now() < deadline,
                "never saw {what}: shown from {:?}, writing to {:?}, transport {:?}, read {:?}, \
                 current {:?}, place {:?}, editing {:?}, row {:?}",
                data.shown_source(&self.agent),
                data.write_place(&self.agent),
                data.sign_ins_transport_epoch,
                data.configurations.of(&self.agent).map(|held| (
                    held.read.as_ref().map(|read| read.autonomy),
                    held.failed.clone()
                )),
                configurations::current(&self.rt.state, &self.agent),
                source::place(data, &self.agent),
                opened(&self.rt.state, crate::state::FIRST)
                    .map(|opened| opened.questions.editing()),
                rect_of(&self.rt, ROW),
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn idle(&mut self) {
        for _ in 0..30 {
            self.frame();
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    /// The configure calls the workshop was handed.
    fn sent_there(&self) -> Vec<Value> {
        self.workshop
            .asked()
            .into_iter()
            .filter(|asked| asked.method == "agent.configure")
            .map(|asked| {
                assert!(asked.write, "a change goes as a change");
                asked.params
            })
            .collect()
    }

    fn place(&self) -> Option<Place> {
        source::place(&self.rt.state.data, &self.agent)
    }
}

/// Gives the window the fleet a live connection reads, so the Fonsos it
/// shows stay while the connection is up: every Fonso of the sample, idle
/// on this computer as far as the fleet says.
fn seed_fleet(s: &mut App) {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/agent-identity-reads-v1/fleet-identity.json"
    ))
    .unwrap();
    let agents: Vec<_> = s
        .model
        .agents
        .iter()
        .map(|agent| {
            let mut reply = fixture[0]["reply"]["result"].clone();
            let mut entry = reply["agents"][2].clone();
            entry["agentId"] = json!(agent.id);
            entry["displayName"] = json!(agent.name);
            reply["agents"] = json!([entry]);
            let reply: AgentFleetIdentityReply = serde_json::from_value(reply).unwrap();
            let Presence::Present(mut agents) = reply.agents else {
                panic!("the fixture names Fonsos")
            };
            agents.pop().unwrap()
        })
        .collect();
    let rows: Vec<_> = s
        .model
        .agents
        .iter()
        .map(|agent| {
            json!({
                "agentId": agent.id, "activity": "idle",
                "residence": {"harness": "broca", "session": agent.id, "state": "active"},
            })
        })
        .collect();
    let reply = json!({"kind": "resync", "cursor": "test:1", "final": true, "agents": rows});
    s.data.fleet.replace(agents);
    s.data
        .apply_residences(residence::Update::Notice(residence::notice_for_tests(
            reply.to_string().as_bytes(),
        )));
}

/// The details of a Fonso on the workshop, which shares `offered`, with
/// its read current under its watch. The reads are answered from `server`.
fn on_workshop(offered: &[Op], server: Server) -> Paired {
    let (mut rt, agent, calls, _) = app(server);
    let workshop = Recorder::new();
    workshop.offer(offered);
    workshop.reply(
        "agent.configure",
        json!({"result": {"revision": 4}}).to_string(),
    );
    let (live, link) = LinkControl::start();
    live.stand_in_here(Recorder::new().conn("this-computer"));
    rt.update(|s, _| {
        seed_fleet(s);
        move_to_workshop(s, &agent, &workshop);
        *s.live = Some(live);
    });
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    rt.frame(0.);
    let mut paired = Paired {
        rt,
        agent: agent.clone(),
        calls,
        workshop,
        _link: link,
    };
    paired
        .rt
        .update(|s, tx| crate::dialog::details::open(s, &agent, tx));
    let watched = agent.clone();
    paired.until("a read of the configuration", move |rt| {
        rt.state
            .data
            .configurations
            .of(&watched)
            .is_some_and(|held| held.read.is_some())
    });
    paired.until("the details", |rt| rect_of(rt, ROW).is_some());
    let hint = Hint {
        agent: agent.clone(),
        kind: HintKind::Resync,
        revision: None,
    };
    paired
        .rt
        .update(|s, _| configurations::hinted(&mut s.data, &hint));
    paired
}

#[test]
fn waiting_controls_questions_save() {
    use crate::dialog::details::tests::bring_into_sight;
    use crate::test_support::waiting::{hold_reply, observe};

    for lost in [false, true] {
        let mut w = on_workshop(DETAILS_OFFERS, Server::holding(3, None));
        let agent = w.agent.clone();
        w.until("the box takes typing", |rt| {
            writable(&rt.state, &agent).is_some() && rect_of(rt, FIELD).is_some()
        });
        focus(&mut w.rt, FIELD);
        w.until("the editor", |rt| questions(rt).editor.is_some());
        pick(&mut w.rt, 1);
        bring_into_sight(&mut w.rt, SAVE);
        focus(&mut w.rt, SAVE);
        w.workshop
            .replace_reply_when("agent.configure", json!({}), b"{}");
        if !lost {
            tap(&mut w.rt, Key::Enter);
            w.until("why the first answer could not be read", |rt| {
                rect_of(rt, NOTICE).is_some()
            });
            w.workshop.replace_reply_when(
                "agent.configure",
                json!({}),
                br#"{"result":{"revision":4}}"#,
            );
            bring_into_sight(&mut w.rt, SAVE);
            focus(&mut w.rt, SAVE);
        }
        let prior = w.sent_there().len();
        let resume = hold_reply(&w.workshop, "agent.configure");
        let workshop = w.workshop.clone();
        let seen = observe(
            &mut w.rt,
            SAVE,
            |_| {
                workshop
                    .asked()
                    .iter()
                    .filter(|ask| ask.method == "agent.configure")
                    .count()
                    == prior + 1
            },
            |rt| {
                assert!(text(rt, "Saving…"), "the long wait was not named");
                if !lost {
                    assert!(
                        element(rt, |e| e.key.as_deref() == Some(NOTICE) && e.opacity < 1.)
                            .is_some()
                    );
                }
                resume();
            },
            |rt| {
                if lost {
                    rect_of(rt, NOTICE).is_some()
                } else {
                    rect_of(rt, SAVE).is_none()
                }
            },
        );
        let moved = seen.while_waiting();
        assert!(moved.is_empty(), "lost={lost}: {moved:?}");
        assert!(seen.waits_with_focus(), "{:?}", seen.focus_problem());
        assert!(!text(&w.rt, "Saving…"), "the face outlasted the answer");
        assert_eq!(w.sent_there().len(), prior + 1);
        assert!(configures(&w.calls).is_empty());
    }
}

#[test]
fn a_paired_holder_takes_the_change_through_its_offers_and_nothing_goes_here() {
    let mut w = on_workshop(DETAILS_OFFERS, Server::holding(3, None));
    let agent = w.agent.clone();
    w.until("the box takes typing", |rt| {
        writable(&rt.state, &agent).is_some() && rect_of(rt, FIELD).is_some()
    });
    assert!(matches!(w.place(), Some(Place::Paired(_))));
    focus(&mut w.rt, FIELD);
    w.until("the editor", |rt| questions(rt).editor.is_some());
    pick(&mut w.rt, 1);
    crate::gate::take_authorized();
    press(&mut w.rt, SAVE);
    let deadline = Instant::now() + Duration::from_secs(10);
    while w.sent_there().is_empty() {
        assert!(Instant::now() < deadline, "the change never left");
        w.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    let sent = w.sent_there();
    let [params] = sent.as_slice() else {
        panic!("one change, got {sent:?}")
    };
    assert_eq!(params["agentId"], json!(agent));
    assert_eq!(params["expectedRevision"], json!(3));
    assert!(params["requestKey"].is_string());
    assert_eq!(
        params["changes"],
        json!([{"kind": "autonomy", "level": 0.4}])
    );
    assert_eq!(crate::gate::take_authorized().len(), 1);
    w.until("the editor closed on success", |rt| {
        !questions(rt).editing()
    });
    w.idle();
    assert!(
        configures(&w.calls).is_empty(),
        "nothing went to this computer"
    );
    assert_eq!(w.sent_there().len(), 1, "sent once");
}

#[test]
fn without_each_configuration_offer_no_change_is_offered_there_or_here() {
    let mut w = on_workshop(DETAILS_OFFERS, Server::holding(3, Some(json!(0.5))));
    let agent = w.agent.clone();
    w.until("the box takes typing", |rt| {
        writable(&rt.state, &agent).is_some()
    });
    for missing in CONFIGURATION {
        w.workshop.offer(&offers_without(missing));
        w.until("the withdrawal", |rt| {
            source::place(&rt.state.data, &agent).is_none()
        });
        w.idle();
        w.until("the row still showing what was read", |rt| {
            says(rt, Some("0.5"))
        });
        assert!(rect_of(&w.rt, FIELD).is_none(), "{missing:?}");
        // The rest of the details keep their controls.
        assert!(rect_of(&w.rt, crate::dialog::details::RENAME).is_some());
        w.workshop.offer(DETAILS_OFFERS);
        w.until("the offers back", |rt| {
            source::place(&rt.state.data, &agent).is_some()
        });
    }
    assert!(w.sent_there().is_empty());
    assert!(configures(&w.calls).is_empty());
}

#[test]
fn a_press_drawn_before_a_withdrawal_sends_nothing_once_the_offer_is_back() {
    let mut w = on_workshop(DETAILS_OFFERS, Server::holding(3, None));
    let agent = w.agent.clone();
    w.until("the box takes typing", |rt| rect_of(rt, FIELD).is_some());
    focus(&mut w.rt, FIELD);
    w.until("the editor", |rt| questions(rt).editor.is_some());
    pick(&mut w.rt, 2);
    let Some(Place::Paired(before)) = w.place() else {
        panic!("a paired place")
    };
    let held = held_save(&w.rt);
    w.workshop.offer(&offers_without(Op::CoreAgentConfigure));
    w.until("the withdrawal", |rt| {
        source::place(&rt.state.data, &agent).is_none()
    });
    w.rt.update(|s, tx| held(s, tx));
    w.workshop.offer(DETAILS_OFFERS);
    w.until("the offers back", |rt| {
        source::place(&rt.state.data, &agent).is_some()
    });
    let Some(Place::Paired(after)) = w.place() else {
        panic!("a paired place")
    };
    assert_eq!(after.link, before.link, "the same link throughout");
    assert_ne!(after.offers, before.offers);
    w.rt.update(|s, tx| held(s, tx));
    w.idle();
    assert!(w.sent_there().is_empty(), "the held press sent nothing");
    assert_eq!(box_text(&w.rt), "0.9", "the draft stays");
    press(&mut w.rt, SAVE);
    let deadline = Instant::now() + Duration::from_secs(10);
    while w.sent_there().is_empty() {
        assert!(Instant::now() < deadline, "the fresh press never left");
        w.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(w.sent_there().len(), 1);
    assert!(configures(&w.calls).is_empty());
}

#[test]
fn a_draft_never_follows_its_fonso_to_another_computer() {
    let (mut rt, agent, calls, _) = ready(Server::holding(2, Some(json!(0.3))));
    focus(&mut rt, FIELD);
    pick(&mut rt, 2);
    let held = held_save(&rt);
    let workshop = Recorder::new();
    workshop.offer(DETAILS_OFFERS);
    rt.update(|s, _| move_to_workshop(s, &agent, &workshop));
    settle(&mut rt, 4);
    assert_eq!(box_text(&rt), "0.9", "what was typed stays to be seen");
    rt.update(|s, tx| held(s, tx));
    press(&mut rt, SAVE);
    tap(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert!(configures(&calls).is_empty());
    assert!(
        workshop
            .asked()
            .iter()
            .all(|asked| asked.method != "agent.configure")
    );
}

/// Save while the app has lost its links. Nothing goes out to either
/// computer, and the editor says that nothing was saved, not that the change
/// may have been.
#[test]
fn a_save_the_app_could_not_send_says_that_nothing_was_saved() {
    let mut w = on_workshop(DETAILS_OFFERS, Server::holding(3, None));
    w.until("the box takes typing", |rt| rect_of(rt, FIELD).is_some());
    focus(&mut w.rt, FIELD);
    w.until("the editor", |rt| questions(rt).editor.is_some());
    pick(&mut w.rt, 1);
    let save = held_save(&w.rt);
    w.rt.update(|s, tx| {
        let live = s.live.take();
        save(s, tx);
        *s.live = live;
    });
    w.until("why nothing was saved", |rt| {
        text(
            rt,
            "Agent Coordination can\u{2019}t be reached right now. Nothing was saved.",
        )
    });
    w.idle();
    assert!(w.sent_there().is_empty());
    assert!(configures(&w.calls).is_empty());
}
