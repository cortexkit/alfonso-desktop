//! A plugin's connection on the Catalog, in a settled window: its row and
//! side say how it is, for that plugin alone, and Sign in again does what
//! the sign-in's own row in Sign-ins & keys does, through this window's
//! gate.

use std::cell::RefCell;

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::state::{Effect, WriteBody, WriteKind};
use rune::Runtime;

use crate::panes::sign_ins::scenes::outside::{hold_rows, key};
use crate::screen_tests::{click, rect_of, window_of};
use crate::state::App;

mod ask_for_access;
mod rules_button;

thread_local! {
    /// The vault's writes the window started, by kind.
    static WRITES: RefCell<Vec<WriteKind>> = const { RefCell::new(Vec::new()) };
    /// The sign-ins the window started, as their requests read.
    static STARTS: RefCell<Vec<serde_json::Value>> = const { RefCell::new(Vec::new()) };
}

fn record(effect: Effect) {
    if let Effect::Write { kind, body, .. } = effect {
        if let (WriteKind::Start, WriteBody::Plain((_, _, bytes))) = (kind, &body) {
            STARTS.with_borrow_mut(|starts| starts.push(serde_json::from_slice(bytes).unwrap()));
        }
        WRITES.with_borrow_mut(|writes| writes.push(kind));
    }
}

fn writes() -> Vec<WriteKind> {
    WRITES.with_borrow(Clone::clone)
}

