//! A key of several values added from the Add dialog on its own, with no
//! install card: the one `key.create` its form's press sends, what that
//! press authorises, and the replies, over the recorded token-key samples.

use std::time::Instant;

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::{AddKey, Effect, ReadKind, State, WriteBody, WriteId, WriteKind};
use super::{Owner, Turn};
use crate::gate::{Gate, Press};
use crate::sign_ins::state::Input;
use crate::wire::login::Provider;
use crate::wire::login::create::KeyText;

fn token_key() -> Value {
    serde_json::from_slice(fixture_bytes!("token-key-v1.1/desktop-key.json")).unwrap()
}

#[test]
fn the_two_recorded_keys_stay_distinct_without_a_category_or_group() {
    use crate::sign_ins::{groups, rows, uses::Section};
    use crate::wire::connectors::decode_list;
    let example = token_key();
    let body = json!({"result":{"rows":[example["connectors.list_row"],example["connectors.list_labelled_row"]]}});
    let entries = decode_list(&serde_json::to_vec(&body).unwrap()).unwrap();
    assert_eq!(entries.len(), 2);
    let sections = groups(&entries);
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].section, Section::Other);
    assert_eq!(sections[0].rows.len(), 2);
    for (row, label) in entries.iter().zip([None, Some("work")]) {
        assert!(row.category.is_none() && row.groups.is_empty());
        assert_eq!(row.name, "App Store Connect");
        assert_eq!(rows::label(row), label);
    }
    assert_ne!(entries[0].id, entries[1].id);
}

#[test]
fn a_changed_media_choice_requires_a_new_form_before_sending() {
    let mut vault = Vault::new(catalog());
    let current = vault.store();
    let mut previous = current.clone();
    previous.media_choice = !current.media_choice;
    assert!(
        vault.add(&previous, 1, "work", Press::Direct).is_none(),
        "a changed choice was not reviewed"
    );
    assert!(vault.state.creation().is_none());
    assert!(vault.add(&current, 2, "work", Press::Direct).is_some());
}

/// The vault's catalog: App Store Connect's row as recorded, and a single
/// key that is started as a sign-in.
fn catalog() -> Value {
    json!({"result": {"providers": [
        token_key()["login.providers_row"],
        {"id": "apikey:deepseek", "provider": "deepseek", "display_name": "DeepSeek",
         "mode": "key", "device_option": false, "account_id": "none"},
    ]}})
}

struct Vault {
    state: State,
    gate: Gate,
    now: Instant,
    reads: Vec<ReadKind>,
}

impl Vault {
    fn new(catalog: Value) -> Self {
        let now = Instant::now();
        let mut vault = Self {
            state: State::default(),
            gate: Gate::settled(now),
            now,
            reads: Vec::new(),
        };
        assert!(vault.state.open().is_empty());
        vault.connect(&catalog);
        vault
    }

    fn connect(&mut self, catalog: &Value) {
        for effect in self.state.reconnect() {
            let Effect::Read(read) = effect else { continue };
            let body = match read.kind {
                ReadKind::List => json!({"result":{"rows":[]}}),
                ReadKind::Providers => catalog.clone(),
                _ => unreachable!("an empty list asks for nothing else"),
            };
            self.state
                .read_reply(&read, Ok(&serde_json::to_vec(&body).unwrap()));
        }
    }

    fn store(&self) -> Provider {
        self.state
            .providers()
            .unwrap()
            .iter()
            .find(|entry| entry.id == "tokenkey:appstoreconnect")
            .unwrap()
            .clone()
    }

    /// Add key on the form opened `form`th on `entry`, with `name` typed.
    fn add(
        &mut self,
        entry: &Provider,
        form: u64,
        name: &str,
        press: Press,
    ) -> Option<(WriteId, Value)> {
        let generation = self.state.generation();
        let opened = AddKey {
            entry,
            form,
            generation,
            name,
            this_computer_only: false,
        };
        let now = self.now;
        let effect = self.state.create_key(
            &opened,
            false,
            || {
                vec![
                    ("issuer_id".into(), KeyText::new("made-up-issuer".into())),
                    ("key_id".into(), KeyText::new("MADEUP1234".into())),
                    ("private_key".into(), KeyText::new("made-up text".into())),
                ]
            },
            Input {
                gate: &mut self.gate,
                press,
                now,
            },
        )?;
        let Effect::Write {
            id,
            kind: WriteKind::Create,
            body: WriteBody::Key((_, _, body)),
        } = effect
        else {
            panic!("Add key sends a new key");
        };
        Some((id, serde_json::from_slice(body.as_ref()).unwrap()))
    }

