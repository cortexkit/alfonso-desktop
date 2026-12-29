use std::cell::Cell;
use std::time::Instant;

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::{Effect, Generation, ReadKind, State, WriteBody, WriteId, WriteKind};
use super::{Owner, Turn};
use crate::gate::{Gate, Press};
use crate::sign_ins::gateway::{Field, GatewayDraft, KeyForm, Kind, PlainDraft};
use crate::sign_ins::state::Input;
use crate::wire::connectors::Scheme;
use crate::wire::login::create::KeyText;

fn samples() -> Value {
    serde_json::from_slice(fixture_bytes!(
        "desktop-vault-actions-v1/desktop-key-create.json"
    ))
    .unwrap()
}

fn sample(operation: &str, path: &[&str]) -> Vec<u8> {
    let samples = samples();
    let mut at = &samples[operation];
    for step in path {
        at = &at[*step];
    }
    serde_json::to_vec(&at["body"]).unwrap()
}

struct Vault {
    state: State,
    gate: Gate,
    now: Instant,
    reads: Vec<ReadKind>,
}

impl Vault {
    fn new() -> Self {
        let now = Instant::now();
        let mut vault = Self {
            state: State::default(),
            gate: Gate::settled(now),
            now,
            reads: Vec::new(),
        };
        assert!(vault.state.open().is_empty());
        vault.connect();
        vault
    }

    fn connect(&mut self) {
        let providers: Value = serde_json::from_slice(fixture_bytes!(
            "vault-access-approval-vectors-v1.1/login-providers.gateway.json"
        ))
        .unwrap();
        for effect in self.state.reconnect() {
            let Effect::Read(read) = effect else { continue };
            let body = match read.kind {
                ReadKind::List => json!({"result":{"rows":[]}}),
                ReadKind::Providers => providers["body"].clone(),
                _ => unreachable!("an empty list asks for nothing else"),
            };
            self.state
                .read_reply(&read, Ok(&serde_json::to_vec(&body).unwrap()));
        }
        assert!(self.state.gateway_choices().is_some());
    }

    fn retry(&mut self, press: Press) -> Option<Effect> {
        self.state.retry_create(
            Owner::Gateway,
            Input {
                gate: &mut self.gate,
                press,
                now: self.now,
            },
        )
    }

    /// Fills the gateway form as the sampled gateway row reads back, and
    /// presses Add the gateway.
    fn add_gateway(&mut self, press: Press) -> Option<(WriteId, Value, Vec<u8>)> {
        let choices = self.state.gateway_choices().unwrap().clone();
        let checked = GatewayDraft {
            kind: Kind::Named(0),
            key_header: "",
            key_sent: Scheme::Raw,
            address: "https://gateway.example.com/v1",
            vendor: Some("openai"),
            name: "acme",
            has_key: true,
            headers: vec!["x-acme-tenant: tenant-1"],
        }
        .check(&choices)
        .unwrap();
        let effect = self.state.create_gateway(
            &checked,
            || {
                (
                    vec![KeyText::new("x-acme-tenant: tenant-1".into())],
                    KeyText::new("sk-test-key".into()),
                )
            },
            Input {
                gate: &mut self.gate,
                press,
                now: self.now,
            },
        )?;
        Some(self.sent(effect))
    }

    fn add_plain(&mut self, service: &str, label: &str) -> (WriteId, Value, Vec<u8>) {
        let name = PlainDraft {
            service,
            label,
            has_key: true,
        }
        .check()
        .unwrap();
        let effect = self
            .state
            .create_plain(
                &name,
                label,
                || KeyText::new("sk-test-key".into()),
                Input {
                    gate: &mut self.gate,
                    press: Press::Direct,
                    now: self.now,
                },
            )
            .expect("a complete form sends");
        self.sent(effect)
    }

    fn sent(&mut self, effect: Effect) -> (WriteId, Value, Vec<u8>) {
        let Effect::Write {
            id,
            kind: WriteKind::Create,
            body: WriteBody::Key((_, _, body)),
        } = effect
        else {
            panic!("a press on a form sends a new key");
        };
        let bytes = body.as_ref().to_vec();
        (id, serde_json::from_slice(&bytes).unwrap(), bytes)
    }

