//! The rows named by the service behind them, in a window: the plugin's
//! title and picture once the Catalog has answered, the connection's name
//! before, and what each asks of the Catalog and of websites.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use alfonso_core::sign_ins::uses::Section;
use alfonso_core::wire::cloud_catalog::{Get, Reply};
use rune::{Key, Runtime};
use serde_json::{Value, json};

use super::{in_sight, key, row_key, scene, text, wait};
use crate::panes::sign_ins::TITLE;
use crate::panes::sign_ins::scenes;
use crate::screen_tests::{click, labelled, rect_of, settle, window_of};
use crate::shown::Shown;
use crate::source::site_icons::tests::knows;
use crate::state::App;

/// The paths of the Catalog's list and of its pictures.
const LIST: &str = "/v1/browse";
const ICONS: &str = "/v1/connectors/icons/";
const LINEAR: &str = "oauth:mcp:linear";
const PNG: &[u8] = include_bytes!("../../../../fixtures/catalog-browse-v1.1/icon.png");
const DIGEST: &str = "f68d581ed440b1aae9ecccd7e7696c3d3157c81fae0e39e9eccd073af648c73e";

#[test]
fn page_fault_opened_key_facts_align_and_only_show_an_applicable_cost() {
    let mut github = scene("sign-ins-purposes", (1280., 800.));
    let mut search = scene("keys-limit", (1280., 800.));
    let text_y = |rt: &Runtime<App>, words| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(words))
            .map(|e| e.rect[1])
    };
    wait(&mut github, "GitHub's details", |rt| {
        text_y(rt, "Pull requests").is_some()
    });
    assert!(text_y(&github, "Cost").is_none());
    wait(&mut search, "the search key's facts", |rt| {
        text_y(rt, "Searches").is_some()
    });
    let cost = text_y(&search, "Cost").unwrap();
    let unknown = text_y(&search, "Unknown").unwrap();
    assert!((cost - unknown).abs() <= 1.);
}

fn at(id: &str) -> String {
    let section = match id {
        "apikey:openai" => Section::AiModels,
        "apikey:artificial-analysis" => Section::Other,
        _ => Section::Communication,
    };
    row_key(1, section, id)
}

fn text_at(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.text.map(|text| text.to_string()))
}

fn name(rt: &Runtime<App>, id: &str) -> String {
    text_at(rt, &format!("{}-name", at(id))).unwrap_or_else(|| panic!("{id} is drawn"))
}

fn second_line(rt: &Runtime<App>, id: &str) -> String {
    text_at(rt, &format!("{}-muted", at(id))).unwrap_or_else(|| panic!("{id} has a second line"))
}

fn spoken(rt: &Runtime<App>, id: &str) -> String {
    let key = format!("{}-disclose", at(id));
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(&key))
        .and_then(|e| e.label)
        .unwrap_or_else(|| panic!("{id} is drawn"))
        .to_string()
}

fn picture(rt: &Runtime<App>, id: &str) -> bool {
    rect_of(rt, &format!("sign-ins-picture-{id}")).is_some()
}

#[test]
fn sign_ins_names_a_plugins_row_by_its_title_and_shows_its_logo() {
    let mut rt = scene("sign-ins-names", (1440., 1100.));
    wait(&mut rt, "the rows are named", |rt| {
        name(rt, LINEAR) == "Linear"
    });
    assert!(
        picture(&rt, LINEAR),
        "Linear's row shows the Catalog's picture"
    );
    assert_eq!(
        second_line(&rt, LINEAR),
        "person@example.com · added 17 Dec",
        "never the vault's code for the server"
    );
    assert_eq!(
        spoken(&rt, LINEAR),
        "Linear, person@example.com, added 17 Dec"
    );
    assert_eq!(
        name(&rt, "oauth:google-workspace:person"),
        "Google Workspace"
    );
    assert_eq!(
        name(&rt, "apikey:artificial-analysis"),
        "artificial-analysis"
    );
    assert_eq!(name(&rt, "apikey:openai"), "OpenAI");
    assert_eq!(name(&rt, "oauth:mcp:field-notes"), "Field Notes");
    assert!(picture(&rt, "oauth:mcp:field-notes"), "its website's icon");
    assert!(!picture(&rt, "oauth:mcp:harbor"), "its website has none");
    // Only the servers added by their address ask a website.
    wait(&mut rt, "the page asked for the other's icon", |rt| {
        knows(&rt.state, "docs.harbor.example")
    });
    for (site, asked) in [
        ("fieldnotes.example", true),
        ("docs.harbor.example", true),
        ("linear.app", false),
        ("mcp.linear.app", false),
        ("mcp.sentry.dev", false),
    ] {
        assert_eq!(knows(&rt.state, site), asked, "{site}");
    }
}

