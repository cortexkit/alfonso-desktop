//! Every pane of a Fonso, and the dialogs about it, read by the app's own
//! sources over a link that a recorder answers, so that what the sources
//! write while a read is on its way is on the screen too. The Fonso lives on
//! a paired computer: all of it then comes over that one link, and the link
//! can be lost and found again.

use std::sync::Arc;

use alfonso_chat::list::shared::View;
use alfonso_core::views::{Component, Extent, Node, column, row};
use alfonso_core::wire::residence;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::super::paired_reads::remote_panes::{
    asks_of, home_known, lists_artifacts, lists_asks, notes_page, step_page,
};
use super::super::paired_reads::{
    Paired, WORKSHOP, WORKSHOP_BOX, computer, focus_agent, place_elsewhere, remote_home,
    window_with,
};
use super::*;
use crate::source::reach::fake::Recorder;

const CHAT: u64 = 2;
const BOARD: u64 = 3;
const ASKS: u64 = 4;
const CACHE: u64 = 5;
const TIMELINE: u64 = 6;
const WORK: u64 = 7;
const ARTIFACTS: u64 = 8;
const READER: u64 = 9;
const NOTES: u64 = 10;
const CONTEXT: u64 = 11;
const BREAKDOWN: u64 = 12;
const STEPS: u64 = 13;
const MAP: u64 = 14;

const ARTIFACT: &str = "art_workshop_release";

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The panes of one Fonso, each in a size at which it shows its whole form.
fn group(agent: &str) -> Node {
    let pane = Node::pane;
    Node::Group {
        id: 1,
        agent: agent.to_owned(),
        root: Box::new(row(vec![
            (
                column(vec![
                    (pane(CONTEXT, Component::Context), Extent::Px(120.)),
                    (pane(CHAT, Component::Chat), Extent::Fr(1.)),
                ]),
                Extent::Fr(1.),
            ),
            (
                column(vec![
                    (pane(BOARD, Component::Board), Extent::Fr(1.)),
                    (pane(ASKS, Component::Asks), Extent::Fr(1.)),
                    (pane(CACHE, Component::Cache), Extent::Fr(1.)),
                ]),
                Extent::Fr(1.),
            ),
            (
                column(vec![
                    (pane(TIMELINE, Component::Timeline), Extent::Fr(1.)),
                    (pane(WORK, Component::Work), Extent::Fr(1.)),
                    (pane(NOTES, Component::Notes), Extent::Fr(1.)),
                ]),
                Extent::Fr(1.),
            ),
            (
                column(vec![
                    (pane(BREAKDOWN, Component::Breakdown), Extent::Fr(1.)),
                    (pane(STEPS, Component::StepLog), Extent::Fr(1.)),
                    (pane(MAP, Component::ContextMap), Extent::Fr(1.)),
                ]),
                Extent::Fr(1.),
            ),
            (
                column(vec![
                    (pane(ARTIFACTS, Component::Artifacts), Extent::Fr(1.)),
                    (pane(READER, Component::Reader), Extent::Fr(2.)),
                ]),
                Extent::Fr(1.),
            ),
        ])),
    }
}

/// What Spending Tracker keeps of the model steps of the Fonso's home chat.
fn stored_steps(agent: &str) -> Value {
    let (harness, session) = remote_home(agent);
    let step = |at: i64| {
        json!({"cursor": at, "step_ref": format!("step-{at}"), "run_id": format!("run-{}", at / 3),
            "occurred_at_ms": 1_790_000_000_000_i64 + at * 10_000, "prompt": 1_000 + at,
            "cache_read": 900, "verdict": "stable", "prompt_dropped": false, "retention": null})
    };
    let steps: Vec<Value> = (1..20).map(step).collect();
    json!({"result": {"harness": harness, "session": session, "earlier_steps": false,
        "undated_steps": 0, "steps": steps}})
}

/// A window on one Fonso, and the paired computer that answers for it.
struct Rig {
    w: Paired,
    there: Arc<Recorder>,
    /// What the watch of the context open now can still be sent.
    context: UnboundedSender<Vec<u8>>,
    /// How many times the fleet's row said that there is something new.
    news: i64,
}