fn wait(rt: &mut Runtime<App>, reason: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if ready(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(ready(rt), "{reason}");
}

fn count(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .count()
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    count(rt, words) > 0
}

/// What the window shows: its page's template.
fn showing(rt: &Runtime<App>) -> String {
    rt.state
        .view_of(rt.state.windows.first_id())
        .template_name()
        .to_owned()
}

/// The Catalog's picture `scene` in a settled window, with the vault's
/// writes recorded instead of sent, then `change` made to it.
fn window(scene: &str, change: fn(&mut App)) -> (Runtime<App>, u64) {
    WRITES.with_borrow_mut(Vec::clear);
    STARTS.with_borrow_mut(Vec::clear);
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(name, _)| *name == scene)
        .unwrap_or_else(|| panic!("no scene {scene}"))
        .1;
    let mut rt = window_of((1440., 900.));
    rt.update(move |s, _| {
        show(s);
        change(s);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    let pane = super::scenes::side_pane(&rt.state);
    wait(&mut rt, "the side shows the connection", |rt| {
        rect_of(rt, &format!("catalog-{pane}-connection")).is_some()
    });
    (rt, pane)
}

fn press_sign_in(rt: &mut Runtime<App>, pane: u64) {
    let control = format!("catalog-{pane}-sign-in-again");
    let rect = rect_of(rt, &control).expect("Sign in again is shown");
    click(rt, rect);
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
}

#[test]
fn the_plugin_removal_names_the_kept_sign_in_as_the_vault_lists_it() {
    let mut rt = crate::screen_tests::buttons::scene("plugin-remove", (1440., 900.));
    wait(
        &mut rt,
        "the plugin removal spells out its consequences",
        |rt| {
            shows(
                rt,
                "You stay signed in to Linear until you remove it in Sign-ins & keys.",
            )
        },
    );
    assert!(shows(
        &rt,
        "What you allowed or blocked for its tools is deleted, too."
    ));
}

#[test]
fn each_state_reads_on_its_plugins_row_and_side_alone() {
    let (rt, _) = window("catalog-signin", |_| {});
    // Five plugins are listed; only Linear's connection needs a sign-in.
    assert!(shows(&rt, "@cortexkit/plugin-notion") && shows(&rt, "@cortexkit/plugin-gmail"));
    assert_eq!(count(&rt, "Needs a sign-in"), 1);
    assert!(shows(
        &rt,
        "Linear needs a sign-in. Until then, Fonsos can’t use it."
    ));
    assert!(shows(
        &rt,
        "Choose where to open Linear\u{2019}s sign-in link. It was signed in as ada@example.com."
    ));

    let (rt, pane) = window("catalog-degraded", |_| {});
    assert_eq!(count(&rt, "Not working right now"), 1);
    assert!(shows(
        &rt,
        "Linear can’t be reached, or its last check failed. It’s checked again by itself."
    ));
    assert!(rect_of(&rt, &format!("catalog-{pane}-sign-in-again")).is_none());

    let (rt, pane) = window("catalog-ok", |_| {});
    assert!(shows(&rt, "Working"));
    assert!(shows(&rt, "Signed in as ada@example.com."));
    assert!(rect_of(&rt, &format!("catalog-{pane}-sign-in-again")).is_none());
    for words in ["Needs a sign-in", "Not working right now", "Switched off"] {
        assert!(!shows(&rt, words), "a working plugin's row carries no mark");
    }

    let (rt, pane) = window("catalog-switched-off", |_| {});
    assert_eq!(count(&rt, "Switched off"), 2, "on the row and in the side");
    assert!(rect_of(&rt, &format!("catalog-{pane}-sign-in-again")).is_none());
}

#[test]
fn a_state_not_checked_yet_or_unknown_shows_nothing() {
    for state in ["pending", "hibernating"] {
        let (mut rt, pane) = window("catalog-signin", |_| {});
        rt.update(move |s, _| {
            crate::panes::sign_ins::scenes::outside::hold_overview(s, |body| {
                for connection in body["connections"].as_array_mut().into_iter().flatten() {
                    if connection["plugin"] == "@cortexkit/plugin-linear" {
                        connection["credential"] = "oauth:linear".into();
                        connection["state"] = state.into();
                    }
                }
            });
        });
        wait(&mut rt, "the section went", |rt| {
            rect_of(rt, &format!("catalog-{pane}-connection")).is_none()
        });
        assert!(!shows(&rt, "Needs a sign-in"), "{state}");
    }
}

#[test]
fn sign_in_again_starts_the_sign_in_and_shows_its_row() {
    let (mut rt, pane) = window("catalog-signin", |_| {});
    press_sign_in(&mut rt, pane);
    assert_eq!(writes(), [WriteKind::Start], "one sign-in started");
    wait(&mut rt, "the window shows Sign-ins & keys", |rt| {
        showing(rt) == crate::panes::sign_ins::TITLE
    });
    assert_eq!(
        rt.state
            .panes
            .sign_ins
            .vault
            .panel()
            .and_then(|panel| panel.row_id()),
        Some("oauth:linear")
    );
}

#[test]
fn a_press_the_gate_refuses_starts_nothing_and_stays() {
    let (mut rt, pane) = window("catalog-signin", |_| {});
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press_sign_in(&mut rt, pane);
    assert!(writes().is_empty());
    assert_eq!(showing(&rt), alfonso_core::panes::catalog::TITLE);
}

#[test]
fn a_key_or_an_unlisted_sign_in_opens_sign_ins_and_starts_nothing() {
    let (mut rt, pane) = window("catalog-signin", |s| {
        hold_rows(s, vec![key("oauth:linear", "Linear")]);
    });
    assert!(shows(
        &rt,
        "Linear needs a sign-in. Until then, Fonsos can’t use it."
    ));
    assert!(
        !shows(&rt, "Choose where to open Linear\u{2019}s sign-in link."),
        "a key opens no browser"
    );
    press_sign_in(&mut rt, pane);
    wait(&mut rt, "the window shows Sign-ins & keys", |rt| {
        showing(rt) == crate::panes::sign_ins::TITLE
    });
    assert!(writes().is_empty());

    let (mut rt, pane) = window("catalog-signin", |s| hold_rows(s, Vec::new()));
    assert!(shows(
        &rt,
        "Linear needs a sign-in. Until then, Fonsos can’t use it."
    ));
    press_sign_in(&mut rt, pane);
    wait(&mut rt, "the window shows Sign-ins & keys", |rt| {
        showing(rt) == crate::panes::sign_ins::TITLE
    });
    assert!(writes().is_empty());
}

const LINEAR: &str = "@cortexkit/plugin-linear";
const TEAM_A: &str = "https://Mcp.example.com/team-a";
/// The id a new sign-in to [`TEAM_A`] is kept under, by the vault's rule.
const TEAM_A_ID: &str = "oauth:mcp:mcp.example.com-5b81bd10";

/// The Linear plugin's connection, needing a sign-in, reaching the generic
/// MCP server at `url` through the vault's generic record made for
/// `resource` (none when `None`).
fn served(s: &mut App, url: &str, resource: Option<&str>) {
    let mut row = crate::panes::sign_ins::scenes::outside::account(TEAM_A_ID, "MCP server", "Alex");
    if let Some(resource) = resource {
        row["resource"] = serde_json::json!(resource);
    }
    hold_rows(s, vec![row]);
    let url = url.to_owned();
    crate::panes::sign_ins::scenes::outside::hold_overview(s, move |body| {
        for connection in body["connections"].as_array_mut().into_iter().flatten() {
            if connection["plugin"] == LINEAR {
                connection["credential"] = serde_json::json!(TEAM_A_ID);
                connection["state"] = serde_json::json!("auth_required");
                connection["url"] = serde_json::json!(url);
            }
        }
    });
}

fn starts() -> Vec<serde_json::Value> {
    STARTS.with_borrow(Clone::clone)
}

/// Whether the window offers a sign-in link on this computer.
fn offers_link(rt: &Runtime<App>) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|text| text.starts_with("Choose where to open"))
    })
}