#[test]
fn sign_ins_names_tell_two_sign_ins_to_one_service_apart() {
    let mut rt = scene("sign-ins-names", (1440., 1100.));
    let [a, b] = ["oauth:mcp:sentry-a", "oauth:mcp:sentry-b"];
    wait(&mut rt, "the rows are named", |rt| name(rt, a) == "Sentry");
    assert_eq!(name(&rt, b), "Sentry");
    assert_eq!(second_line(&rt, a), "person@example.com · added 16 Dec");
    assert_eq!(second_line(&rt, b), "work@example.com · added 16 Dec");

    // With no account to tell them by, both name their server's host; every
    // other row stays as it was.
    rt.update(|s, _| {
        let overview = s.data.connections.overview.as_mut().unwrap();
        overview.digest = "sha256:no-accounts".into();
        for connection in &mut overview.connections {
            connection.account = None;
        }
    });
    wait(&mut rt, "the hosts tell them apart", |rt| {
        second_line(rt, a) == "added 16 Dec · mcp.sentry.dev"
    });
    assert_eq!(second_line(&rt, b), "added 16 Dec · mcp.sentry.dev");
    assert_eq!(second_line(&rt, LINEAR), "added 17 Dec");
}

#[test]
fn sign_ins_names_are_found_by_both_names_and_the_host() {
    let mut rt = scene("sign-ins-names", (1440., 1100.));
    wait(&mut rt, "the rows are named", |rt| {
        name(rt, LINEAR) == "Linear"
    });
    let drawn = |rt: &Runtime<App>, id: &str| rect_of(rt, &at(id)).is_some();
    text(&mut rt, "/");
    for (typed, others) in [
        ("linear", false),
        ("mcp.linear.app", false),
        ("mcp server", true),
    ] {
        for letter in typed.chars() {
            text(&mut rt, &letter.to_string());
        }
        assert_eq!(rt.state.panes.sign_ins.search.text, typed);
        wait(&mut rt, "the search left Linear", |rt| {
            drawn(rt, LINEAR) && !drawn(rt, "apikey:openai")
        });
        assert_eq!(drawn(&rt, "oauth:mcp:harbor"), others, "{typed}");
        key(&mut rt, Key::Escape);
        wait(&mut rt, "every row is back", |rt| {
            drawn(rt, "apikey:openai")
        });
    }
}

#[test]
fn sign_ins_names_an_opened_row_its_services_and_its_removal_alike() {
    let mut rt = scene("sign-ins-names-opened", (1440., 1100.));
    wait(&mut rt, "the row is named", |rt| {
        name(rt, LINEAR) == "Linear"
    });
    let words = |rt: &Runtime<App>, wanted: &str| super::words(rt, wanted);
    assert!(words(&rt, "Signed in as") && words(&rt, "person@example.com"));
    assert!(labelled(&rt, "Rules and history for Linear, person@example.com").is_some());
    let key = rt
        .state
        .panes
        .sign_ins
        .vault
        .row_key(LINEAR)
        .expect("the row is listed");
    rt.update(|s, _| s.panes.sign_ins.remove = Some(key));
    wait(&mut rt, "the removal asks by the same name", |rt| {
        words(rt, "Remove Linear, person@example.com?")
    });
    for element in rt.elements() {
        for said in [element.text.as_deref(), element.label.as_deref()] {
            let said = said.unwrap_or_default();
            assert!(!said.contains("MCP server"), "{said}");
            assert!(!alfonso_core::sign_ins::names::is_code(said), "{said}");
        }
    }
}

