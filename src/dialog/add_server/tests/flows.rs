//! A press on Add server and what follows: the one add, or the key's
//! create and then the add, the overview read after it, and Sign in… only
//! once the overview lists the very server the add named.

use alfonso_core::panes::catalog::add_server::identity::Shows;
use alfonso_core::wire::connections::add_mcp;
use alfonso_core::wire::login::server;
use rune::Key;
use serde_json::json;

use super::*;

/// How many asks of the vault about the sign-in page's server the rows'
/// poll made since the last call; from the first call on, they are kept
/// here instead of sent.
fn asked(rt: &mut Runtime<App>) -> usize {
    let mut asked = 0;
    rt.update(|s, _| asked = crate::panes::sign_ins::connect_describes_for_test(s).len());
    asked
}

/// The first two Alfonsos offered, which the tests pick.
fn two(rt: &Runtime<App>) -> Vec<String> {
    let offered = offered(rt);
    assert!(
        offered.len() >= 2,
        "the sample fleet offers two Fonsos bound here: {offered:?}"
    );
    offered[..2].to_vec()
}

/// A pointer press belongs to the review visible at pointer down. Changing
/// the picks with the keyboard must not reuse it for another list.
#[test]
fn holding_add_across_a_second_pick_waits_for_a_fresh_press() {
    let mut rt = window();
    let picks = two(&rt);
    review(&mut rt, By::Pointer, URL, Way::Browser, &picks[..1]);
    let [x, y, w, h] = rect_of(&rt, keys::ADD).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    assert!(enabled(&rt, keys::ADD));
    rt.frame(1.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    assert!(rt.accessibility_action(&keys::pick(&picks[1]), rune::accesskit::Action::Click, None));
    settle(&mut rt);
    assert!(enabled(&rt, keys::ADD));
    assert_eq!(count("connections.add_mcp"), 0);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(
        count("connections.add_mcp"),
        0,
        "the original press used the new picks"
    );
    assert!(crate::gate::take_authorized().is_empty());
    rt.frame(1.);
    press(&mut rt, keys::ADD);
    let adds = sent("connections.add_mcp");
    assert_eq!(adds.len(), 1);
    assert_eq!(adds[0]["params"]["picks"], json!(picks));
}

#[test]
fn holding_add_across_a_connection_change_waits_for_a_fresh_press() {
    let mut rt = window();
    review(&mut rt, By::Pointer, URL, Way::None, &[]);
    assert!(enabled(&rt, keys::ADD));
    let [x, y, w, h] = rect_of(&rt, keys::ADD).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.frame(1.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.update(|s, _| Shown::quiet(&mut s.data.connections).adding.link_for_test = Some(2));
    settle(&mut rt);
    assert_eq!(runtime::link(&rt.state), Some(2));
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(
        count("connections.add_mcp"),
        0,
        "the original press used the new connection"
    );
    assert!(crate::gate::take_authorized().is_empty());
    rt.frame(1.);
    press(&mut rt, keys::ADD);
    assert_eq!(count("connections.add_mcp"), 1);
}

#[test]
fn a_browser_add_sends_one_exact_add_and_sign_in_waits_for_the_server_in_the_list() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = window();
        asked(&mut rt);
        let picks = two(&rt);
        review(&mut rt, by, URL, Way::Browser, &picks);
        assert!(enabled(&rt, keys::ADD), "{by:?}: Add server is ready");
        assert!(shows(&rt, words::BROWSER_CONFIRM));
        by.press(&mut rt, keys::ADD);
        let adds = sent("connections.add_mcp");
        assert_eq!(adds.len(), 1, "{by:?}: one add");
        assert_eq!(
            adds[0]["params"],
            json!({ "auth": "oauth", "name": NAME, "picks": picks, "url": URL }),
            "{by:?}: the exact address, name and picks"
        );
        let waits = crate::source::connections::waits_for_test(&rt.state);
        assert!(
            waits
                .iter()
                .any(|(method, wait)| method == "connections.add_mcp"
                    && *wait == std::time::Duration::from_secs(300)),
            "{by:?}: the add waits for this computer's check: {waits:?}"
        );
        let passed = crate::gate::take_authorized();
        assert_eq!(passed.len(), 1, "{by:?}: one press passed the gate");
        assert_eq!(passed[0].kind, "connections.add_mcp");
        assert_eq!(passed[0].target, URL);
        // Another press while the add is out sends nothing.
        assert!(!enabled(&rt, keys::ADD));
        press(&mut rt, keys::ADD);
        assert_eq!(count("connections.add_mcp"), 1, "{by:?}");

        answer(&mut rt, "connections.add_mcp", added("auth_required"));
        wait(&mut rt, "the sign-in page shows", |rt| {
            page(rt) == Some(Page::SignIn)
        });
        assert_eq!(identity(&rt), Some(Shows::Waiting));
        assert!(!enabled(&rt, keys::SIGN_IN), "{by:?}: Sign in waits");
        assert!(shows(&rt, words::SIGN_IN_WAITING));
        assert_eq!(count("connections.overview"), 1, "{by:?}: one read after");
        answer(
            &mut rt,
            "connections.overview",
            overview(vec![row(ID, URL, "auth_required")]),
        );
        assert_eq!(identity(&rt), Some(Shows::SignIn));
        // The vault hasn't said yet that the address can sign in.
        assert!(!enabled(&rt, keys::SIGN_IN), "{by:?}: the vault's answer");
        assert_eq!(asked(&mut rt), 1, "{by:?}: the page asks the vault once");
        vault_answers(&mut rt);
        assert!(enabled(&rt, keys::SIGN_IN), "{by:?}: Sign in is ready");
        by.press(&mut rt, keys::SIGN_IN);
        let started = starts();
        assert_eq!(started.len(), 1, "{by:?}: one sign-in");
        assert_eq!(
            started[0],
            json!({"method": "login.start", "params": {
                "provider": server::PROVIDER,
                "resource": URL,
                "id": server::new_id(URL).unwrap(),
                "replace": false,
            }}),
            "{by:?}: the sign-in goes to the exact address, never the add's id"
        );
        // Nothing more was written.
        assert_eq!(count("connections.add_mcp"), 1);
        assert_eq!(count("apikey.create"), 0);
        // Not now closes it, starting nothing.
        by.press(&mut rt, keys::NOT_NOW);
        wait(&mut rt, "the dialog closed", |rt| opened(rt).is_none());
        assert_eq!(starts().len(), 1);
        assert_eq!(asked(&mut rt), 0, "{by:?}: no ask once the page closed");
    }
}