    fn answer(&mut self, id: WriteId, reply: Result<&[u8], &CallError>) {
        if let Some(Effect::Read(read)) = self.state.create_reply(id, reply) {
            self.reads.push(read.kind);
        }
    }

    /// Loses the answer to the write `id`, as a dropped route does.
    fn lose(&mut self, id: WriteId) {
        self.answer(id, Err(&CallError::OutcomeUnknown("lost reply".into())));
        assert!(self.state.creation().unwrap().lost());
    }

    /// `owner`'s Try again, and the request it sent, if any.
    fn retry(&mut self, owner: Owner<'_>, press: Press) -> Option<Value> {
        let now = self.now;
        let Effect::Write {
            kind: WriteKind::Create,
            body: WriteBody::Key((_, _, body)),
            ..
        } = self.state.retry_create(
            owner,
            Input {
                gate: &mut self.gate,
                press,
                now,
            },
        )?
        else {
            panic!("Try again sends a new key");
        };
        Some(serde_json::from_slice(body.as_ref()).unwrap())
    }

    /// An install card's Add key for App Store Connect under `connect_ref`.
    fn card(&mut self, connect_ref: &str) -> Option<(WriteId, Value)> {
        let now = self.now;
        let Effect::Write {
            id,
            kind: WriteKind::Create,
            body: WriteBody::Key((_, _, body)),
        } = self.state.create_fields(
            "appstoreconnect",
            connect_ref,
            "",
            Vec::new(),
            false,
            || vec![("issuer_id".into(), KeyText::new("made-up-issuer".into()))],
            Input {
                gate: &mut self.gate,
                press: Press::Direct,
                now,
            },
        )?
        else {
            panic!("a card's Add key sends a new key");
        };
        Some((id, serde_json::from_slice(body.as_ref()).unwrap()))
    }
}

fn recorded(case: &str) -> Vec<u8> {
    serde_json::to_vec(&token_key()["key.create"][case]["body"]).unwrap()
}

fn fields() -> Value {
    json!({"issuer_id": "made-up-issuer", "key_id": "MADEUP1234", "private_key": "made-up text"})
}

/// One press sends one `key.create` with the provider, the name when one
/// was given and the values: no card reference and no `replace`, not even
/// as null. Success reads the list again and asks the window to show the
/// new key.
#[test]
fn add_key_sends_one_key_create_with_no_reference_and_success_reads_the_list() {
    for (name, case, params) in [
        (
            "",
            "create",
            json!({"provider": "appstoreconnect", "fields": fields()}),
        ),
        (
            " work ",
            "create_labelled",
            json!({"provider": "appstoreconnect", "label": "work", "fields": fields()}),
        ),
    ] {
        let mut vault = Vault::new(catalog());
        let store = vault.store();
        let (id, sent) = vault.add(&store, 1, name, Press::Direct).unwrap();
        assert_eq!(sent, json!({"method": "key.create", "params": params}));
        let creation = vault.state.creation().unwrap();
        assert!(creation.sending());
        assert_eq!(creation.added_from(), Some(1));
        assert_eq!(creation.connect(), None);
        assert!(
            vault.add(&store, 1, name, Press::Direct).is_none(),
            "nothing more goes while it is on its way"
        );
        vault.answer(id, Ok(&recorded(case)));
        assert!(vault.state.creation().is_none());
        assert_eq!(vault.reads, [ReadKind::List]);
        let added = token_key()["key.create"][case]["body"]["result"]["id"].clone();
        assert_eq!(
            vault.state.take_turn(),
            Some(Turn::Added(added.as_str().unwrap().into()))
        );
    }
}

