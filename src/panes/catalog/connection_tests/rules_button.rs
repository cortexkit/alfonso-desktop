//! The Catalog's rules buttons follow their connection lines and keep each
//! account's dialog separate, including while the connection list changes.

use rune::{ElementInfo, Key, Runtime};

use super::{count, shows, wait};
use crate::dialog::{Dialog, SURFACE};
use crate::panes::catalog::tools_reach_tests::scene;
use crate::panes::sign_ins::scenes::outside::{account, hold_rows};
use crate::screen_tests::{click, press_key, rect_of, settle};
use crate::state::App;

const LINEAR: &str = "@cortexkit/plugin-linear";
const CONNECTION: &str = "plugin-ck__linear";
const OTHER_CONNECTION: &str = "plugin-ck__linear-personal";
const BUTTON: &str = "Rules and history…";
const FIRST: &str = "Rules and history for Linear, ada@example.com";
const OTHER: &str = "Rules and history for Linear, ben@example.com";
const WIDE: (f32, f32) = (1440., 900.);
const NARROW: (f32, f32) = (980., 640.);

fn element(rt: &Runtime<App>, matches: impl Fn(&ElementInfo) -> bool) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && matches(e))
}

fn button(rt: &Runtime<App>, label: &str) -> Option<ElementInfo> {
    element(rt, |e| {
        e.role == "button" && e.label.as_deref() == Some(label)
    })
}

fn words(rt: &Runtime<App>, words: &str) -> [f32; 4] {
    element(rt, |e| e.text.as_deref() == Some(words))
        .unwrap()
        .rect
}

fn opens(rt: &Runtime<App>) -> Option<(&str, &str)> {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::ConnectionRules(opened)) => Some((&opened.state.connection, &opened.name)),
        _ => None,
    }
}

fn close(rt: &mut Runtime<App>) {
    press_key(rt, Key::Escape);
    wait(rt, "the rules dialog closed", |rt| {
        opens(rt).is_none() && rect_of(rt, SURFACE).is_none()
    });
}

fn focus_on(rt: &Runtime<App>, key: &str) -> bool {
    element(rt, |e| e.focused && e.key.as_deref() == Some(key)).is_some()
}

#[test]
fn rules_button_sits_beside_the_state_wide_and_below_it_narrow() {
    for (size, narrow) in [(WIDE, false), (NARROW, true)] {
        let (rt, pane) = scene("server-tools", size);
        let [x, y, w, h] = button(&rt, FIRST).expect("the rules button is named").rect;
        let [left, top, width, _] = rect_of(&rt, &format!("catalog-{pane}-connection")).unwrap();
        let [_, state, _, _] = words(&rt, "Working");
        let [_, account, _, account_h] = words(&rt, "Signed in as ada@example.com.");
        let [_, search, _, _] = rect_of(&rt, &format!("catalog-{pane}-tools-search")).unwrap();
        assert_eq!(count(&rt, BUTTON), 1);
        assert!(top < state && state < account && y + h < search);
        if narrow {
            assert!((x - left).abs() < 1. && y >= account + account_h);
        } else {
            assert!((x + w - left - width).abs() < 1.);
            assert!(y < account && y + h > state);
        }
    }
}

#[test]
fn rules_button_only_offers_connections_the_plugin_can_open() {
    let (rt, _) = scene("server-added", WIDE);
    assert!(
        !shows(&rt, BUTTON),
        "a manually added server has no button here"
    );

    for (why, change) in [
        ("no installed plugin", 0),
        ("no connection", 1),
        ("before the first sign-in", 2),
        ("an ambiguous connection id", 3),
        ("a credential missing from the vault", 4),
    ] {
        let (mut rt, _) = scene("server-tools", WIDE);
        rt.update(move |s, _| {
            if change == 0 {
                s.data.cloud_catalog.installed = None;
                return;
            }
            let rows = &mut s.data.connections.overview.as_mut().unwrap().connections;
            let at = rows
                .iter()
                .position(|row| row.connection_id == CONNECTION)
                .unwrap();
            match change {
                1 => {
                    rows.remove(at);
                }
                2 => {
                    rows[at].credential = None;
                    rows[at].state = alfonso_core::wire::connections::Health::AuthRequired;
                }
                3 => rows.push(rows[at].clone()),
                _ => rows[at].credential = Some("oauth:missing".into()),
            }
        });
        wait(&mut rt, why, |rt| !shows(rt, BUTTON));
    }

    let (mut rt, _) = scene("server-tools", WIDE);
    rt.update(|s, _| {
        let row = s
            .data
            .connections
            .overview
            .as_mut()
            .unwrap()
            .connections
            .iter_mut()
            .find(|row| row.connection_id == CONNECTION)
            .unwrap();
        row.credential = None;
    });
    wait(&mut rt, "the checked connection needs no sign-in", |rt| {
        button(rt, "Rules and history for Linear").is_some()
    });
}