#[test]
fn a_late_success_after_the_link_changed_never_offers_sign_in_even_on_an_identical_list() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = window();
        review(&mut rt, by, URL, Way::Browser, &[]);
        by.press(&mut rt, keys::ADD);
        assert_eq!(count("connections.add_mcp"), 1);
        // The daemon link changes while the add waits for its answer.
        rt.update(|s, _| Shown::quiet(&mut s.data.connections).adding.link_for_test = Some(2));
        settle(&mut rt);
        assert!(opened(&rt).is_some_and(|opened| opened.core.pending()));
        answer(&mut rt, "connections.add_mcp", added("auth_required"));
        wait(&mut rt, "the sign-in page shows", |rt| {
            page(rt) == Some(Page::SignIn)
        });
        assert!(
            opened(&rt).and_then(|opened| opened.core.added()).is_some(),
            "{by:?}: the server is recorded as added"
        );
        answer(
            &mut rt,
            "connections.overview",
            overview(vec![row(ID, URL, "auth_required")]),
        );
        assert_eq!(identity(&rt), Some(Shows::Unconfirmed), "{by:?}");
        assert!(shows(
            &rt,
            alfonso_core::panes::catalog::add_server::UNCONFIRMED
        ));
        assert!(!enabled(&rt, keys::SIGN_IN), "{by:?}: no Sign in");
        assert!(
            opened(&rt)
                .and_then(super::super::Opened::sign_in_need)
                .is_none(),
            "{by:?}: nothing for the vault to start"
        );
        press(&mut rt, keys::SIGN_IN);
        assert!(starts().is_empty(), "{by:?}");
        assert_eq!(count("connections.add_mcp"), 1, "{by:?}: one add");
    }
}

