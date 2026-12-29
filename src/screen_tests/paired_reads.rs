//! An Alfonso held on a paired computer, read through that computer's link.
//! Both computers are recorders standing in for the daemon (`fake::Recorder`):
//! the paired one answers from pinned samples, and this computer's answers
//! nothing about the Alfonso, which is how a test sees that nothing about it
//! was asked here.

use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_chat::list::shared::View;
use alfonso_core::wire::transcript::Key;
use alfonso_core::wire::{Link, residence};
use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
use rune::Runtime;
use serde_json::{Value, json};

use crate::source::connection::testing::LinkControl;
use crate::source::reach::Away;
use crate::source::reach::fake::Recorder;
use crate::state::App;
use crate::views::NodeView as _;

tests_in! { paired_reads: mod abilities; }
tests_in! { paired_reads: mod approval_cards; }
tests_in! { paired_reads: mod approvals; }
tests_in! { paired_reads: mod asked_fonso; }
tests_in! { paired_reads: mod context_moves; }
tests_in! { paired_reads: mod controls; }
tests_in! { paired_reads: mod details; }
tests_in! { paired_reads: mod details_edits; }
tests_in! { paired_reads: mod details_memory; }
tests_in! { paired_reads: mod file_links; }
tests_in! { paired_reads: mod logins; }
tests_in! { paired_reads: mod memories; }
tests_in! { paired_reads: mod moved_reviews; }
tests_in! { paired_reads: mod plans; }
tests_in! { paired_reads: mod plugins; }
tests_in! { paired_reads: mod rebinding; }
tests_in! { paired_reads: mod remote_lists; }
pub(super) mod remote_panes;
tests_in! { paired_reads: mod shared_actions; }
tests_in! { paired_reads: mod summarizer; }
tests_in! { paired_reads: mod worker_controls; }
tests_in! { paired_reads: mod writes; }

pub(super) const WORKSHOP: &str = "workshop-fingerprint";
pub(super) const WORKSHOP_BOX: &str = "0123456789abcdef0123456789abcdef";
pub(super) const SHED: &str = "shed-fingerprint";
pub(super) const SHED_BOX: &str = "fedcba9876543210fedcba9876543210";
/// The words of the first message in the paired computer's pinned page.
pub(super) const REMOTE_WORDS: &str = "Please run the synthetic work tool and report its result.";

/// The window, this computer's recorder, and the link's control.
pub(super) struct Paired {
    // A test can build two independent windows to reverse the order of the
    // replies. Keep the full app off the stack as each helper returns it.
    pub(super) rt: Box<Runtime<App>>,
    pub(super) here: Arc<Recorder>,
    pub(super) agent: String,
    _link: LinkControl,
}

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The session the workshop's Entorhinal names as the Alfonso's home.
pub(super) fn remote_home(agent: &str) -> Key {
    home_on(agent, "remote")
}

/// The Alfonso's home on the computer whose sessions are named `computer`.
pub(super) fn home_on(agent: &str, computer: &str) -> Key {
    ("broca".into(), format!("ses_{computer}_{agent}"))
}

/// A paired computer that holds `agents`, answering every read the app makes
/// of them from the pinned samples.
pub(super) fn computer(agents: &[&str]) -> Arc<Recorder> {
    computer_with_home(agents, "remote")
}

/// The reply `details` with a model in it. The recordings name none, and
/// details without one are read again a few times: in a slow test the second
/// answer would undo what an earlier step changed.
pub(super) fn naming_a_model(mut details: Value) -> Value {
    details["result"]["runnerModule"] = "example-runner".into();
    details["result"]["runnerHeadModel"] = json!({"provider": "example", "model": "example-model"});
    details
}