/// A generic MCP server's record made for the very address the plugin's
/// connection reaches is signed in to again in the browser, by its own
/// stored id and that address.
#[test]
fn a_servers_sign_in_again_names_its_id_and_the_address_the_connection_reaches() {
    let (mut rt, pane) = window("catalog-signin", |s| served(s, TEAM_A, Some(TEAM_A)));
    assert!(offers_link(&rt));
    press_sign_in(&mut rt, pane);
    assert_eq!(
        starts(),
        [serde_json::json!({"method": "login.start", "params": {
            "provider": "mcp", "id": TEAM_A_ID, "resource": TEAM_A, "replace": true,
        }})]
    );
}

/// A record made for another spelling of the address, or with no address,
/// can't be signed in to from here: the section doesn't say the browser
/// opens, and the press only shows Sign-ins & keys.
#[test]
fn a_server_record_for_another_address_or_none_only_opens_sign_ins() {
    for change in [
        (|s: &mut App| served(s, TEAM_A, Some("https://mcp.example.com/team-a"))) as fn(&mut App),
        |s| served(s, "https://Mcp.example.com/team-a/", Some(TEAM_A)),
        |s| served(s, TEAM_A, None),
    ] {
        let (mut rt, pane) = window("catalog-signin", change);
        assert!(!offers_link(&rt));
        press_sign_in(&mut rt, pane);
        wait(&mut rt, "the window shows Sign-ins & keys", |rt| {
            showing(rt) == crate::panes::sign_ins::TITLE
        });
        assert!(writes().is_empty());
    }
}

/// A press drawn before the connection's address or the vault's record
/// changed does nothing at all, not even open Sign-ins & keys; the press as
/// drawn now signs in.
#[test]
fn a_press_drawn_before_the_address_or_the_record_changed_does_nothing() {
    let (mut rt, pane) = window("catalog-signin", |s| served(s, TEAM_A, Some(TEAM_A)));
    let drawn = super::connection::drawn_now(&rt.state, LINEAR).unwrap();
    for change in [
        (|s: &mut App| served(s, "https://mcp.example.com/team-a", Some(TEAM_A))) as fn(&mut App),
        |s| served(s, TEAM_A, Some("https://Mcp.example.com/team-b")),
    ] {
        let stale = drawn.clone();
        rt.update(move |s, tx| {
            change(s);
            super::connection::press_drawn(s, &stale, pane, tx);
        });
        for _ in 0..4 {
            rt.frame(1. / 60.);
        }
        assert!(writes().is_empty());
        assert_eq!(showing(&rt), alfonso_core::panes::catalog::TITLE);
    }
    rt.update(|s, _| served(s, TEAM_A, Some(TEAM_A)));
    let fresh = super::connection::drawn_now(&rt.state, LINEAR).unwrap();
    rt.update(move |s, tx| super::connection::press_drawn(s, &fresh, pane, tx));
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert_eq!(writes(), [WriteKind::Start]);
}

/// The overview's row of a plugin connection that was never bound to a
/// sign-in but reaches a generic MCP server, as Service Connections
/// recorded it (Team B in `fixtures/connections-app-v1.17`).
const TWO_ADDRESSES: &[u8] =
    include_bytes!("../../../fixtures/connections-app-v1.17/overview-two-addresses.json");
const TEAM_B: &str = "https://Mcp.example.com/team-b";
/// The id a new sign-in to [`TEAM_B`] is kept under, by the vault's rule.
const TEAM_B_ID: &str = "oauth:mcp:mcp.example.com-e6c08829";

