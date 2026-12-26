//! The status page's card for Credential Vault when the vault's list shows
//! logins that need a new sign-in: its button does in the app what the
//! command in the vault's health report would, through the same steps as
//! Sign-ins & keys.

use alfonso_core::sign_ins::uses::Section;
use alfonso_core::views::{Component, STATUS_PAGE_PLACE};
use rune::Runtime;
use serde_json::{Value, json};

use super::{
    App, Effect, Gate, ROUTE, Recording, TITLE, WriteKind, actions, last_start, outside,
    place_rows, press, record, rect_of, reply, route, row_key, scenes, start_row, wait, window,
    window_of, writes,
};

/// The key of the card's button for Credential Vault.
const FIX: &str = "status-fix-claustrum";

/// The status page's picture scene named `name`.
fn status_scene(name: &str) -> fn(&mut App) {
    crate::panes::status_page::scenes::SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .1
}

/// A window showing the status page with Credential Vault degraded, its
/// health report ending with a command to run, and the vault's list `rows`
/// read on its open connection, with the vault's writes recorded.
fn status_window(rows: Vec<Value>) -> Runtime<App> {
    let mut rt = window_of((1440., 900.));
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    let degraded = status_scene("status-page");
    rt.update(move |s, _| {
        degraded(s);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.documents.outside = Some(Vec::new());
        let (vault, watch) = scenes::inventory_and_watch(rows, false, Vec::new());
        s.panes.sign_ins.vault = vault;
        record(Effect::WatchInventory(watch));
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    wait(&mut rt, "the card offers a fix", |rt| {
        rect_of(rt, FIX).is_some()
    });
    rt
}

fn label(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
}

/// What the window shows: its page's template.
fn showing(rt: &Runtime<App>) -> String {
    rt.state
        .view_of(rt.state.windows.first_id())
        .template_name()
        .to_owned()
}

/// The Sign-ins & keys pane the window shows.
fn sign_ins_pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .shown_panes(rt.state.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == Component::SignIns)
        .map(|(pane, _)| pane)
        .expect("the window shows Sign-ins & keys")
}

/// While another sign-in is open, the card's press shows that one where it
/// stands and starts nothing. One that failed holds nothing up.
#[test]
fn status_card_sign_in_again_shows_the_open_sign_in_and_replaces_a_failed_one() {
    for fails in [false, true] {
        let mut rows = place_rows();
        rows.push(scenes::connector(
            "busy",
            "Claude",
            "ai_models",
            "ok",
            Some("anthropic"),
            false,
        ));
        let mut rt = status_window(rows);
        rt.update(move |s, _| {
            let watch = scenes::goes_on::of_row(s, "busy");
            if fails {
                scenes::goes_on::expires(s, &watch);
            }
        });
        press(&mut rt, FIX);
        wait(&mut rt, "the window shows Sign-ins & keys", |rt| {
            showing(rt) == TITLE
        });
        let (row, sent) = if fails {
            ("test-account", vec![WriteKind::Start])
        } else {
            ("busy", Vec::new())
        };
        assert_eq!(writes(), sent);
        let vault = &rt.state.panes.sign_ins.vault;
        assert_eq!(vault.panel().and_then(|panel| panel.row_id()), Some(row));
        assert_eq!(vault.opened_row(), Some(row));
    }
}

#[test]
fn status_card_sign_in_again_starts_the_same_sign_in_as_the_logins_own_row() {
    // The login's own Sign in again, in Sign-ins & keys.
    let mut place = window();
    start_row(&mut place, "test-account", "sign-in-again");
    let own = ROUTE.with_borrow(|route| route.writes.clone());
    assert_eq!(own.len(), 1, "the row's press started one sign-in");
    drop(place);

    let mut rt = status_window(place_rows());
    assert_eq!(
        label(&rt, FIX).as_deref(),
        Some("Sign in again for Credential Vault")
    );
    assert!(
        rect_of(&rt, "status-copy-claustrum").is_none(),
        "the command is not the card's button"
    );
    assert!(
        rect_of(&rt, "status-details-claustrum").is_some(),
        "the command stays reachable under Details"
    );

    press(&mut rt, FIX);
    let sent = ROUTE.with_borrow(|route| route.writes.clone());
    assert_eq!(sent.len(), 1, "the card's press started one sign-in");
    assert_eq!(sent[0].1, WriteKind::Start);
    assert_eq!(
        sent[0].2, own[0].2,
        "the card's press sends what the row's own Sign in again sends"
    );
    wait(&mut rt, "the window shows Sign-ins & keys", |rt| {
        showing(rt) == TITLE
    });
    let vault = &rt.state.panes.sign_ins.vault;
    assert_eq!(
        vault.panel().and_then(|panel| panel.row_id()),
        Some("test-account"),
        "the sign-in's steps are under the login's row"
    );
    assert_eq!(vault.opened_row(), Some("test-account"));
    let pane = sign_ins_pane(&rt);
    wait(&mut rt, "the login's row is drawn", |rt| {
        rect_of(rt, &row_key(pane, Section::AiModels, "test-account")).is_some()
    });

    // The vault's answer offers the link without opening it.
    reply(
        &mut rt,
        last_start(),
        json!({"session":"card","mode":"device","url":"https://device.example/","url_complete":"https://device.example/full","user_code":"CODE"}),
    );
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(rt.state.documents.outside.as_ref().unwrap().is_empty());
    assert!(rect_of(&rt, super::session::COPY_LINK).is_some());
    press(&mut rt, super::session::PAGE);
    assert_eq!(
        rt.state.documents.outside.as_deref(),
        Some([outside::Action::Web("https://device.example/full".into())].as_slice()),
        "the sign-in page opened once"
    );
}

/// A sign-in started from the card asks about another account where its
/// steps are drawn, in Sign-ins & keys.
#[test]
fn status_card_sign_in_with_another_account_asks_in_the_place() {
    let mut rt = status_window(place_rows());
    press(&mut rt, FIX);
    wait(&mut rt, "the window shows Sign-ins & keys", |rt| {
        showing(rt) == TITLE
    });
    super::other_account::used_another_account(&mut rt, last_start());
    let keep = crate::panes::sign_ins::other_account::KEEP;
    wait(&mut rt, "Keep has the keyboard", |rt| {
        super::focused(rt).as_deref() == Some(keep)
    });
}

#[test]
fn status_card_press_the_gate_refuses_starts_nothing_and_stays_on_the_page() {
    let mut rt = status_window(place_rows());
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, FIX);
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(writes().is_empty(), "a refused press sent nothing");
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    assert_eq!(showing(&rt), STATUS_PAGE_PLACE, "the window stayed");
}