/// The same, naming each home session after `name`.
pub(super) fn computer_with_home(agents: &[&str], name: &str) -> Arc<Recorder> {
    let recorder = Recorder::new();
    for agent in agents {
        let (_, session) = home_on(agent, name);
        let resync = json!({"kind": "resync", "sessions": [{
            "harness": "broca", "session": session, "runner": "broca",
            "registered_at_ms": 700, "ref": "remote-ref", "ref_kind": "broca",
            "liveness": "unknown", "network": "unknown",
        }]});
        recorder.events("agent.sessions_watch", vec![bytes(&resync)]);
    }
    let board = json!({"result": json_of(include_str!(
        "../../fixtures/board-versions-v2.1/state-agent.reply.json"
    ))});
    let details = naming_a_model(
        json_of(include_str!(
            "../../fixtures/agent-details-v2/broca-work.json"
        ))["reply"]
            .clone(),
    );
    let meta = json_of(include_str!(
        "../../fixtures/mc-app-read-samples-v18/meta.json"
    ))["response"]
        .clone();
    let breakdown = json_of(include_str!(
        "../../fixtures/mc-app-read-samples-v18/token-breakdown.json"
    ))["response"]
        .clone();
    let runner = json_of(include_str!(
        "../../fixtures/agent-sessions-v1/session-for-harness.json"
    ))[0]["reply"]
        .clone();
    // It has only the chats of the Fonsos that live there.
    for agent in agents {
        recorder.reply_when(
            "session.transcript_page",
            json!({"session": home_on(agent, name).1}),
            include_str!("../../fixtures/phone-reader-broca-renumber-v1/02-after-newest-page.json"),
        );
    }
    recorder
        .reply("board.state", bytes(&board))
        .reply("agent.details", bytes(&details))
        .reply_when(
            "session_data.read",
            json!({"section": "meta"}),
            bytes(&meta),
        )
        .reply_when(
            "session_data.read",
            json!({"section": "token_breakdown"}),
            bytes(&breakdown),
        )
        .reply("agent.session_for_harness", bytes(&runner))
        .events("context.watch", Vec::new());
    recorder
}

/// The design sample's fleet, live, read through recorders: this computer's
/// answers nothing. The focused Alfonso is the one the tests move.
pub(super) fn window() -> Paired {
    window_with(|_, _| {})
}

/// The same, with `setup` given the focused Alfonso before the window
/// connects: a place set there is known before anything is read.
pub(super) fn window_with(setup: impl FnOnce(&mut App, &str)) -> Paired {
    window_with_recorder(|s, agent, _| setup(s, agent))
}

pub(super) fn window_with_recorder(setup: impl FnOnce(&mut App, &str, &Recorder)) -> Paired {
    window_sized(1400., 1000., setup)
}

/// The same, in a window `width` by `height` points.
pub(super) fn window_sized(
    width: f32,
    height: f32,
    setup: impl FnOnce(&mut App, &str, &Recorder),
) -> Paired {
    connected_window(width, height, setup, |live, here| {
        live.stand_in_here(here.conn("this-computer"));
    })
    .0
}

