use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use alfonso_core::panes::autonomy_level::Level;
use alfonso_core::panes::persona_config::abilities::ChangeKind;
use alfonso_core::panes::persona_config::plugins::ServerDigest;
use alfonso_core::wire::Op;
use alfonso_core::wire::agent_configuration::{Autonomy, Hint, HintKind};
use rune::Runtime;
use serde_json::json;

use super::*;
use crate::screen_tests::{settle, window_of};
use crate::source::reach::fake::Recorder;

mod requests;

const AGENT: &str = "currency-fonso";
const READ: &str = "agent.configuration";
const WATCH: &str = "agent.configuration_watch";

/// An answer made up for these tests, not one a service gave. It has none
/// of a persona's own skill lists, which only the read of a persona needs.
fn bytes(revision: u64, supported: bool) -> Vec<u8> {
    json!({"result": {
        "revision": revision, "persona": {"id": "reader"},
        "supportsAutonomyLevel": supported,
        "capabilities": [], "flows": []
    }})
    .to_string()
    .into_bytes()
}

fn frame(kind: &str, revision: u64) -> Vec<u8> {
    json!({"agentId": AGENT, "kind": kind, "revision": revision})
        .to_string()
        .into_bytes()
}

fn app() -> App {
    let mut s = App::with_config(Default::default(), None, true);
    s.data.agent_dialogs.calls = Some(Box::new(|_, _| {
        panic!("the test supplies read completions")
    }));
    s.data.decide_for_test(AGENT);
    let route = Route::of(&s.data, AGENT);
    let mut followed = Followed::due();
    followed.currency.route = Some(route);
    Shown::quiet(&mut s.data.configurations)
        .reads
        .insert(AGENT.into(), followed);
    s
}

fn start(s: &mut App) -> u64 {
    let held = Shown::quiet(&mut s.data.configurations);
    held.serial += 1;
    held.reads
        .get_mut(AGENT)
        .unwrap()
        .currency
        .start_read(held.serial);
    held.serial
}

fn completed(s: &mut App, serial: u64, revision: u64, supported: bool) {
    let result = wire::agent_configuration_reply(Ok(bytes(revision, supported)));
    assert!(result.is_ok(), "invalid fixture: {result:?}");
    apply(&mut s.data, AGENT, serial, result);
}

fn questions(s: &App) -> Option<ReadStamp> {
    let read = s.data.configurations.of(AGENT)?.read.as_ref()?;
    current(s, AGENT)
        .filter(|stamp| stamp.watch.is_some() && read.autonomy != Autonomy::Unavailable)
}

fn hint(revision: u64, kind: HintKind) -> Hint {
    Hint {
        agent: AGENT.into(),
        kind,
        revision: Some(revision),
    }
}

fn failed(s: &App) -> Option<&str> {
    s.data.configurations.of(AGENT)?.failed.as_deref()
}

fn state(s: &App) -> &Currency {
    &s.data.configurations.reads[AGENT].currency
}