/// A key the vault already has under that name is refused, never replaced:
/// the form says so and stays, and nothing is sent again by itself.
#[test]
fn a_conflict_is_refused_with_the_forms_words_and_nothing_is_replaced() {
    let mut vault = Vault::new(catalog());
    let store = vault.store();
    let (id, sent) = vault.add(&store, 1, "work", Press::Direct).unwrap();
    assert!(sent["params"].get("replace").is_none());
    vault.answer(id, Ok(&recorded("exists")));
    let creation = vault.state.creation().unwrap();
    assert_eq!(creation.added_from(), Some(1));
    assert_eq!(
        creation.problem(),
        Some("The vault already has a key with this name. Type a different name.")
    );
    assert!(vault.reads.is_empty());
    assert_eq!(vault.state.take_turn(), None);
    // A refused value names the field by the vault's label for it.
    let (id, _) = vault.add(&store, 1, "home", Press::Direct).unwrap();
    vault.answer(id, Ok(&recorded("invalid_pem")));
    assert_eq!(
        vault.state.creation().unwrap().problem(),
        Some("The vault didn\u{2019}t accept the Private key (.p8). Check it and try again.")
    );
    assert_eq!(
        vault.state.creation().unwrap().refused_name(),
        Some("private_key")
    );
}

/// A lost answer keeps the request for an explicit Try again, which sends
/// it unchanged and only on a press of the form that made it; nothing goes
/// by itself.
#[test]
fn a_lost_answer_is_sent_again_only_by_try_again_and_unchanged() {
    let mut vault = Vault::new(catalog());
    let store = vault.store();
    let (id, sent) = vault.add(&store, 4, "", Press::Direct).unwrap();
    vault.lose(id);
    assert_eq!(vault.state.creation().unwrap().added_from(), Some(4));
    assert!(
        vault.add(&store, 4, "", Press::Direct).is_none(),
        "a fresh press waits for Try again"
    );
    assert!(vault.retry(Owner::Added(4), Press::Refused).is_none());
    assert_eq!(vault.retry(Owner::Added(4), Press::Direct), Some(sent));
    assert!(vault.state.creation().unwrap().sending());
}

/// The vault holds one write, whichever form made it. Another form's Try
/// again never sends it and another form's closing never lets it go: an
/// install card's lost key isn't tried again from the Add dialog's forms or
/// from a card under another reference, and the Add dialog's isn't tried
/// again from a card or from a later opening of its form. Each owner's own
/// Try again still sends its kept request once.
#[test]
fn only_the_form_that_made_a_write_tries_it_again_or_lets_it_go() {
    let mut vault = Vault::new(catalog());
    let store = vault.store();
    let (id, added) = vault.add(&store, 4, "", Press::Direct).unwrap();
    vault.lose(id);
    let card = Owner::Card {
        provider: "appstoreconnect",
        connect_ref: "install-card:01",
    };
    for other in [Owner::Gateway, Owner::Plain, card, Owner::Added(5)] {
        assert!(vault.state.creation_of(other).is_none(), "{other:?}");
        assert!(vault.retry(other, Press::Direct).is_none(), "{other:?}");
        vault.state.drop_creation_of(other);
        assert!(
            vault
                .state
                .creation()
                .is_some_and(|creation| creation.lost()),
            "{other:?} let it go"
        );
    }
    assert!(vault.card("install-card:01").is_none(), "the card waits");
    assert_eq!(vault.retry(Owner::Added(4), Press::Direct), Some(added));
    vault.state.drop_creation_of(Owner::Added(4));
    assert!(vault.state.creation().is_none());

    let (id, sent) = vault.card("install-card:01").unwrap();
    vault.lose(id);
    for other in [
        Owner::Gateway,
        Owner::Plain,
        Owner::Added(4),
        Owner::Card {
            provider: "appstoreconnect",
            connect_ref: "install-card:02",
        },
        Owner::Card {
            provider: "otherstore",
            connect_ref: "install-card:01",
        },
    ] {
        assert!(vault.retry(other, Press::Direct).is_none(), "{other:?}");
        vault.state.drop_creation_of(other);
        assert!(
            vault
                .state
                .creation()
                .is_some_and(|creation| creation.lost()),
            "{other:?} let it go"
        );
    }
    assert!(vault.add(&store, 5, "", Press::Direct).is_none());
    assert_eq!(vault.retry(card, Press::Direct), Some(sent));
}