    fn answer(&mut self, id: WriteId, reply: Result<&[u8], &CallError>) {
        if let Some(Effect::Read(read)) = self.state.create_reply(id, reply) {
            self.reads.push(read.kind);
        }
    }
}

fn the_sampled_gateway() -> Value {
    // The settings of the gateway row in connectors-v1/gateway.metadata.json,
    // whose id the gateway.create success sample answers with.
    json!({"method":"gateway.create", "params":{
        "vendor":"openai", "name":"acme", "base_url":"https://gateway.example.com/v1",
        "auth":{"header":"authorization","scheme":"bearer"},
        "headers":{"x-acme-tenant":"tenant-1"}, "key":"sk-test-key"
    }})
}

#[test]
fn one_press_sends_the_gateway_once_and_success_reads_the_list_again() {
    let mut vault = Vault::new();
    let (id, request, _) = vault.add_gateway(Press::Direct).unwrap();
    assert_eq!(request, the_sampled_gateway());
    let creation = vault.state.creation().unwrap();
    assert!(creation.sending() && creation.form() == KeyForm::Gateway);
    // Nothing more goes while the first is on its way, even on a new press.
    assert!(vault.add_gateway(Press::Direct).is_none());

    vault.answer(id, Ok(&sample("gateway.create", &["success"])));
    assert!(vault.state.creation().is_none());
    assert_eq!(vault.reads, [ReadKind::List]);
    assert_eq!(
        vault.state.take_turn(),
        Some(Turn::Added("apikey:openai-gw-acme".into()))
    );
    assert_eq!(vault.state.take_turn(), None);
    // A second answer to the same write changes nothing.
    vault.answer(id, Ok(&sample("gateway.create", &["success"])));
    assert_eq!(vault.reads, [ReadKind::List]);
}

#[test]
fn a_gateway_no_model_can_use_opens_its_row_and_says_so() {
    let listed: Value =
        serde_json::from_slice(fixture_bytes!("connectors-v1/gateway.metadata.json")).unwrap();
    let id = "apikey:openai-gw-acme";
    for coverage in [Some("none"), None] {
        let mut vault = Vault::new();
        let (sent, _, _) = vault.add_gateway(Press::Direct).unwrap();
        let mut answer: Value =
            serde_json::from_slice(&sample("gateway.create", &["success"])).unwrap();
        if let Some(word) = coverage {
            answer["result"]["gateway_model_coverage"] = json!(word);
        }
        let answer = serde_json::to_vec(&answer).unwrap();
        let Some(Effect::Read(list)) = vault.state.create_reply(sent, Ok(&answer)) else {
            panic!("the list is read again");
        };
        assert_eq!(
            vault.state.take_turn(),
            Some(Turn::Added(id.into())),
            "the form closes either way"
        );
        let list_body = serde_json::to_vec(&listed).unwrap();
        vault.state.read_reply(&list, Ok(&list_body));
        if coverage.is_some() {
            assert_eq!(vault.state.opened_row(), Some(id));
            assert_eq!(
                vault.state.done_notes(id),
                [
                    "Saved. No model uses a gateway for OpenAI yet, so it has no effect until the model list supports it."
                ]
            );
        } else {
            assert_eq!(vault.state.opened_row(), None);
            assert!(vault.state.done_notes(id).is_empty());
        }
    }
}

#[test]
fn a_press_the_gate_refuses_sends_nothing_and_leaves_the_key_in_the_form() {
    let mut vault = Vault::new();
    let taken = Cell::new(false);
    let choices = vault.state.gateway_choices().unwrap().clone();
    let checked = GatewayDraft {
        kind: Kind::Other,
        key_header: "x-api-key",
        key_sent: Scheme::Raw,
        address: "https://llm.acme.example/v1",
        vendor: Some("anthropic"),
        name: "acme",
        has_key: true,
        headers: Vec::new(),
    }
    .check(&choices)
    .unwrap();
    // A press that only brought the window forward, and one in a window
    // that hasn't settled yet.
    vault.gate.unsettle();
    for press in [Press::Refused, Press::Direct] {
        assert!(
            vault
                .state
                .create_gateway(
                    &checked,
                    || {
                        taken.set(true);
                        (Vec::new(), KeyText::new("k".into()))
                    },
                    Input {
                        gate: &mut vault.gate,
                        press,
                        now: vault.now,
                    },
                )
                .is_none()
        );
    }
    assert!(!taken.get(), "the key left the form for a refused press");
    assert!(vault.state.creation().is_none());
    // A window that only looks never sends.
    vault.gate = Gate::settled(vault.now);
    vault.gate.look_only();
    assert!(vault.add_gateway(Press::Direct).is_none());
}

