use std::time::Instant;

use serde_json::{Value, json};

use super::*;

struct Route {
    state: State,
    effects: Vec<Effect>,
    writes: Vec<(Generation, WriteKind, Value)>,
    reads: Vec<Read>,
    watch: Option<InventoryWatch>,
    session: Option<SessionWatch>,
    pages: Vec<String>,
    clipboard: Vec<String>,
    /// The calls to other computers' vaults.
    homes: Vec<(HomeLink, HomeCall)>,
    gate: Gate,
    now: Instant,
}

impl Route {
    fn new() -> Self {
        let now = Instant::now();
        let mut route = Self {
            state: State::default(),
            effects: Vec::new(),
            writes: Vec::new(),
            reads: Vec::new(),
            watch: None,
            session: None,
            pages: Vec::new(),
            clipboard: Vec::new(),
            homes: Vec::new(),
            gate: Gate::settled(now),
            now,
        };
        assert!(route.state.open().is_empty());
        route.reconnect();
        route
    }

    fn reconnect(&mut self) {
        self.effects.extend(self.state.reconnect());
        self.flush();
    }

    fn flush(&mut self) {
        for effect in self.effects.drain(..) {
            match effect {
                Effect::Read(read) => {
                    let (_, _, bytes) = read.request();
                    let body: Value = serde_json::from_slice(&bytes).unwrap();
                    let (field, name) = match &read.kind {
                        ReadKind::List => ("method", "connectors.list"),
                        ReadKind::Providers => ("method", "login.providers"),
                        ReadKind::Prices(_) => ("name", "plan.prices"),
                        ReadKind::ProviderName(_) | ReadKind::GatewayModels(_) => {
                            ("name", "catalog.get")
                        }
                        ReadKind::NeededScopes(_) => ("method", "connections.sign_in_scopes"),
                        ReadKind::FlowServices(_) | ReadKind::KeyIds => {
                            unreachable!("only Flows asks for these")
                        }
                    };
                    assert_eq!(body[field], name);
                    self.reads.push(read);
                }
                Effect::WatchInventory(watch) => self.watch = Some(watch),
                Effect::WatchSession(watch) => self.session = Some(watch),
                Effect::Write { id, kind, body } => {
                    let body = match body {
                        WriteBody::Plain((_, _, body)) => serde_json::from_slice(&body),
                        WriteBody::Secret((_, _, body)) => serde_json::from_slice(body.as_ref()),
                        WriteBody::Key((_, _, body)) => serde_json::from_slice(body.as_ref()),
                    };
                    self.writes.push((id.generation, kind, body.unwrap()));
                }
                Effect::OpenPage(page) => self.pages.push(page.as_str().into()),
                Effect::CopyText(text) => self.clipboard.push(text),
                Effect::AtHome { to, call } => self.homes.push((to, call)),
            }
        }
    }