/// A form opened on a catalog row sends nothing once the catalog's row
/// differs from it in any member, the voice-and-media question included;
/// the press leaves no write behind, and a fresh press on the row as the
/// catalog has it now sends.
#[test]
fn a_form_opened_on_a_row_that_differs_in_any_member_sends_nothing() {
    let mut vault = Vault::new(catalog());
    let store = vault.store();
    let changes: [fn(&mut Provider); 6] = [
        |entry| entry.media_choice = !entry.media_choice,
        |entry| entry.device_option = !entry.device_option,
        |entry| entry.resource_required = !entry.resource_required,
        |entry| entry.display_name.push_str(" (old)"),
        |entry| entry.fields[2].max_bytes += 1,
        |entry| entry.fields[0].label.push_str(" (old)"),
    ];
    for change in changes {
        let mut previous = store.clone();
        change(&mut previous);
        assert!(vault.add(&previous, 1, "work", Press::Direct).is_none());
        assert!(vault.state.creation().is_none());
    }
    assert!(vault.add(&store, 1, "work", Press::Direct).is_some());
}

/// A press the gate refuses, a name the vault doesn't keep keys under, a
/// form opened on an entry the catalog now lists differently, or one opened
/// before the connection changed, sends nothing, and the values stay in
/// the form.
#[test]
fn a_refused_press_a_bad_name_or_a_stale_form_sends_nothing() {
    let mut vault = Vault::new(catalog());
    let store = vault.store();
    assert!(vault.add(&store, 1, "", Press::Refused).is_none());
    vault.gate.look_only();
    assert!(vault.add(&store, 1, "", Press::Direct).is_none());
    vault.gate = Gate::settled(vault.now);
    for name in ["my key", "a:b", &"a".repeat(65)] {
        assert!(
            vault.add(&store, 1, name, Press::Direct).is_none(),
            "{name}"
        );
    }
    let mut changed = store.clone();
    changed.fields[1].max_bytes = 11;
    assert!(vault.add(&changed, 1, "", Press::Direct).is_none());
    let mut renamed = store.clone();
    renamed.display_name = "App Store".into();
    assert!(vault.add(&renamed, 1, "", Press::Direct).is_none());
    // The connection comes back: a form opened before it sends nothing.
    let generation = vault.state.generation();
    vault.connect(&catalog());
    assert_ne!(vault.state.generation(), generation);
    let opened = AddKey {
        entry: &store,
        form: 1,
        generation,
        name: "",
        this_computer_only: false,
    };
    assert!(vault.state.added_key_entry(&opened).is_none());
    let now = vault.now;
    let mut handed = false;
    assert!(
        vault
            .state
            .create_key(
                &opened,
                false,
                || {
                    handed = true;
                    Vec::new()
                },
                Input {
                    gate: &mut vault.gate,
                    press: Press::Direct,
                    now,
                },
            )
            .is_none()
    );
    assert!(!handed, "the values never left the form");
    assert!(vault.add(&store, 1, "", Press::Direct).is_some());
}

/// A key of several values is never started as a sign-in, even when asked
/// to directly, and an entry whose fields the form can't fill doesn't fall
/// back to one. A single key still starts its sign-in.
#[test]
fn a_key_of_several_values_never_starts_a_sign_in() {
    let mut odd = catalog();
    odd["result"]["providers"][0]["fields"][1]["kind"] = json!("secret");
    for catalog in [catalog(), odd] {
        let mut vault = Vault::new(catalog);
        let now = vault.now;
        let input = Input {
            gate: &mut vault.gate,
            press: Press::Direct,
            now,
        };
        assert!(
            vault
                .state
                .start_add("tokenkey:appstoreconnect", false, "", false, input)
                .is_none()
        );
        assert!(vault.state.panel().is_none());
    }
    let mut vault = Vault::new(catalog());
    let now = vault.now;
    let input = Input {
        gate: &mut vault.gate,
        press: Press::Direct,
        now,
    };
    let Some(Effect::Write {
        kind: WriteKind::Start,
        body: WriteBody::Plain((_, _, body)),
        ..
    }) = vault
        .state
        .start_add("apikey:deepseek", false, "", false, input)
    else {
        panic!("a single key starts its sign-in");
    };
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({"method": "login.start", "params": {"provider": "deepseek", "id": "apikey:deepseek", "replace": false}})
    );
}