/// The Catalog's list with Linear alone in it.
fn listing() -> Vec<u8> {
    json!({"schema": "ck-catalog-browse/v1", "packages": [{
        "name": "@cortexkit/plugin-linear", "title": "Linear", "kind": "plugin",
        "latest_version": "1.0.0", "summary": "Issues.", "first_party": true,
        "published_at": "2026-10-01T09:00:00Z", "icon": {"sha256": DIGEST},
    }]})
    .to_string()
    .into_bytes()
}

/// The Catalog's host for a test, which answers with Linear's picture and,
/// when it is `up`, its listing. Gives each path asked for.
fn catalog(s: &mut App, up: bool) -> Arc<Mutex<Vec<String>>> {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let noted = asked.clone();
    Shown::quiet(&mut s.data.cloud_catalog).fetch = Some(Arc::new(move |get: Get| {
        noted.lock().unwrap().push(get.path().to_owned());
        let body = if get.path().starts_with(ICONS) {
            PNG.to_vec()
        } else if up {
            listing()
        } else {
            return Err("the Catalog is out of reach".into());
        };
        Ok(Reply {
            status: 200,
            etag: None,
            body,
        })
    }));
    asked
}

/// How often a path that starts with `start` was asked for.
fn asks(asked: &Mutex<Vec<String>>, start: &str) -> usize {
    let asked = asked.lock().unwrap();
    asked.iter().filter(|path| path.starts_with(start)).count()
}

/// Forgets what the scene's Catalog said, as if nobody had read it.
fn unread(s: &mut App) {
    let held = &mut *s.data.cloud_catalog;
    held.packages = None;
    held.icons = HashMap::new();
}

#[test]
fn sign_ins_names_show_the_connections_name_until_the_title_comes_and_nothing_moves() {
    let mut rt = window_of((1440., 1100.));
    let mut asked = None;
    rt.update(|s, _| {
        scenes::names::show_for_test(s);
        unread(s);
        asked = Some(catalog(s, false));
    });
    let asked = asked.unwrap();
    wait(&mut rt, "the connection's name stands", |rt| {
        rect_of(rt, &at(LINEAR)).is_some() && name(rt, LINEAR) == "linear"
    });
    settle(&mut rt, 10);
    assert_eq!(asks(&asked, LIST), 1, "the page asked for the list, once");
    assert_eq!(asks(&asked, ICONS), 0);
    assert!(!picture(&rt, LINEAR));
    let places = |rt: &Runtime<App>| {
        let rows = rt.state.panes.sign_ins.vault.rows().unwrap();
        rows.iter()
            .map(|row| {
                let row = at(&row.id);
                let start = |key: String| rect_of(rt, &key).map(|[x, y, ..]| [x, y]);
                (
                    rect_of(rt, &row),
                    start(format!("{row}-disclose")),
                    start(format!("{row}-name")),
                )
            })
            .collect::<Vec<_>>()
    };
    let before = places(&rt);

    rt.update(|s, _| {
        let page = alfonso_core::wire::cloud_catalog::browse::decode(&listing()).unwrap();
        s.data.cloud_catalog.packages = Some(page.packages);
    });
    wait(&mut rt, "Linear has its title and picture", |rt| {
        name(rt, LINEAR) == "Linear" && picture(rt, LINEAR)
    });
    settle(&mut rt, 5);
    assert_eq!(
        places(&rt),
        before,
        "a name and a picture that come move nothing"
    );
    assert_eq!(asks(&asked, ICONS), 1, "one picture, asked for once");
}