#[test]
fn a_refusal_marks_its_field_saves_nothing_and_lets_the_form_send_again() {
    let mut vault = Vault::new();
    for (rule, field) in [
        ("base_url_path", Field::Address),
        ("base_url", Field::Address),
        ("auth", Field::Gateway),
        ("provider_id", Field::Name),
        ("header_value", Field::Headers),
    ] {
        let (id, _, _) = vault.add_gateway(Press::Direct).unwrap();
        vault.answer(
            id,
            Ok(&sample(
                "gateway.create",
                &["invalid_gateway_settings", rule],
            )),
        );
        let creation = vault.state.creation().unwrap();
        assert_eq!(creation.field(), Some(field), "{rule}");
        assert!(!creation.sending() && !creation.lost(), "{rule}");
        assert!(vault.state.may_create());
    }
    assert_eq!(
        vault.state.creation().unwrap().problem(),
        Some(
            "The vault didn’t accept a header’s value. Write it after the colon as plain text, at most 1,024 characters."
        )
    );
    for (case, field) in [("empty_key", Field::ApiKey), ("exists", Field::Name)] {
        let (id, _, _) = vault.add_gateway(Press::Direct).unwrap();
        vault.answer(id, Ok(&sample("gateway.create", &[case])));
        assert_eq!(vault.state.creation().unwrap().field(), Some(field));
    }
    let (id, _, _) = vault.add_gateway(Press::Direct).unwrap();
    vault.answer(id, Ok(&sample("gateway.create", &["invalid_params"])));
    assert_eq!(vault.state.creation().unwrap().field(), None);
    assert!(vault.reads.is_empty(), "a refusal changes no row");
    assert_eq!(vault.state.take_turn(), None);
}

#[test]
fn a_lost_answer_keeps_the_same_request_for_try_again() {
    let mut vault = Vault::new();
    let (id, _, first) = vault.add_gateway(Press::Direct).unwrap();
    vault.answer(id, Err(&CallError::OutcomeUnknown("lost reply".into())));
    let creation = vault.state.creation().unwrap();
    assert!(creation.lost());
    assert_eq!(creation.problem(), Some("The vault didn’t answer in time."));
    // Only Try again sends, and only on a press the gate allows.
    assert!(!vault.state.may_create());
    assert!(vault.add_gateway(Press::Direct).is_none());
    assert!(vault.retry(Press::Refused).is_none());
    let retry = vault.retry(Press::Direct).unwrap();
    let (again, _, bytes) = vault.sent(retry);
    assert_ne!(again, id);
    assert_eq!(bytes, first, "Try again sends the same request");
    // The first write's late answer is not this one's.
    vault.answer(id, Ok(&sample("gateway.create", &["success"])));
    assert!(vault.state.creation().unwrap().sending());
    vault.answer(again, Ok(&sample("gateway.create", &["exists"])));
    assert_eq!(vault.state.creation().unwrap().field(), Some(Field::Name));
    assert!(!vault.state.creation().unwrap().lost());
}

#[test]
fn a_route_lost_on_the_way_keeps_the_request_for_the_next_connection() {
    let mut vault = Vault::new();
    let (id, _, first) = vault.add_gateway(Press::Direct).unwrap();
    let old: Generation = id.generation;
    vault.connect();
    assert!(vault.state.creation().unwrap().lost());
    // The old connection's answer can't land on the new one.
    vault.answer(id, Ok(&sample("gateway.create", &["success"])));
    assert!(vault.state.creation().unwrap().lost());
    let retry = vault
        .retry(Press::Direct)
        .expect("Try again sends on the new connection");
    let (again, _, bytes) = vault.sent(retry);
    assert_ne!(again.generation, old);
    assert_eq!(bytes, first, "Try again sends the same request");
    vault.answer(again, Ok(&sample("gateway.create", &["success"])));
    assert_eq!(vault.reads, [ReadKind::List]);
}