/// A test that checks the kind of connection needs a real local client.
/// The usual stand-in carries a paired fingerprint even when used here.
fn connected_window<T>(
    width: f32,
    height: f32,
    setup: impl FnOnce(&mut App, &str, &Recorder),
    connect: impl FnOnce(&crate::source::Live, &Arc<Recorder>) -> T,
) -> (Paired, T) {
    let mut rt = Box::new(super::window_of((width, height)));
    let (live, link) = LinkControl::start();
    let here = Recorder::new();
    let connection = connect(&live, &here);
    let mut agent = String::new();
    rt.update(|s, _| {
        live_sample_fleet(s);
        agent.clone_from(&s.windows.first().focus);
        setup(s, &agent, &here);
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
    assert!(rt.state.data.link.is_connected());
    (
        Paired {
            rt,
            here,
            agent,
            _link: link,
        },
        connection,
    )
}

/// Gives the app the design sample's Fonsos as a live fleet would: each
/// named from the pinned identity read, and each at home in an active
/// session, so a connected window's rail lists them as the sample's does.
pub(crate) fn live_sample_fleet(s: &mut App) {
    let fixture: Value = json_of(include_str!(
        "../../fixtures/agent-identity-reads-v1/fleet-identity.json"
    ));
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
                panic!("fixture has no Fonsos")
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

impl Paired {
    /// Puts `agent` on the paired computer with box id `box_id`, called
    /// `name`, and gives the window that computer's link: `None` for one
    /// that has not answered yet.
    pub(super) fn hold_elsewhere(
        &mut self,
        agent: &str,
        computers: &[(&str, &str, Option<&Arc<Recorder>>)],
        on: (&str, &str),
    ) {
        self.rt
            .update(|s, _| place_elsewhere(s, agent, computers, on));
    }

    /// Puts `agent` back on this computer.
    pub(super) fn hold_here(&mut self, agent: &str) {
        let agent = agent.to_owned();
        self.rt.update(move |s, _| {
            s.data.places.by_agent.remove(&agent);
        });
    }

    /// Draws frames until `ready` holds, for at most ten seconds: the reads
    /// run on the connection's own threads.
    pub(super) fn until(&mut self, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.rt.frame(0.);
            if ready(&self.rt) {
                return;
            }
            assert!(Instant::now() < deadline, "never saw {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Draws frames for a while, so a read that would go out has gone.
    pub(super) fn idle(&mut self) {
        for _ in 0..30 {
            self.rt.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Every operation this computer was asked that names the Alfonso or
    /// one of its sessions.
    pub(super) fn asked_here_about(&self, agent: &str) -> Vec<String> {
        let (_, remote) = remote_home(agent);
        self.here
            .asked()
            .into_iter()
            .filter(|asked| asked.names(agent) || asked.names(&remote))
            .map(|asked| asked.method)
            .collect()
    }
}

/// Puts `agent` on the paired computer with box id `on.0`, called `on.1`,
/// among `computers`, each a fingerprint, a box id and its link: `None` for
/// one that has not answered yet.
pub(super) fn place_elsewhere(
    s: &mut App,
    agent: &str,
    computers: &[(&str, &str, Option<&Arc<Recorder>>)],
    on: (&str, &str),
) {
    let (box_id, name) = on;
    let place = crate::source::reach::tests::elsewhere(agent, box_id, name);
    let paired: Vec<(&str, &str)> = computers
        .iter()
        .map(|(fingerprint, box_id, _)| (*fingerprint, *box_id))
        .collect();
    let links: Vec<_> = computers
        .iter()
        .map(|(fingerprint, _, link)| ((*fingerprint).to_owned(), link.map(|link| link.link())))
        .collect();
    s.data.links.stand_in(&paired, links);
    s.data.places.by_agent.insert(place.agent_id.clone(), place);
}

/// The Alfonso the design sample focuses, which the tests move.
pub(super) fn focus_agent() -> String {
    super::window_of((1400., 1000.))
        .state
        .windows
        .first()
        .focus
        .to_string()
}

/// Whether `words` are drawn anywhere in the window.
pub(super) fn drawn(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().iter().any(|node| {
        !node.exiting
            && node
                .text
                .as_deref()
                .is_some_and(|text| text.contains(words))
    })
}

/// Whether the window holds the paired computer's reads of `agent`.
pub(super) fn read_from_paired(rt: &Runtime<App>, agent: &str) -> bool {
    let data = &rt.state.data;
    let home = remote_home(agent);
    data.held_chat_list(&home)
        .is_some_and(|chat| chat.held().resume(View::Simple).is_some())
        && data.boards.by_agent.contains_key(agent)
        && data.details.by_agent.contains_key(agent)
        && data
            .breakdowns
            .sessions()
            .any(|session| session.session == home.1)
}

#[test]
fn an_alfonso_on_a_paired_computer_shows_what_that_computer_says_and_nothing_is_asked_here() {
    let workshop = computer(&[&focus_agent()]);
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))],
            (WORKSHOP_BOX, "Workshop"),
        );
    });
    let agent = w.agent.clone();
    w.until(
        "the paired computer's chat, board, details and context",
        |rt| read_from_paired(rt, &agent) && drawn(rt, REMOTE_WORDS),
    );
    let state = &w.rt.state;
    assert_eq!(state.data.away(&agent), Some(Away::Paired));
    assert_eq!(state.data.chat_of(&agent), Some(remote_home(&agent)));
    // The model the panes draw holds the board and work read there.
    assert!(state.model.boards.contains_key(&agent));
    assert!(state.model.work.contains_key(&agent));
    let asked: Vec<_> = workshop
        .asked()
        .into_iter()
        .map(|asked| asked.method)
        .collect();
    for method in [
        "agent.sessions_watch",
        "session.chat_watch",
        "board.state",
        "agent.details",
        "session_data.read",
        "context.watch",
    ] {
        assert!(
            asked.iter().any(|asked| asked == method),
            "{method}: {asked:?}"
        );
    }
    assert_eq!(w.asked_here_about(&agent), Vec::<String>::new());
}

#[test]
fn while_the_computers_link_has_not_answered_nothing_of_the_alfonso_is_read_anywhere() {
    let workshop = computer(&[&focus_agent()]);
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, None)],
            (WORKSHOP_BOX, "Workshop"),
        );
    });
    let agent = w.agent.clone();
    w.until("the Fonso waiting for its computer", |rt| {
        rt.state.data.away(&agent) == Some(Away::Waiting)
    });
    w.idle();
    assert_eq!(w.asked_here_about(&agent), Vec::<String>::new());
    assert!(workshop.asked().is_empty());
    assert_eq!(w.rt.state.data.chat_of(&agent), None);
    assert!(!drawn(&w.rt, REMOTE_WORDS));
}

