//! The rows' rules, drawn from the pinned samples: the vault's describe
//! answers, Basal's served flow card carrying connect statements, the
//! Catalog's review with needs, and the Sign-ins & keys state run as the
//! window runs it.

use std::time::Instant;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};

use super::test_data::flow_card;
use super::*;
use crate::gate::{Gate, Press};
use crate::sign_ins::state::{
    ConnectMethod, Effect, Input, InventoryWatch, Read, ReadKind, SessionWatch, WriteBody, WriteId,
};

fn describe_sample(case: &str) -> Value {
    let samples: Value =
        serde_json::from_slice(fixture_bytes!("connect-flow-v1/connect-describe.json")).unwrap();
    samples["cases"][case]["body"].clone()
}

/// The recorded desktop answer, with browser sign-ins added for Notion and
/// Linear in the recorded shape of a known provider.
fn described(notion_connected: bool, linear_connected: bool, store_connected: bool) -> Vec<u8> {
    let mut body = describe_sample("desktop_disconnected");
    let providers = &mut body["result"]["providers"];
    providers["appstoreconnect"]["connected"] = json!(store_connected);
    providers["notion"] =
        json!({"connected": notion_connected, "display_name": "Notion", "mode": "browser"});
    providers["linear"] =
        json!({"connected": linear_connected, "display_name": "Linear", "mode": "browser"});
    serde_json::to_vec(&body).unwrap()
}

const REF: &str = "install-card:01";

fn needs(providers: &[&str]) -> Vec<Need> {
    providers
        .iter()
        .map(|provider| Need {
            provider: (*provider).into(),
            connect_ref: REF.into(),
            resource: None,
        })
        .collect()
}

/// The Sign-ins & keys state, open and connected, as the window runs it for
/// an open card.
struct Vaulted {
    vault: Vault,
    reads: Vec<Read>,
    writes: Vec<(WriteId, Value)>,
    sessions: Vec<SessionWatch>,
    watch: Option<InventoryWatch>,
    listed: bool,
    pages: usize,
    gate: Gate,
    now: Instant,
}

impl Vaulted {
    fn new() -> Self {
        let now = Instant::now();
        let mut vaulted = Self {
            vault: Vault::default(),
            reads: Vec::new(),
            writes: Vec::new(),
            sessions: Vec::new(),
            watch: None,
            listed: false,
            pages: 0,
            gate: Gate::settled(now),
            now,
        };
        let mut effects = vaulted.vault.open();
        effects.extend(vaulted.vault.reconnect());
        vaulted.take(effects);
        vaulted
    }

    fn take(&mut self, effects: impl IntoIterator<Item = Effect>) {
        for effect in effects {
            match effect {
                Effect::Read(read) => self.reads.push(read),
                Effect::Write { id, body, .. } => {
                    let bytes = match body {
                        WriteBody::Plain((_, _, body)) => body,
                        WriteBody::Secret((_, _, body)) => body.as_ref().to_vec(),
                        WriteBody::Key((_, _, body)) => body.as_ref().to_vec(),
                    };
                    self.writes
                        .push((id, serde_json::from_slice(&bytes).unwrap()));
                }
                Effect::WatchSession(watch) => self.sessions.push(watch),
                Effect::OpenPage(_) => self.pages += 1,
                Effect::WatchInventory(watch) => self.watch = Some(watch),
                Effect::AtHome { .. } | Effect::CopyText(_) => {}
            }
        }
    }

    fn reply(&mut self, kind: ReadKind, value: Value) {
        let read = self
            .reads
            .iter()
            .rev()
            .find(|read| read.kind == kind)
            .unwrap()
            .clone();
        let effects = self
            .vault
            .read_reply(&read, Ok(&serde_json::to_vec(&value).unwrap()));
        self.take(effects);
    }

    /// The vault's list, as read first or again after the watch reported
    /// a change.
    fn list(&mut self, rows: Vec<Value>) {
        if self.listed {
            let effect = self.vault.inventory_notice(
                self.watch.unwrap(),
                br#"{"kind":"changed","epoch":"one","seq":1,"version":"1"}"#,
            );
            self.take(effect);
        }
        self.listed = true;
        self.reply(ReadKind::List, json!({"result": {"rows": rows}}));
    }

    fn providers(&mut self, providers: Vec<Value>) {
        self.reply(
            ReadKind::Providers,
            json!({"result": {"providers": providers}}),
        );
    }

    fn sign_in(&mut self, provider: &str, name: &str) -> WriteId {
        let now = self.now;
        let effect = self.vault.start_connect(
            &under(provider, REF)[0],
            name,
            ConnectMethod::SignIn,
            Input {
                gate: &mut self.gate,
                press: Press::Direct,
                now,
            },
        );
        self.take(effect);
        self.writes.last().unwrap().0
    }

    fn started(&mut self, id: WriteId, session: Value) {
        let effects = self.vault.start_reply(
            id,
            Ok(&serde_json::to_vec(&json!({"result": session})).unwrap()),
        );
        self.take(effects);
    }

