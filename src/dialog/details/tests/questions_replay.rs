//! Prefrontal's preliminary recording of a Fonso's own level for unanswered
//! questions, replayed by hand through the Questions row of Details: on
//! this computer, and on a paired computer that shares the configuration's
//! read, watch and change with Details. The recording is not part of this
//! repository and no committed test reads it: a copy of its
//! `samples.json`, kept outside the repository's ignored folders, is named
//! by `AGENT_CONFIGURATION_RECORDING`:
//!
//! `AGENT_CONFIGURATION_RECORDING=<copy> cargo test -p alfonso-desktop --lib -- \
//!  --ignored questions_replay`
//!
//! None of the recorded reads says the service supports the level, so as
//! recorded none offers a change (the replay in
//! `crates/wire/src/wire/agent_configuration/autonomy_tests/replay.rs`
//! shows that). Here each read is served with only the support flag added,
//! a control kept apart from the recording, and the person makes each
//! recorded write in the row: every request carries the recorded fields,
//! change, revision and type of level, and goes only to the computer that
//! holds the Fonso.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use super::*;

/// The cases of the copy `AGENT_CONFIGURATION_RECORDING` names, by name.
fn recording() -> BTreeMap<String, Value> {
    let path = std::env::var_os("AGENT_CONFIGURATION_RECORDING")
        .expect("set AGENT_CONFIGURATION_RECORDING to a copy of the recording's samples.json");
    serde_json::from_slice(&std::fs::read(path).expect("the recording's copy")).unwrap()
}

/// The recorded read `reply` with only the support flag added.
fn supported(reply: &Value) -> Value {
    let mut control = reply.clone();
    control["result"]["supportsAutonomyLevel"] = json!(true);
    control
}

/// The row's words over the read `reply`.
fn row_words(reply: &Value) -> String {
    match reply["result"].get("autonomyLevel") {
        Some(level) => format!("If you don\u{2019}t answer: {}", recorded_level(level)),
        None => "If you don\u{2019}t answer: Inherit from Settings".to_owned(),
    }
}

fn recorded_level(level: &Value) -> Level {
    Level::parse_text(&level.to_string()).unwrap_or_else(|| panic!("{level} is a level"))
}

/// What a recorded write changes.
fn recorded_change(params: &Value) -> Change {
    match &params["changes"][0]["level"] {
        Value::Null => Change::Inherit,
        level => Change::Set(recorded_level(level)),
    }
}

/// What the stand-in Prefrontal answers: the read, and the answer to the
/// next change, each as recorded; and how many reads it answered.
struct Stand {
    read: Value,
    answer: Value,
    reads: usize,
}

type Shared = Rc<RefCell<Stand>>;

fn answer(seen: &Calls, stand: &Shared, op: Op, params: Value) -> Result<Vec<u8>, CallError> {
    match op {
        Op::CoreAgentConfiguration => {
            seen.borrow_mut().push((op, params));
            let mut stand = stand.borrow_mut();
            stand.reads += 1;
            Ok(stand.read.to_string().into_bytes())
        }
        Op::CoreAgentConfigure => {
            seen.borrow_mut().push((op, params));
            let reply = stand.borrow().answer.clone();
            if reply.get("code").is_some() {
                Err(scenes::refusal(reply))
            } else {
                Ok(reply.to_string().into_bytes())
            }
        }
        _ => default_reply(seen, op, params),
    }
}

/// The way to the computer that holds the Fonso.
trait Route {
    fn rt(&mut self) -> &mut Runtime<App>;
    fn view(&self) -> &Runtime<App>;
    fn agent(&self) -> String;
    fn stand(&self) -> &Shared;
    /// One frame, after what the connection delivered.
    fn frame(&mut self);
    /// The changes the Fonso's computer was handed.
    fn sent(&self) -> Vec<Value>;
    /// How many changes went anywhere else.
    fn sent_elsewhere(&self) -> usize;
    /// The next change is answered with `reply`, as recorded.
    fn answer_with(&mut self, reply: &Value);
}

fn wait<R: Route>(route: &mut R, what: &str, ready: impl Fn(&R) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready(route) {
        assert!(Instant::now() < deadline, "never saw {what}");
        route.frame();
    }
}

struct Local {
    rt: Runtime<App>,
    agent: String,
    calls: Calls,
    stand: Shared,
}

