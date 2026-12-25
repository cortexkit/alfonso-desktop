//! The names the routing page gives accounts that routing itself gave no
//! label: looked up in the vault's rows as Sign-ins & keys names them, read
//! through Sign-ins & keys' existing vault reader while a window names them.

use std::time::{Duration, Instant};

use alfonso_core::panes::settings::navigation::{RoutingPlace, Tab};
use alfonso_core::sign_ins::rows as sign_in_rows;
use alfonso_core::sign_ins::state::{ReadKind, State as Vault};
use alfonso_core::wire::routing_page::simulation_reply;
use rune::Runtime;
use serde_json::{Value, json};

use super::{answer, pane, part, says, unread};
use crate::screen_tests::{rect_of, settle};
use crate::shown::Shown;
use crate::source::Live;
use crate::source::reach::fake::Recorder;
use crate::source::routing_page as source;
use crate::state::{App, FIRST};

/// A label from the vault on one row, an unlabelled key matched by its
/// `account_id`, two alike keys of one service, one key the vault doesn't
/// list, and a label routing itself gave.
const LABELLED: &str = "apikey:xai:labelled";
const PLAIN_ACCOUNT: &str = "provider-acct-xai-2";
const TWIN_A: &str = "apikey:xai:twin-a";
const TWIN_B: &str = "apikey:xai:twin-b";
const UNLISTED: &str = "apikey:xai:unlisted";
const ROUTED_LABEL: &str = "apikey:xai:routed";

const DAY_MS: i64 = 86_400_000;

fn vault_rows() -> Vec<Value> {
    let now: i64 = 1_798_200_000_000;
    let key = |id: &str, name: &str, label: Value, added: i64| {
        json!({
            "id": id, "incarnation": "1", "kind": "api_key", "name": name,
            "label": label, "category": "ai_models", "added_at_ms": added,
            "status": {"state": "ok"}, "setup": [], "permissions": [],
        })
    };
    let mut by_account = key(
        "apikey:xai:vault-plain",
        "xAI Work",
        Value::Null,
        now - 5 * DAY_MS,
    );
    by_account["account_id"] = json!(PLAIN_ACCOUNT);
    vec![
        key(LABELLED, "xAI", json!("Studio"), now - 20 * DAY_MS),
        by_account,
        key(TWIN_A, "xAI", Value::Null, now - 10 * DAY_MS),
        key(TWIN_B, "xAI", Value::Null, now - 2 * DAY_MS),
        key(ROUTED_LABEL, "xAI", json!("Vault label"), now - 9 * DAY_MS),
    ]
}

/// The recorded v1.2 page with the five kinds of account on its plan.
fn page_value() -> Value {
    let recorded: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/route-settings-page-v1.2/page.json"
    )))
    .unwrap();
    let mut page = recorded["built-in"]["reply"]["result"].clone();
    page["plans"][1]["accounts"] = json!([
        {"account_id": LABELLED, "label": null, "state": "ready"},
        {"account_id": PLAIN_ACCOUNT, "label": null, "state": "ready"},
        {"account_id": TWIN_A, "label": null, "state": "ready"},
        {"account_id": TWIN_B, "label": null, "state": "ready"},
        {"account_id": UNLISTED, "label": null, "state": "ready"},
        {"account_id": ROUTED_LABEL, "label": "From routing", "state": "ready"},
    ]);
    page
}

struct VaultLink {
    here: std::sync::Arc<Recorder>,
    live: Option<Live>,
    _daemon: crate::source::reach::fake::Daemon,
}

impl VaultLink {
    fn start(rows: &[Value]) -> Self {
        let here = Recorder::new();
        let list = json!({"result": {"rows": rows}}).to_string();
        let providers = json!({"result": {"providers": []}}).to_string();
        here.reply("connectors.list", list)
            .reply("login.providers", providers)
            .events("connectors.watch", Vec::new());
        let live = Live::for_avatar_benchmark(std::sync::Arc::new(|| {}));
        let _daemon = here.serve_all_here(&live);
        Self {
            here,
            live: Some(live),
            _daemon,
        }
    }