impl Rig {
    fn open() -> Self {
        Self::open_with(|_| ())
    }

    /// The same, with what `answers` puts in place of the usual answers.
    fn open_with(answers: impl FnOnce(&Recorder)) -> Self {
        // The notice of a Fonso that moved away is off here: these tests
        // check what people see until that notice is switched on.
        alfonso_core::panes::moved_away::off_in_this_test();
        let agent = focus_agent();
        let there = computer(&[&agent]);
        lists_asks(&there, &asks_of(&agent, ""));
        lists_artifacts(&there, &agent, ARTIFACT);
        let board = json!({"result": json_of(include_str!(
            "../../../fixtures/board-versions-v2/state-rotten-wait.json"
        ))});
        there.replace_reply_when("board.state", json!({}), &bytes(&board));
        let states = json_of(include_str!(
            "../../../fixtures/mc-app-read-samples-v18/states.json"
        ))["response"]
            .clone();
        let made_of = json_of(include_str!(
            "../../../fixtures/agent-configuration-v1.5/samples.json"
        ))["fresh"]["reply"]
            .clone();
        let choices = json!({"result": {"catalog_version": "41",
        "runner_module": "thalamus-harness", "models": [
            {"provider": "anthropic", "model": "claude-sonnet-5",
             "service_tiers": ["standard"]},
        ]}});
        there
            .reply("notes.page", notes_page())
            .reply("context.states", bytes(&states))
            .reply("agent.configuration", bytes(&made_of))
            .reply("route.head_choices", bytes(&choices))
            .events("usage.steps.subscribe", Vec::new())
            .reply("usage.steps.read", step_page())
            .reply("usage.cache.steps", bytes(&stored_steps(&agent)));
        answers(&there);
        let context = there.next_live_events("context.watch");
        let mut w = window_with(|s, agent| {
            s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(s.model.now)));
            place_elsewhere(
                s,
                agent,
                &[(WORKSHOP, WORKSHOP_BOX, Some(&there))],
                (WORKSHOP_BOX, "Workshop"),
            );
            s.show_page("Focus");
            s.show_alone(agent.to_owned());
            s.set_shown_root(group(agent));
            home_known(s, agent);
        });
        w.until("the Fonso's data", |rt| {
            let data = &rt.state.data;
            let home = remote_home(&agent);
            data.held_chat_list(&home)
                .is_some_and(|chat| !chat.held().runs(View::Full).is_empty())
                && data.boards.by_agent.contains_key(&agent)
                && data.details.by_agent.contains_key(&agent)
                && data.breakdowns.sessions().any(|s| s.session == home.1)
                && data.remote_feed(&agent).is_some()
                && crate::panes::artifacts::held(&rt.state, &agent)
                    .is_some_and(|list| !list.rows.is_empty())
        });
        let key = agent.clone();
        w.rt.update(move |s, _| {
            let row = crate::panes::artifacts::held(s, &key)
                .and_then(|list| list.rows.iter().find(|row| row.names(ARTIFACT)).cloned())
                .expect("the listed artifact");
            s.windows.first_mut().panes.artifacts.pick(&key, &row.id);
        });
        w.idle();
        w.idle();
        Self {
            w,
            there,
            context,
            news: 0,
        }
    }

    /// Says that everything about the Fonso may have changed, as its
    /// computers do: each source then reads again.
    fn nudge(&mut self) {
        self.news += 1;
        let agent = self.w.agent.clone();
        let (_, home) = remote_home(&agent);
        let at = self.w.rt.state.model.now + self.news;
        let row = json!({"kind": "changes", "cursor": format!("test:{}", self.news + 1),
            "final": true, "agents": [{"agentId": agent, "latestActivityMs": at,
            "board": {"statusText": "", "updatedAtMs": at, "truncated": false, "lanes": []}}]});
        let session = json!({"harness": "broca", "runner": "broca", "session": home});
        let notice = json!({"cursor": format!("abc:{}", self.news), "sessions": [session]});
        let _ = self.context.send(bytes(&json!({"result": notice})));
        self.change(move |data| {
            let notice = residence::notice_for_tests(row.to_string().as_bytes());
            data.apply_residences(residence::Update::Notice(notice));
            crate::shown::Shown::quiet(&mut data.artifacts).read_again_of([&agent]);
        });
    }

    fn change(&mut self, change: impl FnOnce(&mut crate::source::Data) + Send + 'static) {
        let live = self.w.rt.state.live.as_ref().unwrap();
        live.queue_for_test(change);
    }

    fn asked(&self) -> usize {
        self.there.asked().len()
    }

    /// Draws until nothing has been asked for half a second, so that what the
    /// first news brings is on the page before that page is taken to rest, on
    /// a busy computer too.
    fn answered(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(20);
        let (mut asked, mut since) = (self.asked(), Instant::now());
        while since.elapsed() < Duration::from_millis(500) {
            assert!(Instant::now() < deadline, "the Fonso is read on and on");
            self.w.rt.frame(FRAME);
            std::thread::sleep(Duration::from_millis(3));
            let now = self.asked();
            if now != asked {
                (asked, since) = (now, Instant::now());
            }
        }
    }

    /// Takes the Fonso's data through all that a source goes through, and
    /// notes what of `still`'s page changed.
    fn play(&mut self, still: &mut Still) {
        self.read_again(still);
        self.lose_link(still);
    }

    fn read_again(&mut self, still: &mut Still) {
        let there = self.there.clone();
        // The first news brings the row its board, which it had none of.
        self.nudge();
        self.answered();
        *still = Still::without(
            &mut self.w.rt,
            &still.place,
            &still.within,
            &still.leave_out,
        );

        let before = self.asked();
        there.hold();
        self.nudge();
        still.until(&mut self.w.rt, "everything is read again", |_| {
            there.asked().len() > before + 2
        });
        there.answer();
        self.quiet(still, "the same answers come");

        there.fail(true);
        let before = self.asked();
        self.nudge();
        still.until(&mut self.w.rt, "everything is read again", |_| {
            there.asked().len() > before + 2
        });
        self.quiet(still, "every read fails once");
        there.fail(false);
        self.nudge();
        self.quiet(still, "the reads answer again");

        let open = there.watching();
        self.context = there.next_live_events("context.watch");
        there.end_watches();
        let mut dropped = false;
        still.until(&mut self.w.rt, "the watches end and open again", |_| {
            dropped |= there.watching() < open;
            dropped && there.watching() >= open
        });
        self.quiet(still, "the watches are open again");

        self.change(|data| {
            crate::source::connection::connection_changed(
                data,
                subc_client_rs::ConnectionState::Dropped,
            )
        });
        self.quiet(still, "this computer's connection drops");
        self.change(|data| {
            crate::source::connection::connection_changed(
                data,
                subc_client_rs::ConnectionState::Restored { epoch: 2 },
            )
        });
        self.quiet(still, "this computer's connection is back");
    }

    /// Loses the link to the Fonso's computer and finds it again.
    fn lose_link(&mut self, still: &mut Still) {
        let there = self.there.clone();
        still.may_dim(true);
        self.link(false);
        self.quiet(still, "the link to its computer is lost");
        self.context = there.next_live_events("context.watch");
        there.hold();
        self.link(true);
        self.quiet(still, "the link is back and everything is read again");
        there.answer();
        self.quiet(still, "the new link answers");
        still.may_dim(false);
        self.quiet(still, "a while after the new link");
    }

    fn quiet(&mut self, still: &mut Still, what: &str) {
        let until = Instant::now() + Duration::from_millis(400);
        still.until(&mut self.w.rt, what, |_| Instant::now() > until);
    }

    fn link(&mut self, up: bool) {
        let there = up.then(|| self.there.clone());
        let agent = self.w.agent.clone();
        self.w.rt.update(|s, _| {
            place_elsewhere(
                s,
                &agent,
                &[(WORKSHOP, WORKSHOP_BOX, there.as_ref())],
                (WORKSHOP_BOX, "Workshop"),
            );
        });
    }
}