    fn action(
        &mut self,
        press: Press,
        action: impl FnOnce(&mut State, Input<'_>) -> Option<Effect>,
    ) -> Option<WriteId> {
        let effect = action(
            &mut self.state,
            Input {
                gate: &mut self.gate,
                press,
                now: self.now,
            },
        );
        let id = match &effect {
            Some(Effect::Write { id, .. }) => Some(*id),
            _ => None,
        };
        self.effects.extend(effect);
        self.flush();
        id
    }

    /// The person confirms to the computer what the last assistive press
    /// was refused for.
    fn confirm(&mut self) {
        let asked = self.gate.take_unconfirmed();
        assert!(!asked.is_empty(), "nothing was asked");
        self.gate.confirm_assistive(asked, self.now);
    }

    fn read(&self, kind: ReadKind) -> Read {
        self.reads
            .iter()
            .rev()
            .find(|read| read.kind == kind)
            .unwrap()
            .clone()
    }

    fn reply(&mut self, read: &Read, value: Value) {
        self.effects.extend(
            self.state
                .read_reply(read, Ok(&serde_json::to_vec(&value).unwrap())),
        );
        self.flush();
    }

    fn list(&mut self, rows: Vec<Value>) {
        self.reply(&self.read(ReadKind::List), json!({"result":{"rows":rows}}));
    }

    fn providers(&mut self) {
        self.reply(&self.read(ReadKind::Providers), json!({"providers":[
            {"id":"apikey:openai", "provider":"openai", "display_name":"Ópen AI", "mode":"key", "account_id":"none", "device_option":false},
            {"id":"chatgpt:openai", "provider":"openai", "display_name":"ChatGPT", "mode":"browser", "account_id":"required", "device_option":true},
            {"id":"code", "provider":"some-provider", "display_name":"Code", "mode":"device", "account_id":"none", "device_option":false},
            {"id":"future", "provider":"future", "display_name":"Future", "mode":"future", "account_id":"none", "device_option":false}
        ]}));
    }

    fn notice(&mut self) {
        self.effects.extend(self.state.inventory_notice(
            self.watch.unwrap(),
            br#"{"kind":"changed","epoch":"one","seq":1,"version":"1"}"#,
        ));
        self.flush();
    }

    fn start_add(&mut self) -> WriteId {
        self.action(Press::Direct, |state, input| {
            state.start_add("apikey:openai", false, "", false, input)
        })
        .unwrap()
    }

    fn start_reply(&mut self, id: WriteId, value: Value) {
        self.effects.extend(
            self.state
                .start_reply(id, Ok(&serde_json::to_vec(&value).unwrap())),
        );
        self.flush();
    }

    fn session_event(&mut self, value: Value) {
        self.state.session_reply(
            self.session.as_ref().unwrap(),
            Ok(&serde_json::to_vec(&value).unwrap()),
        );
    }

    fn operator_reply(&mut self, id: WriteId, value: Value) {
        self.effects.extend(
            self.state
                .operator_reply(id, Ok(&serde_json::to_vec(&value).unwrap())),
        );
        self.flush();
    }
}

fn row(id: &str, state: &str) -> Value {
    json!({"id":id,"incarnation":"one","kind":"account","name":id,"status":{"state":state,"reason":"SECRET-MARKER"},"setup":[],"permissions":[]})
}

fn unknown_app() -> Value {
    json!({"result":{"error":{"code":"not_found","class":"permanent"}}})
}

fn refusal(code: &str) -> Value {
    json!({"result":{"error":{"code":code,"class":"permanent","message":"SECRET-MARKER"}}})
}

fn provider_row(id: &str, provider: &str, source: &str) -> Value {
    let mut row = row(id, "ok");
    row["fusiform_provider_id"] = json!(provider);
    row["plan"] = json!({"tier":"pro","source":source});
    row
}

/// A price list with the plan "Pro", or with that tier's row as it is once
/// the plan is no longer published: without a name and a price.
fn prices(provider: &str, published: bool) -> Value {
    let (name, price) = if published {
        (json!("Pro"), json!({"amount":0}))
    } else {
        (Value::Null, Value::Null)
    };
    json!({"result":{"prices":[{"provider_id":provider,"tier":"pro","name":name,"price":price}]}})
}

fn catalog(name: &str) -> Value {
    json!({"result":{"models":{"one":{"provider.name":name}}}})
}

#[test]
fn freshness_rejects_older_list_success_and_failure() {
    let mut route = Route::new();
    assert!(route.state.rows().is_none());
    let old = route.read(ReadKind::List);
    route.notice();
    route.list(vec![row("current", "ok")]);
    route.reply(&old, unknown_app());
    route.reply(&old, json!({"rows":[row("stale", "ok")]}));
    assert!(
        !route.state.unrecognised(),
        "stale failure entered unrecognised state"
    );
    assert_eq!(route.state.rows().unwrap()[0].id, "current");
    assert!(route.state.rows_writable());
}

fn quiet_opening() -> (Route, actions::RowKey) {
    let mut route = Route::new();
    let saved = suspension("needs_sign_in");
    let id = saved["id"].as_str().unwrap().to_owned();
    route.list(vec![saved]);
    route.action(Press::Refused, |state, input| {
        state.close(Close::Place, input)
    });
    route.effects.extend(route.state.open_list());
    route.flush();
    assert!(route.state.open_row(&id));
    let key = route.state.row_key(&id).unwrap();
    assert!(route.state.list_under_way());
    (route, key)
}

#[test]
fn quiet_opening_keeps_exact_row_controls_live() {
    let (mut route, key) = quiet_opening();
    assert!(route.state.takes_change(&key));
    assert!(!route.state.rows_writable(), "the full list remains held");
    assert!(
        route
            .action(Press::Direct, |s, i| s.press_row(
                &key,
                RowWrite::ClearCondition,
                i
            ))
            .is_some()
    );
    assert_eq!(route.writes[0].2["params"]["credential_id"], key.id());
}

#[test]
fn quiet_opening_notice_holds_controls_until_its_own_answer() {
    let (mut route, key) = quiet_opening();
    let earlier = route.read(ReadKind::List);
    route.notice();
    assert!(!route.state.takes_change(&key));
    route.reply(&earlier, json!({"rows": [suspension("needs_sign_in")]}));
    assert!(!route.state.takes_change(&key));
    route.list(vec![suspension("needs_sign_in")]);
    assert!(route.state.takes_change(&key));
}

#[test]
fn quiet_opening_that_changed_the_drawn_row_sends_nothing() {
    let (mut route, key) = quiet_opening();
    let mut changed = suspension("needs_sign_in");
    changed["incarnation"] = json!("00000000000000000000000000000007");
    route.list(vec![changed]);
    assert!(route.state.rows_writable());
    assert!(
        route
            .action(Press::Direct, |s, i| s.press_row(
                &key,
                RowWrite::ClearCondition,
                i
            ))
            .is_none()
    );
    assert!(route.writes.is_empty());
}

#[test]
fn quiet_opening_refusal_holds_controls() {
    let (mut route, key) = quiet_opening();
    route.reply(&route.read(ReadKind::List), refusal("unavailable"));
    assert!(!route.state.takes_change(&key));
}

#[test]
fn quiet_opening_list_can_answer_without_opening_a_watch() {
    let mut route = Route::new();
    route.action(Press::Refused, |state, input| {
        state.close(Close::Place, input)
    });
    route.reconnect();
    route.watch = None;
    route.effects.extend(route.state.read_before_opening());
    route.flush();
    route.list(vec![row("recorded-account", "ok")]);
    assert!(route.watch.is_none());
    assert_eq!(route.state.rows().unwrap()[0].id, "recorded-account");
    assert!(!route.state.rows_writable(), "the route is still closed");
    route.effects.extend(route.state.open_list());
    route.flush();
    assert!(route.watch.is_some());
    let key = route.state.row_key("recorded-account").unwrap();
    assert!(route.state.takes_change(&key));
}

#[test]
fn freshness_rejects_previous_generation_for_every_read_kind() {
    let mut route = Route::new();
    route.list(vec![provider_row("a", "one", "operator")]);
    route.providers();
    let old = route.reads.clone();
    let old_watch = route.watch.unwrap();
    route.reconnect();
    let count = route.reads.len();
    let notice = br#"{"kind":"changed","epoch":"old","seq":2,"version":"1"}"#;
    assert!(route.state.inventory_notice(old_watch, notice).is_none());
    for read in old {
        route.reply(
            &read,
            match read.kind {
                ReadKind::List | ReadKind::Providers => unknown_app(),
                ReadKind::Prices(_) => prices("one", true),
                ReadKind::ProviderName(_) => catalog("Stale"),
                ReadKind::NeededScopes(_) => unreachable!("no listed sign-in needs any"),
                ReadKind::GatewayModels(_) => unreachable!("no gateway's form is open"),
                ReadKind::FlowServices(_) | ReadKind::KeyIds => {
                    unreachable!("only Flows asks for these")
                }
            },
        );
    }
    assert!(!route.state.unrecognised());
    assert!(
        route.state.price_read("one").last_good.is_none(),
        "old generation installed prices"
    );
    assert_eq!(route.state.catalog_name("one"), None);
    assert_eq!(route.state.rows().unwrap()[0].id, "a");
    assert_eq!(route.reads.len(), count);
}

#[test]
fn fresher_kind_failures_keep_last_good_and_are_independent() {
    let mut route = Route::new();
    let one_price = ReadKind::Prices("one".into());
    let two_price = ReadKind::Prices("two".into());
    let one_name = ReadKind::ProviderName("one".into());
    let old_provider = route.read(ReadKind::Providers);
    route.providers();
    route.list(vec![provider_row("a", "one", "operator")]);
    route.reply(&route.read(one_price.clone()), prices("one", true));
    route.reply(&route.read(one_name.clone()), catalog("One"));
    route.notice();
    route.list(vec![
        provider_row("a", "one", "operator"),
        provider_row("b", "two", "operator"),
    ]);
    route.reply(&route.read(two_price.clone()), prices("two", true));
    let old_prices = route.read(one_price.clone());
    let old_name = route.read(one_name.clone());
    assert_eq!(
        route.reads.iter().filter(|r| r.kind == one_price).count(),
        1
    );
    assert_eq!(route.reads.iter().filter(|r| r.kind == one_name).count(), 1);

    route.reconnect();
    route.list(vec![
        provider_row("a", "one", "operator"),
        provider_row("b", "two", "operator"),
    ]);
    route.reply(&route.read(ReadKind::Providers), json!({}));
    route.reply(&route.read(one_price.clone()), json!({}));
    route.reply(&route.read(one_name.clone()), json!({}));
    route.reply(&old_prices, prices("one", false));
    route.reply(&old_name, catalog("Stale"));
    route.reply(&old_provider, unknown_app());
    let one = route.state.price_read("one");
    assert_eq!(one.last_good.unwrap()[0].tier, "pro");
    assert_eq!(
        one.failure,
        Some("Model Catalog can’t be reached right now.")
    );
    assert_eq!(route.state.catalog_name("one"), Some("One"));
    assert!(route.state.catalog_failure("one").is_some());
    assert!(route.state.providers_failure().is_some());
    assert_eq!(route.state.providers().unwrap().len(), 4);
    assert_eq!(route.state.price_read("two").last_good.unwrap().len(), 1);
    assert!(route.state.price_read("two").failure.is_none());
    route.notice();
    route.list(vec![
        provider_row("a", "one", "operator"),
        provider_row("b", "two", "operator"),
    ]);
    assert_eq!(
        route.reads.iter().filter(|r| r.kind == one_price).count(),
        2
    );

    route.action(Press::Direct, |state, input| {
        state.close(Close::Place, input)
    });
    route.effects.extend(route.state.open());
    route.flush();
    route.list(vec![
        provider_row("a", "one", "operator"),
        provider_row("b", "two", "operator"),
    ]);
    assert_eq!(
        route.reads.iter().filter(|r| r.kind == one_price).count(),
        3
    );
    assert_eq!(route.reads.iter().filter(|r| r.kind == one_name).count(), 3);
    assert_eq!(
        route.reads.iter().filter(|r| r.kind == two_price).count(),
        2
    );
}

/// Model Catalog answers `no_coverage` for a provider it has never recorded,
/// as for a Voyage AI key. That answer means no catalog name and no listed
/// plans, so the row keeps the vault's name and shows no out-of-reach line.
/// Any other refusal is still a failure.
#[test]
fn catalog_no_coverage_is_an_answer_and_other_refusals_are_failures() {
    use subc_client_rs::CallError;
    use subc_protocol::ErrorBody;

    let refused = |code: &str| {
        CallError::Module(ErrorBody::new(
            code,
            "unknown provider \"voyage\": fusiform has never recorded a model under that id",
        ))
    };
    let name = ReadKind::ProviderName("voyage".into());
    let prices = ReadKind::Prices("voyage".into());
    let mut route = Route::new();
    route.list(vec![provider_row("a", "voyage", "operator")]);
    for kind in [name.clone(), prices.clone()] {
        let read = route.read(kind);
        assert!(
            route
                .state
                .read_reply(&read, Err(&refused("no_coverage")))
                .is_empty()
        );
    }
    assert_eq!(route.state.catalog_failure("voyage"), None);
    assert_eq!(route.state.catalog_name("voyage"), None);
    let row = &route.state.rows().unwrap()[0];
    assert_eq!(crate::sign_ins::provider_name(row, None), "a");
    let read = route.state.price_read("voyage");
    assert_eq!(read.failure, None);
    assert_eq!(read.last_good, Some(&[][..]));
    assert_eq!(
        crate::sign_ins::plans::plan_picker(row, read)
            .unwrap()
            .empty,
        Some(crate::sign_ins::plans::NO_PLANS)
    );

    route.reconnect();
    route.list(vec![provider_row("a", "voyage", "operator")]);
    for kind in [name, prices] {
        let read = route.read(kind);
        route.state.read_reply(&read, Err(&refused("bad_request")));
    }
    let cannot = Some("Model Catalog can’t be reached right now.");
    assert_eq!(route.state.catalog_failure("voyage"), cannot);
    assert_eq!(route.state.price_read("voyage").failure, cannot);
}

#[test]
fn unrecognised_retires_pending_start_and_needs_two_good_reads() {
    let mut route = Route::new();
    route.providers();
    route.list(vec![row("a", "ok")]);
    let start = route.start_add();
    route.notice();
    route.reply(&route.read(ReadKind::List), unknown_app());
    assert!(route.state.unrecognised());
    assert!(route.state.rows().is_none());
    assert!(
        route.state.panel().is_none(),
        "unrecognised did not retire the pending start"
    );
    route.start_reply(
        start,
        json!({"session":"late","mode":"loopback","url":"https://login.example/start"}),
    );
    assert!(route.pages.is_empty());
    assert!(route.session.is_none());
    assert_eq!(route.writes.len(), 1);

    route.reconnect();
    route.list(vec![row("a", "ok")]);
    assert!(route.state.unrecognised());
    route.providers();
    assert!(!route.state.unrecognised());
    assert!(route.state.rows_writable());
}

#[test]
fn the_plain_add_form_cannot_start_a_login_that_needs_a_server_address() {
    let recorded: Value =
        serde_json::from_slice(fixture_bytes!("mcp-signin/login-providers.gateway.json")).unwrap();
    let mut route = Route::new();
    route.reply(&route.read(ReadKind::Providers), recorded["body"].clone());
    let entries = route.state.providers().unwrap();
    assert_eq!(entries.len(), 277);
    assert_eq!(
        entries
            .iter()
            .filter(|entry| entry.resource_required)
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        ["oauth:mcp"]
    );
    let offered = route
        .state
        .add_entries("")
        .any(|entry| entry.id == "oauth:mcp");
    let sent = route.action(Press::Direct, |s, i| {
        s.start_add("oauth:mcp", false, "", false, i)
    });
    assert!(
        sent.is_none() && route.writes.is_empty(),
        "offered: {offered}, writes: {:?}",
        route.writes
    );
    assert!(!offered);
    assert!(
        route
            .state
            .add_entries("grok")
            .any(|entry| entry.id == "oauth:xai")
    );
    assert!(
        route
            .action(Press::Direct, |s, i| s.start_add(
                "oauth:xai",
                false,
                "",
                false,
                i
            ))
            .is_some()
    );
    assert_eq!(route.writes.len(), 1);
    assert_eq!(
        route.writes[0].2,
        json!({"method":"login.start","params":{"provider":"xai","id":"oauth:xai","replace":false}})
    );
}

#[test]
fn an_unreadable_address_requirement_keeps_only_that_entry_out_of_plain_add() {
    let mut route = Route::new();
    let entry = |id: &str, required: Value| {
        json!({
            "provider":id,"id":id,"display_name":"Server","mode":"browser",
            "device_option":false,"account_id":"none","resource_required":required
        })
    };
    route.reply(
        &route.read(ReadKind::Providers),
        json!({"providers":[
            entry("unreadable", json!("false")),entry("null", Value::Null),
            entry("needs-server", json!(true)),entry("ordinary", json!(false))
        ]}),
    );
    assert_eq!(route.state.providers().unwrap().len(), 4);
    assert_eq!(
        route
            .state
            .add_entries("Server")
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        ["ordinary"]
    );
}

#[test]
fn add_entries_and_retry_keep_the_picked_form() {
    let mut route = Route::new();
    route.providers();
    let ids = |filter| {
        route
            .state
            .add_entries(filter)
            .map(|p| p.id.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids("oPeN AĨ"), ["apikey:openai"]);
    assert_eq!(ids("OPENAI"), ["apikey:openai", "chatgpt:openai"]);
    assert_eq!(ids(""), ["apikey:openai", "chatgpt:openai", "code"]);
    assert!(
        route
            .action(Press::Direct, |s, i| s.start_add(
                "chatgpt:openai",
                true,
                " \t ",
                false,
                i
            ))
            .is_none()
    );
    assert!(
        route
            .action(Press::Direct, |s, i| s.start_add(
                "apikey:openai",
                true,
                "",
                false,
                i
            ))
            .is_none()
    );
    let id = route
        .action(Press::Direct, |s, i| {
            s.start_add("chatgpt:openai", true, " acct ", false, i)
        })
        .unwrap();
    let expected = json!({"method":"login.start","params":{"provider":"openai","id":"chatgpt:openai","replace":false,"device":true,"account_id":"acct"}});
    assert_eq!(route.writes[0].2, expected);
    route.start_reply(
        id,
        json!({"mode":"device","session":"one","user_code":"CODE"}),
    );
    assert_eq!(route.state.panel().unwrap().account_id(), Some("acct"));
    route.session_event(json!({"event":"failed","reason":"expired"}));
    assert_eq!(
        route.state.panel().unwrap().start_again_label(),
        Some("Try again")
    );
    route
        .action(Press::Direct, |s, i| s.start_again(id, i))
        .unwrap();
    assert_eq!(route.writes[1].2, expected);
}

#[test]
fn done_waits_for_the_named_row_and_preserves_known_notes() {
    let mut route = Route::new();
    route.providers();
    route.list(vec![row("other", "ok")]);
    let id = route.start_add();
    route.start_reply(
        id,
        json!({"session":"one","mode":"device","user_code":"CODE"}),
    );
    route.session_event(json!({"event":"waiting"}));
    route.session_event(json!({"event":"done","id":"saved","identity":{},"notes":["plan_unavailable","future","key_unchecked"]}));
    assert!(route.state.panel().is_none());
    assert_eq!(route.state.opened_row(), None);
    route.notice();
    route.list(vec![row("other", "ok"), row("saved", "ok")]);
    assert_eq!(route.state.opened_row(), Some("saved"));
    assert_eq!(
        route.state.done_notes("saved"),
        [
            "The vault couldn’t find the plan. Set it yourself if you want it shown.",
            "Saved without checking the key."
        ]
    );
    route.action(Press::Direct, |s, i| s.close(Close::Row, i));
    assert!(route.state.done_notes("saved").is_empty());
}

/// A replaced key can stop automations. The line about it stands with the
/// others; a count that can't be read takes nothing from the saved key.
#[test]
fn a_replaced_key_names_the_automations_it_stopped() {
    for (count, line) in [
        (
            json!(1),
            Some(
                "1 automation used the old key and needs your approval again. Ask the Fonso that set it up to install a new version.",
            ),
        ),
        (
            json!(3),
            Some(
                "3 automations used the old key and need your approval again. Ask the Fonsos that set them up to install new versions.",
            ),
        ),
        (json!("many"), None),
    ] {
        let mut route = Route::new();
        route.providers();
        route.list(vec![row("other", "ok")]);
        let id = route.start_add();
        route.start_reply(
            id,
            json!({"session":"one","mode":"device","user_code":"CODE"}),
        );
        route.session_event(json!({
            "event": "done", "id": "saved", "identity": {}, "notes": [], "automations_waiting": count
        }));
        let lines = route.state.done_notes("saved");
        assert_eq!(lines[0], "Saved.");
        assert_eq!(lines.get(1).map(|line| line.as_ref()), line);
    }
}

#[test]
fn other_computers_replacement_shows_the_number_of_automations_kept() {
    for (count, line) in [
        (json!(1), Some("1 automation goes on with the new key.")),
        (json!(3), Some("3 automations go on with the new key.")),
        (json!("many"), None),
    ] {
        let mut route = Route::new();
        route.providers();
        route.list(vec![row("other", "ok")]);
        let id = route.start_add();
        route.start_reply(id, json!({"session":"one","mode":"key"}));
        route.session_event(json!({
            "event":"done", "id":"saved", "identity":{}, "notes":[], "automations_kept":count
        }));
        let lines = route.state.done_notes("saved");
        assert_eq!(lines[0], "Saved.");
        assert_eq!(lines.get(1).map(|line| line.as_ref()), line);
    }
}

#[test]
fn a_recorded_key_replacement_says_the_automation_goes_on() {
    use crate::sign_ins::rows::RowAction;

    let sample: Value = serde_json::from_str(fixture!(
        "key-replace-kept-v1-pretag/login-replacement.json"
    ))
    .unwrap();
    let credential = "apikey:openai:work";
    let mut existing = row(credential, "key_refused");
    existing["kind"] = json!("api_key");
    existing["provider"] = json!("openai");

    let mut route = Route::new();
    route.providers();
    route.list(vec![existing]);
    let key = route.state.row_key(credential).unwrap();
    let start = route
        .action(Press::Direct, |s, i| {
            s.start_row(&key, RowAction::ReplaceKey, i)
        })
        .unwrap();
    let sent = &route.writes.last().unwrap().2["params"];
    assert_eq!(sent["id"], sample["login.start"]["params"]["id"]);
    assert_eq!(sent["replace"], true);
    route.start_reply(start, sample["login.start"]["reply"]["body"].clone());

    let events = sample["login.watch"]["replies"].as_array().unwrap();
    route.session_event(events[0]["body"].clone());
    assert!(route.state.done_notes(credential).is_empty());
    let complete = &sample["login.complete"];
    assert!(route.state.set_secret(
        start,
        crate::wire::sealed::SecretText::new(complete["params"]["key"].as_str().unwrap().into())
    ));
    let saved = route
        .action(Press::Direct, |s, i| s.submit(start, i))
        .unwrap();
    let ack = serde_json::to_vec(&complete["reply"]["body"]).unwrap();
    assert!(route.state.complete_reply(saved, Ok(&ack)).is_none());
    assert!(route.state.done_notes(credential).is_empty());

    route.session_event(events[1]["body"].clone());
    assert_eq!(
        route.state.done_notes(credential),
        ["Saved.", "1 automation goes on with the new key."]
    );
}

#[test]
fn other_computers_restore_preserves_the_id_and_uses_only_the_current_list() {
    let mut route = Route::new();
    let body: Value = serde_json::from_slice(fixture_bytes!(
        "connectors-v2-other-computers-pretag/other-computers.json"
    ))
    .unwrap();
    route.reply(&route.read(ReadKind::List), body.clone());
    let lost = route.state.lost_logins().to_vec();
    assert_eq!(route.state.hidden_logins()[0].id, "oauth:anthropic");
    assert!(
        route
            .action(Press::Direct, |state, input| state
                .start_lost_login(&lost[1], input))
            .is_none()
    );
    assert!(
        route
            .action(Press::Refused, |state, input| state
                .start_lost_login(&lost[0], input))
            .is_none()
    );
    let mut changed = body;
    changed["result"]["lost_logins"][0]["sign_in"]["provider"] = json!("different");
    route.notice();
    assert!(
        route
            .action(Press::Direct, |state, input| state
                .start_lost_login(&lost[2], input))
            .is_none()
    );
    route.reply(&route.read(ReadKind::List), changed);
    assert!(
        route
            .action(Press::Direct, |state, input| state
                .start_lost_login(&lost[0], input))
            .is_none()
    );
    let id = route
        .action(Press::Direct, |state, input| {
            state.start_lost_login(&lost[2], input)
        })
        .unwrap();
    assert_eq!(route.writes.len(), 1);
    assert_eq!(
        route.writes[0].2,
        json!({"method":"login.start","params":{
            "id":"oauth:mcp:tools", "provider":"mcp", "resource":"https://tools.example.test/mcp", "replace":false
        }})
    );
    route.start_reply(
        id,
        json!({"session":"one","mode":"device","user_code":"CODE"}),
    );
    route.session_event(json!({"event":"done","id":"oauth:mcp:tools","identity":{},"notes":[]}));
    assert_eq!(route.state.done_notes("oauth:mcp:tools")[0], "Saved.");
    route.notice();
    route.list(vec![row("oauth:mcp:tools", "ok")]);
    assert!(route.state.lost_logins().is_empty() && route.state.hidden_logins().is_empty());
}

#[test]
fn other_computers_dismiss_never_requests_removal_of_a_credential() {
    // Both write answers are written by hand from the vault's contract.
    for (answer, dropped) in [
        (json!({"result":{"dropped":true}}), true),
        (
            json!({"result":{"error":{"code":"not_found","class":"permanent","message":"gone"}}}),
            false,
        ),
    ] {
        let mut route = Route::new();
        let body: Value = serde_json::from_slice(fixture_bytes!(
            "connectors-v2-other-computers-pretag/other-computers.json"
        ))
        .unwrap();
        route.reply(&route.read(ReadKind::List), body);
        let lost = route.state.lost_logins()[1].clone();
        assert!(
            route
                .action(Press::Refused, |state, input| state
                    .dismiss_lost(&lost, input))
                .is_none()
        );
        let id = route
            .action(Press::Direct, |state, input| {
                state.dismiss_lost(&lost, input)
            })
            .unwrap();
        assert!(
            route
                .action(Press::Direct, |state, input| state
                    .dismiss_lost(&lost, input))
                .is_none()
        );
        assert_eq!(route.writes.len(), 1);
        assert_eq!(
            route.writes[0].2,
            json!({"method":"operator.op","params":{
                "op":"admin.lost_login_drop","v":1,"credential_id":"oauth:cursor"
            }})
        );
        let last = route.read(ReadKind::List);
        route.operator_reply(id, answer);
        assert_eq!(!route.state.lost_logins().contains(&lost), dropped);
        assert_eq!(route.read(ReadKind::List) == last, dropped);
        if !dropped {
            route.list(vec![row("oauth:cursor", "ok")]);
            assert!(route.state.lost_logins().is_empty());
        }
        assert_eq!(route.writes.len(), 1);
    }
}

fn safety_samples() -> Value {
    serde_json::from_slice(fixture_bytes!(
        "vault-safety-settings-v1/vault-safety-settings.json"
    ))
    .unwrap()
}

/// The voice-and-media answer travels with `login.start` only for a key
/// entry the vault marks, and a declined answer ends with its own saved
/// line. The samples name their keys with a label; the Add list starts the
/// catalog entry itself, so only the id differs from the recorded request.
#[test]
fn a_marked_key_entry_sends_the_answer_and_a_dropped_group_gets_its_saved_line() {
    let samples = safety_samples();
    let mut route = Route::new();
    route.reply(
        &route.read(ReadKind::Providers),
        samples["login.providers"]["ask"]["reply"]["body"].clone(),
    );
    route.list(vec![row("other", "ok")]);
    for (case, media, saved) in [
        ("media_true", true, "Saved."),
        (
            "media_false",
            false,
            "Saved. It isn’t used for voice and media.",
        ),
    ] {
        let session = &samples["key_session"][case];
        let id = route
            .action(Press::Direct, |s, i| {
                s.start_add("apikey:openai", false, "", media, i)
            })
            .unwrap();
        let mut expected = session["login.start"]["params"].clone();
        expected["id"] = json!("apikey:openai");
        assert_eq!(
            route.writes.last().unwrap().2,
            json!({"method":"login.start", "params":expected}),
            "{case}"
        );
        route.start_reply(id, session["login.start"]["reply"]["body"].clone());
        for reply in session["login.watch"]["replies"].as_array().unwrap() {
            if reply["frame"] == "StreamData" {
                route.session_event(reply["body"].clone());
            }
        }
        assert!(route.state.panel().is_none(), "{case}");
        let key = session["login.watch"]["replies"][1]["body"]["id"]
            .as_str()
            .unwrap();
        assert_eq!(route.state.done_notes(key), [saved], "{case}");
    }

    // An entry the vault doesn't ask about sends nothing new, whatever the
    // switch says.
    route
        .action(Press::Direct, |s, i| {
            s.start_add("apikey:anthropic", false, "", true, i)
        })
        .unwrap();
    assert_eq!(
        route.writes.last().unwrap().2["params"],
        json!({"provider":"anthropic", "id":"apikey:anthropic", "replace":false})
    );
}

#[test]
fn key_leaves_the_field_on_send_and_rejection_requires_a_new_start() {
    use crate::wire::sealed::SecretText;
    let mut route = Route::new();
    route.list(vec![row("my-key", "key_refused")]);
    let key = route.state.row_key("my-key").unwrap();
    let id = route
        .action(Press::Direct, |s, i| {
            s.start_row(&key, super::super::rows::RowAction::ReplaceKey, i)
        })
        .unwrap();
    route.start_reply(id, json!({"session":"one","mode":"key"}));
    assert!(
        route
            .state
            .set_secret(id, SecretText::new("SECRET-MARKER".into()))
    );
    route.action(Press::Direct, |s, i| s.submit(id, i)).unwrap();
    assert!(
        !route.state.panel().unwrap().has_secret(),
        "field retained the sent key"
    );
    assert!(
        route
            .action(Press::Direct, |s, i| s.submit(id, i))
            .is_none()
    );
    route.session_event(json!({"event":"failed","reason":"key_rejected"}));
    let panel = route.state.panel().unwrap();
    assert_eq!(panel.start_again_label(), Some("Try again"));
    assert!(!panel.problem().unwrap().contains("SECRET-MARKER"));
    assert_eq!(
        panel.submission(),
        None,
        "rejected session still accepts a key"
    );
    assert!(!route.state.set_secret(id, SecretText::new("again".into())));
    assert!(
        route
            .action(Press::Direct, |s, i| s.submit(id, i))
            .is_none()
    );
    let next = route
        .action(Press::Direct, |s, i| s.start_again(id, i))
        .unwrap();
    assert_eq!(
        route
            .writes
            .iter()
            .map(|(_, kind, _)| *kind)
            .collect::<Vec<_>>(),
        [WriteKind::Start, WriteKind::Complete, WriteKind::Start]
    );
    assert_eq!(
        route.writes[2].2,
        json!({"method":"login.start","params":{"id":"my-key","replace":true}})
    );
    route.start_reply(next, json!({"session":"two","mode":"key"}));
    assert!(
        route
            .state
            .set_secret(next, SecretText::new("fresh".into()))
    );
    route
        .action(Press::Direct, |s, i| s.submit(next, i))
        .unwrap();
    assert_eq!(route.writes[3].2["params"]["session"], "two");
}

#[test]
fn retired_start_and_closed_session_cannot_affect_the_replacement() {
    let mut route = Route::new();
    route.providers();
    let pending = route.start_add();
    route.action(Press::Direct, |s, i| s.close(Close::Escape, i));
    let a = route.start_add();
    let browser = json!({"session":"same-wire-id","mode":"loopback","url":"https://example.test/"});
    route.start_reply(pending, browser.clone());
    assert!(route.pages.is_empty(), "closed pending start opened a page");
    route.start_reply(a, browser.clone());
    route.start_reply(a, browser.clone());
    assert!(route.pages.is_empty());
    route.action(Press::Direct, |s, i| s.press_page(a, i));
    assert_eq!(route.pages, ["https://example.test/"]);
    let old_watch = route.session.clone().unwrap();
    route
        .action(Press::Direct, |s, i| s.close(Close::Escape, i))
        .unwrap();
    let b = route.start_add();
    route.start_reply(b, browser.clone());
    route.action(Press::Direct, |s, i| s.press_copy_link(a, i));
    assert!(route.clipboard.is_empty());
    route.action(Press::Direct, |s, i| s.press_page(b, i));
    route
        .state
        .session_reply(&old_watch, Ok(br#"{"event":"failed","reason":"expired"}"#));
    assert_eq!(
        route.state.panel().unwrap().phase(),
        &PanelPhase::Live(crate::wire::login::Mode::Loopback),
        "old session changed the replacement panel"
    );
    route.reconnect();
    route.start_reply(b, browser);
    assert_eq!(route.pages.len(), 2);
    assert_eq!(
        route
            .writes
            .iter()
            .filter(|w| w.1 == WriteKind::Cancel)
            .count(),
        1
    );
    assert_eq!(
        route.state.list_notice(),
        Some("This sign-in has ended. Start it again.")
    );
}

#[test]
fn escape_refusal_empties_field_but_keeps_live_panel_leaving_does_not() {
    let mut route = Route::new();
    route.providers();
    let id = route.start_add();
    route.start_reply(id, json!({"session":"one","mode":"key"}));
    route
        .state
        .set_secret(id, crate::wire::sealed::SecretText::new("secret".into()));
    route.gate = Gate::just_activated(route.now);
    route.action(Press::Direct, |s, i| s.close(Close::Escape, i));
    let panel = route
        .state
        .panel()
        .expect("refused Escape incorrectly closed a live panel");
    assert!(!panel.has_secret());
    assert_eq!(route.writes.len(), 1);
    route.action(Press::Direct, |s, i| s.close(Close::Place, i));
    assert!(route.state.panel().is_none());
    assert_eq!(route.writes.len(), 1);
}

#[test]
fn unknown_and_unsafe_pages_emit_no_browser_effect() {
    let mut route = Route::new();
    route.providers();
    for (mode, url) in [
        ("future", "https://valid.example/"),
        ("loopback", "http://unsafe.example/"),
    ] {
        let id = route.start_add();
        route.start_reply(id, json!({"session":"one","mode":mode,"url":url}));
        let panel = route.state.panel().unwrap();
        assert!(panel.page().is_none());
        assert!(panel.copy_link().is_none());
        if mode == "future" {
            assert_eq!(
                panel.words().unwrap().text,
                super::super::words::UNKNOWN_ENDING
            );
            assert_eq!(panel.submission(), None);
            assert!(panel.start_again_label().is_none());
            assert!(route.session.is_none());
        }
        route.action(Press::Direct, |s, i| s.press_page(id, i));
        assert!(route.pages.is_empty());
        route.action(Press::Direct, |s, i| s.close(Close::Panel, i));
    }
}

#[test]
fn refusal_requires_one_read_and_blocks_fresh_presses_until_current_success() {
    for body in [unknown_app(), refusal("conflict")] {
        let mut route = Route::new();
        route.list(vec![row("a", "signed_out"), row("b", "signed_out")]);
        let a = route.state.row_key("a").unwrap();
        let b = route.state.row_key("b").unwrap();
        let write = route
            .action(Press::Direct, |s, i| {
                s.press_row(&a, RowWrite::Reactivate, i)
            })
            .unwrap();
        route.operator_reply(write, body.clone());
        route.operator_reply(write, body);
        assert_eq!(
            route
                .reads
                .iter()
                .filter(|r| r.kind == ReadKind::List)
                .count(),
            2
        );
        assert!(!route.state.unrecognised());
        assert!(
            !route
                .state
                .row_notice("a")
                .unwrap()
                .contains("SECRET-MARKER")
        );
        route.action(Press::Direct, |s, i| {
            s.press_row(&b, RowWrite::Reactivate, i)
        });
        assert_eq!(
            route.writes.len(),
            1,
            "fresh press sent a write while refusal reread was withheld"
        );
        route.reply(&route.read(ReadKind::List), json!({}));
        route.action(Press::Direct, |s, i| {
            s.press_row(&b, RowWrite::Reactivate, i)
        });
        assert_eq!(
            route.writes.len(),
            1,
            "fresh press sent a write after refusal reread failed"
        );
        route.notice();
        route.list(vec![row("a", "signed_out"), row("b", "signed_out")]);
        route
            .action(Press::Direct, |s, i| {
                s.press_row(&b, RowWrite::Reactivate, i)
            })
            .unwrap();
        assert_eq!(route.writes[1].2["params"]["id"], "b");
    }
}

/// A change the vault refuses because the row changed since the list was
/// read names the row as the list shows it, and reads the list once, so the
/// sentence's "This page now shows the latest" is true.
#[test]
fn a_stale_change_names_its_row_and_reads_the_list_once() {
    let mut route = Route::new();
    route.list(vec![row("Work account", "signed_out")]);
    let key = route.state.row_key("Work account").unwrap();
    let lists = |route: &Route| {
        route
            .reads
            .iter()
            .filter(|r| r.kind == ReadKind::List)
            .count()
    };
    let before = lists(&route);
    let write = route
        .action(Press::Direct, |s, i| {
            s.press_row(&key, RowWrite::Reactivate, i)
        })
        .unwrap();
    route.operator_reply(write, refusal("conflict"));
    assert_eq!(
        route.state.row_notice("Work account").unwrap(),
        "Work account changed somewhere else before your change arrived, so nothing was changed. This page now shows the latest. Try again."
    );
    assert_eq!(lists(&route), before + 1, "the list is read once");
    assert_eq!(route.writes.len(), 1, "nothing is sent again on its own");
}

#[test]
fn start_by_id_not_found_is_an_item_refusal_not_admission_failure() {
    let mut route = Route::new();
    route.list(vec![row("a", "needs_sign_in")]);
    let key = route.state.row_key("a").unwrap();
    let start = route
        .action(Press::Direct, |s, i| {
            s.start_row(&key, super::super::rows::RowAction::SignInAgain, i)
        })
        .unwrap();
    route.start_reply(start, unknown_app());
    assert!(!route.state.unrecognised());
    assert_eq!(
        route.state.panel().unwrap().problem(),
        Some("This is no longer in the vault.")
    );
    assert_eq!(
        route
            .reads
            .iter()
            .filter(|r| r.kind == ReadKind::List)
            .count(),
        2
    );
    assert_eq!(route.writes.len(), 1);
}

fn run_hold(route: &mut Route, timer: u64) {
    for tick in 1..=30 {
        route.effects.extend(route.state.hold_tick(
            timer,
            &mut route.gate,
            route.now + crate::hold::TICK * tick,
        ));
    }
    route.flush();
}

#[test]
fn hold_keeps_its_own_target_and_drops_on_any_row_fact_change() {
    let original = provider_row("a", "one", "operator");
    let mut updates = vec![vec![]];
    for (field, value) in [
        ("incarnation", json!("two")),
        ("status", json!({"state":"needs_sign_in"})),
        (
            "condition",
            json!({"reason":"provider_ineligible","since_ms":123}),
        ),
        ("home_computer", json!("fed-computer:other")),
        ("fusiform_provider_id", json!("two")),
    ] {
        let mut updated = original.clone();
        updated[field] = value;
        updates.push(vec![updated]);
    }
    updates.push(vec![original.clone(), row("b", "ok")]);
    for (case, rows) in updates.into_iter().enumerate() {
        let mut route = Route::new();
        route.list(vec![original.clone()]);
        route.state.open_row("a");
        let key = route.state.row_key("a").unwrap();
        route.action(Press::Direct, |s, i| s.press_row(&key, RowWrite::Remove, i));
        let timer = route.state.hold_timer().unwrap();
        route.notice();
        route.list(rows);
        run_hold(&mut route, timer);
        if case == 6 {
            assert_eq!(route.writes.len(), 1, "an unchanged held row was dropped");
            assert_eq!(route.writes[0].2["params"]["id"], "a");
        } else {
            assert!(
                route.writes.is_empty(),
                "hold dispatched after row changed (case {case})"
            );
            assert!(route.state.hold_timer().is_none());
        }
    }
}

#[test]
fn holds_do_not_send_across_notice_route_loss_or_unrecognised_state() {
    for cause in ["notice", "route loss", "unrecognised"] {
        let mut route = Route::new();
        route.list(vec![row("a", "ok")]);
        route.state.open_row("a");
        let a = route.state.row_key("a").unwrap();
        route.action(Press::Direct, |s, i| s.press_row(&a, RowWrite::Remove, i));
        let timer = route.state.hold_timer().unwrap();
        match cause {
            "notice" => route.notice(),
            "route loss" => route.state.route_lost(),
            "unrecognised" => route.reply(&route.read(ReadKind::Providers), unknown_app()),
            _ => unreachable!(),
        }
        run_hold(&mut route, timer);
        assert!(route.writes.is_empty(), "hold dispatched after {cause}");
    }
}

#[test]
fn another_listing_of_the_open_row_lets_go_of_what_was_readied_but_not_a_sign_in() {
    let mut route = Route::new();
    route.list(vec![provider_row("a", "one", "operator"), row("b", "ok")]);
    assert!(
        !route.state.reopen_row("a"),
        "a closed row has no listing open"
    );
    assert!(route.state.open_row("a"));
    let a = route.state.row_key("a").unwrap();
    route.action(Press::Direct, |s, i| s.press_row(&a, RowWrite::SignOut, i));
    assert!(route.state.armed().is_some());
    assert!(route.state.reopen_row("a"));
    assert!(route.state.armed().is_none(), "sign out stayed armed");
    assert_eq!(route.state.opened_row(), Some("a"));
    route.action(Press::Direct, |s, i| s.press_row(&a, RowWrite::Remove, i));
    assert!(route.state.hold_timer().is_some());
    assert!(route.state.open_plan_picker(&a));
    assert!(route.state.reopen_row("a"));
    assert!(route.state.hold_timer().is_none(), "the hold went on");
    assert!(route.state.plan_picker_row().is_none());
    assert!(!route.state.reopen_row("b"), "b is not the open row");
    assert!(route.writes.is_empty());

    // While a sign-in is under way for the row, it stays where it started.
    route
        .action(Press::Direct, |s, i| {
            s.start_row(&a, super::super::rows::RowAction::SignInAgain, i)
        })
        .unwrap();
    assert_eq!(
        route.state.panel().and_then(|panel| panel.row_id()),
        Some("a")
    );
    assert!(!route.state.reopen_row("a"));
}

#[test]
fn escape_disarms_signout_repeat_cannot_confirm_and_assistive_press_is_once() {
    let mut route = Route::new();
    route.list(vec![row("a", "ok")]);
    route.state.open_row("a");
    let a = route.state.row_key("a").unwrap();
    route.action(Press::Direct, |s, i| s.press_row(&a, RowWrite::SignOut, i));
    assert!(route.state.armed().is_some());
    route.action(Press::Refused, |s, i| s.press_row(&a, RowWrite::SignOut, i));
    assert!(route.writes.is_empty());
    route.action(Press::Direct, |s, i| s.close(Close::Escape, i));
    assert!(route.state.armed().is_none(), "Escape left sign out armed");
    route.action(Press::Direct, |s, i| s.press_row(&a, RowWrite::SignOut, i));
    route.state.focus_left_row("a");
    assert!(route.state.armed().is_none());
    // The first readies it, the second is asked about, and the one after
    // the answer sends. One more only readies it again.
    for press in 0..4 {
        if press == 2 {
            assert!(route.writes.is_empty());
            route.confirm();
        }
        route.action(Press::Assistive, |s, i| {
            s.press_row(&a, RowWrite::Remove, i)
        });
    }
    assert_eq!(route.writes.len(), 1);
    assert_eq!(
        route.writes[0].2["params"],
        json!({"op":"admin.remove", "v":1, "id":"a"})
    );
}

#[test]
fn resolved_grant_only_revokes_from_its_own_row_and_membership_is_rechecked() {
    let mut route = Route::new();
    let mut a = row("a", "ok");
    a["permissions"] = json!(["ga", "declared", "settings", "unresolved"]);
    let mut b = row("b", "ok");
    b["permissions"] = json!(["gb"]);
    let grant = |id, label, selector| Grant {
        id,
        label,
        origin: GrantOrigin::HandGiven(crate::wire::connectors::GrantSelector {
            principal_kind: "enrolled",
            principal_id: label,
            selector_kind: "exact",
            selector,
            operation: "read",
        }),
    };
    let grants = [
        grant("ga", "routing", "a"),
        grant("gb", "broca", "b"),
        Grant {
            id: "declared",
            label: "declared",
            origin: GrantOrigin::Declared,
        },
        Grant {
            id: "settings",
            label: "settings",
            origin: GrantOrigin::Settings,
        },
    ];
    route.state.set_grants(&grants);
    route.list(vec![a.clone(), b.clone()]);
    route.state.open_row("a");
    let key = route.state.row_key("a").unwrap();
    assert_eq!(
        route
            .state
            .row_grants("a", &grants)
            .iter()
            .map(|g| g.label)
            .collect::<Vec<_>>(),
        ["routing"]
    );
    for id in ["gb", "declared", "settings", "unresolved"] {
        route.action(Press::Direct, |s, i| s.press_take_away(&key, id, i));
        assert!(route.state.hold_timer().is_none());
    }
    route.action(Press::Direct, |s, i| s.press_take_away(&key, "ga", i));
    let timer = route.state.hold_timer().unwrap();
    route.notice();
    route.list(vec![row("a", "ok"), b.clone()]);
    run_hold(&mut route, timer);
    assert!(
        route.writes.is_empty(),
        "revoked a grant no longer listed on the row"
    );
    route.notice();
    route.list(vec![a, b]);
    for _ in 0..2 {
        route.action(Press::Assistive, |s, i| s.press_take_away(&key, "ga", i));
    }
    assert!(route.writes.is_empty(), "sent before the person confirmed");
    route.confirm();
    route.action(Press::Assistive, |s, i| s.press_take_away(&key, "ga", i));
    assert_eq!(route.writes.len(), 1);
    assert_eq!(
        route.writes[0].2["params"],
        json!({"op":"admin.grant_revoke_v2","v":2,"principal_kind":"enrolled","principal_id":"routing","selector_kind":"exact","selector":"a","operation":"read"})
    );
}

#[test]
fn the_plan_picker_keeps_both_reviewed_versions_of_a_synced_key() {
    let sample: Value =
        serde_json::from_str(fixture!("sync-conflict-listing-v1.3/cases.json")).unwrap();
    let receiver = &sample["duplicate_merge"]["receiver"];
    let inventory = &sample["duplicate_merge"]["inventory"];
    let id = receiver["id"].as_str().unwrap();
    let mut entry = provider_row(id, "openai", "operator");
    entry["kind"] = json!("api_key");
    entry["incarnation"] = receiver["incarnation"].clone();
    entry["sync"] = inventory.clone();
    let items = inventory["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| json!({"item_id":one["item_id"],"version":one["version"]}))
        .collect::<Vec<_>>();
    assert_eq!(items.len(), 2);
    let mut route = Route::new();
    route.list(vec![entry]);
    route.state.open_row(id);
    let key = route.state.row_key(id).unwrap();
    assert!(route.state.open_plan_picker(&key));
    route
        .action(Press::Direct, |state, input| {
            state.pick_plan(&key, None, input)
        })
        .unwrap();
    assert_eq!(route.writes.len(), 1);
    assert_eq!(
        route.writes[0].2["params"],
        json!({"op":"admin.set_plan","v":2,"credential_id":id,"items":items})
    );
}

#[test]
fn picker_refuses_a_plan_no_longer_published_and_an_override_that_disappeared() {
    let mut route = Route::new();
    route.list(vec![provider_row("a", "one", "operator")]);
    let kind = ReadKind::Prices("one".into());
    route.reply(&route.read(kind.clone()), prices("one", true));
    route.reconnect();
    route.list(vec![provider_row("a", "one", "operator")]);
    route.state.open_row("a");
    let prices_read = route.read(kind);
    let a = route.state.row_key("a").unwrap();
    assert!(route.state.open_plan_picker(&a));
    assert_eq!(route.state.price_read("one").last_good.unwrap().len(), 1);
    route.reply(&prices_read, prices("one", false));
    route.action(Press::Direct, |s, i| s.pick_plan(&a, Some("pro"), i));
    assert!(route.writes.is_empty(), "a plan that is gone sent set_plan");
    assert!(route.state.open_plan_picker(&a));
    route.notice();
    route.list(vec![provider_row("a", "one", "detected")]);
    assert!(
        route.state.plan_picker_row().is_none(),
        "changed plan source left the picker open"
    );
    assert!(route.state.open_plan_picker(&a));
    route.action(Press::Direct, |s, i| s.pick_plan(&a, None, i));
    assert!(
        route.writes.is_empty(),
        "clear sent without an operator override"
    );
    route.notice();
    route.list(vec![provider_row("a", "one", "operator")]);
    assert!(route.state.open_plan_picker(&a));
    route
        .action(Press::Direct, |s, i| s.pick_plan(&a, None, i))
        .unwrap();
    assert_eq!(
        route.writes[0].2["params"],
        json!({"op":"admin.set_plan", "v":2, "credential_id":"a"})
    );
}

#[test]
fn look_only_sends_no_write_opens_no_page_and_copies_no_code() {
    let mut route = Route::new();
    route.providers();
    let mut condition = row("google", "ok");
    condition["condition"] = json!({"reason":"provider_verification_required","since_ms":7,"action_url":"https://accounts.google.com/"});
    route.list(vec![condition]);
    let key = route.state.row_key("google").unwrap();
    let link = PageLink::condition("https://accounts.google.com/").unwrap();
    let id = route.start_add();
    let count = route.writes.len();
    route.gate.look_only();
    route.start_reply(
        id,
        json!({"session":"one","mode":"device","url":"https://device.example/","user_code":"CODE"}),
    );
    route.action(Press::Assistive, |s, i| s.press_copy_code(id, i));
    route.action(Press::Direct, |s, i| s.press_page(id, i));
    route.action(Press::Direct, |s, i| s.press_condition_page(&key, &link, i));
    route.action(Press::Direct, |s, i| {
        s.press_row(&key, RowWrite::ClearCondition, i)
    });
    route.action(Press::Assistive, |s, i| s.close(Close::Escape, i));
    assert_eq!(route.writes.len(), count);
    assert!(route.pages.is_empty(), "look-only opened a page");
    assert!(route.clipboard.is_empty());
    route.action(Press::Direct, |s, i| s.close(Close::Place, i));
    route.effects.extend(route.state.open());
    route.flush();
    route.action(Press::Direct, |s, i| {
        s.start_add("apikey:openai", false, "", false, i)
    });
    assert_eq!(route.writes.len(), count);
}

#[test]
fn a_provider_reply_never_chooses_a_browser_or_changes_the_clipboard() {
    for mode in ["device", "loopback", "paste"] {
        let mut route = Route::new();
        route.providers();
        let id = route.start_add();
        route.start_reply(
            id,
            json!({"session":"test", "mode":mode, "url":"https://login.example/"}),
        );
        assert!(route.session.is_some());
        assert!(route.pages.is_empty(), "{mode} launched a browser");
        assert!(route.clipboard.is_empty());
        route.action(Press::Direct, |s, i| s.press_page(id, i));
        assert_eq!(route.pages, ["https://login.example/"]);
    }
}

#[test]
fn pages_and_clipboard_act_once_per_live_press() {
    let mut route = Route::new();
    route.providers();
    let id = route.start_add();
    route.start_reply(id, json!({"session":"one","mode":"device","url":"https://device.example/","url_complete":"https://device.example/complete","user_code":"CODE"}));
    assert!(route.pages.is_empty());
    route.action(Press::Refused, |s, i| s.press_copy_link(id, i));
    assert!(route.clipboard.is_empty());
    route.action(Press::Direct, |s, i| s.press_copy_link(id, i));
    assert_eq!(route.clipboard, ["https://device.example/"]);
    route.action(Press::Direct, |s, i| s.press_page(id, i));
    assert_eq!(route.pages, ["https://device.example/complete"]);
    route.action(Press::Refused, |s, i| s.press_page(id, i));
    route.action(Press::Direct, |s, i| s.press_page(id, i));
    route.action(Press::Assistive, |s, i| s.press_copy_code(id, i));
    assert_eq!(route.pages.len(), 2);
    assert_eq!(route.clipboard, ["https://device.example/", "CODE"]);
    let mut condition = row("google", "ok");
    condition["condition"] = json!({"reason":"provider_verification_required","since_ms":7,"action_url":"https://accounts.google.com/"});
    route.list(vec![condition]);
    let key = route.state.row_key("google").unwrap();
    let approved = PageLink::condition("https://accounts.google.com/").unwrap();
    let other = PageLink::condition("https://accounts.google.com/other").unwrap();
    route.action(Press::Direct, |s, i| {
        s.press_condition_page(&key, &other, i)
    });
    assert_eq!(route.pages.len(), 2);
    route.action(Press::Direct, |s, i| {
        s.press_condition_page(&key, &approved, i)
    });
    assert_eq!(route.pages[2], "https://accounts.google.com/");
}

#[test]
fn provider_admission_failure_keeps_rows_but_retires_secret_and_prevents_writes() {
    let mut route = Route::new();
    route.list(vec![row("a", "key_refused")]);
    let key = route.state.row_key("a").unwrap();
    let id = route
        .action(Press::Direct, |s, i| {
            s.start_row(&key, super::super::rows::RowAction::ReplaceKey, i)
        })
        .unwrap();
    route.start_reply(id, json!({"session":"one","mode":"key"}));
    assert!(
        route
            .state
            .set_secret(id, crate::wire::sealed::SecretText::new("secret".into()))
    );
    route.reply(&route.read(ReadKind::Providers), unknown_app());
    assert!(route.state.unrecognised());
    assert_eq!(route.state.rows().unwrap()[0].id, "a");
    assert!(route.state.panel().is_none());
    assert!(
        route
            .action(Press::Direct, |s, i| s.submit(id, i))
            .is_none()
    );
    assert!(
        route
            .action(Press::Direct, |s, i| s.start_row(
                &key,
                super::super::rows::RowAction::ReplaceKey,
                i
            ))
            .is_none()
    );
    assert_eq!(route.writes.len(), 1);
}

#[test]
fn pasted_callback_is_emptied_on_gate_refusal_and_never_opens_as_a_page() {
    let mut route = Route::new();
    route.providers();
    let id = route.start_add();
    route.start_reply(
        id,
        json!({"session":"one","mode":"paste","url":"https://login.example/"}),
    );
    let callback = "https://callback.invalid/?code=SECRET-MARKER";
    route
        .state
        .set_secret(id, crate::wire::sealed::SecretText::new(callback.into()));
    route.gate = Gate::just_activated(route.now);
    route.action(Press::Direct, |s, i| s.submit(id, i));
    assert!(
        !route.state.panel().unwrap().has_secret(),
        "a refused send kept the callback in the field"
    );
    assert_eq!(route.writes.len(), 1);
    route.gate = Gate::settled(route.now);
    route
        .state
        .set_secret(id, crate::wire::sealed::SecretText::new(callback.into()));
    let complete = route.action(Press::Direct, |s, i| s.submit(id, i)).unwrap();
    assert_eq!(route.writes[1].2["params"]["callback"], callback);
    assert!(
        route.pages.is_empty(),
        "neither start nor the pasted return address opens a page"
    );
    let body = serde_json::to_vec(&refusal("callback_invalid")).unwrap();
    assert!(route.state.complete_reply(complete, Ok(&body)).is_none());
    assert_eq!(
        route.state.panel().unwrap().problem(),
        Some("That isn’t the code or address from the page. Paste it again.")
    );
    assert!(!route.state.panel().unwrap().has_secret());
    assert!(
        route
            .action(Press::Direct, |s, i| s.submit(id, i))
            .is_none()
    );
}

#[test]
fn admitted_error_and_row_status_never_echo_provider_text() {
    let mut route = Route::new();
    let lines = crate::log::capture(|| {
        route.list(vec![row("a", "signed_out")]);
        let a = route.state.row_key("a").unwrap();
        let write = route
            .action(Press::Direct, |s, i| {
                s.press_row(&a, RowWrite::Reactivate, i)
            })
            .unwrap();
        route.operator_reply(write, refusal("needs_reauth"));
    });
    let row = &route.state.rows().unwrap()[0];
    let status = super::super::rows::row_status(row, None);
    assert_eq!(status.line.as_deref(), Some("Signed out"));
    assert!(!format!("{row:?} {status:?}").contains("SECRET-MARKER"));
    assert_eq!(route.state.row_notice("a"), Some("Sign in again first."));
    assert!(
        lines.iter().all(|line| !line.contains("SECRET-MARKER")),
        "provider marker was logged"
    );
    assert!(lines.iter().any(|line| line.contains("NeedsReauth")));
}

/// The pinned row with a verification condition, turned into one Google
/// suspended, in the vault's state `state`: the pinned examples hold
/// suspensions only as report receipts, and a suspension carries no page.
fn suspension(state: &str) -> Value {
    let pins: Value = serde_json::from_str(fixture!("login-conditions-v1/surfaces.json")).unwrap();
    let mut row = pins["connectors_condition"]["result"]["rows"][0].clone();
    row["condition"] = json!({"reason":"provider_suspended","since_ms":7});
    row["status"]["state"] = json!(state);
    row
}

/// The vault's recorded answer `case` to `admin.clear_condition`.
fn clear_reply(case: &str) -> Value {
    let pins: Value =
        serde_json::from_str(fixture!("login-conditions-v1/consumer-ops.json")).unwrap();
    pins[case].clone()
}

#[test]
fn google_restored_access_sends_one_clear_for_the_row_it_was_pressed_on() {
    use super::super::rows::RowAction;

    const ID: &str = "oauth:antigravity:condition-fixture";
    let mut route = Route::new();
    let suspended = suspension("needs_sign_in");
    let other = row("other", "needs_sign_in");
    route.list(vec![suspended.clone(), other.clone()]);
    let key = route.state.row_key(ID).unwrap();

    // Neither a sign-in nor turning the account back on starts from it,
    // closed or open.
    for open in [false, true] {
        if open {
            assert!(route.state.open_row(ID));
        }
        route.action(Press::Direct, |s, i| {
            s.start_row(&key, RowAction::SignInAgain, i)
        });
        route.action(Press::Direct, |s, i| {
            s.press_row(&key, RowWrite::Reactivate, i)
        });
    }
    assert!(route.writes.is_empty(), "{:?}", route.writes);

    // A row or condition replaced since the press's row was drawn
    // authorizes nothing. On a working row a suspension outside Antigravity
    // would still offer a clear, in other words, so losing the group must
    // refuse the press too.
    let working = suspension("ok");
    route.notice();
    route.list(vec![working.clone(), other.clone()]);
    let working_key = route.state.row_key(ID).unwrap();
    for (field, value) in [
        ("incarnation", json!("00000000000000000000000000000002")),
        (
            "condition",
            json!({"reason":"provider_verification_required","since_ms":7}),
        ),
        (
            "condition",
            json!({"reason":"provider_suspended","since_ms":8}),
        ),
        ("groups", json!(["llm-provider"])),
        ("status", json!({"state":"signed_out"})),
    ] {
        let mut replaced = working.clone();
        replaced[field] = value;
        route.notice();
        route.list(vec![replaced, other.clone()]);
        route.action(Press::Direct, |s, i| {
            s.press_row(&working_key, RowWrite::ClearCondition, i)
        });
        assert!(route.writes.is_empty(), "sent after {field} changed");
    }
    route.notice();
    route.list(vec![suspended.clone(), other.clone()]);

    // A press the gate refuses sends nothing.
    route.action(Press::Refused, |s, i| {
        s.press_row(&key, RowWrite::ClearCondition, i)
    });
    assert!(route.writes.is_empty());

    let write = route
        .action(Press::Direct, |s, i| {
            s.press_row(&key, RowWrite::ClearCondition, i)
        })
        .expect("a live press clears the condition");
    route.action(Press::Assistive, |s, i| {
        s.press_row(&key, RowWrite::ClearCondition, i)
    });
    assert_eq!(route.writes.len(), 1, "a second press while one is out");
    assert_eq!(route.writes[0].1, WriteKind::Operator);
    assert_eq!(
        route.writes[0].2,
        json!({"method":"operator.op","params":{"op":"admin.clear_condition","v":1,"credential_id":ID}})
    );

    // A refusal says why, reads the list again and sends nothing more.
    let reads = route.reads.len();
    route.operator_reply(write, clear_reply("clear_not_found"));
    assert_eq!(
        route.state.row_notice(ID),
        Some("This is no longer in the vault.")
    );
    assert_eq!(route.reads.len(), reads + 1);
    route.list(vec![suspended.clone(), other.clone()]);
    assert_eq!(route.writes.len(), 1, "a refused clear was sent again");

    // So does a call that never arrived.
    let write = route
        .action(Press::Direct, |s, i| {
            s.press_row(&key, RowWrite::ClearCondition, i)
        })
        .unwrap();
    route.effects.extend(route.state.operator_reply(
        write,
        Err(&subc_client_rs::CallError::OutcomeUnknown(
            "timed out".into(),
        )),
    ));
    route.flush();
    assert!(route.state.row_notice(ID).is_some());
    assert_eq!(route.writes.len(), 2, "a lost clear was sent again");

    let write = route
        .action(Press::Direct, |s, i| {
            s.press_row(&key, RowWrite::ClearCondition, i)
        })
        .unwrap();
    route.operator_reply(write, clear_reply("clear_applied"));
    assert_eq!(route.state.row_notice(ID), None);
    assert_eq!(route.writes.len(), 3);

    // The next read shows what remains: here, a sign-in that still needs
    // doing, which the row offers again. The other account never changed.
    let mut cleared = suspended.clone();
    cleared.as_object_mut().unwrap().remove("condition");
    route.notice();
    route.list(vec![cleared, other]);
    let rows = route.state.rows().unwrap();
    for row in rows {
        let status = super::super::rows::row_status(row, None);
        assert_eq!(status.line.as_deref(), Some("Needs a new sign-in"));
    }
    assert!(super::actions::has_row_action(
        &rows[0],
        false,
        RowAction::SignInAgain
    ));
    assert_eq!(route.writes.len(), 3);
    assert!(
        route
            .writes
            .iter()
            .all(|(_, _, body)| body["params"]["credential_id"] == ID)
    );
}

#[test]
fn a_look_only_window_sends_no_clear_for_a_suspension() {
    let mut route = Route::new();
    route.list(vec![suspension("signed_out")]);
    let key = route
        .state
        .row_key("oauth:antigravity:condition-fixture")
        .unwrap();
    route.gate.look_only();
    for press in [Press::Direct, Press::Assistive] {
        route.action(press, |s, i| s.press_row(&key, RowWrite::ClearCondition, i));
    }
    assert!(route.writes.is_empty());
}

mod at_home;
mod outlast;
mod rewatch;
mod versions;

mod withdrawn;

mod second_key;

mod access_card;
mod gateway_models;
mod moving;
mod needed_scopes;
mod rescope;

mod second_account;

mod other_account;

mod this_computer_only;

/// A removal whose answer never came, or came and couldn't be read, may have
/// been made: the row asks for a look at the list. One that certainly never
/// left, or that the router turned away, says only that.
#[test]
fn a_removal_that_may_have_arrived_asks_for_a_look_at_the_list() {
    use subc_client_rs::CallError;
    let turned_away = CallError::RouteDead(Box::new(subc_protocol::ErrorBody::new(
        "unknown_channel",
        "the route is no longer open",
    )));
    for (error, uncertain) in [
        (CallError::OutcomeUnknown("timed out".into()), true),
        (
            CallError::NotSent("the answer couldn't be read".into()),
            true,
        ),
        (crate::wire::no_link(), false),
        (turned_away, false),
    ] {
        let mut route = Route::new();
        route.list(vec![row("a", "ok")]);
        route.state.open_row("a");
        let a = route.state.row_key("a").unwrap();
        let sent = [0, 1, 2, 3].map(|press| {
            if press == 2 {
                route.confirm();
            }
            route.action(Press::Assistive, |s, i| {
                s.press_row(&a, RowWrite::Remove, i)
            })
        });
        assert_eq!(route.writes.len(), 1);
        let write = sent.into_iter().flatten().next().unwrap();
        let more = route.state.operator_reply(write, Err(&error));
        route.effects.extend(more);
        route.flush();
        let notice = route.state.row_notice("a").unwrap();
        assert_eq!(
            notice.ends_with("Look at the list before trying again."),
            uncertain,
            "{error:?}: {notice}"
        );
        assert_eq!(route.writes.len(), 1, "sent again by itself");
    }
}

/// `panel_key_note` finds the catalog key entry a sign-in panel asks a key
/// for, and never lends another key's or an account's note to it.
#[test]
fn panel_key_note_belongs_to_the_key_being_typed_alone() {
    use crate::sign_ins::rows::RowAction;

    let sample: Value =
        serde_json::from_str(fixture!("login-provider-note-v1/login-providers.json")).unwrap();
    let expected = "Without billing, Google may use what you send to improve its products, except in the EEA, Switzerland and the UK.";
    let key_row = |id: &str, provider: Option<&str>, model_provider: Option<&str>| {
        // A refused key offers ReplaceKey without opening the row first.
        let mut value = row(id, "key_refused");
        value["kind"] = json!("api_key");
        value["provider"] = json!(provider);
        value["fusiform_provider_id"] = json!(model_provider);
        value
    };
    let mut account = row("oauth:google", "needs_sign_in");
    account["kind"] = json!("account");
    account["fusiform_provider_id"] = json!("google");

    let catalog = sample["cases"]["desktop"]["body"].clone();
    let fresh_route = |rows: Vec<Value>| {
        let mut route = Route::new();
        route.list(rows);
        route.reply(&route.read(ReadKind::Providers), catalog.clone());
        route
    };

    // Added from Add: the entry's own note is on the panel from the start,
    // before the vault has even opened its key step, and stays once open.
    let mut route = fresh_route(Vec::new());
    let add = route
        .action(Press::Direct, |s, i| {
            s.start_add("apikey:google", false, "", false, i)
        })
        .unwrap();
    let panel = route.state.panel().unwrap();
    assert_eq!(route.state.panel_key_note(panel), Some(expected));
    route.start_reply(add, json!({"session":"one","mode":"key"}));
    let panel = route.state.panel().unwrap();
    assert_eq!(route.state.panel_key_note(panel), Some(expected));

    // Replacing a saved key: under the entry's own id, under a named id, or
    // under an id the person gave with only the provider naming the entry.
    // Another provider's key and another provider's sign-in get none.
    let rows = vec![
        key_row("apikey:google", Some("google"), Some("google")),
        key_row("apikey:google:work", None, Some("google")),
        key_row("my-key", Some("google"), Some("google")),
        key_row(
            "apikey:google-vertex",
            Some("google-vertex"),
            Some("google"),
        ),
        key_row("apikey:openai", Some("openai"), Some("openai")),
        account,
    ];
    for (id, action, wanted) in [
        ("apikey:google", RowAction::ReplaceKey, Some(expected)),
        ("apikey:google:work", RowAction::ReplaceKey, Some(expected)),
        ("my-key", RowAction::ReplaceKey, Some(expected)),
        ("apikey:google-vertex", RowAction::ReplaceKey, None),
        ("apikey:openai", RowAction::ReplaceKey, None),
        ("oauth:google", RowAction::SignInAgain, None),
    ] {
        let replace = action == RowAction::ReplaceKey;
        let mut route = fresh_route(rows.clone());
        let key = route.state.row_key(id).unwrap();
        let started = route
            .action(Press::Direct, |s, i| s.start_row(&key, action, i))
            .unwrap();
        let panel = route.state.panel().unwrap();
        assert_eq!(
            route.state.panel_key_note(panel),
            wanted,
            "{id} before start reply"
        );
        if replace {
            route.start_reply(started, json!({"session":"one","mode":"key"}));
            let panel = route.state.panel().unwrap();
            assert_eq!(
                route.state.panel_key_note(panel),
                wanted,
                "{id} once the panel is answered"
            );
        }
    }

    // Switching from one provider's key to another's takes the first note
    // away and brings it back when the person returns to that provider.
    let mut route = fresh_route(rows);
    let google = route.state.row_key("apikey:google").unwrap();
    route
        .action(Press::Direct, |s, i| {
            s.start_row(&google, RowAction::ReplaceKey, i)
        })
        .unwrap();
    assert_eq!(
        route.state.panel_key_note(route.state.panel().unwrap()),
        Some(expected)
    );
    route.action(Press::Direct, |s, i| {
        s.close(crate::sign_ins::state::Close::Panel, i)
    });
    assert!(route.state.panel().is_none());
    let openai = route.state.row_key("apikey:openai").unwrap();
    route
        .action(Press::Direct, |s, i| {
            s.start_row(&openai, RowAction::ReplaceKey, i)
        })
        .unwrap();
    assert_eq!(
        route.state.panel_key_note(route.state.panel().unwrap()),
        None
    );
    route.action(Press::Direct, |s, i| {
        s.close(crate::sign_ins::state::Close::Panel, i)
    });
    route
        .action(Press::Direct, |s, i| {
            s.start_row(&google, RowAction::ReplaceKey, i)
        })
        .unwrap();
    assert_eq!(
        route.state.panel_key_note(route.state.panel().unwrap()),
        Some(expected)
    );
}