#[test]
fn the_route_refusing_an_unstamped_app_is_not_a_lost_answer() {
    let mut vault = Vault::new();
    let (id, _, _) = vault.add_gateway(Press::Direct).unwrap();
    let samples = samples();
    let error = CallError::Module(
        serde_json::from_value(samples["gateway.create"]["unstamped"]["body"].clone()).unwrap(),
    );
    vault.answer(id, Err(&error));
    let creation = vault.state.creation().unwrap();
    assert!(!creation.lost());
    assert_eq!(
        creation.problem(),
        Some("This computer didn’t let the app add a key.")
    );
    assert!(vault.retry(Press::Direct).is_none());
}

#[test]
fn a_plain_key_is_sent_under_its_name_and_its_refusals_turn_the_form() {
    let mut vault = Vault::new();
    let (id, request, _) = vault.add_plain(" unlisted-service ", " work ");
    assert_eq!(
        request,
        json!({"method":"apikey.create", "params":{"name":"unlisted-service:work", "key":"sk-test-key"}})
    );
    vault.answer(id, Ok(&sample("apikey.create", &["success_with_label"])));
    assert_eq!(
        vault.state.take_turn(),
        Some(Turn::Added("apikey:unlisted-service:work".into()))
    );

    for (case, field) in [
        ("invalid_name", Field::Service),
        ("exists", Field::Service),
        ("empty_key", Field::ApiKey),
        ("invalid_params", Field::Service),
    ] {
        let (id, _, _) = vault.add_plain("unlisted-service", "");
        vault.answer(id, Ok(&sample("apikey.create", &[case])));
        let creation = vault.state.creation().unwrap();
        if case == "invalid_params" {
            assert_eq!(creation.field(), None);
        } else {
            assert_eq!(creation.field(), Some(field), "{case}");
        }
        assert_eq!(creation.form(), KeyForm::Plain);
    }
    let (id, _, _) = vault.add_plain("unlisted-service", "my work");
    vault.answer(id, Ok(&sample("apikey.create", &["invalid_name"])));
    assert_eq!(vault.state.creation().unwrap().field(), Some(Field::Label));

    let (id, _, _) = vault.add_plain("openai-gw-acme", "");
    vault.answer(id, Ok(&sample("apikey.create", &["gateway_name"])));
    assert_eq!(vault.state.take_turn(), Some(Turn::ToGateway));
    let creation = vault.state.creation().unwrap();
    assert_eq!(creation.form(), KeyForm::Gateway);
    assert_eq!(
        creation.problem(),
        Some("This name belongs to a gateway, which needs an address. Fill in the rest here.")
    );

    let (id, _, _) = vault.add_plain("openai", "");
    vault.answer(id, Ok(&sample("apikey.create", &["catalog_provider"])));
    assert_eq!(
        vault.state.take_turn(),
        Some(Turn::ToSignIn(Some("apikey:openai".into())))
    );
    assert!(vault.state.creation().is_none());
    assert!(vault.reads.len() == 1, "only the success read the list");
}

#[test]
fn closing_the_form_forgets_the_write_and_its_answer() {
    let mut vault = Vault::new();
    let (id, _, _) = vault.add_gateway(Press::Direct).unwrap();
    vault.state.drop_creation_of(Owner::Gateway);
    vault.answer(id, Ok(&sample("gateway.create", &["success"])));
    assert!(vault.reads.is_empty());
    assert_eq!(vault.state.take_turn(), None);
    let (id, _, _) = vault.add_gateway(Press::Direct).unwrap();
    vault.state.close(
        crate::sign_ins::state::Close::Place,
        Input {
            gate: &mut vault.gate,
            press: Press::Refused,
            now: vault.now,
        },
    );
    assert!(vault.state.creation().is_none());
    vault.answer(id, Ok(&sample("gateway.create", &["success"])));
    assert!(vault.reads.is_empty());
}
