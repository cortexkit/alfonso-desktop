//! The form that adds an automation's key, played over the vault's recorded
//! answers. Every request is compared whole, and every write and read the
//! state asks for is counted.

use std::time::Instant;

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::connect::Need;
use crate::gate::{Gate, Press};
use crate::sign_ins::state::{ConnectMethod, InventoryWatch, Owner};

const REF: &str = "install:openai-second";
/// The session of the recorded key step.
const SESSION: &str = "00000000000000000000000000000000";
const KEY: &str = "sk-SECRET-MARKER";
/// The number the tests' first form is opened under.
const FIRST: u64 = 7;

fn sample(body: &str, path: &[&str]) -> Vec<u8> {
    let samples: Value = serde_json::from_str(body).unwrap();
    let mut at = &samples;
    for step in path {
        at = match step.parse::<usize>() {
            Ok(index) => &at[index],
            Err(_) => &at[*step],
        };
    }
    assert!(!at["body"].is_null(), "{path:?}");
    serde_json::to_vec(&at["body"]).unwrap()
}

fn action_sample(path: &[&str]) -> Vec<u8> {
    sample(
        fixture!("desktop-vault-actions-v1/desktop-vault-actions.json"),
        path,
    )
}

fn labelled_sample(path: &[&str]) -> Vec<u8> {
    sample(
        fixture!("login-labelled-key-v1/login-labelled-key.json"),
        path,
    )
}

fn token_sample(case: &str) -> Vec<u8> {
    sample(
        fixture!("token-key-v1.1/desktop-key.json"),
        &["key.create", case],
    )
}

/// The recorded catalog: `ask` while the vault asks about voice and media,
/// else `automatic`.
fn catalog(case: &str) -> Vec<u8> {
    sample(
        fixture!("vault-safety-settings-v1/vault-safety-settings.json"),
        &["login.providers", case, "reply"],
    )
}

fn described(change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut body: Value = serde_json::from_slice(&sample(
        fixture!("connect-flow-v1/connect-describe.json"),
        &["cases", "desktop_disconnected"],
    ))
    .unwrap();
    change(&mut body["result"]["providers"]);
    serde_json::to_vec(&body).unwrap()
}

/// What the vault recorded about a second key under one reference: each
/// request and its answers, in order.
fn bound_steps() -> Vec<Value> {
    let recorded: Value =
        serde_json::from_str(fixture!("connect-ref-bound-v1/desktop.json")).unwrap();
    assert_eq!(recorded["v"], "ck-connect-ref-bound-samples/v1");
    recorded["steps"].as_array().unwrap().clone()
}

/// The recorded refusal of a second key, as the answer to `method`.
fn bound_reply(method: &str) -> Vec<u8> {
    let steps = bound_steps();
    let step = steps
        .iter()
        .find(|step| {
            step["method"] == method
                && step["reply"]["body"]["result"]["error"]["code"] == "connect_ref_bound"
        })
        .expect("a recorded refusal");
    serde_json::to_vec(&step["reply"]["body"]).unwrap()
}

/// The recorded event that ends a session whose key came second.
fn bound_event() -> Vec<u8> {
    let steps = bound_steps();
    let event = steps
        .iter()
        .filter_map(|step| step["replies"].as_array())
        .flatten()
        .map(|reply| &reply["body"])
        .find(|body| body["event"] == "failed")
        .expect("a recorded ending");
    serde_json::to_vec(event).unwrap()
}

/// The event that ends the recorded session `case`.
fn ending(case: &str) -> Vec<u8> {
    action_sample(&["login.watch", case, "1"])
}

fn lost() -> CallError {
    CallError::OutcomeUnknown("lost reply".into())
}

/// The state as the window runs it, with every effect kept.
struct Window {
    state: State,
    gate: Gate,
    now: Instant,
    providers: Vec<String>,
    reads: Vec<Read>,
    writes: Vec<(WriteId, WriteKind, Vec<u8>)>,
    watches: Vec<SessionWatch>,
    inventory: Vec<InventoryWatch>,
}