#[test]
fn the_key_reaches_only_the_vaults_create_and_the_add_names_what_it_kept() {
    let clipboard = rune::clipboard::memory();
    let mut rt = window();
    rt.use_clipboard(&clipboard);
    review(&mut rt, By::Keyboard, URL, Way::Key, &[]);
    assert!(shows(&rt, words::KEY_CONFIRM));
    assert!(shows(&rt, &format!("{} \u{b7} X-API-Key", words::KEY)));
    // Back on the form, the key field shows dots, speaks no key, and
    // copies none.
    enter(&mut rt, keys::BACK);
    wait(&mut rt, "the form shows", |rt| page(rt) == Some(Page::Form));
    let control = keys::KEY.to_owned();
    rt.update(move |_, tx| crate::ui::focus(tx, control));
    rt.frame(0.);
    key(&mut rt, Key::Command('a'));
    key(&mut rt, Key::Command('c'));
    assert!(
        clipboard
            .content()
            .is_none_or(|content| !content.text().contains(SENTINEL)),
        "the key field copied the key"
    );
    key(&mut rt, Key::Command('z'));
    assert!(
        opened(&rt).is_some_and(|opened| opened.key.text == SENTINEL),
        "undo reached the key field"
    );
    let unseen = |rt: &Runtime<App>| {
        !rt.accessibility_json().to_string().contains(SENTINEL)
            && !format!("{:?}", rt.elements()).contains(SENTINEL)
    };
    assert!(unseen(&rt), "the window shows or speaks the key");
    enter(&mut rt, keys::CONTINUE);
    wait(&mut rt, "the review shows", |rt| {
        page(rt) == Some(Page::Review)
    });

    enter(&mut rt, keys::ADD);
    let creates = sent("apikey.create");
    assert_eq!(creates.len(), 1, "one create");
    let name = add_mcp::key_name(URL).unwrap();
    assert_eq!(
        creates[0]["params"],
        json!({ "name": name, "key": SENTINEL })
    );
    assert_eq!(
        count("connections.add_mcp"),
        0,
        "the add waits for the create"
    );
    assert!(
        opened(&rt).is_some_and(|opened| opened.key.text.is_empty()),
        "the key left its field"
    );
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert!(
        !format!("{passed:?}").contains(SENTINEL),
        "the gate saw the key"
    );

    answer(&mut rt, "apikey.create", created());
    let adds = sent("connections.add_mcp");
    assert_eq!(adds.len(), 1, "the add follows the create");
    assert_eq!(
        adds[0]["params"],
        json!({
            "auth": "key",
            "credential_id": add_mcp::credential_id(URL).unwrap(),
            "header_name": "X-API-Key",
            "name": NAME,
            "picks": [],
            "url": URL,
        })
    );
    answer(&mut rt, "connections.add_mcp", added("pending"));
    wait(&mut rt, "the saved page shows", |rt| {
        page(rt) == Some(Page::Done)
    });
    assert!(shows(&rt, words::DONE_NOTE));
    assert_eq!(count("apikey.create"), 1);
    assert_eq!(count("connections.add_mcp"), 1);
    assert!(
        !all_sent().contains(SENTINEL),
        "the key left in another request"
    );
    assert!(unseen(&rt), "the window shows or speaks the key");
}