/// The Linear plugin's connection replaced by the recorded unbound row,
/// renamed to Linear's plugin, with no `credential` at all as a live row
/// leaves it out (the sample writes it as null), reaching `url`.
fn unbound(s: &mut App, url: Option<&str>) {
    let recorded: serde_json::Value = serde_json::from_slice(TWO_ADDRESSES).unwrap();
    let mut row = recorded["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["url"] == TEAM_B)
        .expect("the sample's unbound row")
        .clone();
    assert_eq!(row["credential"], serde_json::Value::Null);
    assert_eq!(row["state"], "auth_required");
    let fields = row.as_object_mut().unwrap();
    fields.remove("credential");
    fields.insert("plugin".into(), LINEAR.into());
    match url {
        Some(url) => fields.insert("url".into(), url.into()),
        None => fields.remove("url"),
    };
    crate::panes::sign_ins::scenes::outside::hold_overview(s, move |body| {
        for connection in body["connections"].as_array_mut().into_iter().flatten() {
            if connection["plugin"] == LINEAR {
                *connection = row.clone();
            }
        }
    });
}

/// The new sign-in to `url` a press starts, as its request reads.
fn server_start(url: &str, id: &str) -> serde_json::Value {
    serde_json::json!({"method": "login.start", "params": {
        "provider": "mcp", "resource": url, "id": id, "replace": false,
    }})
}

/// A connection that names no sign-in but reaches a generic MCP server is
/// signed in to at that exact address, as an install card's Connect row
/// signs in to it: one new sign-in, and nothing else. The section then
/// follows it, offering no second press while it runs.
#[test]
fn a_connection_naming_no_sign_in_starts_a_sign_in_to_its_exact_address() {
    let (mut rt, pane) = window("catalog-signin", |s| unbound(s, Some(TEAM_B)));
    press_sign_in(&mut rt, pane);
    assert_eq!(writes(), [WriteKind::Start]);
    assert_eq!(starts(), [server_start(TEAM_B, TEAM_B_ID)]);
    assert_eq!(showing(&rt), alfonso_core::panes::catalog::TITLE);
    wait(&mut rt, "the section follows the sign-in", |rt| {
        shows(rt, alfonso_core::connect::SIGNING)
    });
    assert!(rect_of(&rt, &format!("catalog-{pane}-sign-in-again")).is_none());
}

/// With no address either, there is nothing to sign in to here: the press
/// shows Sign-ins & keys and starts nothing, as before.
#[test]
fn a_connection_naming_no_sign_in_and_no_address_only_opens_sign_ins() {
    let (mut rt, pane) = window("catalog-signin", |s| unbound(s, None));
    press_sign_in(&mut rt, pane);
    wait(&mut rt, "the window shows Sign-ins & keys", |rt| {
        showing(rt) == crate::panes::sign_ins::TITLE
    });
    assert!(writes().is_empty());
}

/// A press drawn before the unbound connection's address changed signs in
/// to neither address and doesn't open Sign-ins & keys; the press as drawn
/// now signs in to the new address.
#[test]
fn a_press_drawn_before_the_unbound_address_changed_does_nothing() {
    const MOVED: &str = "https://Mcp.example.com/team-b/";
    let (mut rt, pane) = window("catalog-signin", |s| unbound(s, Some(TEAM_B)));
    let stale = super::connection::drawn_now(&rt.state, LINEAR).unwrap();
    rt.update(move |s, tx| {
        unbound(s, Some(MOVED));
        super::connection::press_drawn(s, &stale, pane, tx);
    });
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(writes().is_empty());
    assert_eq!(showing(&rt), alfonso_core::panes::catalog::TITLE);

    let fresh = super::connection::drawn_now(&rt.state, LINEAR).unwrap();
    rt.update(move |s, tx| super::connection::press_drawn(s, &fresh, pane, tx));
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    let id = alfonso_core::wire::login::server::new_id(MOVED).unwrap();
    assert_eq!(starts(), [server_start(MOVED, &id)]);
}

/// The Google Workspace sign-in the pictures' Gmail plugin uses.
const WORKSPACE: &str = "oauth:google-workspace";

fn press_add_permission(rt: &mut Runtime<App>, pane: u64) {
    let rect = rect_of(rt, &super::connection::permission_key(pane)).expect("Add permission");
    click(rt, rect);
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
}

fn permission_start(scopes: &[&str]) -> serde_json::Value {
    serde_json::json!({"method": "login.start", "params": {
        "provider": "google-workspace", "id": WORKSPACE, "replace": true, "scopes": scopes,
    }})
}

const MODIFY: &str = "https://www.googleapis.com/auth/gmail.modify";
const SETTINGS: &str = "https://www.googleapis.com/auth/gmail.settings.basic";
const NOT_ALLOWED: &str = "This sign-in doesn\u{2019}t allow Gmail to:";

/// Gmail, whose saved sign-in was made for Calendar, says so on its row and
/// page, which names what it can't do. Add permission signs in again to that
/// account for exactly the missing permissions, once, and the page follows
/// the sign-in. Calendar says nothing.
#[test]
fn the_recorded_missing_permissions_are_added_to_the_account_the_connection_uses() {
    let (mut rt, pane) = window("catalog-permission", |_| {});
    assert_eq!(
        count(&rt, "Needs permission at Google"),
        2,
        "on Gmail's row and in its page"
    );
    for words in [
        "Signed in as ada@example.com.",
        NOT_ALLOWED,
        "Read and change your email, and send email",
        "See and change your email settings and filters",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(!shows(&rt, "Working"));
    assert_eq!(count(&rt, "Add permission"), 1, "on the page alone");
    assert!(rect_of(&rt, &format!("catalog-{pane}-sign-in-again")).is_none());

    press_add_permission(&mut rt, pane);
    assert_eq!(starts(), [permission_start(&[MODIFY, SETTINGS])]);
    assert_eq!(showing(&rt), alfonso_core::panes::catalog::TITLE);
    wait(&mut rt, "the section follows the sign-in", |rt| {
        shows(rt, alfonso_core::connect::SIGNING)
    });
    assert!(rect_of(&rt, &super::connection::permission_key(pane)).is_none());
}

/// The overview read once the permissions were added, and one whose list
/// can't be read, leave the plugin working.
#[test]
fn a_plugin_works_again_once_nothing_is_missing() {
    for change in [
        super::connection_scenes::permissions_added as fn(&mut App),
        |s| super::connection_scenes::lacking(s, |row| row["missing_scopes"] = "words".into()),
    ] {
        let (mut rt, pane) = window("catalog-permission", |_| {});
        rt.update(move |s, _| change(s));
        wait(&mut rt, "the page says Working", |rt| shows(rt, "Working"));
        assert!(!shows(&rt, "Needs permission at Google") && !shows(&rt, NOT_ALLOWED));
        assert!(rect_of(&rt, &super::connection::permission_key(pane)).is_none());
    }
}

/// A permission without words isn't listed, and where none has words
/// nothing is. The sign-in asks for all of them all the same.
#[test]
fn a_permission_without_words_is_asked_for_and_not_listed() {
    let (mut rt, pane) = window("catalog-permission", |s| {
        super::connection_scenes::lacking(s, |row| {
            row["missing_access"][0]
                .as_object_mut()
                .unwrap()
                .remove("label");
        });
    });
    assert!(shows(&rt, NOT_ALLOWED));
    assert!(shows(&rt, "See and change your email settings and filters"));
    assert!(!shows(&rt, MODIFY));
    press_add_permission(&mut rt, pane);
    assert_eq!(starts(), [permission_start(&[MODIFY, SETTINGS])]);

    let (mut rt, pane) = window("catalog-permission", |s| {
        super::connection_scenes::lacking(s, |row| {
            row.as_object_mut().unwrap().remove("missing_access");
        });
    });
    assert!(shows(&rt, "Needs permission at Google") && !shows(&rt, NOT_ALLOWED));
    press_add_permission(&mut rt, pane);
    assert_eq!(starts(), [permission_start(&[MODIFY, SETTINGS])]);
}

/// A press the gate refuses, and one drawn before the missing permissions
/// changed, start nothing.
#[test]
fn a_refused_or_outdated_press_on_add_permission_starts_nothing() {
    let (mut rt, pane) = window("catalog-permission", |_| {});
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press_add_permission(&mut rt, pane);
    assert!(writes().is_empty());

    let (mut rt, pane) = window("catalog-permission", |_| {});
    let gmail = super::connection_scenes::GMAIL;
    let stale = super::connection::drawn_now(&rt.state, gmail).unwrap();
    rt.update(move |s, tx| {
        super::connection_scenes::lacking(s, |row| {
            for list in ["missing_scopes", "missing_access"] {
                row[list].as_array_mut().unwrap().remove(0);
            }
        });
        super::connection::press_drawn(s, &stale, pane, tx);
    });
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert!(writes().is_empty());
    press_add_permission(&mut rt, pane);
    assert_eq!(starts(), [permission_start(&[SETTINGS])]);
}

/// A sign-in the vault doesn't list can't be made again from here: the press
/// shows Sign-ins & keys and starts nothing.
#[test]
fn a_missing_permission_of_an_unlisted_sign_in_opens_sign_ins() {
    let (mut rt, pane) = window("catalog-permission", |s| hold_rows(s, Vec::new()));
    press_add_permission(&mut rt, pane);
    wait(&mut rt, "the window shows Sign-ins & keys", |rt| {
        showing(rt) == crate::panes::sign_ins::TITLE
    });
    assert!(writes().is_empty());
}

/// While Service Connections can't be read, a saved server's Sign in again
/// can't be pressed, and the page says why instead of taking a press that does
/// nothing.
#[test]
fn a_servers_sign_in_again_rests_while_service_connections_is_away() {
    use alfonso_core::panes::catalog::CONNECTIONS_OFFLINE;
    use alfonso_core::wire::connections::overview_and_targets;

    let (mut rt, pane) = window("server-added", |s| {
        let mut body: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/connections-app-v1.17/overview.json"
        ))
        .unwrap();
        // The recorded server is signed out.
        let server: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/connections-app-v1.17/mcp-overview-row.json"
        ))
        .unwrap();
        body["connections"] = serde_json::json!([server]);
        let reply = serde_json::to_vec(&body).unwrap();
        let (overview, targets) = overview_and_targets(Ok(reply)).unwrap();
        s.data.connections.overview = Some(overview);
        s.data.connections.targets = targets;
    });
    let control = format!("catalog-{pane}-sign-in-again");
    let disabled = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(&control))
            .expect("Sign in again is shown")
            .disabled
    };
    wait(&mut rt, "Sign in again is shown", |rt| {
        rect_of(rt, &control).is_some()
    });
    assert!(!disabled(&rt));
    assert!(!shows(&rt, CONNECTIONS_OFFLINE));

    rt.update(|s, _| s.data.connections.failed = true);
    wait(&mut rt, "the page says why", |rt| {
        shows(rt, CONNECTIONS_OFFLINE)
    });
    assert!(disabled(&rt));
    let before = showing(&rt);
    press_sign_in(&mut rt, pane);
    assert_eq!((writes(), showing(&rt)), (Vec::new(), before));

    rt.update(|s, _| s.data.connections.failed = false);
    wait(&mut rt, "it can be pressed again", |rt| !disabled(rt));
    assert!(!shows(&rt, CONNECTIONS_OFFLINE));
}