#[test]
fn sign_ins_names_ask_for_no_picture_of_a_row_out_of_sight() {
    let mut rt = window_of((1100., 640.));
    let mut asked = None;
    rt.update(|s, _| {
        scenes::names::show_for_test(s);
        // Enough rows before Linear's section that it is far below.
        let mut rows: Vec<Value> = (0..80)
            .map(|n| {
                let id = format!("apikey:filler-{n}");
                scenes::connector(
                    &id,
                    &format!("Filler {n:02}"),
                    "ai_models",
                    "ok",
                    None,
                    true,
                )
            })
            .collect();
        rows.extend(scenes::names::rows(false));
        s.panes.sign_ins.vault = scenes::inventory(rows, false);
        unread(s);
        asked = Some(catalog(s, true));
    });
    let asked = asked.unwrap();
    wait(&mut rt, "the page read the list itself", |rt| {
        rt.state.data.cloud_catalog.packages.is_some()
    });
    settle(&mut rt, 10);
    assert!(!in_sight(&rt, &at(LINEAR)));
    assert_eq!(asks(&asked, ICONS), 0, "no picture for a row nobody sees");
    assert!(!knows(&rt.state, "docs.harbor.example"), "nor a website's");

    rt.update(|_, tx| {
        tx.scroll_into_view_in(crate::panes::sign_ins::viewport_key(1), at(LINEAR));
    });
    wait(&mut rt, "the row in sight has its picture", |rt| {
        in_sight(rt, &at(LINEAR)) && picture(rt, LINEAR)
    });
    assert_eq!(asks(&asked, ICONS), 1);
}

/// A row keeps its place under the person: pressing where it stood opens it
/// also after its name changed.
#[test]
fn sign_ins_names_a_late_title_keeps_the_order_until_the_page_opens_again() {
    let mut rt = window_of((1440., 1100.));
    rt.update(|s, _| {
        scenes::names::show_for_test(s);
        unread(s);
        let overview = s.data.connections.overview.as_mut().unwrap();
        for connection in &mut overview.connections {
            if connection.connection_id == "linear" {
                connection.name = Some("zz issues".into());
            }
        }
    });
    wait(&mut rt, "the connection's name stands", |rt| {
        rect_of(rt, &at(LINEAR)).is_some() && name(rt, LINEAR) == "zz issues"
    });
    let top = |rt: &Runtime<App>, id: &str| rect_of(rt, &at(id)).unwrap()[1];
    let harbor = "oauth:mcp:harbor";
    let last = top(&rt, LINEAR);
    assert!(top(&rt, "oauth:mcp:sentry-b") < last);
    rt.update(|s, _| scenes::names::hold_catalog(s, false));
    wait(&mut rt, "the title came", |rt| name(rt, LINEAR) == "Linear");
    settle(&mut rt, 5);
    assert_eq!(top(&rt, LINEAR), last, "the row kept its place");
    let row = rect_of(&rt, &format!("{}-disclose", at(LINEAR))).unwrap();
    click(&mut rt, row);
    wait(&mut rt, "the press opened it", |rt| {
        rt.state.panes.sign_ins.vault.opened_row() == Some(LINEAR)
    });

    rt.update(|s, _| s.show_view_keyed("Flows"));
    settle(&mut rt, 5);
    rt.update(|s, _| s.show_view_keyed(TITLE));
    wait(&mut rt, "the page opened again", |rt| {
        rect_of(rt, &at(LINEAR)).is_some()
    });
    assert!(top(&rt, harbor) < top(&rt, LINEAR));
    assert!(top(&rt, LINEAR) < top(&rt, "oauth:mcp:sentry-a"));
}