#[test]
fn a_create_that_meets_a_saved_key_stops_before_the_add_and_frees_the_address() {
    let mut rt = window();
    review(&mut rt, By::Pointer, URL, Way::Key, &[]);
    press(&mut rt, keys::ADD);
    assert_eq!(count("apikey.create"), 1);
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/mcp-remote-key-v1/mcp-remote-key.json"
    ))
    .unwrap();
    answer(
        &mut rt,
        "apikey.create",
        body(sample["apikey.create"]["exists"]["body"].clone()),
    );
    assert!(shows(&rt, words::STOP_ALREADY));
    assert_eq!(count("connections.add_mcp"), 0, "no add");
    assert_eq!(count("connections.overview"), 0, "nothing to settle");
    assert!(
        Shown::peek(&rt.state.data.connections)
            .adding
            .held(URL)
            .is_none(),
        "the address is free"
    );
    // A new key may be entered and sent again, by another press.
    assert!(!enabled(&rt, keys::ADD), "a new key is needed first");
}

#[test]
fn a_declined_add_uses_the_kept_key_again_only_after_a_list_read_since() {
    let mut rt = window();
    review(&mut rt, By::Pointer, URL, Way::Key, &[]);
    press(&mut rt, keys::ADD);
    answer(&mut rt, "apikey.create", created());
    answer(&mut rt, "connections.add_mcp", declined());
    assert!(shows(
        &rt,
        &format!("{} {}", words::DECLINED, words::KEY_SAVED)
    ));
    assert_eq!(count("connectors.list"), 1, "one read of the vault's list");
    assert!(
        !enabled(&rt, keys::ADD),
        "not before the list confirms the key"
    );
    answer(&mut rt, "connectors.list", listed());
    assert!(shows(&rt, words::SAVED_KEY));
    assert!(enabled(&rt, keys::ADD));
    enter(&mut rt, keys::ADD);
    assert_eq!(count("apikey.create"), 1, "no second create");
    let adds = sent("connections.add_mcp");
    assert_eq!(adds.len(), 2, "only the add");
    assert_eq!(adds[1]["params"], adds[0]["params"]);
    // Each further press needs another read after the latest refusal.
    answer(&mut rt, "connections.add_mcp", declined());
    assert!(!enabled(&rt, keys::ADD));
    assert_eq!(count("connectors.list"), 2);
    // A list without the key ends its use: only a new key may go.
    answer(
        &mut rt,
        "connectors.list",
        body(json!({ "result": { "rows": [], "version": "v", "watch": true } })),
    );
    assert!(!shows(&rt, words::SAVED_KEY));
    assert!(!enabled(&rt, keys::ADD));
    press(&mut rt, keys::ADD);
    assert_eq!(count("connections.add_mcp"), 2);
    assert_eq!(count("apikey.create"), 1);
    // A fresh key goes through a new create; the vault already keeps one
    // under this server's name, so it stops there.
    enter(&mut rt, keys::BACK);
    paste_into(&mut rt, keys::KEY, "another-made-up-key");
    enter(&mut rt, keys::CONTINUE);
    wait(&mut rt, "the review", |rt| page(rt) == Some(Page::Review));
    enter(&mut rt, keys::ADD);
    assert_eq!(count("apikey.create"), 2);
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/mcp-remote-key-v1/mcp-remote-key.json"
    ))
    .unwrap();
    answer(
        &mut rt,
        "apikey.create",
        body(sample["apikey.create"]["exists"]["body"].clone()),
    );
    assert!(shows(&rt, words::STOP_ALREADY));
    assert_eq!(count("connections.add_mcp"), 2, "no add after the stop");
}

