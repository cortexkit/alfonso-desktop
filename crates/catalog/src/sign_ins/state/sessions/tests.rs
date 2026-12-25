//! Reviewing a sign-in made with the person's own OAuth app, and the checks
//! a press makes before the input gate. Every list, catalog and description
//! here is synthetic; the credential ids are the ones the vault's recorded
//! own-app sign-ins use (`fixtures/own-client-start-v1/cases.json`).

use std::collections::BTreeMap;
use std::time::Instant;

use serde_json::{Value, json};

use super::*;
use crate::gate::{Gate, Press};
use crate::sign_ins::state::{Read, ReadKind};
use crate::wire::connect::{Client, Described};
use crate::wire::connect::{Field, FieldKind, Metadata};
use crate::wire::login::create::MOST_SCOPES;
use crate::wire::projects::review::{Scope, Tools};

mod dispatch;

const GOOGLE: &str = "google-workspace";
const SLACK: &str = "slack";
const GOOGLE_ID: &str = "oauth:google-workspace";
const SLACK_ID: &str = "oauth:slack";
/// The ids those recorded sign-ins save their accounts under: the catalog
/// entry's id with a label after it. The vault's own catalog has no entry
/// under them; [`labelled_entries`] adds synthetic ones.
const GOOGLE_LABELLED: &str = "oauth:google-workspace:own-client-start";
const SLACK_LABELLED: &str = "oauth:slack:own-client-start";
const KEY_ID: &str = "apikey:openai";
/// The person's app values the tests press with. The secret is the literal
/// the recordings stand in for one, so a built body compares equal to them.
const CLIENT_ID: &str = "synthetic-workspace-client";
const CLIENT_SECRET: &str = "<client-secret>";

/// The sign-ins state with the reads it asked for, answered by hand, the
/// input gate its presses go through, and every write a press sent.
struct Vault {
    state: State,
    reads: Vec<Read>,
    gate: Gate,
    now: Instant,
    sent: Vec<Effect>,
}

/// An authorization a test leaves on the gate before each press. Asking
/// the gate replaces it, so finding it still there shows the press never
/// reached the gate.
fn untouched() -> Operation {
    Operation {
        kind: "test.untouched",
        target: String::new(),
        choice: String::new(),
    }
}

impl Vault {
    /// Open and connected, with neither the list nor the catalog answered.
    fn connected() -> Self {
        let now = Instant::now();
        let mut vault = Self {
            state: State::default(),
            reads: Vec::new(),
            gate: Gate::settled(now),
            now,
            sent: Vec::new(),
        };
        assert!(vault.state.open().is_empty());
        let effects = vault.state.reconnect();
        vault.keep(effects);
        vault
    }

    fn ready(rows: Vec<Value>, entries: Vec<Value>) -> Self {
        let mut vault = Self::connected();
        vault.list(rows);
        vault.catalog(entries);
        vault
    }

    fn keep(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            if let Effect::Read(read) = effect {
                self.reads.push(read);
            }
        }
    }

    fn answer(&mut self, kind: ReadKind, body: Value) {
        let read = self
            .reads
            .iter()
            .rev()
            .find(|read| read.kind == kind)
            .unwrap()
            .clone();
        let effects = self
            .state
            .read_reply(&read, Ok(&serde_json::to_vec(&body).unwrap()));
        self.keep(effects);
    }

    fn list(&mut self, rows: Vec<Value>) {
        self.answer(ReadKind::List, json!({"result":{"rows":rows}}));
    }

    fn catalog(&mut self, entries: Vec<Value>) {
        self.answer(ReadKind::Providers, json!({"providers":entries}));
    }

    /// The page opened again on the same link: both reads start over.
    fn read_again(&mut self) {
        let effects = self.state.open_reads();
        self.keep(effects);
    }

    fn review(&mut self, facts: PersonalFacts<'_>) -> Result<PersonalReview, ReviewRefusal> {
        self.state.review_personal(facts)
    }

    /// Presses `review` through a settled gate, with app values fit for its
    /// target: both for a new account, none for signing in again. A press
    /// that sends spent the gate; a refusal other than the gate's own never
    /// reached it, and leaves no review held.
    fn press(
        &mut self,
        review: &PersonalReview,
        facts: PersonalFacts<'_>,
    ) -> Result<(), ReviewRefusal> {
        let (client_id, client_secret) = client_for(facts);
        self.press_with(review, facts, client_id, client_secret, Press::Direct)
    }

    fn press_with(
        &mut self,
        review: &PersonalReview,
        facts: PersonalFacts<'_>,
        client_id: Option<KeyText>,
        client_secret: Option<KeyText>,
        press: Press,
    ) -> Result<(), ReviewRefusal> {
        // A gate inside its dwell takes no authorization at all.
        let marked = self
            .gate
            .authorize(untouched(), Press::Direct, self.now)
            .is_ok();
        let result = self.state.press_personal(
            review,
            facts,
            client_id,
            client_secret,
            Input {
                gate: &mut self.gate,
                press,
                now: self.now,
            },
        );
        let asked = !self.gate.authorized(&untouched(), self.now);
        assert!(self.held().is_none(), "a press always takes the review");
        match result {
            Ok(effect) => {
                assert!(asked, "a press that sends spent the gate");
                self.sent.push(effect);
                Ok(())
            }
            Err(refusal) => {
                if marked {
                    assert_eq!(
                        asked,
                        matches!(refusal, ReviewRefusal::Gate(_)),
                        "{refusal:?}"
                    );
                }
                Err(refusal)
            }
        }
    }

    fn held(&self) -> Option<&PersonalReview> {
        self.state.sessions.review.as_ref()
    }

    /// A refused review leaves nothing behind: no review held, no panel.
    fn refuses(&mut self, facts: PersonalFacts<'_>, expected: ReviewRefusal) {
        assert_eq!(self.review(facts), Err(expected));
        assert!(self.held().is_none());
        assert!(self.state.panel().is_none());
    }

    /// A refused press leaves nothing behind either, and the review it
    /// pressed is gone, so pressing it again finds none.
    fn press_refuses(
        &mut self,
        review: &PersonalReview,
        facts: PersonalFacts<'_>,
        expected: ReviewRefusal,
    ) {
        assert_eq!(self.press(review, facts), Err(expected));
        assert!(self.held().is_none());
        assert!(self.state.panel().is_none());
        assert_eq!(self.press(review, facts), Err(ReviewRefusal::NoReview));
    }
}

/// The app values a press gives for `facts`' target: both for a new
/// account, none for signing in again.
fn client_for(facts: PersonalFacts<'_>) -> (Option<KeyText>, Option<KeyText>) {
    match facts.origin {
        PersonalOrigin::Connect(PersonalConnect {
            target: ConnectTarget::Replace { .. },
            ..
        }) => (None, None),
        _ => (text(CLIENT_ID), text(CLIENT_SECRET)),
    }
}

fn text(value: &str) -> Option<KeyText> {
    Some(KeyText::new(value.into()))
}

/// A catalog entry for a browser sign-in with the person's own app.
fn entry(id: &str, provider: &str, name: &str) -> Value {
    json!({"id":id,"provider":provider,"display_name":name,"mode":"browser","client":"own","account_id":"none","device_option":false})
}

/// The catalog as the vault publishes it for both providers, with one key
/// entry for an ordinary start.
fn entries() -> Vec<Value> {
    vec![
        entry(GOOGLE_ID, GOOGLE, "Google Workspace"),
        entry(SLACK_ID, SLACK, "Slack"),
        json!({"id":KEY_ID,"provider":"openai","display_name":"OpenAI","mode":"key","account_id":"none","device_option":false}),
    ]
}