#[test]
fn two_alfonsos_on_two_computers_each_keep_their_own_context_watch() {
    let mut w = window();
    let first = w.agent.clone();
    let second =
        w.rt.state
            .model
            .agents
            .iter()
            .map(|agent| agent.id.clone())
            .find(|agent| *agent != first)
            .expect("a second Fonso");
    // A page with a group for each, so both are in sight.
    w.rt.update({
        let (first, second) = (first.clone(), second.clone());
        move |s, _| {
            let key = s
                .views()
                .iter()
                .find(|view| view.root.group_subjects().len() >= 2)
                .expect("a page with two groups")
                .id
                .clone();
            s.edit_page(None, &key, false, |page| {
                page.edit_root(|root| {
                    let groups: Vec<_> = root.groups().into_iter().map(|(id, _)| id).collect();
                    root.set_agent(groups[0], &first);
                    root.set_agent(groups[1], &second);
                });
                Some(())
            });
            s.show_view_keyed(&key);
        }
    });
    let workshop = computer(&[&first]);
    let shed = computer(&[&second]);
    let computers = [
        (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
        (SHED, SHED_BOX, Some(&shed)),
    ];
    w.hold_elsewhere(&first, &computers, (WORKSHOP_BOX, "Workshop"));
    w.hold_elsewhere(&second, &computers, (SHED_BOX, "Shed"));
    w.until(
        "each computer's context watch over its own Fonso's home",
        |_| {
            workshop.asked().iter().any(|asked| {
                asked.watch
                    && asked.method == "context.watch"
                    && asked.names(&remote_home(&first).1)
            }) && shed.asked().iter().any(|asked| {
                asked.watch
                    && asked.method == "context.watch"
                    && asked.names(&remote_home(&second).1)
            })
        },
    );
    // Neither computer is asked about the other's Alfonso.
    assert!(
        !workshop
            .asked()
            .iter()
            .any(|asked| asked.names(&remote_home(&second).1))
    );
    assert!(
        !shed
            .asked()
            .iter()
            .any(|asked| asked.names(&remote_home(&first).1))
    );
    assert!(workshop.watching_method("context.watch") && shed.watching_method("context.watch"));
    assert!(w.rt.state.data.context_watch_count() >= 2);
}

#[test]
fn magic_context_and_the_local_session_share_one_watch() {
    let mut w = window_with_recorder(|s, agent, here| {
        let home = s
            .data
            .chat_of(agent)
            .expect("the local fleet's home session");
        s.data
            .apply_context_runner(home, Ok(Some("broca".into())), None, Instant::now());
        here.events("context.watch", Vec::new());
        crate::source::magic_context::scene(s, "you");
    });
    let session = w.rt.state.data.chat_of(&w.agent).unwrap().1;
    let here = w.here.clone();
    w.until("one local watch over the home session and You", |_| {
        here.asked().iter().any(|ask| {
            ask.watch
                && ask.method == "context.watch"
                && ask.params["global"] == true
                && ask.names(&session)
        })
    });
    assert_eq!(w.rt.state.data.context_watch_count(), 1);
    let calls = here.asked();
    assert_eq!(
        calls
            .iter()
            .filter(|ask| ask.watch && ask.method == "context.watch")
            .count(),
        1
    );
    assert!(here.watching_method("context.watch"));
}