    fn event(&mut self, event: Value) {
        let watch = self.sessions.last().unwrap().clone();
        self.vault
            .session_reply(&watch, Ok(&serde_json::to_vec(&event).unwrap()));
    }
}

fn account(id: &str, provider: &str, identity: &str) -> Value {
    json!({"id": id, "incarnation": "one", "kind": "account", "name": id,
           "provider": provider, "identity": identity,
           "status": {"state": "ok"}, "setup": [], "permissions": []})
}

fn token_key(id: &str) -> Value {
    let samples: Value =
        serde_json::from_slice(fixture_bytes!("token-key-v1/desktop-key.json")).unwrap();
    let mut row = samples["connectors.list_row"].clone();
    row["id"] = json!(id);
    row
}

fn answered(providers: &[&str], body: &[u8]) -> Describe {
    let mut describe = Describe::default();
    let read = describe.want(&needs(providers), 0, true).unwrap();
    assert!(describe.reply(read.id, Ok(body)));
    describe
}

fn shown(row: &Row) -> (&str, Option<&str>, &End) {
    (row.name.as_str(), row.line.as_deref(), &row.end)
}

/// `Describe` hands key forms the address from `connect.describe` and the
/// service's name, and nothing once the answer is forgotten or failed.
#[test]
fn a_describe_answer_gives_the_key_page_only_where_it_has_a_safe_address() {
    let mut body = describe_sample("desktop_disconnected");
    body["result"]["providers"]["openai"]["key_url"] =
        json!("https://openai-keys.example/api-keys");
    body["result"]["providers"]["appstoreconnect"]["key_url"] = json!("http://store.example/key");
    let body = serde_json::to_vec(&body).unwrap();
    let mut describe = answered(&["openai", "appstoreconnect"], &body);
    assert_eq!(
        describe.key_page("openai"),
        Some(("https://openai-keys.example/api-keys", "OpenAI (API Key)"))
    );
    assert_eq!(describe.key_page("appstoreconnect"), None);
    assert_eq!(describe.key_page("nobody"), None);
    describe.forget();
    assert_eq!(describe.key_page("openai"), None);
}

#[test]
fn a_flow_card_needs_each_provider_and_reference_its_connect_statements_name() {
    let card = flow_card(
        &[
            ("appstoreconnect", REF),
            ("notion", REF),
            ("notion", REF),
            ("linear", "other"),
        ],
        1_700_000_000_000,
    );
    assert_eq!(
        card_needs(&card),
        [
            Need {
                provider: "appstoreconnect".into(),
                connect_ref: REF.into(),
                resource: None,
            },
            Need {
                provider: "notion".into(),
                connect_ref: REF.into(),
                resource: None,
            },
            Need {
                provider: "linear".into(),
                connect_ref: "other".into(),
                resource: None,
            },
        ]
    );
    // Basal's card for a flow with no vault request names none.
    let served: Value = serde_json::from_slice(fixture_bytes!(
        "basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json"
    ))
    .unwrap();
    assert!(card_needs(&crate::wire::consent::card(&served).unwrap()).is_empty());
}