/// The catalog with the labelled ids the published samples sign in under.
fn labelled_entries() -> Vec<Value> {
    let mut all = entries();
    all.push(entry(GOOGLE_LABELLED, GOOGLE, "Google Workspace"));
    all.push(entry(SLACK_LABELLED, SLACK, "Slack"));
    all
}

/// The catalog with the Slack entry changed by `change`.
fn slack_entry_with(change: impl FnOnce(&mut Value)) -> Vec<Value> {
    let mut all = entries();
    change(&mut all[1]);
    all
}

/// A healthy saved account the vault lists under `provider`.
fn account(id: &str, provider: &str) -> Value {
    json!({"id":id,"incarnation":"one","kind":"account","name":"Slack","label":"Work","identity":"person@example.com","provider":provider,"status":{"state":"ok"},"setup":[],"permissions":[]})
}

fn candidate(item: &str) -> Value {
    json!({"item_id":item,"version":1,"owner":"computer-one","created_at_ms":0})
}

fn service(name: &str) -> Service {
    Service {
        connected: false,
        display_name: name.into(),
        mode: ProviderMode::Browser,
        client: Client::Own,
        fields: Vec::new(),
        key_url: None,
        note: None,
    }
}

/// The vault's keyed description of both providers.
fn described() -> Answer {
    Answer {
        providers: BTreeMap::from([
            (GOOGLE.into(), Described::Known(service("Google Workspace"))),
            (SLACK.into(), Described::Known(service("Slack"))),
        ]),
        resources: BTreeMap::new(),
    }
}

fn strings(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| (*text).into()).collect()
}

fn scopes_of(provider: &str) -> Vec<String> {
    if provider == SLACK {
        strings(&["chat:write", "channels:read", "users:read"])
    } else {
        strings(&[
            "https://www.googleapis.com/auth/gmail.send",
            "https://www.googleapis.com/auth/calendar.events",
        ])
    }
}

/// A reviewed plugin's connector listing `scopes`, each with a label that
/// differs from its scope.
fn connector(scopes: &[String]) -> ReviewedConnector {
    ReviewedConnector {
        name: "Synthetic".into(),
        url: "https://mcp.example.com/synthetic".into(),
        tools: Tools::FromServer,
        reads: None,
        writes: None,
        scopes: Some(
            scopes
                .iter()
                .map(|scope| Scope {
                    scope: scope.clone(),
                    label: Some(format!("Lets it use {scope}")),
                })
                .collect(),
        ),
    }
}

/// What an install card shows for one provider's need.
struct Card {
    need: Need,
    described: Answer,
    connector: ReviewedConnector,
    scopes: Vec<String>,
    opening: u64,
    field_revision: u64,
}

impl Card {
    fn new(provider: &str) -> Self {
        let scopes = scopes_of(provider);
        Self {
            need: Need {
                provider: provider.into(),
                connect_ref: "card-reference".into(),
                resource: None,
            },
            described: described(),
            connector: connector(&scopes),
            scopes,
            opening: 7,
            field_revision: 1,
        }
    }

    fn facts<'a>(&'a self, target: ConnectTarget<'a>) -> PersonalFacts<'a> {
        PersonalFacts {
            opening: self.opening,
            field_revision: self.field_revision,
            origin: PersonalOrigin::Connect(PersonalConnect {
                need: &self.need,
                described: &self.described,
                connector: &self.connector,
                scopes: &self.scopes,
                target,
            }),
        }
    }

    fn new_account<'a>(&'a self, entry_id: &'a str) -> PersonalFacts<'a> {
        self.facts(ConnectTarget::New { entry_id })
    }

    fn again<'a>(&'a self, key: &'a RowKey) -> PersonalFacts<'a> {
        self.facts(ConnectTarget::Replace { key })
    }
}

/// One change to a synthetic value, and the refusal it brings.
type Change<T, R> = (fn(&mut T), R);

fn add(entry_id: &str) -> PersonalFacts<'_> {
    PersonalFacts {
        opening: 3,
        field_revision: 1,
        origin: PersonalOrigin::Add {
            entry_id,
            label: None,
        },
    }
}

#[test]
fn add_reviews_the_current_google_workspace_entry_and_passes_once() {
    let mut vault = Vault::ready(Vec::new(), labelled_entries());
    let review = vault.review(add(GOOGLE_LABELLED)).unwrap();
    assert_eq!(vault.held(), Some(&review));
    assert_eq!(review.generation, vault.state.generation());
    let Reviewed {
        opening,
        field_revision,
        origin,
        target,
        scopes,
    } = &review.reviewed;
    assert_eq!((*opening, *field_revision), (3, 1));
    assert_eq!(
        origin,
        &PersonalSource::Add {
            name: "Google Workspace".into()
        }
    );
    let PersonalTarget::New { entry, id } = target else {
        panic!("an add is a new account");
    };
    assert_eq!(id, GOOGLE_LABELLED);
    assert_eq!(
        (entry.id.as_str(), entry.provider.as_str()),
        (GOOGLE_LABELLED, GOOGLE)
    );
    assert!(
        scopes.is_empty(),
        "an add asks for no permissions of its own"
    );

    vault.press(&review, add(GOOGLE_LABELLED)).unwrap();
    assert!(vault.held().is_none());
    assert!(vault.state.panel().is_some());
    assert_eq!(vault.sent.len(), 1);
    assert_eq!(
        vault.press(&review, add(GOOGLE_LABELLED)),
        Err(ReviewRefusal::NoReview)
    );
}

#[test]
fn connect_reviews_a_new_account_for_each_scoped_provider() {
    for (provider, id) in [(GOOGLE, GOOGLE_ID), (SLACK, SLACK_ID)] {
        let mut vault = Vault::ready(Vec::new(), entries());
        let card = Card::new(provider);
        let review = vault.review(card.new_account(id)).unwrap();
        let PersonalTarget::New {
            entry,
            id: target_id,
        } = &review.reviewed.target
        else {
            panic!("{provider}: a new account");
        };
        assert_eq!(target_id, id);
        assert_eq!((entry.id.as_str(), entry.provider.as_str()), (id, provider));
        assert_eq!(review.reviewed.scopes, card.scopes);
        assert_eq!(
            review.reviewed.origin,
            PersonalSource::Connect {
                need: card.need.clone(),
                service: match &card.described.providers[provider] {
                    Described::Known(service) => service.clone(),
                    _ => unreachable!(),
                },
                connector: Box::new(card.connector.clone()),
            }
        );
        vault.press(&review, card.new_account(id)).unwrap();
        assert_eq!(vault.sent.len(), 1);
        assert!(vault.held().is_none());
    }
}

#[test]
fn connect_signs_in_again_to_a_labelled_account_without_looking_up_its_id() {
    // The catalog lists `oauth:slack` only; the saved account's id is
    // labelled, and no entry has it.
    let mut vault = Vault::ready(vec![account(SLACK_LABELLED, SLACK)], entries());
    let key = vault.state.row_key(SLACK_LABELLED).unwrap();
    let card = Card::new(SLACK);
    let review = vault.review(card.again(&key)).unwrap();
    assert_eq!(
        review.reviewed.target,
        PersonalTarget::Replace {
            key: Box::new(key.clone()),
            identity: Some("person@example.com".into()),
            label: Some("Work".into()),
            name: "Slack".into(),
        }
    );
    // Signing in again needs no open row in the Sign-ins & keys list.
    assert_eq!(vault.state.opened_row(), None);
    assert!(vault.press(&review, card.again(&key)).is_ok());

    let mut vault = Vault::ready(vec![account(GOOGLE_LABELLED, GOOGLE)], entries());
    let key = vault.state.row_key(GOOGLE_LABELLED).unwrap();
    let card = Card::new(GOOGLE);
    let review = vault.review(card.again(&key)).unwrap();
    assert!(vault.press(&review, card.again(&key)).is_ok());
}