/// While another sign-in is open, Sign in again and Add permission show that
/// one in Sign-ins & keys and start nothing. One that failed gives way at
/// once.
#[test]
fn a_press_shows_the_open_sign_in_and_replaces_a_failed_one() {
    use crate::panes::sign_ins::scenes::goes_on;

    /// A scene, what is changed in it first, and the press.
    type Place = (&'static str, fn(&mut App), fn(&mut Runtime<App>, u64));

    let unnamed: fn(&mut App) = |s| unbound(s, Some(TEAM_A));
    let places: [Place; 3] = [
        ("catalog-signin", |_| {}, press_sign_in),
        ("catalog-signin", unnamed, press_sign_in),
        ("catalog-permission", |_| {}, press_add_permission),
    ];
    for (at, (scene, change, press)) in places.into_iter().enumerate() {
        let (mut rt, pane) = window(scene, change);
        rt.update(|s, _| {
            goes_on::another(s);
        });
        let open = |rt: &Runtime<App>| {
            let panel = rt.state.panes.sign_ins.vault.panel();
            panel.map(|panel| panel.id())
        };
        let id = open(&rt);
        press(&mut rt, pane);
        wait(&mut rt, "the window shows Sign-ins & keys", |rt| {
            showing(rt) == crate::panes::sign_ins::TITLE
        });
        assert!(writes().is_empty(), "place {at}");
        assert_eq!(open(&rt), id);
        assert!(shows(&rt, alfonso_core::sign_ins::words::CANCEL));

        let (mut rt, pane) = window(scene, change);
        rt.update(|s, _| {
            let watch = goes_on::another(s);
            goes_on::expires(s, &watch);
        });
        press(&mut rt, pane);
        assert_eq!(writes(), [WriteKind::Start], "place {at}");
    }
}