fn second_account(s: &mut App, replaces: bool) {
    hold_rows(
        s,
        vec![
            account("oauth:linear", "Linear", "ada@example.com"),
            account("oauth:linear:personal", "Linear", "ben@example.com"),
        ],
    );
    let rows = &mut s.data.connections.overview.as_mut().unwrap().connections;
    let at = rows
        .iter()
        .position(|row| row.connection_id == CONNECTION)
        .unwrap();
    let mut second = rows[at].clone();
    second.credential = Some("oauth:linear:personal".into());
    second.account = Some("ben@example.com".into());
    if replaces {
        rows[at] = second;
    } else {
        second.connection_id = OTHER_CONNECTION.into();
        rows.push(second);
    }
}

#[test]
fn rules_button_per_account_opens_that_accounts_connection() {
    let (mut rt, _) = scene("server-tools", WIDE);
    rt.update(|s, _| second_account(s, false));
    wait(&mut rt, "both accounts have buttons", |rt| {
        count(rt, BUTTON) == 2
    });
    let account_line = words(&rt, "ben@example.com");
    assert_eq!(count(&rt, "Working"), 1, "the main state is not repeated");
    assert!(words(&rt, "Signed in as ada@example.com.")[1] < account_line[1]);
    let [_, y, _, h] = button(&rt, OTHER).unwrap().rect;
    assert!(y <= account_line[1] && account_line[1] + account_line[3] <= y + h);
    for (label, connection, title) in [
        (FIRST, CONNECTION, "Linear"),
        (OTHER, OTHER_CONNECTION, "Linear · ben@example.com"),
    ] {
        let at = button(&rt, label).unwrap().rect;
        click(&mut rt, at);
        wait(&mut rt, "the account's rules opened", |rt| {
            opens(rt).is_some()
        });
        assert_eq!(opens(&rt), Some((connection, title)));
        close(&mut rt);
    }
}

#[test]
fn rules_button_is_one_tab_stop_and_takes_the_keyboard_back() {
    let (mut rt, pane) = scene("server-tools", WIDE);
    let rules = button(&rt, FIRST).unwrap().key.unwrap();
    let search = format!("catalog-{pane}-tools-search");
    rt.update(|_, tx| crate::ui::focus(tx, crate::holder::pane_key(pane)));
    wait(&mut rt, "the package pane has focus", |rt| {
        focus_on(rt, &crate::holder::pane_key(pane))
    });
    press_key(&mut rt, Key::Tab);
    wait(&mut rt, "Tab to Rules and history", |rt| {
        focus_on(rt, &rules)
    });
    for key in [Key::Enter, Key::Text(" ".into())] {
        press_key(&mut rt, key);
        wait(&mut rt, "the keyboard opened the rules", |rt| {
            opens(rt).is_some()
        });
        assert_eq!(opens(&rt), Some((CONNECTION, "Linear")));
        close(&mut rt);
        wait(&mut rt, "focus returns to Rules and history", |rt| {
            focus_on(rt, &rules)
        });
    }
    press_key(&mut rt, Key::Tab);
    wait(&mut rt, "the next Tab reaches Search tools", |rt| {
        focus_on(rt, &search)
    });
}

#[test]
fn rules_button_ignores_a_press_held_over_a_replacement_account() {
    let (mut rt, _) = scene("server-tools", WIDE);
    let [x, y, w, h] = button(&rt, FIRST).unwrap().rect;
    let at = (x + w / 2., y + h / 2.);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.update(|s, _| second_account(s, true));
    wait(
        &mut rt,
        "the same connection now names the other account",
        |rt| button(rt, OTHER).is_some() && button(rt, FIRST).is_none(),
    );
    assert_eq!(button(&rt, OTHER).unwrap().rect, [x, y, w, h]);
    rt.pointer_up(at.0, at.1);
    settle(&mut rt, 3);
    assert!(
        opens(&rt).is_none(),
        "the old press cannot open the replacement's rules"
    );

    click(&mut rt, [x, y, w, h]);
    wait(&mut rt, "a fresh press opens the replacement", |rt| {
        opens(rt).is_some()
    });
    assert_eq!(opens(&rt), Some((CONNECTION, "Linear · ben@example.com")));
}

#[test]
fn rules_button_leaves_no_focus_stop_if_its_connection_vanished_in_the_dialog() {
    let (mut rt, _) = scene("server-tools", WIDE);
    let old = button(&rt, FIRST).unwrap();
    click(&mut rt, old.rect);
    wait(&mut rt, "the rules opened", |rt| opens(rt).is_some());
    rt.update(|s, _| {
        s.data
            .connections
            .overview
            .as_mut()
            .unwrap()
            .connections
            .retain(|row| row.plugin.as_deref() != Some(LINEAR));
    });
    close(&mut rt);
    wait(&mut rt, "the missing connection's button is gone", |rt| {
        !shows(rt, BUTTON)
    });
    assert!(!focus_on(&rt, old.key.as_deref().unwrap()));
    press_key(&mut rt, Key::Tab);
    wait(
        &mut rt,
        "the keyboard reaches a control still on the page",
        |rt| element(rt, |e| e.focused && e.key.as_deref() != old.key.as_deref()).is_some(),
    );
}