#[test]
fn a_provider_other_than_the_reviewed_one_is_refused() {
    let mut vault = Vault::ready(Vec::new(), entries());
    let mut card = Card::new(SLACK);
    card.need.provider = "github".into();
    vault.refuses(
        card.new_account(SLACK_ID),
        ReviewRefusal::Request(PersonalRefusal::Provider),
    );
    // Slack is never added on its own, and an entry is matched by its
    // provider as well as its id.
    vault.refuses(add(SLACK_ID), ReviewRefusal::EntryMatch);
    let card = Card::new(SLACK);
    vault.refuses(card.new_account(GOOGLE_ID), ReviewRefusal::EntryMatch);
    let card = Card::new(GOOGLE);
    vault.refuses(card.new_account(SLACK_ID), ReviewRefusal::EntryMatch);
}

#[test]
fn the_keyed_service_must_be_the_providers_own_known_browser_service() {
    let mut vault = Vault::ready(vec![account(SLACK_LABELLED, SLACK)], entries());
    let cases: [Change<Answer, PersonalRefusal>; 7] = [
        (
            |answer| {
                answer.providers.remove(SLACK);
            },
            PersonalRefusal::ServiceMissing,
        ),
        // Google Workspace's service, however alike, is not Slack's.
        (
            |answer| {
                let google = answer.providers.remove(GOOGLE).unwrap();
                answer.providers.insert(SLACK.to_uppercase(), google);
                answer.providers.remove(SLACK);
            },
            PersonalRefusal::ServiceMissing,
        ),
        (
            |answer| {
                answer.providers.insert(
                    SLACK.into(),
                    Described::PerAddress(Metadata {
                        display_name: "Slack".into(),
                        mode: ProviderMode::Browser,
                    }),
                );
            },
            PersonalRefusal::ServiceNotKnown,
        ),
        (
            |answer| {
                answer.providers.insert(SLACK.into(), Described::Unknown);
            },
            PersonalRefusal::ServiceNotKnown,
        ),
        (
            |answer| {
                let mut slack = service("Slack");
                slack.client = Client::Unspecified;
                answer
                    .providers
                    .insert(SLACK.into(), Described::Known(slack));
            },
            PersonalRefusal::ServiceClient,
        ),
        (
            |answer| {
                let mut slack = service("Slack");
                slack.mode = ProviderMode::Device;
                answer
                    .providers
                    .insert(SLACK.into(), Described::Known(slack));
            },
            PersonalRefusal::ServiceMode,
        ),
        (
            |answer| {
                let mut slack = service("Slack");
                slack.fields = vec![Field {
                    name: "token".into(),
                    label: "Token".into(),
                    kind: FieldKind::Text,
                    max_bytes: 64,
                }];
                answer
                    .providers
                    .insert(SLACK.into(), Described::Known(slack));
            },
            PersonalRefusal::ServiceFields,
        ),
    ];
    let key = vault.state.row_key(SLACK_LABELLED).unwrap();
    for (change, refusal) in cases {
        let mut card = Card::new(SLACK);
        change(&mut card.described);
        vault.refuses(card.new_account(SLACK_ID), ReviewRefusal::Request(refusal));
        vault.refuses(card.again(&key), ReviewRefusal::Request(refusal));
    }
}

#[test]
fn a_need_for_a_server_address_is_refused() {
    let mut vault = Vault::ready(vec![account(SLACK_LABELLED, SLACK)], entries());
    let key = vault.state.row_key(SLACK_LABELLED).unwrap();
    let mut card = Card::new(SLACK);
    card.need.resource = Some("https://mcp.example.com/slack".into());
    let refusal = ReviewRefusal::Request(PersonalRefusal::NeedResource);
    vault.refuses(card.new_account(SLACK_ID), refusal);
    vault.refuses(card.again(&key), refusal);
}

#[test]
fn the_catalog_entry_must_take_a_personal_browser_sign_in() {
    let cases: [Change<Value, PersonalRefusal>; 7] = [
        (
            |entry| entry["account_id"] = json!("required"),
            PersonalRefusal::EntryAccountId,
        ),
        (
            |entry| entry["account_id"] = json!("per_workspace"),
            PersonalRefusal::EntryAccountId,
        ),
        (
            |entry| entry["resource_required"] = json!(true),
            PersonalRefusal::EntryResource,
        ),
        (
            |entry| {
                entry["fields"] =
                    json!([{"name":"token","label":"Token","kind":"text","max_bytes":64}])
            },
            PersonalRefusal::EntryFields,
        ),
        (
            |entry| {
                entry.as_object_mut().unwrap().remove("client");
            },
            PersonalRefusal::EntryClient,
        ),
        (
            |entry| entry["mode"] = json!("device"),
            PersonalRefusal::EntryMode,
        ),
        (|entry| entry["id"] = json!(""), PersonalRefusal::EntryId),
    ];
    for (change, refusal) in cases {
        let catalog = slack_entry_with(change);
        let id = catalog[1]["id"].as_str().unwrap().to_owned();
        let mut vault = Vault::ready(Vec::new(), catalog);
        let card = Card::new(SLACK);
        vault.refuses(card.new_account(&id), ReviewRefusal::Request(refusal));
    }
    // The same rules hold for Google Workspace added on its own.
    let mut catalog = entries();
    catalog[0]["account_id"] = json!("required");
    let mut vault = Vault::ready(Vec::new(), catalog);
    vault.refuses(
        add(GOOGLE_ID),
        ReviewRefusal::Request(PersonalRefusal::EntryAccountId),
    );
}

#[test]
fn the_entry_must_match_once_by_id_and_provider() {
    let mut twice = entries();
    twice.push(entry(SLACK_ID, SLACK, "Slack again"));
    let mut vault = Vault::ready(Vec::new(), twice);
    vault.refuses(
        Card::new(SLACK).new_account(SLACK_ID),
        ReviewRefusal::EntryMatch,
    );

    let mut vault = Vault::ready(Vec::new(), entries());
    vault.refuses(
        Card::new(SLACK).new_account(SLACK_LABELLED),
        ReviewRefusal::EntryMatch,
    );
    vault.refuses(add(GOOGLE_LABELLED), ReviewRefusal::EntryMatch);
    // An id is matched exactly, never folded.
    vault.refuses(
        Card::new(SLACK).new_account("OAUTH:SLACK"),
        ReviewRefusal::EntryMatch,
    );
}

#[test]
fn a_new_account_id_already_listed_is_refused_whatever_the_rows_kind() {
    let mut key = account(SLACK_ID, "openai");
    key["kind"] = json!("api_key");
    let mut vault = Vault::ready(vec![key], entries());
    vault.refuses(
        Card::new(SLACK).new_account(SLACK_ID),
        ReviewRefusal::IdTaken,
    );

    let mut vault = Vault::ready(vec![account(GOOGLE_ID, GOOGLE)], entries());
    vault.refuses(add(GOOGLE_ID), ReviewRefusal::IdTaken);
}

#[test]
fn an_id_listed_after_the_review_refuses_the_press() {
    let mut vault = Vault::ready(Vec::new(), entries());
    let card = Card::new(SLACK);
    let review = vault.review(card.new_account(SLACK_ID)).unwrap();
    vault.read_again();
    vault.list(vec![account(SLACK_ID, SLACK)]);
    vault.catalog(entries());
    vault.press_refuses(&review, card.new_account(SLACK_ID), ReviewRefusal::IdTaken);
}

