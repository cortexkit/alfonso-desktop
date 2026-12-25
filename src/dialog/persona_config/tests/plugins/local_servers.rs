//! A local server's plugin on the Plugins tab: a program on this computer
//! that Service Connections serves as a plugin. Its grant names the digest
//! of the server's settings entry as the overview the page drew gives it,
//! pinned by `fixtures/connections-local-mcp-v1.4`; a plugin served from an
//! address names none. A grant with no digest to name is never sent.

use std::sync::{Arc, Mutex};

use alfonso_core::wire::Op;
use rune::Runtime;
use serde_json::{Value, json};

use super::{note, open_page, page_open, switch, wait_for, window};
use crate::dialog::Dialog;
use crate::dialog::details::tests::{Calls, press, sent, text};
use crate::dialog::persona_config::SAVE;
use crate::screen_tests::settle;
use crate::shown::Shown;
use crate::state::App;

const FILES: &str = "@local/plugin-acme-files";
const DRIVE: &str = super::DRIVE;
/// The digest of the local server's settings entry once the program
/// changed: any digest other than the recorded one.
const CHANGED: &str = "7b62416d792bd53e468c7c678b51c238d54a092dc9c1c047ca3944d725396b6b";

fn grants() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../fixtures/connections-local-mcp-v1.4/grant.json"
    ))
    .expect("the pinned grants")
}

/// The overview Service Connections recorded with the added local server,
/// with the server's digest `digest`.
fn overview(digest: &str) -> Value {
    let mut body: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/connections-local-mcp-v1.4/overview.json"
    ))
    .expect("the pinned overview");
    body["connections"][0]["server_digest"] = json!(digest);
    // Another digest of the whole answer, as a changed overview has.
    body["digest"] = json!(format!("sha256:{digest}"));
    body
}

/// The digest the recorded overview gives the local server.
fn recorded_digest() -> String {
    grants()["accepted"]["request"]["params"]["server_digest"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Both plugins installed and off: the local server's and one served from
/// an address.
fn list() -> Value {
    json!({"result": {"plugins": [
        {"package": FILES, "state": "none"},
        {"package": DRIVE, "state": "none"},
    ]}})
}

/// The page's window, with Service Connections answering each grant with
/// the recorded reply `grant` and its overview with what `served` holds
/// when it is read.
fn served_window(grant: &str, served: &Arc<Mutex<Value>>) -> (Runtime<App>, String, Calls) {
    let reply = grants()[grant]["reply"]["body"].clone();
    let (mut rt, id, calls) = window("configure", list(), reply);
    let served = Arc::clone(served);
    rt.update(move |s, _| {
        Shown::quiet(&mut s.data.connections).calls =
            Some(Arc::new(move |request: &alfonso_core::wire::Request| {
                let body: Value = serde_json::from_slice(&request.2).unwrap();
                (body["method"] == "connections.overview").then(|| {
                    let overview = served.lock().unwrap().clone();
                    Ok(serde_json::to_vec(&json!({ "result": overview })).unwrap())
                })
            }));
    });
    (rt, id, calls)
}

/// The digest of the local server in the overview the app holds.
fn held_digest(rt: &Runtime<App>) -> Option<String> {
    rt.state
        .data
        .connections
        .overview
        .as_ref()?
        .connections
        .iter()
        .find(|row| row.plugin.as_deref() == Some(FILES))?
        .server_digest
        .clone()
}

/// How many times the overview was read.
fn overview_reads(rt: &Runtime<App>) -> usize {
    crate::source::connections::waits_for_test(&rt.state)
        .iter()
        .filter(|(method, _)| method == "connections.overview")
        .count()
}

/// The page reads the overview while it is open. One press on Save grants
/// the local server's plugin naming the digest the page drew, exactly as
/// recorded, and the plugin served from an address naming none; the press
/// authorizes exactly those calls.
#[test]
fn a_local_servers_grant_names_the_digest_the_page_drew() {
    let served = Arc::new(Mutex::new(overview(&recorded_digest())));
    let (mut rt, id, calls) = served_window("accepted", &served);
    open_page(&mut rt);
    wait_for(&mut rt, "the overview", |rt| {
        held_digest(rt) == Some(recorded_digest())
    });
    switch(&mut rt, FILES);
    switch(&mut rt, DRIVE);
    wait_for(&mut rt, "two changes", |rt| {
        note(rt).as_deref() == Some("2 changes")
    });
    let _ = crate::gate::take_authorized();
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the grants", |_| {
        !sent(&calls, Op::PluginAccessGrant).is_empty()
    });
    settle(&mut rt, 10);
    let recorded = grants()["accepted"]["request"]["params"].clone();
    assert_eq!(recorded["package"], FILES);
    let expected = [
        json!({"agent_id": id, "package": FILES, "server_digest": recorded_digest()}),
        json!({"agent_id": id, "package": DRIVE}),
    ];
    assert_eq!(sent(&calls, Op::PluginAccessGrant), expected);
    wait_for(&mut rt, "the details again", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Details(_)))
    });
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&authorized[0].choice).unwrap(),
        json!(
            expected
                .iter()
                .map(|params| json!({"method": "plugin_access.grant", "params": params}))
                .collect::<Vec<_>>()
        )
    );
}