    fn lists_asked(&self) -> usize {
        self.here
            .asked()
            .iter()
            .filter(|asked| asked.method == "connectors.list")
            .count()
    }

    fn attach(&mut self, rt: &mut Runtime<App>) {
        let live = self.live.take().expect("the link attaches once");
        rt.update(move |s, _| {
            let consumer = live.document_consumer().expect("the stand-in client");
            let epoch = consumer.current_epoch();
            s.data.sign_ins_transport_epoch = Some(epoch);
            *s.live = Some(live);
        });
    }
}

#[track_caller]
fn until(rt: &mut Runtime<App>, what: &str, done: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(rt) {
        assert!(Instant::now() < deadline, "never saw {what}");
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(3));
    }
    settle(rt, 2);
}

fn idle(rt: &mut Runtime<App>, frames: usize) {
    for _ in 0..frames {
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn to_plans(rt: &mut Runtime<App>, tab: Tab) {
    let pane_id = pane(rt, FIRST);
    rt.update(move |s, tx| {
        let window = s.windows.id_of(FIRST);
        super::super::go_to(s, window, pane_id, RoutingPlace::on(tab), tx);
    });
    settle(rt, 3);
}

fn labels(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| Some(element.label?.to_string()))
        .collect()
}

fn text_rect(rt: &Runtime<App>, words: &str) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.text.as_deref() == Some(words))
        .map(|element| element.rect)
}

#[test]
fn a_name_from_the_vault_takes_its_place_once_the_list_arrives() {
    let rows = vault_rows();
    let mut link = VaultLink::start(&rows);
    link.here.hold_replies("connectors.list");

    let mut rt = unread();
    answer(&mut rt, &page_value());
    link.attach(&mut rt);
    idle(&mut rt, 10);
    assert_eq!(
        link.lists_asked(),
        0,
        "the Tasks tab names no unlabelled account here, so it asks for nothing"
    );

    to_plans(&mut rt, Tab::Plans);
    until(&mut rt, "the vault's list read", |_| link.lists_asked() > 0);
    idle(&mut rt, 10);
    for id in [LABELLED, PLAIN_ACCOUNT, TWIN_A, TWIN_B, UNLISTED] {
        assert!(
            !says(&rt, id),
            "{id} shows before the vault's list has come"
        );
    }
    assert!(says(&rt, "From routing"));

    let cards_before = [part(&rt, "plan-example-ai"), part(&rt, "plan-openai")]
        .map(|key| rect_of(&rt, &key).unwrap());
    assert!(says(&rt, "API key"), "what the keys are is known");
    // The one entry that isn't a key by its id.
    let plain_rect_before = text_rect(&rt, "Sign-in").unwrap();

    link.here.release_replies("connectors.list");
    let (now_ms, zone) = (rt.state.fleet_model().now, rt.state.zone());
    let twin_a_name = format!(
        "xAI · {}",
        sign_in_rows::added(1_798_200_000_000 - 10 * DAY_MS, now_ms, zone).unwrap()
    );
    let twin_b_name = format!(
        "xAI · {}",
        sign_in_rows::added(1_798_200_000_000 - 2 * DAY_MS, now_ms, zone).unwrap()
    );
    assert_ne!(twin_a_name, twin_b_name);

    until(&mut rt, "the vault's names on the bars", |rt| {
        says(rt, "Studio")
            && says(rt, "xAI Work")
            && says(rt, &twin_a_name)
            && says(rt, &twin_b_name)
    });

    for id in [LABELLED, PLAIN_ACCOUNT, TWIN_A, TWIN_B] {
        assert!(!says(&rt, id), "{id} was replaced by its vault name");
    }
    assert!(
        says(&rt, UNLISTED),
        "a key the vault doesn't list keeps its id"
    );
    assert!(says(&rt, "From routing"), "a label from routing wins");
    assert!(!says(&rt, "Vault label"));
    assert!(
        labels(&rt)
            .iter()
            .all(|label| !label.contains("apikey:") || label == UNLISTED),
        "{:?}",
        labels(&rt)
    );

    let cards_after = [part(&rt, "plan-example-ai"), part(&rt, "plan-openai")]
        .map(|key| rect_of(&rt, &key).unwrap());
    assert_eq!(cards_after, cards_before, "nothing else moved on the page");
    assert_eq!(
        text_rect(&rt, "xAI Work"),
        Some(plain_rect_before),
        "the name came in its own place"
    );
    assert!(link.here.asked().iter().all(|asked| !asked.write));
}