#[test]
fn connect_permissions_are_exactly_the_connectors_scopes() {
    let mut vault = Vault::ready(Vec::new(), entries());
    let listed = scopes_of(SLACK);
    let reviewed_as = |scopes: Vec<String>| {
        let mut card = Card::new(SLACK);
        card.scopes = scopes;
        card
    };
    let differ = [
        vec![listed[1].clone(), listed[0].clone(), listed[2].clone()],
        listed[..2].to_vec(),
        [listed.clone(), strings(&["admin"])].concat(),
        card_labels(&listed),
        strings(&["CHAT:WRITE", "channels:read", "users:read"]),
    ];
    for scopes in differ {
        vault.refuses(
            reviewed_as(scopes).new_account(SLACK_ID),
            ReviewRefusal::ScopesDiffer,
        );
    }
    vault.refuses(
        reviewed_as(Vec::new()).new_account(SLACK_ID),
        ReviewRefusal::Request(PersonalRefusal::NoScopes),
    );
    let mut card = Card::new(SLACK);
    card.connector.scopes = None;
    vault.refuses(card.new_account(SLACK_ID), ReviewRefusal::ConnectorScopes);
}

/// The labels a connector shows for `scopes`, which are never permissions.
fn card_labels(scopes: &[String]) -> Vec<String> {
    connector(scopes)
        .scopes
        .unwrap()
        .into_iter()
        .map(|scope| scope.label.unwrap())
        .collect()
}

#[test]
fn an_invalid_permission_list_is_refused_even_when_the_connector_lists_it() {
    let mut vault = Vault::ready(Vec::new(), entries());
    let many: Vec<String> = (0..=MOST_SCOPES).map(|at| format!("scope:{at}")).collect();
    for (scopes, refusal) in [
        (strings(&["chat:write", " "]), PersonalRefusal::BlankScope),
        (
            strings(&["chat:write", "chat:write"]),
            PersonalRefusal::RepeatedScope,
        ),
        (many, PersonalRefusal::TooManyScopes),
    ] {
        let mut card = Card::new(SLACK);
        card.connector = connector(&scopes);
        card.scopes = scopes;
        vault.refuses(card.new_account(SLACK_ID), ReviewRefusal::Request(refusal));
    }
}

#[test]
fn the_account_signed_in_to_again_must_be_one_plain_account_of_the_provider() {
    let cases: [Change<Value, ReviewRefusal>; 7] = [
        (
            |row| row["kind"] = json!("api_key"),
            ReviewRefusal::RowNotAccount,
        ),
        (
            |row| row["provider"] = json!(GOOGLE),
            ReviewRefusal::RowProvider,
        ),
        // The model catalog's provider is not the vault's.
        (
            |row| {
                row.as_object_mut().unwrap().remove("provider");
                row["fusiform_provider_id"] = json!(SLACK);
            },
            ReviewRefusal::RowProvider,
        ),
        (
            |row| row["resource"] = json!("https://mcp.example.com/slack"),
            ReviewRefusal::RowResource,
        ),
        (
            |row| row["sync"] = json!({"items":[candidate("one")]}),
            ReviewRefusal::RowSynced,
        ),
        (
            |row| row["sync_conflict"] = json!({"candidates":[candidate("one"), candidate("two")]}),
            ReviewRefusal::RowConflict,
        ),
        (
            |row| row["status"] = json!({"state":"damaged"}),
            ReviewRefusal::RowAction,
        ),
    ];
    for (change, refusal) in cases {
        let mut row = account(SLACK_LABELLED, SLACK);
        change(&mut row);
        let mut vault = Vault::ready(vec![row], entries());
        let key = vault.state.row_key(SLACK_LABELLED).unwrap();
        vault.refuses(Card::new(SLACK).again(&key), refusal);
    }
}

#[test]
fn an_account_listed_twice_is_not_signed_in_to_again() {
    let mut vault = Vault::ready(
        vec![
            account(SLACK_LABELLED, SLACK),
            account(SLACK_LABELLED, SLACK),
        ],
        entries(),
    );
    let key = vault.state.row_key(SLACK_LABELLED).unwrap();
    vault.refuses(Card::new(SLACK).again(&key), ReviewRefusal::RowMissing);
}

#[test]
fn an_account_that_changed_since_the_review_refuses_the_press() {
    let card = Card::new(SLACK);
    // Its row key alone doesn't change: the account shown is another.
    for (field, value) in [
        ("identity", json!("someone.else@example.com")),
        ("label", json!("Home")),
        ("name", json!("Another Slack")),
    ] {
        let mut vault = Vault::ready(vec![account(SLACK_LABELLED, SLACK)], entries());
        let key = vault.state.row_key(SLACK_LABELLED).unwrap();
        let review = vault.review(card.again(&key)).unwrap();
        let mut row = account(SLACK_LABELLED, SLACK);
        row[field] = value;
        vault.read_again();
        vault.list(vec![row]);
        vault.catalog(entries());
        assert_eq!(vault.state.row_key(SLACK_LABELLED).as_ref(), Some(&key));
        vault.press_refuses(&review, card.again(&key), ReviewRefusal::Changed);
    }
    // A row key that no longer matches names no account.
    let mut vault = Vault::ready(vec![account(SLACK_LABELLED, SLACK)], entries());
    let key = vault.state.row_key(SLACK_LABELLED).unwrap();
    let review = vault.review(card.again(&key)).unwrap();
    let mut row = account(SLACK_LABELLED, SLACK);
    row["incarnation"] = json!("two");
    vault.read_again();
    vault.list(vec![row]);
    vault.press_refuses(&review, card.again(&key), ReviewRefusal::RowMissing);
}

#[test]
fn a_new_account_needs_this_links_answered_catalog() {
    let card = Card::new(SLACK);
    // Not yet read.
    let mut vault = Vault::connected();
    vault.list(Vec::new());
    vault.refuses(card.new_account(SLACK_ID), ReviewRefusal::Catalog);
    vault.refuses(add(GOOGLE_ID), ReviewRefusal::Catalog);

    // Read, then being read again: the last catalog is still shown, but
    // isn't current.
    let mut vault = Vault::ready(Vec::new(), entries());
    let review = vault.review(card.new_account(SLACK_ID)).unwrap();
    vault.read_again();
    vault.list(Vec::new());
    assert!(vault.state.providers().is_some());
    assert!(vault.state.current_providers().is_none());
    vault.press_refuses(&review, card.new_account(SLACK_ID), ReviewRefusal::Catalog);
    vault.refuses(card.new_account(SLACK_ID), ReviewRefusal::Catalog);
    vault.refuses(add(GOOGLE_ID), ReviewRefusal::Catalog);

    // A newer read that failed keeps the last catalog shown, and still
    // isn't current.
    vault.answer(ReadKind::Providers, json!({"result":{"unexpected":true}}));
    assert!(vault.state.providers().is_some());
    assert!(vault.state.current_providers().is_none());
    vault.refuses(card.new_account(SLACK_ID), ReviewRefusal::Catalog);

    // A read after that which answers makes it current again.
    vault.read_again();
    vault.list(Vec::new());
    vault.catalog(entries());
    assert!(vault.review(card.new_account(SLACK_ID)).is_ok());
}