#[test]
fn a_lost_add_reads_once_stays_unknown_on_a_failed_read_and_check_again_reads_once_more() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = window();
        review(&mut rt, by, URL, Way::None, &[]);
        by.press(&mut rt, keys::ADD);
        answer(&mut rt, "connections.add_mcp", lost());
        assert!(shows(&rt, words::UNCERTAIN), "{by:?}: never said refused");
        assert_eq!(count("connections.overview"), 1, "{by:?}: one read");
        answer(&mut rt, "connections.overview", lost());
        assert!(shows(&rt, words::UNKNOWN), "{by:?}");
        assert!(!enabled(&rt, keys::ADD), "{by:?}: the address stays held");
        assert_eq!(
            count("connections.overview"),
            1,
            "{by:?}: no read by itself"
        );
        by.press(&mut rt, keys::CHECK_ADD);
        assert_eq!(count("connections.overview"), 2, "{by:?}: Check again");
        press(&mut rt, keys::CHECK_ADD);
        assert_eq!(count("connections.overview"), 2, "{by:?}: one at a time");
        answer(
            &mut rt,
            "connections.overview",
            overview(vec![row("plugin-added__other", URL, "pending")]),
        );
        assert!(
            shows(&rt, alfonso_core::panes::catalog::add_server::IN_LIST),
            "{by:?}"
        );
        assert!(
            Shown::peek(&rt.state.data.connections)
                .adding
                .held(URL)
                .is_none(),
            "{by:?}: the address is free"
        );
        assert_eq!(count("connections.add_mcp"), 1, "{by:?}: never sent again");
        assert!(starts().is_empty(), "{by:?}: no sign-in");
    }
}

#[test]
fn a_refused_duplicate_says_so_and_starts_nothing() {
    let mut rt = window();
    review(&mut rt, By::Pointer, URL, Way::Browser, &[]);
    press(&mut rt, keys::ADD);
    answer(
        &mut rt,
        "connections.add_mcp",
        refusal(
            "server_already_added",
            Some(json!({ "connection_id": "plugin-added__old" })),
        ),
    );
    assert!(shows(
        &rt,
        alfonso_core::panes::catalog::add_server::ALREADY_ADDED
    ));
    assert_eq!(page(&rt), Some(Page::Review));
    assert_eq!(count("connections.overview"), 0);
    assert!(starts().is_empty());
}

/// Service Connections still starting (`module_warming`) when a browser add
/// reaches it: the review says it isn't running and the server wasn't
/// added, and nothing follows by itself. No sign-in page and no sign-in, no
/// read of the list, no second add, no Check again, and the input gate let
/// only the one press through.
#[test]
fn a_warming_service_connections_says_it_is_not_running_and_nothing_follows() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = window();
        review(&mut rt, by, URL, Way::Browser, &[]);
        by.press(&mut rt, keys::ADD);
        assert_eq!(count("connections.add_mcp"), 1, "{by:?}: one add");
        let passed = crate::gate::take_authorized();
        assert_eq!(passed.len(), 1, "{by:?}: one press passed the gate");
        answer(
            &mut rt,
            "connections.add_mcp",
            refusal("module_warming", None),
        );
        wait(&mut rt, "the refusal is said", |rt| {
            shows(rt, words::NOT_RUNNING)
        });
        let said = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(words::NOT_RUNNING))
            .expect("the refusal is drawn");
        assert_eq!(said.role, "status", "{by:?}: the refusal is a status");
        assert_eq!(page(&rt), Some(Page::Review), "{by:?}: no sign-in page");
        assert!(
            opened(&rt).is_some_and(|opened| opened.core.added().is_none()),
            "{by:?}: the server isn't recorded as added"
        );
        // Two seconds of frames: nothing goes out by itself.
        let sent = SENT.with_borrow(Vec::len);
        for _ in 0..120 {
            rt.frame(1. / 60.);
        }
        assert_eq!(SENT.with_borrow(Vec::len), sent, "{by:?}: sent by itself");
        assert_eq!(count("connections.add_mcp"), 1, "{by:?}: never sent again");
        assert_eq!(count("connections.overview"), 0, "{by:?}: no list read");
        assert_eq!(count("apikey.create"), 0, "{by:?}: no key saved");
        assert!(starts().is_empty(), "{by:?}: no sign-in");
        assert!(
            VAULT.with_borrow(Vec::is_empty),
            "{by:?}: nothing written to the vault"
        );
        for control in [
            keys::CHECK_ADD,
            keys::CHECK_KEY,
            keys::CHECK_LIST,
            keys::SIGN_IN,
        ] {
            assert!(
                element(&rt, control).is_none(),
                "{by:?}: {control} is offered"
            );
        }
        assert!(
            crate::gate::take_authorized().is_empty(),
            "{by:?}: something else passed the gate"
        );
    }
}