/// Which operations the recorder had no reply for, to know what a page read
/// that this rig doesn't serve.
fn unserved(there: &Recorder) -> String {
    let mut asked: BTreeMap<String, usize> = BTreeMap::new();
    for one in there.asked() {
        *asked.entry(one.method).or_default() += 1;
    }
    format!("{asked:?}")
}

#[test]
fn the_panes_of_a_fonso_stay_still_while_all_of_it_is_read_again() {
    let mut rig = Rig::open();
    let within = panes(&rig.w.rt);
    let mut still = Still::of(&mut rig.w.rt, "a Fonso's panes", &within);
    rig.read_again(&mut still);
    let mut faults = still.faults();
    // The chat says under its message box why nothing can be sent.
    let chat = [crate::holder::pane_key(CHAT)];
    let name = "a Fonso's panes beside its chat";
    let mut still = Still::without(&mut rig.w.rt, name, &within, &chat);
    rig.lose_link(&mut still);
    faults.extend(still.faults());
    println!("asked there: {}", unserved(&rig.there));
    println!("asked here: {}", unserved(&rig.w.here));
    assert_still(faults);
}

/// The rig with its chat at rest, half a message written in its box.
fn half_written() -> (Rig, Still) {
    let mut rig = Rig::open();
    rig.nudge();
    rig.answered();
    let agent = rig.w.agent.clone();
    rig.w.rt.update(|s, _| {
        s.composer_mut(&agent)
            .unwrap()
            .draft
            .set(alfonso_core::drafts::Draft {
                text: "Half a message".into(),
                ..Default::default()
            });
    });
    let chat = [crate::holder::pane_key(CHAT)];
    let still = Still::of(&mut rig.w.rt, "the chat", &chat);
    (rig, still)
}