/// The recorded overview in which one key serves six connections: the five
/// named "GitHub" are one row with five entries, told apart by their
/// purposes, and "GitHub Actions" keeps its own.
#[test]
fn sign_ins_list_connections_of_one_name_as_one_row_by_purpose() {
    let mut rt = scene("sign-ins-purposes", (1440., 1100.));
    rt.update(|s, _| scenes::names::hold_purposes(s, &[]));
    settle(&mut rt, 3);
    let services = format!("{}-services", at("apikey:github"));
    let shared = format!("{services}-shared-conn-github");
    let ids = [
        ("conn-github", "Issues"),
        ("conn-github-comments", "Issue comments"),
        ("conn-github-pr-comments", "Pull request comments"),
        ("conn-github-prs", "Pull requests"),
        ("conn-github-releases", "Releases"),
    ];
    assert_eq!(
        text_at(&rt, &format!("{shared}-name")).as_deref(),
        Some("GitHub")
    );
    let top = |rt: &Runtime<App>, id: &str| rect_of(rt, &format!("{services}-{id}")).unwrap()[1];
    for (id, purpose) in ids {
        assert_eq!(
            text_at(&rt, &format!("{services}-{id}-name")).as_deref(),
            Some(purpose)
        );
        let rules = format!("Rules and history for GitHub, {purpose}");
        assert!(labelled(&rt, &rules).is_some(), "{rules}");
        assert_eq!(text_at(&rt, &format!("{services}-{id}-state")), None);
    }
    assert!(
        ids.windows(2)
            .all(|two| top(&rt, two[0].0) < top(&rt, two[1].0)),
        "in the service's order"
    );
    let actions = format!("{services}-conn-github-actions-name");
    assert_eq!(text_at(&rt, &actions).as_deref(), Some("GitHub Actions"));
    assert!(labelled(&rt, "Rules and history for GitHub Actions").is_some());
    assert_eq!(text_at(&rt, &format!("{shared}-state")), None);

    // The failed purpose names the problem, not the heading the purposes share.
    rt.update(|s, _| scenes::names::hold_purposes(s, &["conn-github-prs"]));
    wait(&mut rt, "the failed purpose says it", |rt| {
        text_at(rt, &format!("{services}-conn-github-prs-state")).as_deref()
            == Some("Not working right now")
    });
    assert_eq!(text_at(&rt, &format!("{shared}-state")), None);
    for (id, _) in ids {
        assert_eq!(
            text_at(&rt, &format!("{services}-{id}-state")).is_some(),
            id == "conn-github-prs",
            "{id}"
        );
    }

    // Each entry opens the rules of its own connection.
    let button = rect_of(&rt, &format!("{services}-conn-github-releases-rules")).unwrap();
    click(&mut rt, button);
    wait(&mut rt, "the rules opened", |rt| {
        rt.state.windows.first().dialog.is_some()
    });
    assert!(super::words(&rt, "GitHub · Releases"));
}

#[test]
fn sign_ins_show_a_failure_only_at_the_most_specific_visible_line() {
    const FAILURE: &str = "Not working right now";
    let mut rt = scene("sign-ins-purposes", (1440., 1100.));
    let github = at("apikey:github");
    let toggle = format!("{github}-disclose");
    let row_status = format!("{github}-status");
    let services = format!("{github}-services");
    let pull_requests = format!("{services}-conn-github-prs-state");
    let actions = format!("{services}-conn-github-actions-state");
    let says = |rt: &Runtime<App>| {
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.key.as_deref() == Some(&toggle)
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.contains(FAILURE))
        })
    };

    wait(&mut rt, "the failed purpose shows", |rt| {
        text_at(rt, &pull_requests).as_deref() == Some(FAILURE)
    });
    assert!(text_at(&rt, &row_status).is_none() && !says(&rt));
    assert!(text_at(&rt, &format!("{services}-shared-conn-github-state")).is_none());

    rt.update(|s, _| scenes::names::hold_purposes(s, &["conn-github-actions"]));
    wait(
        &mut rt,
        "the failed service without a purpose shows",
        |rt| text_at(rt, &actions).as_deref() == Some(FAILURE),
    );
    assert!(text_at(&rt, &pull_requests).is_none());
    assert!(text_at(&rt, &row_status).is_none() && !says(&rt));

    let button = rect_of(&rt, &toggle).unwrap();
    click(&mut rt, button);
    wait(&mut rt, "the closed key says it instead", |rt| {
        text_at(rt, &row_status).as_deref() == Some(FAILURE)
    });
    assert!(text_at(&rt, &actions).is_none() && says(&rt));
}
