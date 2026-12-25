//! Pictures of a key an automation waits for: its button, and what the form
//! the button opens shows at each step. The vault's answers are the recorded
//! ones, taken through the same decoders and held by core as in a live
//! window. A scene has no connection, so every request a sample press builds
//! goes nowhere, and no picture holds a key.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use alfonso_core::connect::Need;
use alfonso_core::gate::{Gate, Press};
use alfonso_core::sign_ins::state::{
    ConnectMethod, Effect, FlowKeyPress, Input, ReadKind, State as Vault, WriteId,
};
use alfonso_core::wire::login::create::KeyText;
use rune::TextEdit;
use serde_json::{Value, json};

use super::super::scenes::Preview;
use super::{Home, Offer, Open, Value as Typed, bound, offered, opened_mut, settle};
use crate::state::App;
use crate::views::Component;

const ACTIONS: &str =
    include_str!("../../../../fixtures/desktop-vault-actions-v1/desktop-vault-actions.json");
const CATALOG: &str =
    include_str!("../../../../fixtures/vault-safety-settings-v1/vault-safety-settings.json");
const DESCRIBED: &str = include_str!("../../../../fixtures/connect-flow-v1/connect-describe.json");
const LABELLED: &str =
    include_str!("../../../../fixtures/login-labelled-key-v1/login-labelled-key.json");
const VALUES: &str = include_str!("../../../../fixtures/token-key-v1.1/desktop-key.json");

/// The number of a scene's one form.
const OPENING: u64 = 1;
/// A name without a place to break it, for the picture of long words.
const LONG: &str = "AVeryLongKeyNameThatMustWrapWithoutPushingAnythingOutOfSightAtAnyWidth";

/// What a picture shows, once the overview that asks for the key is held.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Look {
    /// The line with its button.
    Button,
    /// The button while another place has a sign-in open.
    Waiting,
    /// The form just opened: a single key's field, or several values.
    Form,
    /// The page that says the connection already has its key.
    HasKey,
    /// The vault has too many sign-ins open, on the first press.
    TooMany,
    /// The Name field, with the free name the vault's list gave.
    Name,
    /// The key field again, for the key's new name.
    Named,
    /// The same, for a name too long for one line.
    NamedLong,
    /// The answer to the save was lost.
    Lost,
}

fn recorded(replies: &str, path: &str) -> Vec<u8> {
    let replies: Value = serde_json::from_str(replies).expect("the pinned answers read");
    let body = replies.pointer(path).expect("a pinned answer");
    serde_json::to_vec(body).expect("an answer encodes")
}

/// A gate of its own, settled a moment ago, lets the sample presses through.
struct Presses {
    gate: Gate,
    now: Instant,
}

impl Presses {
    fn new() -> Self {
        let start = Instant::now();
        let mut gate = Gate::default();
        gate.set_active(0, true, start);
        Self {
            gate,
            now: start + Duration::from_secs(5),
        }
    }