/// An address as long as Apple's private ones stands whole on one line. A
/// longer name stays on one line too, cut in its middle, and is whole in the
/// spoken label.
#[test]
fn an_accounts_name_never_breaks_inside_a_word() {
    const ADDRESS: &str = "a1b2c3d4e5@privaterelay.example.com";
    let long = format!("a-name-as-long-as-nobody-would-type-it-{ADDRESS}");
    let mut page = page_value();
    page["plans"][0]["accounts"] = json!([
        {"account_id": "one", "label": "Short", "state": "ready"},
        {"account_id": "two", "label": ADDRESS, "state": "ready"},
        {"account_id": "three", "label": long, "state": "ready"},
    ]);
    let mut rt = unread();
    answer(&mut rt, &page);
    to_plans(&mut rt, Tab::Plans);
    let named = |name: &str| {
        rt.elements()
            .into_iter()
            .find(|element| !element.exiting && element.text.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("{name} is drawn"))
    };
    let (short, address, cut) = (named("Short"), named(ADDRESS), named(&long));
    assert!(!address.text_cut, "{ADDRESS} is whole: {:?}", address.rect);
    assert!(cut.text_cut, "the longest gives way in its middle");
    assert_eq!(address.rect[3], short.rect[3], "one line");
    assert_eq!(cut.rect[3], short.rect[3], "one line");
    assert!(labels(&rt).contains(&long));
}

#[test]
fn a_look_only_window_shows_the_names_too_and_writes_nothing() {
    let rows = vault_rows();
    let mut link = VaultLink::start(&rows);

    let mut rt = unread();
    rt.update(|s, _| s.windows.get_mut(FIRST).gate.look_only());
    link.attach(&mut rt);
    answer(&mut rt, &page_value());
    to_plans(&mut rt, Tab::Plans);
    until(&mut rt, "the vault's names on the bars", |rt| {
        says(rt, "Studio") && says(rt, "xAI Work")
    });

    assert!(rt.state.windows.get(FIRST).gate.looks_only());
    assert!(!says(&rt, PLAIN_ACCOUNT));
    assert!(link.here.asked().iter().all(|asked| !asked.write));
}

/// The vault's list held in Sign-ins & keys' state, without a connection.
fn held_vault(rows: &[Value]) -> Vault {
    let mut vault = Vault::default();
    // `open` sets the flag without emitting reads on a closed route; `reconnect`
    // then opens the route and issues the list and catalog reads, as a live one.
    assert!(vault.open().is_empty());
    let effects = vault.reconnect();
    let list = json!({"result": {"rows": rows}}).to_string();
    let providers = json!({"result": {"providers": []}}).to_string();
    let mut pending: Vec<_> = effects
        .into_iter()
        .filter_map(|effect| match effect {
            alfonso_core::sign_ins::state::Effect::Read(read) => Some(read),
            _ => None,
        })
        .collect();
    while let Some(read) = pending.pop() {
        let body = if read.kind == ReadKind::List {
            &list
        } else if read.kind == ReadKind::Providers {
            &providers
        } else {
            continue;
        };
        for effect in vault.read_reply(&read, Ok(body.as_bytes())) {
            if let alfonso_core::sign_ins::state::Effect::Read(next) = effect {
                pending.push(next);
            }
        }
    }
    assert!(vault.rows().is_some());
    vault
}