/// Whether the chat says that its Fonso's computer can't be reached.
fn says_no_link(rig: &Rig) -> bool {
    super::super::rect_of(&rig.w.rt, "away-line").is_some()
}

/// Nothing of the chat changes in the first two seconds without a link: its
/// rows, the words in the box, the keyboard, the paperclip and Send. Then a
/// line says why nothing can be sent. Once there is another link the chat is
/// as it was.
#[test]
fn a_chat_says_that_its_link_is_lost_only_after_two_seconds() {
    let (mut rig, mut still) = half_written();
    rig.link(false);
    for _ in 0..19 {
        still.during(&mut rig.w.rt, "the link is lost", |rt| {
            rt.frame(0.03);
        });
    }
    assert!(!says_no_link(&rig));
    rig.w.rt.frame(0.1);
    assert!(!says_no_link(&rig), "less than two seconds");
    rig.w.rt.frame(1.);
    super::super::settle(&mut rig.w.rt, 2);
    assert!(says_no_link(&rig));

    rig.context = rig.there.next_live_events("context.watch");
    rig.link(true);
    rig.answered();
    rig.quiet(&mut still, "the chat over the new link");
    assert_still(still.faults());
}

/// A link that is back within two seconds was never missed.
#[test]
fn a_chat_shows_nothing_of_a_link_that_is_lost_for_a_moment() {
    let (mut rig, mut still) = half_written();
    rig.link(false);
    for _ in 0..10 {
        still.during(&mut rig.w.rt, "the link is lost", |rt| {
            rt.frame(0.03);
        });
    }
    rig.context = rig.there.next_live_events("context.watch");
    rig.link(true);
    rig.quiet(&mut still, "the link is back");
    rig.quiet(&mut still, "the new link answers");
    rig.w.rt.frame(3.);
    rig.quiet(&mut still, "a while after");
    assert!(!says_no_link(&rig));
    assert_still(still.faults());
}

/// The details say it as late as the chat, and say where the Fonso is again as
/// soon as there is another link.
#[test]
fn the_details_say_that_a_link_is_lost_only_after_two_seconds() {
    let mut rig = Rig::open();
    let agent = rig.w.agent.clone();
    rig.w
        .rt
        .update(|s, tx| crate::dialog::details::open(s, &agent, tx));
    rig.w.idle();
    let says = |rig: &Rig, words: &str| super::super::top_of(&rig.w.rt, words).is_some();
    let (there, silent) = ("on Workshop", "Workshop doesn\u{2019}t answer");
    assert!(says(&rig, there));
    rig.link(false);
    for _ in 0..10 {
        rig.w.rt.frame(0.03);
        assert!(says(&rig, there) && !says(&rig, silent));
    }
    rig.w.rt.frame(2.);
    super::super::settle(&mut rig.w.rt, 2);
    assert!(says(&rig, silent) && !says(&rig, there));
    rig.link(true);
    super::super::settle(&mut rig.w.rt, 2);
    assert!(says(&rig, there) && !says(&rig, silent));
}