fn until(s: &mut App, message: &str, condition: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !condition(s) {
        assert!(Instant::now() < deadline, "{message}");
        let live = s.live.as_ref().unwrap();
        live.take(&mut s.data, &mut s.chat_files);
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn interrupted_watch_needs_an_equal_revision_read_from_the_new_generation() {
    let mut s = app();
    let recorder = Recorder::new();
    recorder.reply(READ, bytes(0, true));
    let first = recorder.live_events(WATCH);
    let reopened = recorder.next_live_events(WATCH);
    let live = Live::for_avatar_benchmark(Arc::new(|| {}));
    live.stand_in_here(recorder.conn("fixture"));
    *s.live = Some(live);
    s.data.agent_dialogs.calls = None;
    watch(&mut s, AGENT.into());
    first.send(frame("changed", 0)).unwrap();
    until(&mut s, "the first valid watch frame", |s| {
        state(s).watch.is_some()
    });
    let serial = start(&mut s);
    read(&mut s, AGENT.into(), serial);
    until(&mut s, "the first watched read", |s| questions(s).is_some());
    let drawn = questions(&s).unwrap();

    let signal = s.data.configurations.watches[AGENT].signal.clone();
    first.send(frame("changed", 0)).unwrap();
    until(&mut s, "the hint at the revision held", |s| state(s).due);
    assert_eq!(
        current(&s, AGENT),
        None,
        "the read from before the hint can\u{2019}t be saved over"
    );
    assert_eq!(begin_configure(&mut s, AGENT, drawn), None);
    let serial = start(&mut s);
    read(&mut s, AGENT.into(), serial);
    until(&mut s, "the read after the hint", |s| {
        questions(s).is_some()
    });
    let drawn = questions(&s).unwrap();

    // Let a read from the first watch stay outstanding while the stream
    // ends. Its reply must not regain the authority of the cached value.
    let old = start(&mut s);
    let receipt = state(&s).receipt;
    drop(first);
    let deadline = Instant::now() + Duration::from_secs(8);
    while signal.current(receipt) {
        assert!(
            Instant::now() < deadline,
            "the watch never reported its end"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        questions(&s),
        None,
        "a reported gap blocks a press before the window drains it"
    );
    assert_eq!(begin_configure(&mut s, AGENT, drawn), None);
    until(&mut s, "the watch loss", |s| state(s).watch.is_none());
    assert!(s.data.configurations.of(AGENT).unwrap().read.is_some());
    assert_eq!(questions(&s), None);

    reopened.send(frame("resync", 0)).unwrap();
    until(&mut s, "resync at the same revision", |s| {
        state(s).watch.is_some()
    });
    assert!(
        state(&s).due,
        "the resync asks for a fresh read even at revision zero"
    );
    assert_eq!(questions(&s), None);
    let fresh = start(&mut s);
    completed(&mut s, old, 0, true);
    assert_eq!(
        questions(&s),
        None,
        "the old supported result cannot complete the new read"
    );
    recorder.replace_reply_when(READ, json!({}), &bytes(0, false));
    read(&mut s, AGENT.into(), fresh);
    until(&mut s, "the fresh unsupported read", |s| {
        current(s, AGENT).is_some()
    });
    assert_ne!(current(&s, AGENT).unwrap().watch, drawn.watch);
    assert_eq!(questions(&s), None);
    assert_eq!(
        begin_configure(&mut s, AGENT, drawn),
        None,
        "an equal revision does not restore an old press"
    );
}

#[test]
fn failure_and_a_replaced_connection_cannot_use_the_last_good_read() {
    let mut s = app();
    let resync = Hint {
        agent: AGENT.into(),
        kind: HintKind::Resync,
        revision: Some(0),
    };
    hinted(&mut s.data, &resync);
    let first = start(&mut s);
    completed(&mut s, first, 0, true);
    let drawn = questions(&s).unwrap();

    hinted(&mut s.data, &resync);
    let failed = start(&mut s);
    apply(
        &mut s.data,
        AGENT,
        failed,
        Err("the read did not answer".into()),
    );
    assert!(s.data.configurations.of(AGENT).unwrap().failed.is_some());
    assert_eq!(questions(&s), None);
    assert_eq!(begin_configure(&mut s, AGENT, drawn), None);

    // A same-revision hint can recover a failed read, not revive the stamp
    // of the read that preceded the failure.
    hinted(
        &mut s.data,
        &Hint {
            kind: HintKind::Changed,
            ..resync
        },
    );
    assert!(state(&s).due);
    let recovered = start(&mut s);
    completed(&mut s, recovered, 0, true);
    let recovered = questions(&s).unwrap();
    assert_ne!(drawn, recovered);
    assert_eq!(begin_configure(&mut s, AGENT, drawn), None);

    s.data.sign_ins_transport_epoch = Some(2);
    assert_eq!(
        questions(&s),
        None,
        "a replacement connection must establish its own read and watch"
    );
    assert_eq!(begin_configure(&mut s, AGENT, recovered), None);
    assert!(
        poll(&mut s),
        "with no open editor or Details, the read parks"
    );
    assert!(!s.data.configurations.reads.contains_key(AGENT));
    assert!(s.data.configurations.of(AGENT).unwrap().read.is_some());
    assert_eq!(current(&s, AGENT), None, "parking is not a current read");
}

#[test]
fn hints_before_a_read_starts_share_it_and_one_during_it_asks_for_another() {
    let mut s = app();
    hinted(&mut s.data, &hint(0, HintKind::Resync));
    let first = start(&mut s);
    completed(&mut s, first, 0, true);
    let drawn = questions(&s).unwrap();
    hinted(&mut s.data, &hint(1, HintKind::Changed));
    hinted(&mut s.data, &hint(2, HintKind::Changed));
    let early = start(&mut s);
    assert!(!state(&s).due, "one read answers both hints");

    // The same revision again, an older one, and a kind this app doesn't
    // know: each may tell of a change the read on its way has missed.
    let mut last = early;
    for late in [
        hint(2, HintKind::Changed),
        hint(1, HintKind::Changed),
        hint(2, HintKind::Other("skills".into())),
    ] {
        hinted(&mut s.data, &late);
        assert!(state(&s).due, "{late:?} asks for another read");
        completed(&mut s, last, 2, true);
        assert_eq!(
            s.data.configurations.of(AGENT).unwrap().read.as_ref(),
            wire::agent_configuration_reply(Ok(bytes(0, true)))
                .ok()
                .as_ref(),
            "the read overtaken by {late:?} landed"
        );
        assert_eq!(current(&s, AGENT), None);
        assert_eq!(begin_configure(&mut s, AGENT, drawn), None);
        last = start(&mut s);
    }
    completed(&mut s, early, 2, true);
    assert_eq!(current(&s, AGENT), None, "the first read, later still");
    completed(&mut s, last, 2, true);
    assert_eq!(questions(&s).unwrap().revision, 2);
    assert!(!state(&s).due);
}

#[test]
fn an_answer_nothing_can_be_saved_over_is_a_failed_read_until_a_usable_one() {
    let unusable = [
        ("below the revision known", bytes(4, true)),
        ("with no revision", {
            let mut body: serde_json::Value = serde_json::from_slice(&bytes(5, true)).unwrap();
            body["result"].as_object_mut().unwrap().remove("revision");
            body.to_string().into_bytes()
        }),
    ];
    for (what, body) in unusable {
        let answer = || wire::agent_configuration_reply(Ok(body.clone()));
        assert!(answer().is_ok(), "{what}: it decodes");
        let mut s = app();
        hinted(&mut s.data, &hint(5, HintKind::Resync));
        let first = start(&mut s);
        completed(&mut s, first, 5, true);
        let drawn = questions(&s).unwrap();

        // Neither a read since overtaken nor one over a connection since
        // replaced has failed: the read that counts is still to come.
        hinted(&mut s.data, &hint(5, HintKind::Changed));
        let overtaken = start(&mut s);
        hinted(&mut s.data, &hint(5, HintKind::Changed));
        let serial = start(&mut s);
        apply(&mut s.data, AGENT, overtaken, answer());
        assert_eq!(failed(&s), None, "{what}: an overtaken read failed");
        s.data.sign_ins_transport_epoch = Some(2);
        apply(&mut s.data, AGENT, serial, answer());
        assert_eq!(
            failed(&s),
            None,
            "{what}: an old connection\u{2019}s read failed"
        );
        s.data.sign_ins_transport_epoch = None;

        apply(&mut s.data, AGENT, serial, answer());
        assert_eq!(failed(&s), Some(UNUSABLE), "{what}");
        let held = s.data.configurations.of(AGENT).unwrap();
        assert_eq!(
            held.read.as_ref().unwrap().revision,
            Some(5),
            "{what}: the last good read stays"
        );
        assert_eq!(current(&s, AGENT), None, "{what}");
        assert_eq!(begin_configure(&mut s, AGENT, drawn), None, "{what}");
        assert!(
            !state(&s).due,
            "{what}: it isn\u{2019}t read again by itself"
        );

        // The person asks again, twice before the read starts. An answer
        // that is still too old fails too: the floor stood through the
        // first. One at the known revision can be saved over.
        read_again(&mut s.data, AGENT);
        read_again(&mut s.data, AGENT);
        assert_eq!(failed(&s), Some(UNUSABLE), "{what}: said until an answer");
        let again = start(&mut s);
        assert!(!state(&s).due, "{what}: one read for both");
        completed(&mut s, again, 4, true);
        assert_eq!(failed(&s), Some(UNUSABLE), "{what}");
        read_again(&mut s.data, AGENT);
        let usable = start(&mut s);
        completed(&mut s, usable, 5, true);
        assert_eq!(failed(&s), None, "{what}");
        let now = current(&s, AGENT).unwrap();
        assert_eq!(now.revision, 5, "{what}");
        assert_eq!(begin_configure(&mut s, AGENT, drawn), None, "{what}");
        assert!(begin_configure(&mut s, AGENT, now).is_some(), "{what}");
    }
}

#[test]
fn a_refusal_over_the_skills_holds_save_until_a_read_lands() {
    for refused in [
        Refused::SkillInventoryStale,
        Refused::SkillSourceUnavailable,
    ] {
        let mut s = app();
        hinted(&mut s.data, &hint(7, HintKind::Resync));
        let first = start(&mut s);
        completed(&mut s, first, 7, true);
        let drawn = current(&s, AGENT).unwrap();
        let attempt = begin_configure(&mut s, AGENT, drawn).unwrap();
        let result = Err(refused.clone());
        assert_eq!(
            finish_configure(&mut s.data, AGENT, attempt, &result),
            Some(true)
        );
        assert!(state(&s).due, "{refused:?} asks for a read with no hint");
        assert_eq!(begin_configure(&mut s, AGENT, drawn), None, "{refused:?}");

        let reread = start(&mut s);
        apply(&mut s.data, AGENT, reread, Err("no answer".into()));
        assert_eq!(failed(&s), Some("no answer"), "{refused:?}");
        assert_eq!(current(&s, AGENT), None, "{refused:?}");

        // The same revision is no reason to hold Save once it is read anew.
        read_again(&mut s.data, AGENT);
        let reread = start(&mut s);
        completed(&mut s, reread, 7, true);
        let now = current(&s, AGENT).unwrap();
        assert_eq!(begin_configure(&mut s, AGENT, drawn), None, "{refused:?}");
        assert!(begin_configure(&mut s, AGENT, now).is_some(), "{refused:?}");
    }
    // A refusal that says nothing of a change leaves the read as it was.
    let mut s = app();
    let first = start(&mut s);
    completed(&mut s, first, 7, true);
    let drawn = current(&s, AGENT).unwrap();
    let attempt = begin_configure(&mut s, AGENT, drawn).unwrap();
    finish_configure(&mut s.data, AGENT, attempt, &Err(Refused::Busy));
    assert_eq!(current(&s, AGENT), Some(drawn));
}

/// A window with an Alfonso's details open, whose configuration `server`
/// answers for.
struct Window {
    rt: Runtime<App>,
    agent: String,
    server: Rc<RefCell<Server>>,
}

/// What the stand-in for the service holds, and how often it was read.
struct Server {
    revision: u64,
    /// The revision of a skill inventory made up for these tests.
    inventory: &'static str,
    reads: usize,
    /// The changes it was sent, by method. It answers none of them.
    writes: Vec<&'static str>,
}

/// The changes a Save in these tests may send.
const WRITES: [Op; 4] = [
    Op::CoreAgentConfigure,
    Op::PluginAccessRevoke,
    Op::AbilityAccessGrant,
    Op::AbilityAccessRevoke,
];
const WORKSHOP: &str = "workshop-fingerprint";
const WORKSHOP_BOX: &str = "0123456789abcdef0123456789abcdef";

impl Window {
    fn open() -> Self {
        let mut rt = window_of((1400., 1000.));
        let server = Rc::new(RefCell::new(Server {
            revision: 7,
            inventory: "A",
            reads: 0,
            writes: Vec::new(),
        }));
        let agent = rt.state.model.agents[0].id.clone();
        let holds = server.clone();
        rt.update(|s, tx| {
            s.data.agent_dialogs.calls = Some(Box::new(move |op, _| {
                if WRITES.contains(&op) {
                    holds.borrow_mut().writes.push(op.name());
                }
                if op.name() != READ {
                    let unsent = std::io::Error::other("only the configuration is answered");
                    return Err(CallError::NotSent(unsent.into()));
                }
                let mut server = holds.borrow_mut();
                server.reads += 1;
                let mut body: serde_json::Value =
                    serde_json::from_slice(&bytes(server.revision, true)).unwrap();
                body["result"]["skillInventory"] = json!({
                    "revision": server.inventory, "items": [], "unavailableSources": []
                });
                Ok(body.to_string().into_bytes())
            }));
            crate::dialog::details::open(s, &agent, tx);
        });
        let mut window = Self { rt, agent, server };
        window.settle();
        assert_eq!(window.reads(), 1, "Details read it once");
        window
    }

    fn settle(&mut self) {
        settle(&mut self.rt, 5);
    }

    fn reads(&self) -> usize {
        self.server.borrow().reads
    }

    fn current(&self) -> Option<ReadStamp> {
        current(&self.rt.state, &self.agent)
    }

    fn begin(&mut self, drawn: ReadStamp) -> Option<u64> {
        let agent = self.agent.clone();
        let mut attempt = None;
        self.rt
            .update(|s, _| attempt = begin_configure(s, &agent, drawn));
        attempt
    }

    fn inventory(&self) -> String {
        let held = self.rt.state.data.configurations.of(&self.agent).unwrap();
        let read = held.read.as_ref().unwrap();
        read.skill_inventory.as_ref().unwrap().revision.clone()
    }

    fn move_to_workshop(&mut self) {
        let agent = self.agent.clone();
        self.rt.update(|s, _| {
            s.data.links.stand_in(
                &[(WORKSHOP, WORKSHOP_BOX)],
                [(WORKSHOP.to_owned(), Some(Recorder::new().link()))],
            );
            s.data.places.by_agent.insert(
                agent.clone(),
                crate::source::reach::tests::elsewhere(&agent, WORKSHOP_BOX, "Workshop"),
            );
            s.data.decide_for_test(&agent);
        });
        self.settle();
        assert!(self.rt.state.data.elsewhere(&self.agent));
    }

    fn move_back(&mut self) {
        let agent = self.agent.clone();
        self.rt.update(|s, _| {
            s.data.places.by_agent.remove(&agent);
            s.data.decide_for_test(&agent);
        });
        self.settle();
        assert!(!self.rt.state.data.elsewhere(&self.agent));
    }
}

/// Without a hint, only the opening asks for the read. After one, a read is
/// already due, and the opening shares it.
#[test]
fn opening_the_details_again_reads_again_what_they_already_hold() {
    for (paired, after_hint) in [(false, false), (false, true), (true, false), (true, true)] {
        let case = format!("paired: {paired}, after a hint: {after_hint}");
        let mut window = Window::open();
        if paired {
            window.move_to_workshop();
        }
        let held = window.current().expect("Details holds a read");
        let reads = window.reads();
        window.server.borrow_mut().inventory = "B";
        let agent = window.agent.clone();
        window.rt.update(|s, tx| {
            if after_hint {
                hinted(
                    &mut s.data,
                    &Hint {
                        agent: agent.clone(),
                        ..hint(7, HintKind::Changed)
                    },
                );
            }
            crate::dialog::details::open(s, &agent, tx);
            assert_eq!(fresh(s, &agent), None, "{case}");
            assert_eq!(begin_configure(s, &agent, held), None, "{case}");
        });
        assert_eq!(window.inventory(), "A", "{case}: shown meanwhile");
        window.settle();
        assert_eq!(window.reads(), reads + 1, "{case}: one read");
        assert_eq!(window.inventory(), "B", "{case}");
        let now = window.current().expect("the read the opening asked for");
        assert_eq!(now.revision, held.revision, "{case}");
        assert_eq!(window.begin(held), None, "{case}");
        assert!(window.begin(now).is_some(), "{case}");
    }
}

#[test]
fn opening_made_of_overtakes_a_read_on_its_way() {
    let mut s = app();
    let early = start(&mut s);
    read_page_again(&mut s.data, AGENT);
    assert!(state(&s).due);
    completed(&mut s, early, 7, true);
    assert_eq!(
        current(&s, AGENT),
        None,
        "an answer asked for before the page opened"
    );
    let asked = start(&mut s);
    completed(&mut s, asked, 7, true);
    assert!(current(&s, AGENT).is_some());
}

/// The computer is the same before and after, and so are its revisions:
/// only the connection tells the two apart.
#[test]
fn a_late_answer_over_an_earlier_connection_only_lets_save_go_on() {
    for late in [
        Ok(Configured { revision: 8 }),
        Err(Refused::Changed(Some(8))),
        Err(Refused::SkillInventoryStale),
        Err(Refused::SkillSourceUnavailable),
        Err(Refused::Unknown("No answer came.".into())),
    ] {
        let mut window = Window::open();
        let agent = window.agent.clone();
        let drawn = window.current().unwrap();
        let attempt = window.begin(drawn).unwrap();
        window.move_to_workshop();
        window.move_back();
        let state = &window.rt.state;
        let read = fresh(state, &agent).expect("a read over the new connection");
        assert_ne!(read, drawn);
        assert_eq!(read.revision, drawn.revision);
        assert_eq!(window.current(), None, "the first change is still out");
        assert_eq!(window.begin(read), None);

        let reads = window.reads();
        let request = wire::configure(&agent, &[], 7, "first").unwrap();
        window.rt.update(|s, _| {
            configure_answer(
                &mut s.data,
                "the page it was sent from",
                &agent,
                attempt,
                request,
                late.clone(),
            );
            assert!(
                s.data.agent_dialogs.replies.is_empty(),
                "{late:?} was handed to the page"
            );
        });
        window.settle();
        assert_eq!(
            window.current(),
            Some(read),
            "{late:?} retired the new read"
        );
        assert_eq!(window.reads(), reads, "{late:?} asked for a read");

        // The next read still answers at the revision from before the late
        // answer, which must not count as too old.
        window.rt.update(|s, _| read_again(&mut s.data, &agent));
        window.settle();
        assert_eq!(
            window.current().map(|read| read.revision),
            Some(7),
            "{late:?} raised what is known of the revision"
        );
        let now = window.current().unwrap();
        assert!(window.begin(now).is_some(), "{late:?}");
    }
}

/// One ability turned on, with nothing picked in it.
fn granted(ability: &str) -> Change {
    Change {
        ability: ability.into(),
        kind: ChangeKind::Grant {
            picks: Default::default(),
            reach_digest: "reach".into(),
            changes: None,
        },
    }
}

/// One press that changes a tool, a plugin and three abilities, two of them
/// turned on in one call, made just before a hint or after it. Too late, none
/// of it goes and none is answered, which tells the page to leave every
/// change, and an earlier attempt, as they were; in time, each goes once.
#[test]
fn a_mixed_save_over_an_overtaken_read_sends_and_answers_no_part() {
    for overtaken in [true, false] {
        let mut window = Window::open();
        let agent = window.agent.clone();
        let drawn = window.current().unwrap();
        let mut choice = wire::Change::new(wire::Kind::Capability, "test/v1");
        choice.checked = Some(true);
        let request = wire::configure(&agent, &[choice], drawn.revision, "once").unwrap();
        window.rt.update(|s, tx| {
            if overtaken {
                hinted(
                    &mut s.data,
                    &Hint {
                        agent: agent.clone(),
                        ..hint(7, HintKind::Changed)
                    },
                );
            }
            let went = save(
                s,
                tx.window_key(),
                &agent,
                (drawn, Some(request.clone())),
                PluginSwitches {
                    at: AccessAt::Here,
                    switches: vec![Switch {
                        package: "@test/plugin".into(),
                        on: false,
                        server: ServerDigest::None,
                        signed: None,
                    }],
                },
                AbilityChanges {
                    at: AccessAt::Here,
                    list: None,
                    choices: BTreeMap::new(),
                    grant_items: None,
                    calls: vec![
                        AbilityCall::Grants(["@test/one", "@test/two"].map(granted).to_vec()),
                        AbilityCall::One(Change {
                            ability: "@test/ability".into(),
                            kind: ChangeKind::Revoke,
                        }),
                    ],
                },
                "the page".into(),
            );
            assert_eq!(went, !overtaken);
            let answers: Vec<_> = std::mem::take(&mut s.data.agent_dialogs.replies)
                .into_iter()
                .map(|reply| match reply {
                    super::super::Reply::PersonaConfig(reply) => {
                        assert_eq!(reply.opening, "the page");
                        match reply.answer {
                            Answer::Configure(sent, _) => {
                                assert_eq!(sent, request);
                                "configure"
                            }
                            Answer::Plugin(at, switch, _) => {
                                assert_eq!((at, switch.on), (AccessAt::Here, false));
                                "plugin"
                            }
                            Answer::Ability(at, change, _) => {
                                assert_eq!(at, AccessAt::Here);
                                assert_eq!(change.kind, ChangeKind::Revoke);
                                "ability"
                            }
                            Answer::Grant(at, changes, _) => {
                                assert_eq!((at, changes.len()), (AccessAt::Here, 2));
                                "abilities"
                            }
                            Answer::GrantChecked(..) => panic!("nothing was checked"),
                            Answer::Prepared(..) => panic!("nothing was to be signed"),
                        }
                    }
                    _ => panic!("an answer to another dialog"),
                })
                .collect();
            let expected: &[&str] = if overtaken {
                &[]
            } else {
                &["configure", "plugin", "abilities", "ability"]
            };
            assert_eq!(answers, expected, "overtaken: {overtaken}");
            let held = Shown::peek(&s.data.configurations);
            assert!(held.configuring.is_empty(), "overtaken: {overtaken}");
        });
        let sent = window.server.borrow().writes.clone();
        if overtaken {
            assert!(sent.is_empty(), "{sent:?} went over an overtaken read");
        } else {
            assert_eq!(
                sent,
                [
                    "agent.configure",
                    "plugin_access.revoke",
                    "ability_access.grant",
                    "ability_access.revoke"
                ]
            );
        }
    }
}

#[test]
fn both_configuration_writers_retire_the_other_review_and_ignore_late_reads() {
    use wire::{Change, Kind};

    for (questions_first, result) in [
        (true, Ok(Configured { revision: 6 })),
        (false, Err(Refused::Changed(Some(6)))),
    ] {
        let mut s = app();
        let resync = Hint {
            agent: AGENT.into(),
            kind: HintKind::Resync,
            revision: Some(1),
        };
        hinted(&mut s.data, &resync);
        let old = start(&mut s);
        hinted(&mut s.data, &resync);
        let fresh = start(&mut s);
        completed(&mut s, fresh, 1, true);
        let made_of = current(&s, AGENT).unwrap();
        let watched = questions(&s).unwrap();
        let questions_request = wire::configure_autonomy(
            AGENT,
            alfonso_core::panes::autonomy_level::Change::Set(Level::MIN),
            watched.revision,
            "questions",
        );
        let mut choice = Change::new(Kind::Capability, "test/v1");
        choice.checked = Some(true);
        let made_of_request =
            wire::configure(AGENT, &[choice], made_of.revision, "made-of").unwrap();
        let ((first, request), second) = if questions_first {
            ((watched, questions_request), made_of)
        } else {
            ((made_of, made_of_request), watched)
        };
        assert_eq!(request.params()["expectedRevision"], 1);
        assert_eq!(request.params()["changes"].as_array().unwrap().len(), 1);
        let attempt = begin_configure(&mut s, AGENT, first).unwrap();
        assert_eq!(
            begin_configure(&mut s, AGENT, second),
            None,
            "no second send while the first is pending"
        );
        assert_eq!(
            finish_configure(&mut s.data, AGENT, attempt, &result),
            Some(true)
        );
        assert_eq!(
            begin_configure(&mut s, AGENT, second),
            None,
            "a success or conflict must retire the other review before a reread"
        );
        let next = start(&mut s);
        completed(&mut s, old, 1, true);
        assert_eq!(
            questions(&s),
            None,
            "a late read cannot make the cached revision usable"
        );
        completed(&mut s, next, 5, true);
        assert_eq!(
            s.data
                .configurations
                .of(AGENT)
                .unwrap()
                .read
                .as_ref()
                .unwrap()
                .revision,
            Some(1),
            "a read below the known floor cannot replace the last good read"
        );
        assert_eq!(current(&s, AGENT), None);
        assert_eq!(failed(&s), Some(UNUSABLE));
        hinted(
            &mut s.data,
            &Hint {
                revision: Some(6),
                ..resync
            },
        );
        let next = start(&mut s);
        completed(&mut s, next, 6, true);
        assert_eq!(questions(&s).unwrap().revision, 6);
        assert_eq!(begin_configure(&mut s, AGENT, first), None);
        assert_eq!(
            finish_configure(&mut s.data, AGENT, attempt, &result),
            None,
            "a duplicate result cannot retire the new read"
        );
    }
}

/// The plugin and ability changes one press on Save sends beside the
/// configuration: a plugin turned off and an ability taken away, made over
/// lists read on this computer.
fn parts() -> (PluginSwitches, AbilityChanges) {
    let plugins = PluginSwitches {
        at: AccessAt::Here,
        switches: vec![Switch {
            package: "@test/plugin".into(),
            on: false,
            server: ServerDigest::None,
            signed: None,
        }],
    };
    let abilities = AbilityChanges {
        at: AccessAt::Here,
        list: None,
        grant_items: None,
        choices: BTreeMap::new(),
        calls: vec![AbilityCall::One(Change {
            ability: "@test/ability".into(),
            kind: ChangeKind::Revoke,
        })],
    };
    (plugins, abilities)
}

/// Save that the app stops itself: with no link to this computer's services,
/// or because the Fonso moved after the lists were read. No part goes out and
/// none is answered, which tells the page to leave every change as it was.
#[test]
fn a_save_the_app_stops_sends_and_answers_no_part() {
    for moved in [false, true] {
        let mut window = Window::open();
        let agent = window.agent.clone();
        if moved {
            window.move_to_workshop();
        }
        let drawn = window.current().expect("a read the person may change over");
        let mut choice = wire::Change::new(wire::Kind::Capability, "test/v1");
        choice.checked = Some(true);
        let request = wire::configure(&agent, &[choice], drawn.revision, "once").unwrap();
        window.rt.update(|s, tx| {
            let link = s.data.agent_dialogs.calls.take_if(|_| !moved);
            let (plugins, abilities) = parts();
            let went = save(
                s,
                tx.window_key(),
                &agent,
                (drawn, Some(request)),
                plugins,
                abilities,
                "the page".into(),
            );
            if !moved {
                s.data.agent_dialogs.calls = link;
            }
            assert!(!went, "moved: {moved}");
            assert!(s.data.agent_dialogs.replies.is_empty(), "moved: {moved}");
            let held = Shown::peek(&s.data.configurations);
            assert!(held.configuring.is_empty(), "moved: {moved}");
        });
        assert!(window.server.borrow().writes.is_empty(), "moved: {moved}");
    }
}