#[test]
fn a_review_needs_the_current_list_and_link() {
    let card = Card::new(SLACK);
    let mut vault = Vault::connected();
    vault.refuses(card.new_account(SLACK_ID), ReviewRefusal::Inventory);
    vault.catalog(entries());
    vault.refuses(add(GOOGLE_ID), ReviewRefusal::Inventory);
    vault.list(Vec::new());
    let review = vault.review(card.new_account(SLACK_ID)).unwrap();

    // The list being read again holds the press.
    let effect = vault.state.reread_list();
    vault.keep(vec![effect]);
    vault.press_refuses(
        &review,
        card.new_account(SLACK_ID),
        ReviewRefusal::Inventory,
    );

    // Losing the link drops the review; a new link doesn't bring it back.
    let mut vault = Vault::ready(Vec::new(), entries());
    let review = vault.review(card.new_account(SLACK_ID)).unwrap();
    vault.state.route_lost();
    assert!(vault.held().is_none());
    vault.refuses(card.new_account(SLACK_ID), ReviewRefusal::NotCurrent);
    let effects = vault.state.reconnect();
    vault.keep(effects);
    vault.list(Vec::new());
    vault.catalog(entries());
    vault.press_refuses(&review, card.new_account(SLACK_ID), ReviewRefusal::NoReview);
}

#[test]
fn a_review_made_on_an_earlier_link_is_not_current() {
    let card = Card::new(SLACK);
    let mut vault = Vault::ready(Vec::new(), entries());
    let review = vault.review(card.new_account(SLACK_ID)).unwrap();
    // Held across a new link only by a fault elsewhere; the press still
    // refuses it.
    let held = vault.state.sessions.review.take();
    let effects = vault.state.reconnect();
    vault.keep(effects);
    vault.list(Vec::new());
    vault.catalog(entries());
    vault.state.sessions.review = held;
    vault.press_refuses(
        &review,
        card.new_account(SLACK_ID),
        ReviewRefusal::NotCurrent,
    );
}

#[test]
fn leaving_the_page_drops_the_review() {
    let mut vault = Vault::ready(Vec::new(), entries());
    let review = vault.review(add(GOOGLE_ID)).unwrap();
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let input = Input {
        gate: &mut gate,
        press: Press::Direct,
        now,
    };
    assert!(vault.state.close(Close::Place, input).is_none());
    assert!(vault.held().is_none());
    assert!(vault.state.open().len() > 1);
    assert_eq!(
        vault.press(&review, add(GOOGLE_ID)),
        Err(ReviewRefusal::NoReview)
    );
}

#[test]
fn each_review_replaces_the_last_with_a_new_serial() {
    let mut vault = Vault::ready(Vec::new(), entries());
    let card = Card::new(SLACK);
    let first = vault.review(card.new_account(SLACK_ID)).unwrap();
    let second = vault.review(card.new_account(SLACK_ID)).unwrap();
    assert!(second.serial > first.serial);
    assert_eq!(second.reviewed, first.reviewed);
    assert_ne!(first, second);
    assert_eq!(vault.held(), Some(&second));
    vault.press_refuses(&first, card.new_account(SLACK_ID), ReviewRefusal::NoReview);

    // A refused review drops the one before it too.
    let third = vault.review(card.new_account(SLACK_ID)).unwrap();
    assert!(third.serial > second.serial);
    vault.refuses(add(SLACK_ID), ReviewRefusal::EntryMatch);
    assert_eq!(
        vault.press(&third, card.new_account(SLACK_ID)),
        Err(ReviewRefusal::NoReview)
    );
}

#[test]
fn closing_the_review_or_its_owner_leaving_drops_it() {
    let mut vault = Vault::ready(Vec::new(), entries());
    let card = Card::new(SLACK);
    let review = vault.review(card.new_account(SLACK_ID)).unwrap();
    vault.state.drop_personal_review();
    vault.press_refuses(&review, card.new_account(SLACK_ID), ReviewRefusal::NoReview);

    // Another card's opening leaves it; its own drops it.
    let review = vault.review(card.new_account(SLACK_ID)).unwrap();
    vault.state.invalidate_personal_opening(card.opening + 1);
    assert_eq!(vault.held(), Some(&review));
    vault.state.invalidate_personal_opening(card.opening);
    vault.press_refuses(&review, card.new_account(SLACK_ID), ReviewRefusal::NoReview);
}

#[test]
fn another_sign_in_starting_drops_the_review_and_an_open_panel_holds_the_press() {
    let mut vault = Vault::ready(Vec::new(), entries());
    let card = Card::new(SLACK);
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let review = vault.review(card.new_account(SLACK_ID)).unwrap();
    let started = vault.state.start_add(
        KEY_ID,
        false,
        "",
        false,
        Input {
            gate: &mut gate,
            press: Press::Direct,
            now,
        },
    );
    assert!(matches!(
        started,
        Some(Effect::Write {
            kind: WriteKind::Start,
            ..
        })
    ));
    assert!(vault.held().is_none());
    assert_eq!(
        vault.press(&review, card.new_account(SLACK_ID)),
        Err(ReviewRefusal::NoReview)
    );

    // Reviewed while that sign-in's panel is open: the press waits for it.
    let review = vault.review(card.new_account(SLACK_ID)).unwrap();
    assert_eq!(
        vault.press(&review, card.new_account(SLACK_ID)),
        Err(ReviewRefusal::PanelOpen)
    );
    assert!(vault.held().is_none());
    assert_eq!(
        vault.press(&review, card.new_account(SLACK_ID)),
        Err(ReviewRefusal::NoReview)
    );
}

#[test]
fn a_press_with_facts_other_than_the_reviewed_ones_is_refused() {
    let card = Card::new(SLACK);
    let changed: [fn(&mut Card); 6] = [
        |card| card.opening += 1,
        |card| card.field_revision += 1,
        |card| card.need.connect_ref = "another-card".into(),
        |card| card.connector.url = "https://mcp.example.com/other".into(),
        |card| {
            let Some(Described::Known(slack)) = card.described.providers.get_mut(SLACK) else {
                unreachable!()
            };
            slack.connected = true;
        },
        // Fewer permissions, listed so by the connector too.
        |card| {
            card.scopes.pop();
            card.connector = connector(&card.scopes);
        },
    ];
    for change in changed {
        let mut vault = Vault::ready(Vec::new(), entries());
        let review = vault.review(card.new_account(SLACK_ID)).unwrap();
        let mut fresh = Card::new(SLACK);
        change(&mut fresh);
        vault.press_refuses(&review, fresh.new_account(SLACK_ID), ReviewRefusal::Changed);
    }

    // An entry that changed, and is still eligible, is another entry.
    let mut vault = Vault::ready(Vec::new(), entries());
    let review = vault.review(card.new_account(SLACK_ID)).unwrap();
    vault.read_again();
    vault.list(Vec::new());
    vault.catalog(slack_entry_with(|entry| {
        entry["device_option"] = json!(true)
    }));
    vault.press_refuses(&review, card.new_account(SLACK_ID), ReviewRefusal::Changed);

    // A review pressed with another origin's facts.
    let mut vault = Vault::ready(Vec::new(), entries());
    let review = vault.review(add(GOOGLE_ID)).unwrap();
    vault.press_refuses(
        &review,
        Card::new(GOOGLE).new_account(GOOGLE_ID),
        ReviewRefusal::Changed,
    );
}

// Handing a personal sign-in to another card, a start whose panel left
// before the vault answered it, and starting one again.

/// The vault's answer to a start that opened a session to watch.
fn live_reply() -> Value {
    json!({"result":{"mode":"loopback","session":"0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a","url":"https://login.example/start"}})
}

/// The vault's answer to a start in a mode this app doesn't know.
fn unknown_mode_reply() -> Value {
    json!({"result":{"mode":"carrier","session":"0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b"}})
}

fn refused(code: &str) -> Value {
    json!({"result":{"error":{"code":code,"class":"permanent"}}})
}