/// While nothing says yet that the link is gone, a press on Send still sends
/// nothing: the message stands in the chat as one that couldn't go.
#[test]
fn a_message_sent_into_a_lost_link_goes_nowhere() {
    let (mut rig, _) = half_written();
    let agent = rig.w.agent.clone();
    rig.w.rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
    });
    rig.link(false);
    rig.w.rt.frame(0.1);
    assert!(!says_no_link(&rig));
    let send = (rig.w.rt.elements().into_iter())
        .find(|e| {
            e.role == "button" && matches!(e.label.as_deref(), Some("Send" | "Add to this turn"))
        })
        .expect("Send is drawn")
        .rect;
    super::super::click(&mut rig.w.rt, send);
    rig.w.idle();
    let sent = rig.w.rt.state.data.outbox.for_agent(&agent).last();
    let state = sent.map(|sent| sent.state.clone());
    assert!(
        matches!(
            state,
            Some(alfonso_core::wire::outbox::SendState::Elsewhere)
        ),
        "{state:?}"
    );
    assert!(rig.there.asked().iter().all(|call| !call.write));
}

/// A dialog, and how it is opened on the Fonso of the rig.
type Opens = (&'static str, fn(&mut App, &str, &mut rune::Tx));

const DIALOGS: &[Opens] = &[
    ("its details", |s, agent, tx| {
        crate::dialog::details::open(s, agent, tx)
    }),
    ("its model", |s, agent, tx| {
        crate::dialog::model::open(s, agent, tx)
    }),
    ("a question", |s, agent, _| {
        let id = s.model.open_asks(Some(agent))[0].id.clone();
        let by = crate::dialog::one_holder::By::Itself(s.windows.first_id());
        assert!(crate::panes::ask_dialog::open(s, by, &id));
    }),
    ("its delegated work", |s, agent, _| {
        let item = s.model.work[agent][0].clone();
        assert!(crate::dialog::work::open(
            s,
            crate::state::FIRST,
            agent,
            &item
        ));
    }),
    ("a note", |s, _, _| {
        let (home, note) = s
            .panes
            .notes
            .lists
            .iter()
            .find(|(home, list)| home.place.is_some() && !list.rows().is_empty())
            .map(|(home, list)| (home.clone(), list.rows()[0].id))
            .expect("a note of the Fonso");
        crate::magic_context::notes::dialog::stage(s, crate::state::FIRST, NOTES, &home, note);
    }),
];

#[test]
fn the_dialogs_of_a_fonso_stay_still_while_all_of_it_is_read_again() {
    let mut faults = Vec::new();
    for (name, open) in DIALOGS {
        let mut rig = Rig::open_with(|there| {
            // Only a Fonso whose runner says so can be given another model.
            if *name == "its model" {
                let details = json_of(include_str!(
                    "../../../fixtures/runner-head-set-model-v1/details-runner-head.json"
                ));
                let details = json!({"result": details["reply"]});
                there.replace_reply_when("agent.details", json!({}), &bytes(&details));
            }
        });
        let agent = rig.w.agent.clone();
        rig.w.rt.update(|s, tx| open(s, &agent, tx));
        rig.w.idle();
        rig.w.idle();
        let within = [crate::dialog::SURFACE.to_owned()];
        // The folders are what one link listed and a removal is checked
        // against, so another link lists them anew.
        let anew = ["details-folders-row".to_owned()];
        let mut still = Still::without(&mut rig.w.rt, name, &within, &anew);
        rig.play(&mut still);
        println!("{name}: asked there: {}", unserved(&rig.there));
        println!("{name}: asked here: {}", unserved(&rig.w.here));
        faults.extend(still.faults());
    }
    assert_still(faults);
}