#[test]
fn vault_names_reach_notices_simulation_and_the_paid_key_question_spoken() {
    let rows = vault_rows();
    let vault = held_vault(&rows);
    let mut page = page_value();
    let task = page["tasks"][0]["id"].as_str().unwrap().to_owned();
    page["notices"] = json!([{
        "code": "one_account_left", "task": task, "percent": 100.0, "jobs": 40,
        "account": {"plan": "openai", "account_id": PLAIN_ACCOUNT, "label": null},
    }]);

    // Notices on the Tasks tab.
    let mut rt = unread();
    answer(&mut rt, &page);
    rt.update(|s, _| Shown::quiet(&mut s.panes.sign_ins).vault = vault);
    settle(&mut rt, 3);
    to_plans(&mut rt, Tab::Tasks);
    assert!(says(
        &rt,
        "Only xAI Work on OpenAI has quota for those jobs."
    ));
    assert!(!says(
        &rt,
        "Only provider-acct-xai-2 on OpenAI has quota for those jobs."
    ));

    // The Simulation tab's answer names the sign-in it runs on.
    to_plans(&mut rt, Tab::Simulation);
    let mut calls = Vec::new();
    rt.update(|s, _| calls = crate::source::routing_page::tests::calls(s));
    let (window, number) = calls
        .into_iter()
        .find_map(|call| match call {
            source::Request::Simulation { window, number, .. } => Some((window, number)),
            _ => None,
        })
        .expect("the simulation tab asked for a job");
    let mut sim: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/route-settings-draft-3/simulate.reply.json"
    )))
    .unwrap();
    if let Some(result) = sim.get("result").cloned() {
        sim = result;
    }
    sim["base"] = page["base"].clone();
    sim["catalog"] = page["catalog"].clone();
    sim["pick"]["plan"] = json!("openai");
    sim["pick"]["billing"] = json!("subscription");
    sim["pick"]["account"] = json!({"account_id": PLAIN_ACCOUNT, "label": null});
    let sim = simulation_reply(sim.to_string().as_bytes()).unwrap();
    rt.update(move |s, _| {
        source::take(
            &mut s.data,
            source::Answer::Simulated {
                window,
                number,
                reply: Box::new(Ok(sim)),
            },
        );
    });
    settle(&mut rt, 3);
    assert!(
        rt.elements().iter().any(|e| !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|t| t.contains("OpenAI, xAI Work sign-in."))),
        "the simulation names the vault's key: {:?}",
        rt.elements()
            .iter()
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
    );
    assert!(rt.elements().iter().all(|e| {
        !e.text
            .as_deref()
            .unwrap_or_default()
            .contains(PLAIN_ACCOUNT)
    }));

    // The question about a paid key, where routing named its plan by the
    // key's account id: on screen, spoken on the card and in the dialog.
    let mut question_page = page_value();
    let mut plan = question_page["plans"][1].clone();
    plan["id"] = json!(PLAIN_ACCOUNT);
    plan["billing"] = json!("pay_per_token");
    plan["accounts"] = json!([
        {"account_id": PLAIN_ACCOUNT, "label": null, "state": "ready"}
    ]);
    question_page["plans"] = json!([plan]);
    question_page["notices"] = json!([]);
    question_page["paid_choice"] = json!({
        "jobs_refused": true,
        "plans": [{"id": PLAIN_ACCOUNT, "locked": null}],
    });

    let mut rt = unread();
    answer(&mut rt, &question_page);
    rt.update(|s, _| Shown::quiet(&mut s.panes.sign_ins).vault = held_vault(&rows));
    to_plans(&mut rt, Tab::Tasks);
    let spoken = "No job can run by itself. You have no subscription, and Fonsos may not \
                  use your xAI Work key by themselves yet. Each use costs money.";
    assert!(
        labels(&rt).iter().any(|label| label == spoken),
        "{:?}",
        labels(&rt)
    );

    rt.update(|s, tx| crate::dialog::paid_choice::open(s, PLAIN_ACCOUNT, tx));
    settle(&mut rt, 3);
    assert!(says(&rt, "xAI Work charges for each use."));
    for element in rt.elements().into_iter().filter(|element| !element.exiting) {
        for said in [element.text.as_deref(), element.label.as_deref()]
            .into_iter()
            .flatten()
        {
            assert!(
                !said.contains(PLAIN_ACCOUNT),
                "{said} names the account's id"
            );
        }
    }
}