fn bytes(body: &Value) -> Vec<u8> {
    serde_json::to_vec(body).unwrap()
}

impl Vault {
    /// Reviews and presses `facts`, and returns the start the press sent.
    fn started(&mut self, facts: PersonalFacts<'_>) -> WriteId {
        let review = self.review(facts).unwrap();
        self.press(&review, facts).unwrap();
        match self.sent.last() {
            Some(Effect::Write { id, .. }) => *id,
            _ => unreachable!("a press that sends sends a write"),
        }
    }

    fn answer_start(&mut self, id: WriteId, body: &Value) -> Vec<Effect> {
        self.state.start_reply(id, Ok(&bytes(body)))
    }

    /// Answers the start `id` with a session, and returns its one watch.
    fn live(&mut self, id: WriteId) -> SessionWatch {
        match self.answer_start(id, &live_reply()).as_slice() {
            [Effect::WatchSession(watch)] => watch.clone(),
            _ => panic!("a live start is watched, and nothing else"),
        }
    }

    fn input(gate: &mut Gate, now: Instant) -> Input<'_> {
        Input {
            gate,
            press: Press::Direct,
            now,
        }
    }

    fn close_panel(&mut self) -> Option<Effect> {
        let now = self.now;
        self.state
            .close(Close::Panel, Self::input(&mut self.gate, now))
    }

    fn plain_connect(&mut self, need: &Need) -> Option<Effect> {
        let now = self.now;
        self.state.start_connect(
            need,
            "Slack",
            ConnectMethod::SignIn,
            Self::input(&mut self.gate, now),
        )
    }

    fn start_panel_again(&mut self, id: WriteId) -> Option<Effect> {
        let now = self.now;
        self.state.start_again(id, Self::input(&mut self.gate, now))
    }

    fn detached(&self) -> Option<WriteId> {
        self.state.sessions.detached
    }

    /// The list's next read is refused in a way this app can't act on, so
    /// the state stops trusting the list until two good reads.
    fn enter_unrecognised(&mut self) {
        let effect = self.state.reread_list();
        self.keep(vec![effect]);
        self.answer(ReadKind::List, refused("not_found"));
        assert!(self.state.unrecognised());
    }
}