impl Window {
    /// Connected, with nothing shown yet.
    fn new() -> Self {
        let now = Instant::now();
        let mut window = Self {
            state: State::default(),
            gate: Gate::settled(now),
            now,
            providers: Vec::new(),
            reads: Vec::new(),
            writes: Vec::new(),
            watches: Vec::new(),
            inventory: Vec::new(),
        };
        let effects = window.state.reconnect();
        window.keep(effects);
        window
    }

    /// Flows alone, showing a missing key of `provider`, with every read
    /// answered. The catalog is the recorded `case`.
    fn showing(provider: &str, case: &str) -> Self {
        let mut window = Self::new();
        window.show(&[provider]);
        window.answer_catalog(case);
        window.answer_services(described(|_| {}));
        window.reads.clear();
        window
    }

    fn show(&mut self, providers: &[&str]) {
        self.providers = providers.iter().map(|name| (*name).to_owned()).collect();
        self.poll();
    }

    fn poll(&mut self) {
        self.state.observe_ref_binding(true);
        let effects = self.state.flow_key_reads(&self.providers);
        self.keep(effects);
    }

    fn keep(&mut self, effects: impl IntoIterator<Item = Effect>) {
        for effect in effects {
            match effect {
                Effect::Read(read) => self.reads.push(read),
                Effect::Write { id, kind, body } => {
                    let bytes = match body {
                        WriteBody::Plain((_, _, body)) => body,
                        WriteBody::Secret((_, _, body)) => body.as_ref().to_vec(),
                        WriteBody::Key((_, _, body)) => body.as_ref().to_vec(),
                    };
                    self.writes.push((id, kind, bytes));
                }
                Effect::WatchSession(watch) => self.watches.push(watch),
                Effect::WatchInventory(watch) => self.inventory.push(watch),
                Effect::AtHome { .. } | Effect::OpenPage(_) | Effect::CopyText(_) => {
                    panic!("the form opens no page")
                }
            }
        }
    }