#[test]
fn status_card_with_several_logins_needing_it_opens_sign_ins_on_the_first() {
    // Enough logins above them that the first needing a sign-in starts out
    // of sight in the place's list.
    let mut rows: Vec<Value> = (0..30)
        .map(|at| {
            scenes::connector(
                &format!("ok-{at:02}"),
                &format!("Account {at:02}"),
                "ai_models",
                "ok",
                Some("openai"),
                false,
            )
        })
        .collect();
    for id in ["first-needing", "second-needing"] {
        rows.push(scenes::connector(
            id,
            id,
            "communication",
            "needs_sign_in",
            None,
            false,
        ));
    }
    let mut rt = status_window(rows);
    assert_eq!(
        label(&rt, FIX).as_deref(),
        Some("Open Sign-ins & keys for Credential Vault")
    );

    press(&mut rt, FIX);
    wait(&mut rt, "the window shows Sign-ins & keys", |rt| {
        showing(rt) == TITLE
    });
    assert!(writes().is_empty(), "opening the place sends nothing");
    assert_eq!(
        actions::picked(&rt.state.panes.sign_ins).map(|at| at.id),
        Some("first-needing".to_owned()),
        "the first login needing a sign-in is picked"
    );
    let pane = sign_ins_pane(&rt);
    wait(&mut rt, "the picked login is in sight", |rt| {
        rect_of(rt, &row_key(pane, Section::Communication, "first-needing"))
            .is_some_and(|[_, y, _, h]| y >= 0. && y + h <= 900.)
    });
}

#[test]
fn status_card_keeps_the_vaults_connection_only_while_the_page_is_in_sight() {
    let mut rt = status_window(place_rows());
    rt.update(|s, _| route::open_for_test(s));
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
    assert!(
        route::is_open(&rt.state),
        "the card's list is kept fresh while the page shows it"
    );
    rt.update(|s, tx| s.open_view_keyed(crate::views::COMPUTERS_PLACE, tx));
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
    assert!(
        !route::is_open(&rt.state),
        "away from the page, nothing keeps the connection"
    );
}

#[test]
fn status_card_keeps_its_command_without_a_login_needing_a_sign_in() {
    let rows = vec![scenes::connector(
        "test-ok",
        "ChatGPT",
        "ai_models",
        "ok",
        Some("openai"),
        false,
    )];
    let mut rt = window_of((1440., 900.));
    let degraded = status_scene("status-page");
    rt.update(move |s, _| {
        degraded(s);
        s.panes.sign_ins.vault = scenes::inventory_and_watch(rows, false, Vec::new()).0;
    });
    wait(&mut rt, "the card offers the command", |rt| {
        rect_of(rt, "status-copy-claustrum").is_some()
    });
    assert!(rect_of(&rt, FIX).is_none());
}