/// A credential statement names a stored key: it shows as a request line,
/// never as a row.
#[test]
fn a_stored_key_statement_is_not_a_need() {
    let pinned: Value = serde_json::from_slice(fixture_bytes!(
        "secret-flow-credential-v1/secret-flow-credential-v1.json"
    ))
    .unwrap();
    let bytes = |case: &str| -> Vec<u8> {
        let hex = pinned["vectors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["case"] == case)
            .unwrap()["statement_jcs_hex"]
            .as_str()
            .unwrap()
            .to_owned();
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect()
    };
    let mut card = serde_json::from_slice::<Value>(fixture_bytes!(
        "basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json"
    ))
    .unwrap()["result"]
        .clone();
    let statement: Value = serde_json::from_slice(&bytes("cred")).unwrap();
    card["flowInstall"]["flow_identity"] = statement["flow"].clone();
    card["flowInstall"]["secrets"] = json!([
        {"request_id": "01HF7YAT000000000000000001", "statement_b64url": URL_SAFE_NO_PAD.encode(bytes("cred"))},
        {"request_id": "01HF7YAT000000000000000002", "statement_b64url": URL_SAFE_NO_PAD.encode(bytes("connect"))},
    ]);
    card["expiresAtMs"] = statement["request_expires_at_ms"].clone();
    let card = crate::wire::consent::card(&card).unwrap();
    assert!(matches!(
        card.vault,
        Some(Ok(crate::wire::vault_cards::VaultCard::FlowSecrets { .. }))
    ));
    assert_eq!(
        card_needs(&card),
        [Need {
            provider: "appstoreconnect".into(),
            connect_ref: "card:crash.1".into(),
            resource: None,
        }]
    );
}

/// A checked server review. The multi-service cases below vary its needs;
/// the recorded review itself has one server and one reference.
fn server_review() -> crate::wire::projects::review::Review {
    use crate::wire::projects::review::{Reply, review_reply};
    let records: Vec<Value> =
        serde_json::from_str(fixture!("catalog-review-v2/sections.json")).unwrap();
    let record = records
        .iter()
        .find(|row| row["case"] == "app-plugin-from-server")
        .unwrap();
    let reply = record["reply_bytes"].as_str().unwrap().as_bytes().to_vec();
    let Reply::Read(review) = review_reply(crate::wire::Op::CatalogReviewPrepare, Ok(reply)) else {
        panic!("the recorded server review must decode");
    };
    assert_eq!(review.needs.len(), 1);
    review
}

#[test]
fn a_reviews_needs_are_one_per_provider_and_reference() {
    let review = server_review();
    let reference = "00000000000000000000000000000001";
    let need = |provider: &str, consumer: &str| crate::wire::projects::review::Need {
        provider: provider.into(),
        consumer: consumer.into(),
        connect_ref: reference.to_owned().try_into().unwrap(),
        resource: None,
        ..review.needs[0].clone()
    };
    let rows = review_needs(&[
        need("google", "prefrontal"),
        need("google", "zeta"),
        need("notion", "zeta"),
    ]);
    assert_eq!(
        rows,
        [
            Need {
                provider: "google".into(),
                connect_ref: reference.into(),
                resource: None,
            },
            Need {
                provider: "notion".into(),
                connect_ref: reference.into(),
                resource: None,
            },
        ]
    );
}

#[test]
fn the_vault_is_asked_again_only_when_the_needs_or_the_list_change() {
    let mut describe = Describe::default();
    assert!(describe.want(&[], 0, true).is_none(), "nothing needed");
    let wanted = needs(&["openai", "appstoreconnect", "openai"]);
    assert!(describe.want(&wanted, 0, false).is_none(), "no connection");
    let first = describe.want(&wanted, 0, true).unwrap();
    let (_, _, body) = &first.request;
    assert_eq!(
        serde_json::from_slice::<Value>(body).unwrap(),
        json!({"method": "connect.describe", "params": {"providers": ["appstoreconnect", "openai"]}})
    );
    assert!(
        describe.want(&wanted, 0, true).is_none(),
        "the same ask is out"
    );
    // The Sign-ins & keys watch reported a change: ask again; the first
    // answer, arriving late, changes nothing.
    let second = describe
        .want(&wanted, 1, true)
        .expect("the vault is asked again after the watch's report");
    let body = serde_json::to_vec(&describe_sample("desktop_connected")).unwrap();
    assert!(!describe.reply(first.id, Ok(&body)));
    let vault = Vaulted::new().vault;
    assert!(section(&wanted, &describe, &vault).rows.is_empty());
    assert!(describe.reply(second.id, Ok(&body)));
    assert_eq!(section(&wanted, &describe, &vault).rows.len(), 3);
    // A card naming a provider the answer doesn't cover shows no rows until
    // the vault answers for it too.
    let more = needs(&["openai", "notion"]);
    assert!(section(&more, &describe, &vault).rows.is_empty());
    assert!(describe.want(&more, 1, true).is_some());
    describe.forget();
    assert!(section(&wanted, &describe, &vault).rows.is_empty());
}

/// The keyed answer a sign-in is checked against is the one the rows are
/// drawn from: given only for needs it was asked about, never for others,
/// and never once it failed or was forgotten.
#[test]
fn the_keyed_answer_is_given_only_for_the_needs_it_covers() {
    let mut describe = Describe::default();
    let wanted = needs(&["openai", "appstoreconnect"]);
    let read = describe.want(&wanted, 0, true).unwrap();
    assert!(describe.answer(&wanted).is_none(), "nothing answered yet");
    let body = serde_json::to_vec(&describe_sample("desktop_connected")).unwrap();
    assert!(describe.reply(read.id, Ok(&body)));
    let answer = describe
        .answer(&wanted)
        .expect("the answer covers its needs");
    assert!(answer.providers.contains_key("openai"));
    assert!(
        describe.answer(&needs(&["openai"])).is_some(),
        "a part of them"
    );
    // An answer for other needs is stale for these, even though it names
    // one of their providers.
    assert!(describe.answer(&needs(&["openai", "notion"])).is_none());
    let read = describe.want(&wanted, 1, true).unwrap();
    let refused = serde_json::to_vec(&describe_sample("phone_unregistered")).unwrap();
    describe.reply(read.id, Ok(&refused));
    assert!(describe.answer(&wanted).is_none(), "a failed read");
    describe.forget();
    assert!(describe.answer(&wanted).is_none(), "forgotten");
}

/// Before the vault answers, the section shows its caption and note alone;
/// when it can't be asked, a line says so, and there are still no rows.
#[test]
fn no_rows_before_the_answer_and_a_line_when_the_vault_cant_be_asked() {
    let vault = Vaulted::new().vault;
    let wanted = needs(&["appstoreconnect"]);
    let mut describe = Describe::default();
    let read = describe.want(&wanted, 0, true).unwrap();
    assert_eq!(
        section(&wanted, &describe, &vault),
        Section {
            rows: Vec::new(),
            unchecked: false
        }
    );
    let error = CallError::Module(
        serde_json::from_value(json!({
            "code": "operator_carrier_required",
            "message": "This operation needs the Alfonso desktop app on a route the daemon trusts.",
        }))
        .unwrap(),
    );
    describe.reply(read.id, Err(&error));
    assert_eq!(
        section(&wanted, &describe, &vault),
        Section {
            rows: Vec::new(),
            unchecked: true
        }
    );
    let read = describe.want(&wanted, 1, true).unwrap();
    let refused = serde_json::to_vec(&describe_sample("phone_unregistered")).unwrap();
    describe.reply(read.id, Ok(&refused));
    assert!(section(&wanted, &describe, &vault).unchecked);
}

/// Nothing connected yet: a key to add, a sign-in to make, and
/// a sign-in already made, named by its account.
#[test]
fn rows_at_rest_offer_what_each_provider_needs() {
    let mut vaulted = Vaulted::new();
    vaulted.list(vec![account("oauth:linear", "linear", "ada@example.com")]);
    let wanted = needs(&["appstoreconnect", "notion", "linear", "cursor"]);
    let describe = answered(
        &["appstoreconnect", "notion", "linear", "cursor"],
        &described(false, true, false),
    );
    let section = section(&wanted, &describe, &vaulted.vault);
    assert!(!section.unchecked);
    let rows: Vec<_> = section.rows.iter().map(shown).collect();
    let End::AddKey { fields, media } = rows[0].2 else {
        panic!("App Store Connect takes a key");
    };
    assert!(!media, "no catalog read, no question");
    assert_eq!(
        fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["issuer_id", "key_id", "private_key"]
    );
    assert_eq!(
        (rows[0].0, rows[0].1),
        ("App Store Connect", Some(NEEDS_KEY))
    );
    assert_eq!(rows[1], ("Notion", Some(NEEDS_SIGN_IN), &End::SignIn));
    assert_eq!(
        rows[2],
        (
            "Linear",
            Some("Signed in as ada@example.com"),
            &End::Connected
        )
    );
    // A provider the vault doesn't know shows its id and no button.
    assert_eq!(rows[3], ("cursor", Some(CANT_CONNECT), &End::Nothing));
    assert_eq!(
        section
            .rows
            .iter()
            .map(|r| r.initial.as_str())
            .collect::<Vec<_>>(),
        ["A", "N", "L", "C"]
    );
}

/// The note about approving before connecting stands only while a row waits
/// to be connected: not with nothing under the caption, and not once every
/// service is connected.
#[test]
fn the_note_stands_only_while_something_waits_to_be_connected() {
    let mut vaulted = Vaulted::new();
    vaulted.list(vec![]);
    let note = |providers: &[&str], described: &[u8]| {
        let describe = answered(providers, described);
        section(&needs(providers), &describe, &vaulted.vault).note()
    };
    assert!(note(&["notion", "linear"], &described(false, true, false)));
    assert!(!note(&["notion", "linear"], &described(true, true, false)));
    // A service this app can't connect still waits.
    assert!(note(&["cursor"], &described(true, true, false)));
    let nothing = Section {
        rows: Vec::new(),
        unchecked: true,
    };
    assert!(!nothing.note());
}

/// The plugins a review needs a service for give it its picture. A flow that
/// needs the same service gives none, and neither does another service's
/// plugin.
#[test]
fn only_the_plugins_that_need_a_service_give_it_a_picture() {
    let mut review = server_review();
    let need = review_needs(&review.needs).remove(0);
    let plugin = review.needs[0].package.clone();
    assert_eq!(service_plugins(&review, &need), [plugin.as_str()]);
    let other = Need {
        connect_ref: "another".into(),
        ..need.clone()
    };
    assert!(service_plugins(&review, &other).is_empty());
    review.packages[0].kind = "flow".into();
    assert!(service_plugins(&review, &need).is_empty());
    assert_eq!(
        provider_plugin("slack").as_deref(),
        Some("@cortexkit/plugin-slack")
    );
    assert_eq!(provider_plugin(crate::wire::login::server::PROVIDER), None);
}

/// A provider whose single key the vault's own step takes offers Add key
/// with no fields of the card's own.
#[test]
fn a_single_key_provider_adds_its_key_through_the_vaults_own_step() {
    let mut vaulted = Vaulted::new();
    let wanted = needs(&["openai"]);
    let describe = answered(
        &["openai"],
        &serde_json::to_vec(&describe_sample("desktop_disconnected")).unwrap(),
    );
    assert_eq!(
        section(&wanted, &describe, &vaulted.vault).rows[0].end,
        End::Nothing
    );
    let effect = vaulted.vault.start_connect(
        &under("openai", REF)[0],
        "OpenAI (API Key)",
        ConnectMethod::AddKey { media: None },
        Input {
            gate: &mut vaulted.gate,
            press: Press::Direct,
            now: vaulted.now,
        },
    );
    assert!(effect.is_none(), "never fall back to a browser login");
    vaulted.reply(ReadKind::Providers, safety_catalog("automatic"));
    let rows = section(&wanted, &describe, &vaulted.vault).rows;
    assert_eq!(
        shown(&rows[0]),
        (
            "OpenAI (API Key)",
            Some(NEEDS_KEY),
            &End::AddKey {
                fields: Vec::new(),
                media: false
            }
        )
    );
}

/// The fields come from the Sign-ins & keys list's entry for the provider
/// when it is read, as `key.create` takes them.
#[test]
fn the_key_forms_fields_are_the_listed_ones() {
    let mut vaulted = Vaulted::new();
    let samples: Value =
        serde_json::from_slice(fixture_bytes!("token-key-v1/desktop-key.json")).unwrap();
    let mut entry = samples["login.providers_row"].clone();
    entry["fields"].as_array_mut().unwrap().truncate(2);
    vaulted.providers(vec![entry]);
    let describe = answered(&["appstoreconnect"], &described(false, false, false));
    let rows = section(&needs(&["appstoreconnect"]), &describe, &vaulted.vault).rows;
    let End::AddKey { fields, .. } = &rows[0].end else {
        panic!("a key");
    };
    assert_eq!(fields.len(), 2);
}

/// Signing in: the row waits on the browser until the vault's
/// list says the provider is connected.
#[test]
fn a_sign_in_the_row_started_waits_on_the_browser() {
    let mut vaulted = Vaulted::new();
    vaulted.list(vec![account("oauth:linear", "linear", "ada@example.com")]);
    let wanted = needs(&["appstoreconnect", "notion", "linear"]);
    let describe = answered(
        &["appstoreconnect", "notion", "linear"],
        &described(false, true, false),
    );
    let start = vaulted.sign_in("notion", "Notion");
    assert_eq!(
        vaulted.writes.last().unwrap().1,
        json!({"method": "login.start", "params": {"provider": "notion"}})
    );
    assert_eq!(
        vaulted.vault.panel().unwrap().connect(),
        Some(&under("notion", REF)[0])
    );
    let other_card = under("notion", "another-card");
    assert_eq!(
        section(&other_card, &describe, &vaulted.vault).rows[0].end,
        End::SignIn
    );
    let notion = |vaulted: &Vaulted| section(&wanted, &describe, &vaulted.vault).rows[1].clone();
    assert_eq!(
        (notion(&vaulted).line.as_deref(), notion(&vaulted).end),
        (Some(SIGNING), End::Waiting)
    );
    vaulted.started(
        start,
        json!({"session": "s-1", "mode": "loopback", "url": "https://notion.example/auth"}),
    );
    assert_eq!(vaulted.pages, 0, "a sign-in needs a separate browser press");
    assert_eq!(notion(&vaulted).end, End::Waiting);
    // Only the row that started it waits; the others are as they were.
    let rows = section(&wanted, &describe, &vaulted.vault).rows;
    assert_eq!(rows[0].line.as_deref(), Some(NEEDS_KEY));
    assert_eq!(rows[2].end, End::Connected);
    // Signed in: the vault's list reads again and the row asks the vault.
    vaulted.event(json!({"event": "done", "id": "oauth:notion", "identity": {}, "notes": []}));
    assert!(vaulted.vault.panel().is_none());
    assert!(
        vaulted.vault.opened_row().is_none(),
        "the Sign-ins & keys list opens nothing"
    );
    let describe = answered(
        &["appstoreconnect", "notion", "linear"],
        &described(true, true, false),
    );
    vaulted.list(vec![
        account("oauth:linear", "linear", "ada@example.com"),
        account("oauth:notion", "notion", "ada@example.com"),
    ]);
    let rows = section(&wanted, &describe, &vaulted.vault).rows;
    assert_eq!(
        shown(&rows[1]),
        (
            "Notion",
            Some("Signed in as ada@example.com"),
            &End::Connected
        )
    );
}

#[test]
fn a_sign_in_that_ends_without_connecting_says_why_and_offers_it_again() {
    let mut vaulted = Vaulted::new();
    let wanted = needs(&["notion"]);
    let describe = answered(&["notion"], &described(false, false, false));
    let start = vaulted.sign_in("notion", "Notion");
    vaulted.started(
        start,
        json!({"session": "s-1", "mode": "loopback", "url": "https://notion.example/auth"}),
    );
    vaulted.event(json!({"event": "failed", "reason": "cancelled"}));
    let row = &section(&wanted, &describe, &vaulted.vault).rows[0];
    assert_eq!(
        (row.line.as_deref(), &row.end),
        (
            Some("The sign-in was cancelled. Nothing was changed."),
            &End::SignIn
        )
    );
    // Pressing again starts a new sign-in for the same need.
    vaulted.sign_in("notion", "Notion");
    assert_eq!(
        section(&wanted, &describe, &vaulted.vault).rows[0].end,
        End::Waiting
    );
}

/// A device sign-in reads as the browser's unless its page lacks the code,
/// when the row gives the code in the Sign-ins & keys place's words; a
/// paste sign-in waits with its step open under the row; a mode this app
/// doesn't know says it can't finish here and offers the button again.
#[test]
fn each_sign_in_mode_reads_as_agreed() {
    let wanted = needs(&["notion"]);
    let describe = answered(&["notion"], &described(false, false, false));
    let line = |session: Value| {
        let mut vaulted = Vaulted::new();
        let start = vaulted.sign_in("notion", "Notion");
        vaulted.started(start, session);
        let row = section(&wanted, &describe, &vaulted.vault).rows[0].clone();
        (row.line, row.end)
    };
    assert_eq!(
        line(
            json!({"session": "s", "mode": "device", "url": "https://notion.example/device",
                    "url_complete": "https://notion.example/device?code=ABCD", "user_code": "ABCD"})
        ),
        (Some(SIGNING.into()), End::Waiting)
    );
    assert_eq!(
        line(
            json!({"session": "s", "mode": "device", "url": "https://notion.example/device", "user_code": "ABCD-EFGH"})
        ),
        (
            Some("Type this code on Notion\u{2019}s page: ABCD-EFGH".into()),
            End::Waiting
        )
    );
    assert_eq!(
        line(json!({"session": "s", "mode": "paste", "url": "https://notion.example/auth"})),
        (Some(SIGNING.into()), End::Waiting)
    );
    assert_eq!(
        line(json!({"session": "s", "mode": "future"})),
        (Some(CANT_FINISH.into()), End::SignIn)
    );
}

/// All connected: a key named by its label, sign-ins by their
/// account; with two entries for one provider the row doesn't guess.
#[test]
fn connected_rows_name_the_key_or_the_account() {
    let mut vaulted = Vaulted::new();
    vaulted.list(vec![
        token_key("tokenkey:appstoreconnect:testflight"),
        account("oauth:notion", "notion", "ada@example.com"),
        account("oauth:linear", "linear", "ada@example.com"),
    ]);
    let wanted = needs(&["appstoreconnect", "notion", "linear"]);
    let describe = answered(
        &["appstoreconnect", "notion", "linear"],
        &described(true, true, true),
    );
    let rows = section(&wanted, &describe, &vaulted.vault).rows;
    assert_eq!(
        rows.iter().map(shown).collect::<Vec<_>>(),
        [
            (
                "App Store Connect",
                Some("Key: testflight"),
                &End::Connected
            ),
            (
                "Notion",
                Some("Signed in as ada@example.com"),
                &End::Connected
            ),
            (
                "Linear",
                Some("Signed in as ada@example.com"),
                &End::Connected
            ),
        ]
    );
    // The provider's default entry has no label: the provider's name stands in.
    vaulted.list(vec![token_key("tokenkey:appstoreconnect")]);
    assert_eq!(
        vaulted.vault.inventory_notices(),
        1,
        "the watch's report is counted, for the card to ask the vault again"
    );
    let rows = section(&wanted, &describe, &vaulted.vault).rows;
    assert_eq!(rows[0].line.as_deref(), Some("Key: App Store Connect"));
    // Two keys: no line rather than a guess.
    vaulted.list(vec![
        token_key("tokenkey:appstoreconnect"),
        token_key("tokenkey:appstoreconnect:work"),
    ]);
    let rows = section(&wanted, &describe, &vaulted.vault).rows;
    assert_eq!(
        shown(&rows[0]),
        ("App Store Connect", None, &End::Connected)
    );
}

/// A card's key goes to the vault with the card's reference, after the
/// gate allows the press, and its refusals name the field as the form does.
#[test]
fn a_cards_key_is_sent_with_its_reference_and_refusals_point_at_the_field() {
    use crate::wire::login::create::KeyText;

    let mut vaulted = Vaulted::new();
    let labels = vec![
        ("issuer_id".to_string(), "Issuer ID".to_string()),
        ("key_id".to_string(), "Key ID".to_string()),
        ("private_key".to_string(), "Private key (.p8)".to_string()),
    ];
    let values = || {
        vec![
            ("issuer_id".to_string(), KeyText::new("ISSUER".into())),
            ("key_id".to_string(), KeyText::new("KEY".into())),
            ("private_key".to_string(), KeyText::new("PEM".into())),
        ]
    };
    let send = |vaulted: &mut Vaulted| {
        let now = vaulted.now;
        let effect = vaulted.vault.create_fields(
            "appstoreconnect",
            REF,
            "work",
            labels.clone(),
            true,
            values,
            Input {
                gate: &mut vaulted.gate,
                press: Press::Direct,
                now,
            },
        );
        vaulted.take(effect);
        vaulted.writes.last().unwrap().0
    };
    let id = send(&mut vaulted);
    // The catalog isn't read, so no row asks about voice and media and the
    // switch's position goes nowhere.
    assert_eq!(
        vaulted.writes.last().unwrap().1["params"],
        json!({"provider": "appstoreconnect", "label": "work", "connect_ref": REF,
               "fields": {"issuer_id": "ISSUER", "key_id": "KEY", "private_key": "PEM"}})
    );
    let creation = vaulted.vault.creation().unwrap();
    assert_eq!(creation.connect(), Some(("appstoreconnect", REF)));
    assert!(creation.sending());
    let samples: Value =
        serde_json::from_slice(fixture_bytes!("token-key-v1/desktop-key.json")).unwrap();
    let reply = |case: &str| serde_json::to_vec(&samples["key.create"][case]["body"]).unwrap();
    vaulted.vault.create_reply(id, Ok(&reply("invalid_pem")));
    let creation = vaulted.vault.creation().unwrap();
    assert_eq!(creation.refused_name(), Some("private_key"));
    assert_eq!(
        creation.problem(),
        Some("The vault didn\u{2019}t accept the Private key (.p8). Check it and try again.")
    );
    // Sent again and kept: the form closes on the card, and the Sign-ins &
    // keys list opens nothing for it.
    let id = send(&mut vaulted);
    let effect = vaulted
        .vault
        .create_reply(id, Ok(&reply("create_labelled")));
    assert!(
        matches!(effect, Some(Effect::Read(_))),
        "the list reads again"
    );
    assert!(vaulted.vault.creation().is_none());
    assert!(vaulted.vault.key_kept("appstoreconnect", REF));
    assert!(vaulted.vault.take_turn().is_none());
    vaulted.vault.forget_kept_key("appstoreconnect", REF);
    assert!(!vaulted.vault.key_kept("appstoreconnect", REF));
}

#[test]
fn every_key_create_refusal_reads_plainly() {
    use crate::sign_ins::gateway::fields_refusal_words;
    use crate::wire::login::create::{Failure, decode_created};

    let samples: Value =
        serde_json::from_slice(fixture_bytes!("token-key-v1/desktop-key.json")).unwrap();
    let label = |name: &str| (name == "key_id").then(|| "Key ID".to_string());
    for (case, words) in [
        (
            "exists",
            "The vault already has a key with this name. Type a different name.",
        ),
        (
            "extra_field",
            "The vault didn\u{2019}t accept these fields. This version of Alfonso may not match the vault\u{2019}s.",
        ),
        (
            "invalid_key_id",
            "The vault didn\u{2019}t accept the Key ID. Check it and try again.",
        ),
        (
            "invalid_issuer_id",
            "The vault didn\u{2019}t accept one of the values. Check them and try again.",
        ),
        (
            "not_found",
            "The vault can\u{2019}t add this key from the app yet.",
        ),
        (
            "replace_with_connect_ref",
            "The vault didn\u{2019}t accept this request.",
        ),
        (
            "sign_in_provider",
            "The vault adds this service another way.",
        ),
        (
            "unknown_provider",
            "The vault doesn\u{2019}t know this service.",
        ),
    ] {
        let body = serde_json::to_vec(&samples["key.create"][case]["body"]).unwrap();
        let Err(Failure::Refused(refusal)) = decode_created(&body) else {
            panic!("{case} is a refusal");
        };
        assert_eq!(fields_refusal_words(&refusal, label), words, "{case}");
    }
}

#[test]
fn a_file_too_large_says_the_limit_in_plain_words() {
    assert_eq!(too_large(4096), "This file is larger than 4 KB.");
    assert_eq!(too_large(1000), "This file is larger than 1000 bytes.");
    assert_eq!(too_large(2 * 1024 * 1024), "This file is larger than 2 MB.");
}

fn safety_catalog(setting: &str) -> Value {
    let samples: Value = serde_json::from_slice(fixture_bytes!(
        "vault-safety-settings-v1/vault-safety-settings.json"
    ))
    .unwrap();
    samples["login.providers"][setting]["reply"]["body"].clone()
}

fn connect_media() -> Value {
    serde_json::from_slice(fixture_bytes!("connect-media-v1/connect-media.json")).unwrap()
}

fn under(provider: &str, connect_ref: &str) -> Vec<Need> {
    vec![Need {
        provider: provider.into(),
        connect_ref: connect_ref.into(),
        resource: None,
    }]
}

/// Where the vault asks whether a new key also serves voice and media, a
/// single key's row says so, and Continue's answer goes to the vault with
/// the card's reference and the key row's id, as recorded. For a no, the
/// watch reports that the vault left the key out of voice and media
/// (`media_dropped`); the sign-in ends on the card with no line, since the
/// person chose it.
#[test]
fn a_single_keys_row_sends_the_recorded_media_answer_where_the_vault_asks() {
    let samples = connect_media();
    let describe = answered(
        &["openai"],
        &serde_json::to_vec(&describe_sample("desktop_disconnected")).unwrap(),
    );
    for (case, media) in [("media_true", true), ("media_false", false)] {
        let session = &samples["key_session"][case];
        let start = &session["login.start"];
        let reference = start["params"]["connect_ref"].as_str().unwrap();
        let wanted = under("openai", reference);
        let mut vaulted = Vaulted::new();
        vaulted.reply(ReadKind::Providers, safety_catalog("ask"));
        assert_eq!(
            section(&wanted, &describe, &vaulted.vault).rows[0].end,
            End::AddKey {
                fields: Vec::new(),
                media: true
            }
        );
        let now = vaulted.now;
        let effect = vaulted.vault.start_connect(
            &wanted[0],
            "OpenAI (API Key)",
            ConnectMethod::AddKey { media: Some(media) },
            Input {
                gate: &mut vaulted.gate,
                press: Press::Direct,
                now,
            },
        );
        vaulted.take(effect);
        let (id, sent) = vaulted.writes.last().unwrap().clone();
        assert_eq!(
            sent,
            json!({"method": "login.start", "params": start["params"]}),
            "{case}"
        );
        vaulted.started(id, start["reply"]["body"]["result"].clone());
        // The vault's own key step is open under the row.
        assert_eq!(
            section(&wanted, &describe, &vaulted.vault).rows[0].end,
            End::Nothing
        );
        for reply in session["login.watch"]["replies"].as_array().unwrap() {
            if reply["frame"] == "StreamData" {
                vaulted.event(reply["body"].clone());
            }
        }
        assert!(vaulted.vault.panel().is_none(), "{case}");
        assert!(
            vaulted.vault.done_notes("apikey:openai").is_empty(),
            "{case}: a card's key ends on the card, with no line"
        );
    }
}

/// Even without a media answer the key row must select key mode explicitly.
#[test]
fn a_start_with_no_question_asked_sends_no_media_answer() {
    let describe = answered(
        &["openai"],
        &serde_json::to_vec(&describe_sample("desktop_disconnected")).unwrap(),
    );
    for (setting, answer) in [("automatic", Some(true)), ("ask", None)] {
        let mut vaulted = Vaulted::new();
        vaulted.reply(ReadKind::Providers, safety_catalog(setting));
        assert_eq!(
            section(&needs(&["openai"]), &describe, &vaulted.vault).rows[0].end,
            End::AddKey {
                fields: Vec::new(),
                media: setting == "ask"
            }
        );
        let now = vaulted.now;
        let effect = vaulted.vault.start_connect(
            &under("openai", REF)[0],
            "OpenAI (API Key)",
            ConnectMethod::AddKey { media: answer },
            Input {
                gate: &mut vaulted.gate,
                press: Press::Direct,
                now,
            },
        );
        vaulted.take(effect);
        assert_eq!(
            vaulted.writes.last().unwrap().1,
            json!({"method": "login.start", "params": {"provider": "openai", "id":"apikey:openai", "replace":false, "connect_ref": REF}}),
            "{setting}"
        );
    }
}

/// App Store Connect's key row never asks about voice and media, so its
/// form sends no answer even at "ask". A token-key row that asked would
/// have the form's answer sent with the card's reference, as recorded.
#[test]
fn a_key_forms_media_answer_goes_only_where_its_key_row_asks() {
    use crate::wire::login::create::KeyText;

    let samples = connect_media();
    let sample = &samples["key.create"]["media_false"];
    let params = &sample["params"];
    let reference = params["connect_ref"].as_str().unwrap();
    let wanted = under("appstoreconnect", reference);
    let describe = answered(&["appstoreconnect"], &described(false, false, false));
    let values = || -> Vec<(String, KeyText)> {
        params["fields"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, value)| (name.clone(), KeyText::new(value.as_str().unwrap().into())))
            .collect()
    };
    let send = |vaulted: &mut Vaulted, media: bool| {
        let now = vaulted.now;
        let effect = vaulted.vault.create_fields(
            "appstoreconnect",
            reference,
            "",
            Vec::new(),
            media,
            values,
            Input {
                gate: &mut vaulted.gate,
                press: Press::Direct,
                now,
            },
        );
        vaulted.take(effect);
        vaulted.writes.last().unwrap().clone()
    };
    let asks = |vaulted: &Vaulted| match &section(&wanted, &describe, &vaulted.vault).rows[0].end {
        End::AddKey { fields, media } => {
            assert_eq!(fields.len(), 3);
            *media
        }
        other => panic!("a key form, not {other:?}"),
    };

    let mut vaulted = Vaulted::new();
    vaulted.reply(ReadKind::Providers, safety_catalog("ask"));
    assert!(!asks(&vaulted));
    let mut unasked = params.clone();
    unasked.as_object_mut().unwrap().remove("media");
    assert_eq!(
        send(&mut vaulted, true).1,
        json!({"method": "key.create", "params": unasked})
    );

    let mut catalog = safety_catalog("ask");
    catalog["result"]["providers"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"] == "tokenkey:appstoreconnect")
        .unwrap()["media_choice"] = json!(true);
    let mut vaulted = Vaulted::new();
    vaulted.reply(ReadKind::Providers, catalog);
    assert!(asks(&vaulted));
    let (id, sent) = send(&mut vaulted, false);
    assert_eq!(sent, json!({"method": "key.create", "params": params}));
    vaulted.vault.create_reply(
        id,
        Ok(&serde_json::to_vec(&sample["reply"]["body"]).unwrap()),
    );
    assert!(vaulted.vault.key_kept("appstoreconnect", reference));
}

mod server;