    /// One press on core's form, and the number of the write it built.
    fn press(
        &mut self,
        s: &mut App,
        act: impl FnOnce(&mut Vault, Input<'_>) -> Option<Effect>,
    ) -> Option<WriteId> {
        let input = Input {
            gate: &mut self.gate,
            press: Press::Direct,
            now: self.now,
        };
        match act(&mut s.panes.sign_ins.vault, input) {
            Some(Effect::Write { id, .. }) => Some(id),
            _ => None,
        }
    }
}

/// Draws `look` for the first key the picked flow asks for, over the
/// overview the scene already holds.
pub(crate) fn show(s: &mut App, look: Look) {
    let window = s.windows.first_id();
    let now = s.app_clock_ms();
    let asked = crate::panes::flow_details::keys_shown(s, window, now).remove(0);
    let pane = s
        .shown_panes(window)
        .into_iter()
        .find(|(_, kind)| *kind == Component::FlowDetails)
        .expect("the place shows the details")
        .0;
    let state = &mut *s.panes.sign_ins;
    // No poll asks the vault anything, or takes these answers away.
    state.preview = Some(Preview::FlowKey);
    state.flow_keys.homes.insert(
        window,
        Home {
            link: 0,
            asked: 1,
            answered: 1,
            vault: Some(asked.key.vault.clone()),
            rows: BTreeSet::new(),
            picked_again: None,
        },
    );
    drop(state.vault.reconnect());
    state.vault.observe_ref_binding(true);
    read(&mut state.vault, &asked.key.provider);
    let mut presses = Presses::new();
    if look == Look::Waiting {
        let need = Need {
            provider: "notion".into(),
            connect_ref: "install-card:01".into(),
            resource: None,
        };
        // The place that signs in keeps the vault's list open.
        drop(s.panes.sign_ins.vault.open());
        let started = presses.press(s, |vault, input| {
            vault.start_connect(&need, "Notion", ConnectMethod::SignIn, input)
        });
        assert!(started.is_some(), "the other sign-in starts");
    }
    if matches!(look, Look::Button | Look::Waiting) {
        return;
    }

    let offer = Offer {
        held: s
            .data
            .flows
            .hold_key(&asked, now)
            .expect("the key is asked for"),
        definition: offered(s, window, &asked.key).expect("the button is there"),
    };
    let started = presses.press(s, |vault, input| {
        let press = FlowKeyPress {
            opening: OPENING,
            provider: &asked.key.provider,
            connect_ref: &asked.key.connect_ref,
            definition: &offer.definition,
        };
        vault.open_flow_key(press, input)
    });
    let state = &mut *s.panes.sign_ins;
    let form = state.vault.flow_key().expect("the form is open");
    state.flow_keys.form = Some(Open::new(form, window, pane, &offer));
    match started {
        Some(start) => single(s, look, start, &mut presses),
        None => several(s, look, &mut presses),
    }
    settle(s);
}

/// Answers the reads that a missing key of `provider` needs.
fn read(vault: &mut Vault, provider: &str) {
    for effect in vault.flow_key_reads(&[provider.to_owned()]) {
        let Effect::Read(read) = effect else {
            continue;
        };
        let body = match read.kind {
            ReadKind::Providers => recorded(CATALOG, "/login.providers/automatic/reply/body"),
            _ => recorded(DESCRIBED, "/cases/desktop_disconnected/body"),
        };
        drop(vault.read_reply(&read, Ok(&body)));
    }
}

/// Answers the read of the vault's list that a taken name asks for.
fn list(s: &mut App, provider: &str, body: &[u8]) {
    let vault = &mut s.panes.sign_ins.vault;
    for effect in vault.flow_key_reads(&[provider.to_owned()]) {
        if let Effect::Read(read) = effect {
            drop(vault.read_reply(&read, Ok(body)));
        }
    }
}

/// A single key's step, whose sign-in the press on the button started.
fn single(s: &mut App, look: Look, start: WriteId, presses: &mut Presses) {
    let answer = |s: &mut App, start, body: &[u8]| {
        drop(s.panes.sign_ins.vault.start_reply(start, Ok(body)));
        settle(s);
    };
    let opens = recorded(ACTIONS, "/login.start/key/body");
    match look {
        Look::HasKey => {
            let body = serde_json::to_vec(&bound::reply("login.start"));
            answer(s, start, &body.expect("an answer encodes"));
        }
        Look::TooMany => {
            let body = recorded(ACTIONS, "/login_refusals/login_session_limit/body");
            answer(s, start, &body);
        }
        Look::Name | Look::Named | Look::NamedLong => {
            answer(s, start, &recorded(LABELLED, "/exists/reply/body"));
            list(s, "openai", &recorded(LABELLED, "/connectors.list/body"));
            settle(s);
            if look == Look::Name {
                return;
            }
            let open = opened_mut(s, OPENING).expect("the form is open");
            if look == Look::NamedLong {
                open.name = TextEdit::new(LONG);
            }
            let name = open.name.text.clone();
            let started =
                presses.press(s, |vault, input| vault.name_flow_key(OPENING, &name, input));
            answer(s, started.expect("the named sign-in starts"), &opens);
        }
        Look::Lost => {
            answer(s, start, &opens);
            let sent = presses.press(s, |vault, input| {
                let typed = || Some(KeyText::new("sample".into()));
                vault.save_flow_key(OPENING, typed, input)
            });
            let lost = subc_client_rs::CallError::OutcomeUnknown("a lost answer".into());
            let sent = sent.expect("the sample key is sent");
            drop(s.panes.sign_ins.vault.complete_reply(sent, Err(&lost)));
        }
        _ => answer(s, start, &opens),
    }
}

/// The form of several values. Asked for a name, it has the values typed
/// before in its fields again; the samples are words, not a key.
fn several(s: &mut App, look: Look, presses: &mut Presses) {
    if look != Look::Name {
        return;
    }
    let open = opened_mut(s, OPENING).expect("the form is open");
    let provider = open.key().key.provider.clone();
    let values = open.values.as_mut().expect("a form of several values");
    let mut samples = ["Example issuer", "Example ID"].into_iter();
    for value in &mut values.values {
        match value {
            Typed::Text(edit) => **edit = TextEdit::new(samples.next().unwrap_or_default()),
            Typed::File { name, text, .. } => {
                *name = Some("Example.p8".into());
                *text = Some(KeyText::new("sample".into()));
            }
        }
    }
    open.files = values.file_names();
    let typed = values.take();
    let sent = presses.press(s, |vault, input| {
        vault.create_flow_key(OPENING, "", false, || Some(typed), input)
    });
    let taken = recorded(VALUES, "/key.create/exists/body");
    let vault = &mut s.panes.sign_ins.vault;
    let sent = sent.expect("the sample values are sent");
    drop(vault.create_reply(sent, Ok(&taken)));
    settle(s);
    let rows: Value = serde_json::from_str(VALUES).expect("the pinned rows read");
    let rows = [
        &rows["connectors.list_row"],
        &rows["connectors.list_labelled_row"],
    ];
    let body = serde_json::to_vec(&json!({"result": {"rows": rows}}));
    list(s, &provider, &body.expect("a list encodes"));
}