    /// The methods of the reads asked for since the last look.
    fn read_methods(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.reads)
            .iter()
            .map(|read| {
                serde_json::from_slice::<Value>(&read.request().2).unwrap()["method"].clone()
            })
            .collect()
    }

    fn answer(&mut self, wanted: impl Fn(&ReadKind) -> bool, body: Reply<'_>) {
        let read = self
            .reads
            .iter()
            .rev()
            .find(|read| wanted(&read.kind))
            .expect("the read was asked for")
            .clone();
        let effects = self.state.read_reply(&read, body);
        self.keep(effects);
    }

    fn answer_catalog(&mut self, case: &str) {
        self.answer(|kind| *kind == ReadKind::Providers, Ok(&catalog(case)));
    }

    fn answer_services(&mut self, body: Vec<u8>) {
        self.answer(|kind| matches!(kind, ReadKind::FlowServices(_)), Ok(&body));
    }

    fn definition(&self) -> Option<KeyDefinition> {
        self.state.flow_key_definition(&self.providers[0])
    }

    /// One press, and the request it sent, if any.
    fn press(
        &mut self,
        act: impl FnOnce(&mut State, Input<'_>) -> Option<Effect>,
    ) -> Option<Value> {
        self.press_as(Press::Direct, act)
    }

    fn press_as(
        &mut self,
        press: Press,
        act: impl FnOnce(&mut State, Input<'_>) -> Option<Effect>,
    ) -> Option<Value> {
        let before = self.writes.len();
        let effect = act(
            &mut self.state,
            Input {
                gate: &mut self.gate,
                press,
                now: self.now,
            },
        );
        self.keep(effect);
        assert!(self.writes.len() <= before + 1);
        self.writes
            .get(before)
            .map(|(_, _, body)| serde_json::from_slice(body).unwrap())
    }

    /// A press on Add key… for form `opening`.
    fn open(&mut self, opening: u64) -> Option<Value> {
        let provider = self.providers[0].clone();
        let definition = self.definition().expect("the button is there");
        self.press(|state, input| {
            state.open_flow_key(
                FlowKeyPress {
                    opening,
                    provider: &provider,
                    connect_ref: REF,
                    definition: &definition,
                },
                input,
            )
        })
    }

    fn save(&mut self, typed: Option<&str>) -> Option<Value> {
        let opening = self.form().opening();
        self.press(|state, input| {
            state.save_flow_key(opening, || typed.map(|key| KeyText::new(key.into())), input)
        })
    }

    fn name(&mut self, typed: &str) -> Option<Value> {
        let opening = self.form().opening();
        self.press(|state, input| state.name_flow_key(opening, typed, input))
    }

    fn create(&mut self, name: &str, media: bool, typed: bool) -> Option<Value> {
        let opening = self.form().opening();
        self.press(|state, input| {
            state.create_flow_key(opening, name, media, || typed.then(values), input)
        })
    }

    fn retry(&mut self) -> Option<Value> {
        let opening = self.form().opening();
        self.press(|state, input| state.retry_flow_key(opening, input))
    }

    fn close(&mut self) -> Option<Value> {
        let opening = self.form().opening();
        self.press(|state, input| state.close_flow_key(opening, Close::Escape, input))
    }

    /// The answer to the last write.
    fn reply(&mut self, body: Reply<'_>) {
        let (id, kind) = self
            .writes
            .last()
            .map(|(id, kind, _)| (*id, *kind))
            .unwrap();
        self.reply_to(id, kind, body);
    }

    fn reply_to(&mut self, id: WriteId, kind: WriteKind, body: Reply<'_>) {
        let effects: Vec<Effect> = match kind {
            WriteKind::Start => self.state.start_reply(id, body),
            WriteKind::Complete => self.state.complete_reply(id, body).into_iter().collect(),
            WriteKind::Create => self.state.create_reply(id, body).into_iter().collect(),
            WriteKind::Cancel => self.state.cancel_reply(id, body).into_iter().collect(),
            _ => unreachable!("the form sends nothing else"),
        };
        self.keep(effects);
        self.poll();
    }

    /// The vault opens the key step the last write asked for.
    fn opened(&mut self) {
        self.reply(Ok(&action_sample(&["login.start", "key"])));
        assert_eq!(self.form().step(), FlowStep::Key);
    }

    /// The vault takes the key and says nothing yet about how it ended.
    fn acknowledged(&mut self) {
        self.reply(Ok(&action_sample(&["login.complete"])));
        assert_eq!(self.form().step(), FlowStep::Saving);
        assert!(self.form().sending());
    }

    fn event(&mut self, body: &[u8]) {
        let watch = self.watches.last().unwrap().clone();
        self.state.session_reply(&watch, Ok(body));
        self.poll();
    }

    fn form(&self) -> &FlowKey {
        self.state.flow_key().expect("a form is open")
    }

    fn sent(&self) -> usize {
        self.writes.len()
    }

    /// The form ended in `words`, with Close and nothing else to press.
    fn assert_final(&mut self, words: &str) {
        let form = self.form();
        let ending = match words {
            HAS_KEY => FlowEnding::HasKey,
            MAYBE_SAVED => FlowEnding::MayBeSaved,
            _ => FlowEnding::Other,
        };
        assert_eq!(form.step(), FlowStep::Final(ending));
        assert_eq!(form.problem(), Some(words));
        assert_eq!(form.leave_label(), "Close");
        assert_eq!(form.retry_label(), None);
        assert_eq!(form.name_suggestion(), None);
        assert!(!form.holds_typed());
        let sent = self.sent();
        assert_eq!(self.retry(), None);
        assert_eq!(self.save(Some(KEY)), None);
        assert_eq!(self.close(), None);
        assert_eq!(self.sent(), sent);
        assert!(self.state.flow_key().is_none());
    }
}

/// `flow_key_url` gives the address from Flows' `connect.describe` answer
/// only when it is a safe `https` page, and never blocks the description.
#[test]
fn flow_key_url_comes_from_the_description_only_when_safe() {
    let url = "https://openai-keys.example/api-keys";
    for (given, expected) in [
        (json!(url), Some(url)),
        (json!("http://openai-keys.example/api-keys"), None),
        (json!("https://u:p@openai-keys.example/api-keys"), None),
        (Value::Null, None),
    ] {
        let mut window = Window::new();
        window.show(&["openai"]);
        window.answer_catalog("ask");
        window.answer_services(described(|providers| {
            providers["openai"]["key_url"] = given.clone();
        }));
        assert_eq!(window.state.flow_key_url("openai"), expected, "{given}");
        assert_eq!(window.state.flow_key_url("nobody"), None);
    }
}

/// `flow_key_note` reads the sentence from Flows' `connect.describe` answer
/// on its own: beside a safe address or without one, never from `login.providers`,
/// and absent when the note can't be read or the provider wasn't described.
#[test]
fn flow_key_note_comes_from_the_description_on_its_own() {
    let sentence = "Read this before entering the key.";
    for (given, expected) in [
        (json!(sentence), Some(sentence)),
        (json!(""), None),
        (json!("two\nlines"), None),
        (json!(42), None),
        (Value::Null, None),
    ] {
        let mut window = Window::new();
        window.show(&["openai"]);
        window.answer_catalog("ask");
        window.answer_services(described(|providers| {
            providers["openai"]["note"] = given.clone();
            providers["openai"]
                .as_object_mut()
                .unwrap()
                .remove("key_url");
        }));
        assert_eq!(window.state.flow_key_note("openai"), expected, "{given}");
        assert_eq!(window.state.flow_key_url("openai"), None);
        assert_eq!(window.state.flow_key_note("nobody"), None);
    }
}

/// Flows' lookup on the pinned `connect-flow-v1.7` sample: only `google`
/// answers with the vault's sentence, on either route.
#[test]
fn flow_key_note_reads_the_v1_7_sample() {
    let sample: Value =
        serde_json::from_str(fixture!("connect-flow-v1.7/connect-describe.json")).unwrap();
    let expected = "Without billing, Google may use what you send to improve its products, except in the EEA, Switzerland and the UK.";
    for route in ["desktop", "phone"] {
        let mut window = Window::new();
        window.show(&["google", "openai", "google-workspace"]);
        window.answer_catalog("ask");
        let bytes = serde_json::to_vec(&sample["cases"][route]["body"]).unwrap();
        window.answer_services(bytes);
        assert_eq!(
            window.state.flow_key_note("google"),
            Some(expected),
            "{route}"
        );
        assert!(
            window.state.flow_key_url("google").is_some(),
            "{route}: key_url beside note"
        );
        assert_eq!(window.state.flow_key_note("openai"), None, "{route}");
        assert_eq!(
            window.state.flow_key_note("google-workspace"),
            None,
            "{route}"
        );
    }
}

fn values() -> Vec<(String, KeyText)> {
    [
        ("issuer_id", "issuer-SECRET-MARKER"),
        ("key_id", "id-SECRET-MARKER"),
        ("private_key", KEY),
    ]
    .map(|(name, value)| (name.to_owned(), KeyText::new(value.into())))
    .into()
}

fn start(id: &str) -> Value {
    json!({"method": "login.start", "params": {
        "provider": "openai", "id": id, "replace": false, "connect_ref": REF
    }})
}

fn complete(key: &str) -> Value {
    json!({"method": "login.complete", "params": {"session": SESSION, "key": key}})
}

fn create() -> Value {
    json!({"method": "key.create", "params": {
        "provider": "appstoreconnect",
        "fields": {
            "issuer_id": "issuer-SECRET-MARKER",
            "key_id": "id-SECRET-MARKER",
            "private_key": KEY
        },
        "connect_ref": REF
    }})
}

fn cancel() -> Value {
    json!({"method": "login.cancel", "params": {"session": SESSION}})
}

const HAS_KEY: &str = "This connection already has its key. Nothing was saved.";
const MAYBE_SAVED: &str = "This connection already has a key. It may be the one you just saved.";
const TOO_MANY: &str = "Too many sign-ins are open. Try again in a minute.";

mod answers;
mod endings;
mod reads;
mod recorded;