#[test]
fn a_pick_renamed_or_gone_holds_add_server_until_the_person_looks_again() {
    let mut rt = window();
    let picks = two(&rt);
    review(&mut rt, By::Pointer, URL, Way::Browser, &picks);
    assert!(enabled(&rt, keys::ADD));
    let renamed = picks[0].clone();
    rt.update(move |s, _| {
        if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == renamed) {
            agent.name = format!("{} renamed", agent.name);
        }
    });
    settle(&mut rt);
    assert!(shows(&rt, words::PICKS_CHANGED));
    assert!(!enabled(&rt, keys::ADD));
    press(&mut rt, keys::ADD);
    assert_eq!(count("connections.add_mcp"), 0);
}

/// A browser add pressed with the pointer and answered: its sign-in page
/// shows, and the overview read that follows the add waits for its answer.
fn browser_added(rt: &mut Runtime<App>) {
    review(rt, By::Pointer, URL, Way::Browser, &[]);
    press(rt, keys::ADD);
    answer(rt, "connections.add_mcp", added("auth_required"));
    wait(rt, "the sign-in page shows", |rt| {
        page(rt) == Some(Page::SignIn)
    });
}

#[test]
fn a_failed_read_after_the_add_offers_check_again_and_a_replaced_server_starts_nothing() {
    let mut rt = window();
    browser_added(&mut rt);
    answer(&mut rt, "connections.overview", lost());
    assert!(shows(&rt, words::SIGN_IN_UNCHECKED));
    assert!(!enabled(&rt, keys::SIGN_IN));
    assert_eq!(count("connections.overview"), 1, "no read by itself");
    enter(&mut rt, keys::CHECK_LIST);
    assert_eq!(count("connections.overview"), 2, "Check again reads once");
    // Another server at the address, under another id.
    answer(
        &mut rt,
        "connections.overview",
        overview(vec![row("plugin-added__another", URL, "auth_required")]),
    );
    assert_eq!(identity(&rt), Some(Shows::Gone));
    assert!(shows(&rt, words::SIGN_IN_GONE));
    assert!(!enabled(&rt, keys::SIGN_IN));
    assert!(starts().is_empty());
    assert_eq!(count("connections.add_mcp"), 1);
}

#[test]
fn a_server_an_earlier_sign_in_already_serves_shows_its_state_and_no_sign_in() {
    let mut rt = window();
    browser_added(&mut rt);
    answer(
        &mut rt,
        "connections.overview",
        overview(vec![row(ID, URL, "active")]),
    );
    assert_eq!(
        identity(&rt),
        Some(Shows::Status(
            alfonso_core::wire::connections::Health::Active
        ))
    );
    assert!(shows(&rt, words::ACTIVE));
    assert!(!enabled(&rt, keys::SIGN_IN));
    assert!(
        opened(&rt)
            .and_then(super::super::Opened::sign_in_need)
            .is_none(),
        "the vault is asked nothing"
    );
}

#[test]
fn a_sign_in_press_held_across_a_link_change_starts_nothing() {
    let mut rt = window();
    browser_added(&mut rt);
    answer(
        &mut rt,
        "connections.overview",
        overview(vec![row(ID, URL, "auth_required")]),
    );
    vault_answers(&mut rt);
    assert!(enabled(&rt, keys::SIGN_IN));
    // The link changes while the press is on its way: the press, drawn
    // before, arrives after the dialog heard of the change.
    rt.update(|s, _| Shown::quiet(&mut s.data.connections).adding.link_for_test = Some(2));
    settle(&mut rt);
    assert_eq!(identity(&rt), Some(Shows::Unconfirmed));
    rt.update(super::super::sign_in);
    settle(&mut rt);
    assert!(starts().is_empty(), "no sign-in from a press drawn before");
    assert_eq!(count("connections.add_mcp"), 1);
}