impl Route for Local {
    fn rt(&mut self) -> &mut Runtime<App> {
        &mut self.rt
    }
    fn view(&self) -> &Runtime<App> {
        &self.rt
    }
    fn agent(&self) -> String {
        self.agent.clone()
    }
    fn stand(&self) -> &Shared {
        &self.stand
    }
    fn frame(&mut self) {
        settle(&mut self.rt, 1);
    }
    fn sent(&self) -> Vec<Value> {
        configures(&self.calls)
    }
    fn sent_elsewhere(&self) -> usize {
        0
    }
    fn answer_with(&mut self, reply: &Value) {
        self.stand.borrow_mut().answer = reply.clone();
    }
}

struct Remote {
    w: Paired,
    stand: Shared,
}

impl Route for Remote {
    fn rt(&mut self) -> &mut Runtime<App> {
        &mut self.w.rt
    }
    fn view(&self) -> &Runtime<App> {
        &self.w.rt
    }
    fn agent(&self) -> String {
        self.w.agent.clone()
    }
    fn stand(&self) -> &Shared {
        &self.stand
    }
    fn frame(&mut self) {
        self.w.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    fn sent(&self) -> Vec<Value> {
        self.w.sent_there()
    }
    fn sent_elsewhere(&self) -> usize {
        configures(&self.w.calls).len()
    }
    fn answer_with(&mut self, reply: &Value) {
        let bytes = reply.to_string().into_bytes();
        if reply.get("code").is_some() {
            self.w
                .workshop
                .replace_with_refusal("agent.configure", json!({}), &bytes);
        } else {
            self.w
                .workshop
                .replace_reply_when("agent.configure", json!({}), &bytes);
        }
    }
}

/// The details of a Fonso on this computer, open over `read`.
fn local(read: Value) -> Local {
    let stand = Rc::new(RefCell::new(Stand {
        read,
        answer: Value::Null,
        reads: 0,
    }));
    let (mut rt, agent, calls) = window();
    let (seen, held) = (calls.clone(), stand.clone());
    rt.update(|s, _| {
        s.data.agent_dialogs.calls =
            Some(Box::new(move |op, params| answer(&seen, &held, op, params)));
    });
    show(&mut rt, &agent);
    watch_starts(&mut rt, &agent);
    Local {
        rt,
        agent,
        calls,
        stand,
    }
}

/// The details of a Fonso on the paired workshop, sharing all its offers
/// with Details, open over `read`.
fn remote(read: Value) -> Remote {
    let mut w = on_workshop(DETAILS_OFFERS, Server::holding(0, None));
    let stand = Rc::new(RefCell::new(Stand {
        read,
        answer: Value::Null,
        reads: 0,
    }));
    let (seen, held) = (w.calls.clone(), stand.clone());
    w.rt.update(|s, _| {
        s.data.agent_dialogs.calls =
            Some(Box::new(move |op, params| answer(&seen, &held, op, params)));
    });
    let hint = Hint {
        agent: w.agent.clone(),
        kind: HintKind::Resync,
        revision: None,
    };
    w.rt.update(|s, _| configurations::hinted(&mut s.data, &hint));
    let mut route = Remote { w, stand };
    wait(&mut route, "the recorded read under the watch", |route| {
        route.stand.borrow().reads > 0 && writable(&route.w.rt.state, &route.w.agent).is_some()
    });
    route
}

/// How the person chooses a write's number in the editor.
#[derive(Clone, Copy)]
enum Choose {
    /// A pointer picks the stop at this place.
    Stop(usize),
    /// Typed over whatever the box holds.
    Type(&'static str),
    /// End on the slider.
    End,
    /// Inherit from Settings.
    Inherit,
}

fn choose(rt: &mut Runtime<App>, how: Choose) {
    match how {
        Choose::Stop(at) => pick(rt, at),
        Choose::Type(words) => {
            focus(rt, FIELD);
            rt.key(KeyEvent {
                key: Key::Command('a'),
                mods: Mods {
                    cmd: true,
                    ..Mods::default()
                },
            });
            settle(rt, 2);
            tap(rt, Key::Text(words.into()));
        }
        Choose::End => {
            focus(rt, &slider());
            tap(rt, Key::End);
        }
        Choose::Inherit => press(rt, INHERIT),
    }
}

/// Each recorded write, in the order recorded: the write, the read it was
/// made over, how the person makes it, and the read after it.
const WRITES: [(&str, &str, Choose, &str); 6] = [
    (
        "autonomy_set_zero",
        "fresh",
        Choose::Stop(0),
        "autonomy_zero",
    ),
    (
        "autonomy_set_04",
        "autonomy_zero",
        Choose::Stop(1),
        "autonomy_04",
    ),
    (
        "autonomy_set_0372",
        "autonomy_04",
        Choose::Type("0.372"),
        "autonomy_0372",
    ),
    (
        "autonomy_set_09",
        "autonomy_0372",
        Choose::Stop(2),
        "autonomy_09",
    ),
    (
        "autonomy_set_one",
        "autonomy_09",
        Choose::End,
        "autonomy_one",
    ),
    (
        "autonomy_clear",
        "autonomy_one",
        Choose::Inherit,
        "autonomy_inherited",
    ),
];

/// `sent` carries exactly the recorded write `recorded`'s fields: its
/// change, with the level's type, and its revision; only the Fonso and the
/// key are this app's own.
fn as_recorded(name: &str, sent: &Value, recorded: &Value, agent: &str) {
    let fields = |params: &Value| {
        params
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(
        fields(sent),
        fields(recorded),
        "{name}: the request's fields"
    );
    assert_eq!(sent["agentId"], json!(agent), "{name}");
    assert!(
        sent["requestKey"]
            .as_str()
            .is_some_and(|key| !key.is_empty()),
        "{name}: a key"
    );
    assert_eq!(
        sent["expectedRevision"], recorded["expectedRevision"],
        "{name}: the revision"
    );
    assert_eq!(sent["changes"], recorded["changes"], "{name}: the change");
    let (level, was) = (
        &sent["changes"][0]["level"],
        &recorded["changes"][0]["level"],
    );
    assert_eq!(
        (level.is_f64(), level.is_null()),
        (was.is_f64(), was.is_null()),
        "{name}: the level's type"
    );
}

/// Opens the editor over the row showing `over`, and makes the write
/// `name` as `how`, staging exactly the recorded change.
fn make<R: Route>(
    route: &mut R,
    cases: &BTreeMap<String, Value>,
    name: &str,
    over: &str,
    how: Choose,
) {
    let words = row_words(&cases[over]["reply"]);
    let agent = route.agent();
    wait(route, &format!("the row over {over}"), |route| {
        text(route.view(), &words)
            && writable(&route.view().state, &agent).is_some()
            && rect_of(route.view(), FIELD).is_some()
    });
    focus(route.rt(), FIELD);
    choose(route.rt(), how);
    assert_eq!(
        staged(route.view()),
        Some(recorded_change(&cases[name]["request"]["params"])),
        "{name}"
    );
}

/// Presses Save and returns the one change it sent.
fn save<R: Route>(route: &mut R, name: &str) -> Value {
    let before = route.sent().len();
    // A second on the window's clock first, as a person takes: a press at
    // once in the place of the last one is a double click, which the input
    // gate refuses.
    for _ in 0..20 {
        route.rt().frame(0.05);
    }
    crate::gate::take_authorized();
    press(route.rt(), SAVE);
    wait(route, &format!("{name} sent"), |route| {
        route.sent().len() > before
    });
    let sent = route.sent();
    assert_eq!(sent.len(), before + 1, "{name}: sent once");
    assert_eq!(crate::gate::take_authorized().len(), 1, "{name}: one press");
    sent[before].clone()
}

/// Every recorded write in turn, from the fresh read to following
/// Settings again, each over the read the one before it left.
fn each_write_as_recorded<R: Route>(route: &mut R, cases: &BTreeMap<String, Value>) {
    let agent = route.agent();
    for (name, over, how, after) in WRITES {
        make(route, cases, name, over, how);
        route.answer_with(&cases[name]["reply"]);
        route.stand().borrow_mut().read = supported(&cases[after]["reply"]);
        let reads = route.stand().borrow().reads;
        let sent = save(route, name);
        as_recorded(name, &sent, &cases[name]["request"]["params"], &agent);
        let words = row_words(&cases[after]["reply"]);
        wait(route, &format!("the row after {name}"), |route| {
            text(route.view(), &words) && !questions(route.view()).editing()
        });
        for _ in 0..10 {
            route.frame();
        }
        assert_eq!(
            route.stand().borrow().reads,
            reads + 1,
            "{name}: one read after the success"
        );
    }
    assert_eq!(
        route.sent_elsewhere(),
        0,
        "nothing went to another computer"
    );
}

/// The stale write: refused for a newer revision, which is read again; the
/// draft stays, and a fresh press goes at the newer revision with a new
/// key.
fn the_stale_write<R: Route>(route: &mut R, cases: &BTreeMap<String, Value>) {
    let (name, over) = ("autonomy_stale", "autonomy_zero");
    let agent = route.agent();
    make(route, cases, name, over, Choose::Stop(2));
    route.answer_with(&cases[name]["reply"]);
    route.stand().borrow_mut().read = supported(&cases["autonomy_inherited"]["reply"]);
    let first = save(route, name);
    as_recorded(name, &first, &cases[name]["request"]["params"], &agent);
    wait(route, "the newer read after the refusal", |route| {
        held_revision(&route.view().state, &agent) == Some(6)
    });
    for _ in 0..10 {
        route.frame();
    }
    assert!(questions(route.view()).editing(), "the draft stays");
    assert_eq!(box_text(route.view()), "0.9");
    // Not in the recording: the service takes the fresh press.
    route.answer_with(&json!({"result": {"revision": 7}}));
    let second = save(route, "the fresh press");
    assert_eq!(second["expectedRevision"], json!(6));
    assert_eq!(second["changes"], first["changes"]);
    assert_ne!(second["requestKey"], first["requestKey"], "a new key");
    assert_eq!(
        route.sent_elsewhere(),
        0,
        "nothing went to another computer"
    );
}

/// The repeated key: Always wait over the fresh read, whose answer can't be
/// read, so it may have been saved; the person saves again, and the same
/// request with the same key gets the answer the recording gives a repeat.
fn the_repeated_key<R: Route>(route: &mut R, cases: &BTreeMap<String, Value>) {
    let agent = route.agent();
    make(route, cases, "autonomy_replay", "fresh", Choose::Stop(0));
    // Not in the recording: an answer that can't be read.
    route.answer_with(&json!({}));
    let first = save(route, "autonomy_set_zero");
    as_recorded(
        "autonomy_set_zero",
        &first,
        &cases["autonomy_set_zero"]["request"]["params"],
        &agent,
    );
    wait(route, "the unknown outcome said", |route| {
        rect_of(route.view(), NOTICE).is_some()
            && questions(route.view()).attempts.sending.is_none()
    });
    route.answer_with(&cases["autonomy_replay"]["reply"]);
    route.stand().borrow_mut().read = supported(&cases["autonomy_zero"]["reply"]);
    let again = save(route, "autonomy_replay");
    as_recorded(
        "autonomy_replay",
        &again,
        &cases["autonomy_replay"]["request"]["params"],
        &agent,
    );
    assert_eq!(again, first, "the same key and change");
    let words = row_words(&cases["autonomy_zero"]["reply"]);
    wait(route, "the row after the repeat", |route| {
        text(route.view(), &words) && !questions(route.view()).editing()
    });
    assert_eq!(
        route.sent_elsewhere(),
        0,
        "nothing went to another computer"
    );
}

/// A recording of Prefrontal's `agent.configuration` and `agent.configure`
/// requests and replies for a Fonso's autonomy level, made before the daemon
/// advertised `supportsAutonomyLevel`, kept as a `samples.json` outside this
/// repository. The test is skipped in ordinary runs; it runs only under
/// `--ignored` with `AGENT_CONFIGURATION_RECORDING` set to a copy of it.
#[test]
#[ignore = "skipped without AGENT_CONFIGURATION_RECORDING: replays Prefrontal's preliminary autonomy-level recording"]
fn questions_replay_on_this_computer() {
    let cases = recording();
    let start = |name: &str| supported(&cases[name]["reply"]);
    each_write_as_recorded(&mut local(start("fresh")), &cases);
    the_stale_write(&mut local(start("autonomy_zero")), &cases);
    the_repeated_key(&mut local(start("fresh")), &cases);
}

/// A recording of Prefrontal's `agent.configuration` and `agent.configure`
/// requests and replies for a Fonso's autonomy level, made before the daemon
/// advertised `supportsAutonomyLevel`, kept as a `samples.json` outside this
/// repository. The test is skipped in ordinary runs; it runs only under
/// `--ignored` with `AGENT_CONFIGURATION_RECORDING` set to a copy of it.
#[test]
#[ignore = "skipped without AGENT_CONFIGURATION_RECORDING: replays Prefrontal's preliminary autonomy-level recording"]
fn questions_replay_on_a_paired_computer() {
    let cases = recording();
    let start = |name: &str| supported(&cases[name]["reply"]);
    each_write_as_recorded(&mut remote(start("fresh")), &cases);
    the_stale_write(&mut remote(start("autonomy_zero")), &cases);
    the_repeated_key(&mut remote(start("fresh")), &cases);
}