/// A press on Save drawn while the overview gave the server's earlier
/// digest does nothing once a newer overview is drawn: it never sends the
/// digest the person didn't see, nor the one they did. A fresh press names
/// the digest drawn now.
#[test]
fn a_press_drawn_before_the_overview_changed_sends_nothing() {
    let served = Arc::new(Mutex::new(overview(&recorded_digest())));
    let (mut rt, id, calls) = served_window("accepted", &served);
    open_page(&mut rt);
    wait_for(&mut rt, "the overview", |rt| {
        held_digest(rt) == Some(recorded_digest())
    });
    switch(&mut rt, FILES);
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    let kept = crate::dialog::persona_config::save_as_drawn(&rt.state, crate::state::FIRST)
        .expect("Save is drawn");
    *served.lock().unwrap() = overview(CHANGED);
    rt.update(|s, _| crate::source::connections::frame_for_test(s, &format!("sha256:{CHANGED}")));
    wait_for(&mut rt, "the changed overview", |rt| {
        held_digest(rt).as_deref() == Some(CHANGED)
    });
    settle(&mut rt, 3);
    let _ = crate::gate::take_authorized();
    rt.update(move |s, tx| kept(s, tx));
    settle(&mut rt, 10);
    assert!(sent(&calls, Op::PluginAccessGrant).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert!(page_open(&rt));
    press(&mut rt, SAVE);
    settle(&mut rt, 10);
    assert_eq!(
        sent(&calls, Op::PluginAccessGrant),
        [json!({"agent_id": id, "package": FILES, "server_digest": CHANGED})]
    );
    wait_for(&mut rt, "the details again", |rt| !page_open(rt));
}

/// Service Connections refuses a grant whose program changed since the
/// person saw it. The row says so, nothing is sent again by itself, and the
/// overview is read again, so the person's next press names the digest
/// Service Connections holds now.
#[test]
fn a_changed_server_is_read_again_and_never_sent_again_by_itself() {
    let served = Arc::new(Mutex::new(overview(&recorded_digest())));
    let (mut rt, id, calls) = served_window("server_changed", &served);
    open_page(&mut rt);
    wait_for(&mut rt, "the overview", |rt| {
        held_digest(rt) == Some(recorded_digest())
    });
    // The program changes; nothing has told the app yet.
    *served.lock().unwrap() = overview(CHANGED);
    let reads = overview_reads(&rt);
    switch(&mut rt, FILES);
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the row's refusal", |rt| {
        text(
            rt,
            "The program behind plugin-acme-files changed since you saw it, so it stays off. Check it in the Catalog, then save again.",
        )
    });
    wait_for(&mut rt, "the overview read again", |rt| {
        held_digest(rt).as_deref() == Some(CHANGED)
    });
    assert_eq!(overview_reads(&rt), reads + 1);
    settle(&mut rt, 30);
    assert!(page_open(&rt), "a refusal leaves the page open");
    assert_eq!(
        sent(&calls, Op::PluginAccessGrant),
        [json!({"agent_id": id, "package": FILES, "server_digest": recorded_digest()})],
        "sent once, with the digest drawn"
    );
    switch(&mut rt, FILES);
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the second grant", |_| {
        sent(&calls, Op::PluginAccessGrant).len() == 2
    });
    assert_eq!(
        sent(&calls, Op::PluginAccessGrant)[1],
        json!({"agent_id": id, "package": FILES, "server_digest": CHANGED})
    );
}

/// With no overview read, the local server's plugin has no digest to name:
/// its grant is not sent, nothing is authorized, and its row says the
/// program couldn't be checked.
#[test]
fn a_local_server_with_no_digest_drawn_is_not_sent() {
    let (mut rt, _, calls) = window(
        "configure",
        list(),
        grants()["accepted"]["reply"]["body"].clone(),
    );
    open_page(&mut rt);
    switch(&mut rt, FILES);
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    let _ = crate::gate::take_authorized();
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the row's words", |rt| {
        text(
            rt,
            "This computer couldn\u{2019}t check the program behind plugin-acme-files, so it stays off. Save again in a moment.",
        )
    });
    settle(&mut rt, 10);
    assert!(sent(&calls, Op::PluginAccessGrant).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert!(page_open(&rt));
}