/// A named step that takes a started personal sign-in's panel to one phase.
type Phase = (&'static str, fn(&mut Vault, WriteId));

/// A write id the state never issued, on the current link.
fn unrelated(id: WriteId) -> WriteId {
    WriteId {
        generation: id.generation,
        serial: id.serial + 100,
    }
}

/// The card that replaces `card`: an equal need, under its own opening.
fn successor(card: &Card) -> Card {
    let mut next = Card::new(&card.need.provider);
    next.opening = card.opening + 1;
    assert_eq!(next.need, card.need);
    next
}

#[test]
fn invalidating_an_opening_detaches_its_panel_in_every_phase_and_sends_nothing() {
    let phases: [Phase; 5] = [
        ("starting", |_, _| {}),
        ("live", |vault, id| {
            vault.live(id);
        }),
        ("unknown mode", |vault, id| {
            assert!(vault.answer_start(id, &unknown_mode_reply()).is_empty());
        }),
        ("refused start", |vault, id| {
            assert!(
                vault
                    .answer_start(id, &refused("invalid_params"))
                    .is_empty()
            );
        }),
        ("failed sign-in", |vault, id| {
            let watch = vault.live(id);
            vault.state.session_reply(
                &watch,
                Ok(&bytes(&json!({"event":"failed","reason":"scope_not_granted","missing_scopes":["files:read"]}))),
            );
        }),
    ];
    for (phase, enter) in phases {
        let mut vault = Vault::ready(Vec::new(), entries());
        let card = Card::new(SLACK);
        let id = vault.started(card.new_account(SLACK_ID));
        enter(&mut vault, id);
        let in_phase = vault.state.panel().unwrap().phase().clone();
        assert_eq!(
            in_phase == PanelPhase::Starting,
            phase == "starting",
            "{phase}"
        );
        // A review the same card holds goes with its panel.
        let review = vault.review(card.new_account(SLACK_ID)).unwrap();

        // Another opening's handoff leaves both.
        vault.state.invalidate_personal_opening(card.opening + 1);
        assert_eq!(vault.held(), Some(&review), "{phase}");
        assert_eq!(vault.state.panel().map(Panel::id), Some(id), "{phase}");

        vault.state.invalidate_personal_opening(card.opening);
        assert!(vault.held().is_none(), "{phase}");
        assert!(vault.state.panel().is_none(), "{phase}");
        assert_eq!(vault.sent.len(), 1, "{phase}: nothing more is sent");
        assert!(vault.state.sessions.cancelled.is_empty(), "{phase}");

        // Only an unanswered start holds the next press.
        let next = successor(&card);
        let review = vault.review(next.new_account(SLACK_ID)).unwrap();
        if phase == "starting" {
            assert_eq!(vault.detached(), Some(id));
            vault.press_refuses(
                &review,
                next.new_account(SLACK_ID),
                ReviewRefusal::StartOutstanding,
            );
        } else {
            assert_eq!(vault.detached(), None, "{phase}");
            vault.press(&review, next.new_account(SLACK_ID)).unwrap();
            assert_eq!(vault.state.panel().unwrap().opening(), Some(next.opening));
        }
    }
}

#[test]
fn a_successor_before_the_first_reply_waits_for_the_original_answer() {
    let mut vault = Vault::ready(Vec::new(), entries());
    let card = Card::new(SLACK);
    let original = vault.started(card.new_account(SLACK_ID));
    vault.state.invalidate_personal_opening(card.opening);
    assert!(vault.state.panel().is_none());

    // The card with an equal need may review, but not press.
    assert!(vault.state.personal_start_pending());
    let next = successor(&card);
    let review = vault.review(next.new_account(SLACK_ID)).unwrap();
    vault.press_refuses(
        &review,
        next.new_account(SLACK_ID),
        ReviewRefusal::StartOutstanding,
    );
    // Handing either opening off again doesn't release it.
    vault.state.invalidate_personal_opening(card.opening);
    vault.state.invalidate_personal_opening(next.opening);
    assert_eq!(vault.detached(), Some(original));
    let review = vault.review(next.new_account(SLACK_ID)).unwrap();
    vault.press_refuses(
        &review,
        next.new_account(SLACK_ID),
        ReviewRefusal::StartOutstanding,
    );

    // The original answer opens nothing and leaves the successor's review.
    let review = vault.review(next.new_account(SLACK_ID)).unwrap();
    assert!(vault.answer_start(original, &live_reply()).is_empty());
    assert!(!vault.state.personal_start_pending());
    assert!(vault.state.panel().is_none());
    assert_eq!(vault.held(), Some(&review));
    assert_eq!(vault.detached(), None);

    // A fresh review and press now start the successor's own sign-in.
    let started = vault.started(next.new_account(SLACK_ID));
    assert_eq!(vault.sent.len(), 2);
    assert!(vault.answer_start(original, &live_reply()).is_empty());
    let panel = vault.state.panel().unwrap();
    assert_eq!(
        (panel.id(), panel.opening(), panel.phase()),
        (started, Some(next.opening), &PanelPhase::Starting)
    );
    vault.live(started);
}

#[test]
fn a_successor_after_the_first_reply_is_untouched_by_the_old_session() {
    let mut vault = Vault::ready(Vec::new(), entries());
    let card = Card::new(SLACK);
    let original = vault.started(card.new_account(SLACK_ID));
    let old_watch = vault.live(original);
    vault.state.invalidate_personal_opening(card.opening);
    assert!(vault.state.panel().is_none());
    assert_eq!(vault.detached(), None);

    let next = successor(&card);
    let started = vault.started(next.new_account(SLACK_ID));
    let new_watch = vault.live(started);
    // The old session's ending, its watch closing and its start answered
    // again reach nothing.
    vault.state.session_reply(
        &old_watch,
        Ok(&bytes(&json!({"event":"done","id":SLACK_ID,"identity":{"account_id":"synthetic-team:synthetic-user"},"notes":[]}))),
    );
    vault.state.session_watch_ended(&old_watch);
    assert!(vault.answer_start(original, &live_reply()).is_empty());
    let panel = vault.state.panel().unwrap();
    assert_eq!(
        (panel.id(), panel.phase()),
        (started, &PanelPhase::Live(Mode::Loopback))
    );
    assert!(vault.state.done.is_empty());
    assert_eq!(vault.sent.len(), 2);
    // The successor's own watch still ends it.
    vault.state.session_reply(
        &new_watch,
        Ok(&bytes(&json!({"event":"done","id":SLACK_ID,"identity":{"account_id":"synthetic-team:synthetic-user"},"notes":[]}))),
    );
    assert!(vault.state.panel().is_none());
}

#[test]
fn invalidating_forgets_only_that_openings_cancels() {
    let mut vault = Vault::ready(Vec::new(), entries());
    let card = Card::new(SLACK);
    // A plain card sign-in, cancelled while live.
    let plain = match vault.plain_connect(&card.need) {
        Some(Effect::Write { id, .. }) => id,
        _ => panic!("a plain card sign-in starts"),
    };
    vault.live(plain);
    let Some(Effect::Write {
        id: plain_cancel, ..
    }) = vault.close_panel()
    else {
        panic!("a live session is cancelled");
    };
    // A personal add, cancelled while live.
    let personal = vault.started(add(GOOGLE_ID));
    vault.live(personal);
    let Some(Effect::Write {
        id: personal_cancel,
        ..
    }) = vault.close_panel()
    else {
        panic!("a live session is cancelled");
    };
    assert_eq!(vault.state.sessions.cancelled.len(), 2);

    vault
        .state
        .invalidate_personal_opening(add(GOOGLE_ID).opening);
    assert_eq!(vault.state.sessions.cancelled.len(), 1);
    assert_eq!(vault.sent.len(), 1, "invalidating sends nothing");

    // The new owner's sign-in.
    let mut next = add(GOOGLE_ID);
    next.opening += 1;
    let started = vault.started(next);
    // A refusal that would show a notice and read the list again shows
    // nothing for the forgotten cancel.
    let refusal = bytes(&refused("not_found"));
    assert!(
        vault
            .state
            .cancel_reply(personal_cancel, Ok(&refusal))
            .is_none()
    );
    assert_eq!(vault.state.list_notice(), None);
    assert_eq!(vault.state.panel().map(Panel::id), Some(started));
    // The plain one's cancel is still answered.
    assert!(matches!(
        vault.state.cancel_reply(plain_cancel, Ok(&refusal)),
        Some(Effect::Read(_))
    ));
    assert_eq!(vault.state.panel().map(Panel::id), Some(started));
}

#[test]
fn closing_an_unanswered_personal_start_holds_only_personal_presses() {
    let mut vault = Vault::ready(Vec::new(), entries());
    let card = Card::new(SLACK);
    let original = vault.started(card.new_account(SLACK_ID));
    assert!(
        vault.close_panel().is_none(),
        "no session yet, so no cancel"
    );
    assert!(vault.state.panel().is_none());
    assert_eq!(vault.detached(), Some(original));
    let review = vault.review(card.new_account(SLACK_ID)).unwrap();
    vault.press_refuses(
        &review,
        card.new_account(SLACK_ID),
        ReviewRefusal::StartOutstanding,
    );

    // A plain start goes ahead, and its answer releases nothing.
    let now = vault.now;
    let plain =
        match vault
            .state
            .start_add(KEY_ID, false, "", false, Vault::input(&mut vault.gate, now))
        {
            Some(Effect::Write { id, .. }) => id,
            _ => panic!("a plain add starts"),
        };
    vault.live(plain);
    vault.close_panel();
    assert!(
        vault
            .answer_start(unrelated(original), &live_reply())
            .is_empty()
    );
    assert_eq!(vault.detached(), Some(original));
    let review = vault.review(card.new_account(SLACK_ID)).unwrap();
    vault.press_refuses(
        &review,
        card.new_account(SLACK_ID),
        ReviewRefusal::StartOutstanding,
    );

    // Its own answer opens nothing, watches nothing and cancels nothing.
    assert!(vault.answer_start(original, &live_reply()).is_empty());
    assert!(vault.state.panel().is_none());
    assert_eq!(vault.detached(), None);
    vault.started(card.new_account(SLACK_ID));
}

#[test]
fn a_detached_start_is_released_by_its_answer_even_while_unrecognised() {
    let card = Card::new(SLACK);
    // Detached by a handoff, then the list becomes unrecognised.
    let mut vault = Vault::ready(Vec::new(), entries());
    let original = vault.started(card.new_account(SLACK_ID));
    vault.state.invalidate_personal_opening(card.opening);
    vault.enter_unrecognised();
    assert!(
        vault
            .answer_start(unrelated(original), &live_reply())
            .is_empty()
    );
    assert_eq!(vault.detached(), Some(original));
    assert!(vault.answer_start(original, &live_reply()).is_empty());
    assert_eq!(vault.detached(), None);
    assert!(vault.state.panel().is_none());
    vault.read_again();
    vault.list(Vec::new());
    vault.catalog(entries());
    assert!(!vault.state.unrecognised());
    vault.started(card.new_account(SLACK_ID));

    // Retired by the list becoming unrecognised while it waits.
    let mut vault = Vault::ready(Vec::new(), entries());
    let original = vault.started(card.new_account(SLACK_ID));
    vault.enter_unrecognised();
    assert!(vault.state.panel().is_none());
    assert_eq!(vault.detached(), Some(original));
    vault.read_again();
    vault.list(Vec::new());
    vault.catalog(entries());
    let review = vault.review(card.new_account(SLACK_ID)).unwrap();
    vault.press_refuses(
        &review,
        card.new_account(SLACK_ID),
        ReviewRefusal::StartOutstanding,
    );
    assert!(vault.answer_start(original, &live_reply()).is_empty());
    vault.started(card.new_account(SLACK_ID));
}

#[test]
fn a_detached_start_is_forgotten_when_its_link_or_page_goes() {
    let card = Card::new(SLACK);
    let mut vault = Vault::ready(Vec::new(), entries());
    vault.started(card.new_account(SLACK_ID));
    vault.close_panel();
    assert!(vault.detached().is_some());
    vault.state.route_lost();
    assert_eq!(vault.detached(), None);
    let effects = vault.state.reconnect();
    vault.keep(effects);
    vault.list(Vec::new());
    vault.catalog(entries());
    vault.started(card.new_account(SLACK_ID));

    let mut vault = Vault::ready(Vec::new(), entries());
    vault.started(card.new_account(SLACK_ID));
    vault.close_panel();
    assert!(vault.detached().is_some());
    let now = vault.now;
    vault
        .state
        .close(Close::Place, Vault::input(&mut vault.gate, now));
    assert_eq!(vault.detached(), None);
    let effects = vault.state.open();
    vault.keep(effects);
    vault.list(Vec::new());
    vault.catalog(entries());
    vault.started(card.new_account(SLACK_ID));
}

#[test]
fn a_personal_sign_in_that_failed_or_ended_unknown_is_never_retried_in_place() {
    let endings: [Phase; 4] = [
        ("refused start", |vault, id| {
            assert!(
                vault
                    .answer_start(id, &refused("invalid_params"))
                    .is_empty()
            );
        }),
        ("unknown mode", |vault, id| {
            assert!(vault.answer_start(id, &unknown_mode_reply()).is_empty());
        }),
        ("missing permission", |vault, id| {
            let watch = vault.live(id);
            vault.state.session_reply(
                &watch,
                Ok(&bytes(&json!({"event":"failed","reason":"scope_not_granted","missing_scopes":["files:read"]}))),
            );
        }),
        ("unknown ending", |vault, id| {
            let watch = vault.live(id);
            vault.state.session_watch_ended(&watch);
        }),
    ];
    for (ending, end) in endings {
        let mut vault = Vault::ready(Vec::new(), entries());
        let mut card = Card::new(SLACK);
        let id = vault.started(card.new_account(SLACK_ID));
        end(&mut vault, id);
        let panel = vault.state.panel().unwrap();
        assert!(
            matches!(
                panel.phase(),
                PanelPhase::Failed { .. } | PanelPhase::UnknownMode
            ),
            "{ending}"
        );
        assert!(!panel.can_retry, "{ending}");
        assert_eq!(panel.start_again_label(), None, "{ending}");

        // Neither its own retry nor a plain sign-in for the same need
        // replaces it, and a new personal press waits for its dismissal.
        assert!(vault.start_panel_again(id).is_none(), "{ending}");
        assert!(vault.plain_connect(&card.need).is_none(), "{ending}");
        let review = vault.review(card.new_account(SLACK_ID)).unwrap();
        assert_eq!(
            vault.press(&review, card.new_account(SLACK_ID)),
            Err(ReviewRefusal::PanelOpen),
            "{ending}"
        );
        assert_eq!(vault.state.panel().map(Panel::id), Some(id), "{ending}");
        assert_eq!(vault.sent.len(), 1, "{ending}");

        // Dismissed, it starts again only from a new review and press,
        // with the app values typed afresh.
        vault.close_panel();
        assert!(vault.state.panel().is_none(), "{ending}");
        assert_eq!(vault.detached(), None, "{ending}");
        card.field_revision += 1;
        let again = vault.started(card.new_account(SLACK_ID));
        assert_ne!(again, id, "{ending}");
        assert_eq!(vault.sent.len(), 2, "{ending}");
    }
}

#[test]
fn a_plain_sign_in_and_a_personal_one_never_retry_as_each_other() {
    let mut vault = Vault::ready(Vec::new(), entries());
    let card = Card::new(SLACK);
    let plain = match vault.plain_connect(&card.need) {
        Some(Effect::Write { id, .. }) => id,
        _ => panic!("a plain card sign-in starts"),
    };
    assert!(
        vault
            .answer_start(plain, &refused("invalid_params"))
            .is_empty()
    );
    assert!(vault.state.panel().unwrap().start_again_label().is_some());
    // A personal press doesn't take the failed plain sign-in's place.
    let review = vault.review(card.new_account(SLACK_ID)).unwrap();
    assert_eq!(
        vault.press(&review, card.new_account(SLACK_ID)),
        Err(ReviewRefusal::PanelOpen)
    );
    assert_eq!(vault.state.panel().map(Panel::id), Some(plain));
    assert!(vault.state.panel().unwrap().opening().is_none());
    assert!(vault.sent.is_empty());
    // The plain one still retries as it always has.
    let Some(Effect::Write {
        id: retried,
        kind: WriteKind::Start,
        body: WriteBody::Plain(_),
    }) = vault.start_panel_again(plain)
    else {
        panic!("a failed plain sign-in starts again");
    };
    assert!(vault.state.panel().unwrap().opening().is_none());
    assert_ne!(retried, plain);
}

/// The plain starts for the own-client Google Workspace and Slack entries
/// and accounts, as the app sent them before personal sign-ins existed.
/// A personal sign-in must not change them.
const PLAIN_STARTS: [(&str, &str); 6] = [
    (
        "add oauth:google-workspace",
        r#"{"method":"login.start","params":{"provider":"google-workspace","id":"oauth:google-workspace","replace":false}}"#,
    ),
    (
        "add oauth:slack",
        r#"{"method":"login.start","params":{"provider":"slack","id":"oauth:slack","replace":false}}"#,
    ),
    (
        "connect google-workspace",
        r#"{"method":"login.start","params":{"provider":"google-workspace"}}"#,
    ),
    (
        "connect slack",
        r#"{"method":"login.start","params":{"provider":"slack"}}"#,
    ),
    (
        "row oauth:google-workspace:own-client-start",
        r#"{"method":"login.start","params":{"id":"oauth:google-workspace:own-client-start","replace":true}}"#,
    ),
    (
        "row oauth:slack:own-client-start",
        r#"{"method":"login.start","params":{"id":"oauth:slack:own-client-start","replace":true}}"#,
    ),
];

#[test]
fn plain_starts_for_own_client_entries_are_byte_identical() {
    // The own-client entries exactly as the vault publishes them
    // (`fixtures/login-providers-own-client-v1`).
    let catalog = vec![
        json!({"account_id":"none","client":"own","device_option":false,"display_name":"Google Workspace","id":GOOGLE_ID,"mode":"browser","provider":GOOGLE}),
        json!({"account_id":"none","client":"own","device_option":false,"display_name":"Slack","id":SLACK_ID,"mode":"browser","provider":SLACK}),
    ];
    let rows = vec![
        account(GOOGLE_LABELLED, GOOGLE),
        account(SLACK_LABELLED, SLACK),
    ];
    for (case, expected) in PLAIN_STARTS {
        let mut vault = Vault::ready(rows.clone(), catalog.clone());
        let now = vault.now;
        let input = Vault::input(&mut vault.gate, now);
        let (how, what) = case.split_once(' ').unwrap();
        let effect = match how {
            "add" => vault.state.start_add(what, false, "", false, input),
            "connect" => {
                let need = Need {
                    provider: what.into(),
                    connect_ref: "card-reference".into(),
                    resource: None,
                };
                vault
                    .state
                    .start_connect(&need, "Card", ConnectMethod::SignIn, input)
            }
            _ => {
                assert!(vault.state.open_row(what));
                let key = vault.state.row_key(what).unwrap();
                vault.state.start_row(&key, RowAction::SignInAgain, input)
            }
        };
        let Some(Effect::Write {
            kind: WriteKind::Start,
            body: WriteBody::Plain((_, _, body)),
            ..
        }) = effect
        else {
            panic!("{case}: one plain start");
        };
        assert_eq!(String::from_utf8(body).unwrap(), expected, "{case}");
    }
}

#[test]
fn a_server_start_operation_never_carries_the_display_title() {
    let address = "https://mcp.airtable.example.com/mcp";
    let need = Need {
        provider: server::PROVIDER.into(),
        connect_ref: "card-reference".into(),
        resource: Some(address.into()),
    };
    let form = Form::Connect {
        need,
        how: Connecting::Server {
            resource: address.into(),
            id: "oauth:mcp:mcp.airtable.example.com-01234567".into(),
        },
    };
    let first = form.operation(None, "Airtable");
    assert_eq!(
        first,
        form.operation(None, "Another plugin with this title")
    );
    assert!(!first.choice.contains("Airtable"));
    assert_eq!(
        first,
        Operation {
            kind: "login.start",
            target: framed(server::PROVIDER, address),
            choice: crate::connect::SIGN_IN.into(),
        }
    );
    let retry = form.operation(Some(words::TRY_AGAIN), "Airtable");
    assert_eq!(retry.choice, words::TRY_AGAIN);
    assert_eq!(retry.target, first.target);
}