#[test]
fn a_long_fleet_builds_only_the_picks_in_sight_and_each_is_still_reachable() {
    let mut rt = window();
    rt.update(|s, _| {
        let first = s.model.agents[0].clone();
        for at in 0..60 {
            let mut agent = first.clone();
            agent.id = format!("made-up-{at:02}");
            agent.name = format!("Made up {at:02}");
            s.model.agents.push(agent);
        }
        bind_here(s);
    });
    settle(&mut rt);
    let offered = offered(&rt);
    assert!(offered.len() > 60, "the long fleet is offered");
    review(&mut rt, By::Keyboard, URL, Way::Browser, &[]);
    let built = offered
        .iter()
        .filter(|id| rect_of(&rt, &keys::pick(id)).is_some())
        .count();
    assert!(built < offered.len(), "{built} of {} built", offered.len());
    // The last one, out of sight, is reached by the keyboard, and picked.
    let last = offered.last().unwrap().clone();
    let slot = format!("add-server-pick-slot-{last}");
    rt.update(move |_, tx| tx.scroll_into_view_in("dialog-content", slot));
    settle(&mut rt);
    enter(&mut rt, &keys::pick(&last));
    assert!(
        opened(&rt).is_some_and(|opened| opened.core.picks().iter().any(|pick| pick.id == last)),
        "the last Fonso is picked"
    );
}

/// On the "Sign in to ‹name›" page after adding a server by its address,
/// the sign-in panel and its refusal name the server as that heading does
/// (rule: the page's own heading title), never "MCP server".
#[test]
fn an_added_servers_sign_in_and_refusal_take_its_heading_name() {
    let mut rt = window();
    asked(&mut rt);
    let picks = two(&rt);
    review(&mut rt, By::Pointer, URL, Way::Browser, &picks);
    press(&mut rt, keys::ADD);
    answer(&mut rt, "connections.add_mcp", added("auth_required"));
    wait(&mut rt, "the sign-in page shows", |rt| {
        page(rt) == Some(Page::SignIn)
    });
    answer(
        &mut rt,
        "connections.overview",
        overview(vec![row(ID, URL, "auth_required")]),
    );
    vault_answers(&mut rt);
    assert!(enabled(&rt, keys::SIGN_IN), "Sign in is ready");
    press(&mut rt, keys::SIGN_IN);
    assert_eq!(starts().len(), 1);

    let id = rt
        .state
        .panes
        .sign_ins
        .vault
        .panel()
        .expect("a server sign-in is open")
        .id();
    let refusal = serde_json::to_vec(&json!({"result": {"error": {
        "class": "permanent", "code": "discovery_failed", "message": "vault words"
    }}}))
    .unwrap();
    rt.update(move |s, _| {
        let effects = s.panes.sign_ins.vault.start_reply(id, Ok(&refusal));
        assert!(effects.is_empty(), "a refusal asks no reread");
    });
    settle(&mut rt);

    let expected = "Team docs doesn\u{2019}t describe its sign-in in a way CortexKit can use.";
    let panel = rt
        .state
        .panes
        .sign_ins
        .vault
        .panel()
        .expect("panel stays open after the refusal");
    assert_eq!(panel.problem(), Some(expected));
    assert_eq!(panel.words().unwrap().text, expected);
    assert!(!panel.words().unwrap().title.contains("MCP server"));

    let need = opened(&rt)
        .and_then(|opened| opened.sign_in_need())
        .expect("the dialog still shows its server's need");
    let window = rt.state.windows.first_id();
    let row = crate::panes::sign_ins::connect_row_of(&rt.state, window, &need)
        .expect("row for the added server's need");
    assert_eq!(row.name, NAME, "row named by the heading's server name");
}
