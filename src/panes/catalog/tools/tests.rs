//! The tool area on the Catalog's side, in a settled window whose overview
//! and tool list reads go to a recorded stand-in for Service Connections,
//! and whose watch the test drives through the same steps a subscription
//! takes: when lists are read, and for which target; how a new digest, the
//! watch ending and the watch working again hold every list until a fresh
//! overview and a fresh list answer; and the rows' words, view only.

use std::cell::RefCell;
use std::sync::Arc;

use alfonso_core::gate::Gate;
use alfonso_core::panes::catalog::{Chip, Pick};
use alfonso_core::panes::connections::tools::shared::{LIST_UNREAD, OUT_OF_DATE, TRY_AGAIN};
use alfonso_core::panes::connections::tools::target::Target;
use alfonso_core::panes::connections::tools::{self as rules};
use alfonso_core::wire::cloud_catalog::browse::{Plugin, ToolSource};
use alfonso_core::wire::profile::Savviness;
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::super::Open;
use super::super::lifecycle_scenes::{add, catalog_version, installed};
use super::super::scenes::{level, side_pane, story};
use super::{
    CHECKING, EXPLANATION, LISTED_NONE, NO_TOOLS, SOME_SKIPPED, TITLE, count_key, row_key,
    slot_key, tool_id, try_again_key,
};
use crate::panes::sign_ins::scenes::outside::{account, hold_rows};
use crate::screen_tests::pane_cells::panes_built;
use crate::screen_tests::{click, rect_of, window_of};
use crate::shown::Shown;
use crate::source::connections::{
    answer_held_for_test, frame_for_test, watch_asked_for_test, watch_ends_for_test,
};
use crate::state::App;
use crate::views::Component;

/// A page that shows nothing of a connection's tools.
const ELSEWHERE: &str = "Flows";

const OVERVIEW: &[u8] = include_bytes!("../../../../fixtures/connections-app-v1.17/overview.json");
const TOOLS: &[u8] = include_bytes!("../../../../fixtures/connections-app-v1.17/tools.json");

const LINEAR: &str = "@cortexkit/plugin-linear";
/// Linear's connection in the overview sample.
const CONNECTION: &str = "plugin-ck__linear";
/// A digest other than the sample's.
const CHANGED: &str = "sha256:1111111111111111111111111111111111111111111111111111111111111111";
/// The second window's key.
const B: &str = "b";

const ADDED_ID: &str = "plugin-added__teamdocs";
const ADDED_URL: &str = "https://Docs.Example.test:443/MCP?team=dev";

fn added_server() -> (Runtime<App>, u64) {
    let (mut rt, _) = window(
        |service| {
            let server: Value = serde_json::from_str(include_str!(
                "../../../../fixtures/connections-app-v1.17/mcp-overview-row.json"
            ))
            .unwrap();
            service.overview["connections"] = json!([server]);
        },
        |s| {
            s.windows.first_mut().panes.catalog.pick = None;
            // A server installed by its address is listed under MCP servers.
            s.windows.first_mut().panes.catalog.chip = Chip::McpServers;
            s.data.cloud_catalog.packages = Some(vec![]);
        },
    );
    let pane = super::super::tests::list_pane(&rt);
    wait(
        &mut rt,
        "the saved server appears without a published package",
        |rt| shows(rt, "Team docs"),
    );
    (rt, pane)
}

#[test]
fn a_saved_server_is_keyboard_reachable_in_all_and_mcp_servers_only() {
    use super::super::tests::key;
    use rune::Key;
    let (mut rt, pane) = added_server();
    let row = format!("catalog-{pane}-server-{ADDED_ID}");
    rt.update(move |_, tx| crate::ui::focus(tx, crate::holder::pane_key(pane)));
    rt.frame(0.);
    key(&mut rt, Key::Right);
    assert_eq!(rt.state.windows.get(None).panes.catalog.chip, Chip::Skills);
    assert!(rect_of(&rt, &row).is_none());
    key(&mut rt, Key::Left);
    key(&mut rt, Key::Left);
    // Plugins keeps only packaged plugins.
    assert_eq!(rt.state.windows.get(None).panes.catalog.chip, Chip::Plugins);
    assert!(rect_of(&rt, &row).is_none());
    key(&mut rt, Key::Left);
    wait(&mut rt, "All includes this computer's server", |rt| {
        rect_of(rt, &row).is_some()
    });
    assert_eq!(rt.state.windows.get(None).panes.catalog.chip, Chip::All);
    assert!(list_reads().is_empty());
    key(&mut rt, Key::Home);
    wait(&mut rt, "the keyboard opens the same tools", |rt| {
        live(rt, "search")
    });
    assert_eq!(target(&rt).unwrap().connection_id, ADDED_ID);
    assert_eq!(list_reads().len(), 1);
    assert_eq!(writes::writes(), 0);
}

#[test]
fn an_added_server_reopens_the_exact_tool_review_without_a_package() {
    use writes::{REMOVE, REMOVE_REVISION, approvals, press, press_at, press_draft};
    let (mut rt, pane) = added_server();
    assert!(list_reads().is_empty());
    // The recorded row is enabled for no Fonso.
    assert!(shows(
        &rt,
        &alfonso_core::panes::catalog::mcp::installed_line(Some(0))
    ));
    assert!(shows(&rt, "https://Docs.Example.test:443/MCP"));
    assert!(
        !shows(&rt, ADDED_URL),
        "query strings can contain credentials"
    );
    press(&mut rt, &format!("catalog-{pane}-server-{ADDED_ID}"));
    wait(&mut rt, "the saved server's tools", |rt| {
        live(rt, "remove") && shows(rt, "Remove an item")
    });
    assert_eq!(list_reads(), [json!({"connection_id": ADDED_ID})]);
    assert_eq!(target(&rt).unwrap().url.as_deref(), Some(ADDED_URL));
    for words in ["Install", "Update", "Remove", "Publisher", "Version"] {
        assert!(!shows(&rt, words), "package control or fact: {words}");
    }
    press_at(&mut rt, REMOVE, "review");
    assert!(approvals().is_empty());
    press_draft(&mut rt, "approve");
    assert_eq!(
        approvals(),
        [json!({"connection_id":ADDED_ID,"tools":[{"name":"remove","revision":REMOVE_REVISION}]})]
    );
}

/// What the stand-in for Service Connections holds and was asked.
struct Plexus {
    /// The overview's body.
    overview: Value,
    /// The tool list's body.
    tools: Value,
    /// It refuses every tool list.
    refuse_tools: bool,
    /// The methods it leaves unanswered until the test answers them.
    hold: Vec<&'static str>,
    /// How it answers a change to a tool, given the method and parameters.
    wrote: fn(&str, &Value) -> Result<Vec<u8>, CallError>,
    /// Every request, as `(method, params)`.
    asked: Vec<(String, Value)>,
}

thread_local! {
    static PLEXUS: RefCell<Plexus> = const {
        RefCell::new(Plexus {
            overview: Value::Null,
            tools: Value::Null,
            refuse_tools: false,
            hold: Vec::new(),
            wrote: made,
            asked: Vec::new(),
        })
    };
}

/// The answer of a change made just as asked: the tools approved, or the
/// tool updated, named as the request named them.
fn made(method: &str, params: &Value) -> Result<Vec<u8>, CallError> {
    match method {
        "connections.tools.approve" => wrapped(&json!({
            "outcome": "approved",
            "tools": params["tools"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tool| &tool["name"])
                .collect::<Vec<_>>(),
        })),
        _ => wrapped(&json!({ "outcome": "updated", "tool": params["tool"] })),
    }
}

/// Wrap `body` in the `result` object Service Connections sends.
fn wrapped(body: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&json!({ "result": body })).unwrap())
}

fn refused() -> CallError {
    CallError::Module(ErrorBody::new("unavailable", "the server can't be reached"))
}

fn answer(request: &alfonso_core::wire::Request) -> Option<Result<Vec<u8>, CallError>> {
    let body: Value = serde_json::from_slice(&request.2).unwrap();
    let method = body["method"].as_str().unwrap().to_owned();
    PLEXUS.with_borrow_mut(|plexus| {
        plexus.asked.push((method.clone(), body["params"].clone()));
        if plexus.hold.contains(&method.as_str()) {
            return None;
        }
        match method.as_str() {
            "connections.overview" => Some(wrapped(&plexus.overview)),
            "connections.tools" if plexus.refuse_tools => Some(Err(refused())),
            "connections.tools" => Some(wrapped(&plexus.tools)),
            "connections.tools.approve" | "connections.tools.set" => {
                Some((plexus.wrote)(&method, &body["params"]))
            }
            other => panic!("an unexpected request {other}"),
        }
    })
}

fn plexus(change: impl FnOnce(&mut Plexus)) {
    PLEXUS.with_borrow_mut(change);
}

fn asked(method: &str) -> Vec<Value> {
    PLEXUS.with_borrow(|plexus| {
        plexus
            .asked
            .iter()
            .filter(|(asked, _)| asked == method)
            .map(|(_, params)| params.clone())
            .collect()
    })
}

fn overview_reads() -> usize {
    asked("connections.overview").len()
}

fn list_reads() -> Vec<Value> {
    asked("connections.tools")
}

/// The overview sample, with Linear's connection signed in through the
/// vault's Linear row, as `change` then changes it.
fn overview(change: impl FnOnce(&mut Value)) -> Value {
    let mut body: Value = serde_json::from_slice(OVERVIEW).unwrap();
    for connection in body["connections"].as_array_mut().unwrap() {
        if connection["plugin"] == LINEAR {
            connection["credential"] = json!("oauth:linear");
            connection["account"] = json!("person@example.com");
        }
    }
    change(&mut body);
    body
}

fn digest() -> String {
    overview(|_| {})["digest"].as_str().unwrap().to_owned()
}

/// The overview after Linear signed in as another account: the same
/// connection, a new digest.
fn another_account() -> Value {
    overview(|body| {
        for connection in body["connections"].as_array_mut().unwrap() {
            if connection["plugin"] == LINEAR {
                connection["account"] = json!("someone@example.com");
            }
        }
        body["digest"] = json!(CHANGED);
    })
}

/// The recorded tool list: a held destructive tool and an active read one.
fn sample_tools() -> Value {
    serde_json::from_slice::<Value>(TOOLS).unwrap()["reply"]["body"].clone()
}

/// A listed tool with every value given.
fn tool(name: &str, title: &str, status: &str, reason: Value, label: &str, source: &str) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": null,
        "revision": format!("sha256:{}", "a".repeat(64)),
        "status": status,
        "held_reason": reason,
        "label": label,
        "label_source": source,
        "tags": [],
    })
}

/// Marks the catalog entry `name` as a plugin whose server lists its tools.
fn from_server(s: &mut App, name: &str) {
    for package in s.data.cloud_catalog.packages.iter_mut().flatten() {
        if package.name == name {
            package.plugin = Some(Plugin::Discovery {
                tools: ToolSource::FromServer,
            });
        }
    }
}

/// Linear picked in the Catalog, installed at the catalog's version, its
/// server listing its tools, and the vault listing its sign-in.
fn linear(s: &mut App) {
    level(s, Savviness::Technical);
    story(s, Chip::Plugins, Some(Pick::Package(LINEAR.into())));
    catalog_version(s, LINEAR, "2.3.0", "2026-12-02T09:00:00Z");
    installed(s, |rows| add(rows, LINEAR, "plugin", "2.3.0"));
    hold_rows(
        s,
        vec![account("oauth:linear", "Linear", "person@example.com")],
    );
    from_server(s, LINEAR);
}

/// A settled window showing what `linear` sets up, as `setup` then changes
/// it, with the stand-in answering as `change` sets it up. Returns the
/// window and its Package pane.
fn window(change: impl FnOnce(&mut Plexus), setup: fn(&mut App)) -> (Runtime<App>, u64) {
    // Tall enough that a list of a few tools shows whole.
    window_at((1440., 1800.), change, setup)
}

/// [`window`], `size` large.
fn window_at(
    size: (f32, f32),
    change: impl FnOnce(&mut Plexus),
    setup: fn(&mut App),
) -> (Runtime<App>, u64) {
    plexus(|plexus| {
        plexus.overview = overview(|_| {});
        plexus.tools = sample_tools();
        plexus.refuse_tools = false;
        plexus.hold.clear();
        plexus.wrote = made;
        plexus.asked.clear();
        change(plexus);
    });
    let mut rt = window_of(size);
    rt.update(move |s, _| {
        s.data.connections.calls = Some(Arc::new(answer));
        linear(s);
        setup(s);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    // Another page may show in place of the Catalog.
    let shows_side = rt
        .state
        .shown_panes(crate::state::FIRST)
        .iter()
        .any(|(_, component)| *component == Component::Package);
    let pane = if shows_side { side_pane(&rt.state) } else { 0 };
    wait(&mut rt, "the overview was read", |_| overview_reads() > 0);
    (rt, pane)
}

/// The window of `window` once its tool rows show, each opened to its
/// details as a press on its title would.
fn listed() -> (Runtime<App>, u64) {
    let (mut rt, pane) = window(|_| {}, |_| {});
    wait(&mut rt, "the rows show", |rt| shows(rt, "Remove an item"));
    open_all(&mut rt);
    (rt, pane)
}

/// The tools the first window's side lists now.
fn listed_tools(rt: &Runtime<App>) -> Vec<alfonso_core::wire::connections::tools::Tool> {
    let target = target(rt).expect("the window shows a target");
    rt.state
        .data
        .connection_tools
        .shared
        .view(&target)
        .and_then(|view| view.list())
        .map(|list| list.tools.clone())
        .unwrap_or_default()
}

/// The part of the keys of the row at `index` of the list: its tool's
/// name, never its place.
fn id_at(rt: &Runtime<App>, index: usize) -> String {
    let tools = listed_tools(rt);
    let name = &tools[index].name;
    let copy = tools[..index]
        .iter()
        .filter(|tool| tool.name == *name)
        .count();
    tool_id(&target(rt).unwrap(), name, copy)
}

/// The row at `index` of the list, by its key.
fn row_at(rt: &Runtime<App>, index: usize) -> String {
    row_key(side_pane(&rt.state), &id_at(rt, index))
}

/// Opens every listed row in the first window, as a press on each title
/// would.
fn open_all(rt: &mut Runtime<App>) {
    let names: Vec<String> = listed_tools(rt).into_iter().map(|tool| tool.name).collect();
    update(rt, move |s| {
        s.windows.first_mut().panes.catalog.tools.open.extend(names);
    });
}

#[test]
fn a_connected_server_with_a_tool_list_no_longer_asks_to_connect() {
    let (mut rt, _) = window(
        |service| {
            service.overview = overview(|body| {
                for row in body["connections"].as_array_mut().unwrap() {
                    if row["plugin"] == LINEAR {
                        row["state"] = json!("active");
                    }
                }
            });
        },
        |_| {},
    );
    wait(&mut rt, "the rows show", |rt| shows(rt, "Remove an item"));
    assert_eq!(number_beside_heading(&rt).as_deref(), Some("2"));
    assert!(!shows(&rt, "TOOLS ARE LISTED AFTER YOU CONNECT"));
    assert!(!shows(&rt, "Tools are listed after you connect"));
    // The plugin's row says first that it is installed.
    assert!(rt.elements().iter().any(|e| {
        !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|text| text.ends_with("Connected · 2 tools on this computer"))
    }));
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

fn frames(rt: &mut Runtime<App>) {
    for _ in 0..6 {
        rt.frame(1. / 60.);
    }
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

/// The number beside the area's heading, if one shows.
fn number_beside_heading(rt: &Runtime<App>) -> Option<String> {
    let pane = side_pane(&rt.state);
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(count_key(pane).as_str()))
        .and_then(|e| e.text)
}

/// The group assistive technology hears for the tool whose title and name
/// start its label.
fn group(rt: &Runtime<App>, title_and_name: &str) -> Vec<String> {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.role == "group")
        .filter_map(|e| e.label.clone())
        .filter(|label| label.starts_with(title_and_name))
        .collect()
}

/// The target window `key`'s side shows the tools of.
fn target_in(rt: &Runtime<App>, key: Option<&str>) -> Option<Target> {
    rt.state.windows.get(key).panes.catalog.tools.target.clone()
}

fn target(rt: &Runtime<App>) -> Option<Target> {
    target_in(rt, None)
}

/// Whether the controls of the tool `tool` may be pressed now.
fn live(rt: &Runtime<App>, tool: &str) -> bool {
    target(rt).is_some_and(|target| {
        rt.state
            .data
            .connection_tools
            .shared
            .view(&target)
            .is_some_and(|view| view.live(tool))
    })
}

fn update(rt: &mut Runtime<App>, change: impl FnOnce(&mut App) + 'static) {
    rt.update(move |s, _| change(s));
    frames(rt);
}

#[test]
fn the_side_reads_its_plugins_tools_once_and_draws_each_row_with_its_controls() {
    let (mut rt, pane) = listed();
    assert_eq!(list_reads(), [json!({ "connection_id": CONNECTION })]);
    assert_eq!(overview_reads(), 1);
    for words in [
        TITLE,
        EXPLANATION,
        "Remove an item",
        "Remove an item in the demo service",
        rules::DESTRUCTIVE,
        rules::LABEL_FROM_SERVER,
        "Search",
        "Search in the demo service",
        rules::ON,
        rules::READ_ONLY,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    assert_eq!(count(&rt, EXPLANATION), 1, "said once for the connection");
    assert_eq!(number_beside_heading(&rt).as_deref(), Some("2"));
    // The held tool offers its review on its line, and Turn off among its
    // details; the active one is switched off by its switch. Both can be
    // relabelled. Approve… waits inside the review.
    for (control, times) in [
        (rules::REVIEW, 1),
        (rules::APPROVE, 0),
        (rules::TURN_OFF, 1),
        (rules::TURN_ON, 0),
        (rules::CHANGE_LABEL, 2),
        (TRY_AGAIN, 0),
    ] {
        assert_eq!(count(&rt, control), times, "{control}");
    }
    assert!(
        rect_of(
            &rt,
            &super::actions::control_key(pane, &id_at(&rt, 1), "turn-off")
        )
        .is_some(),
        "the active tool's switch turns it off"
    );
    assert_eq!(
        group(&rt, "Remove an item (remove)"),
        [
            "Remove an item (remove). Needs approval. Destructive, Label from server. Remove an item in the demo service."
        ]
    );
    assert_eq!(group(&rt, "Search (search)").len(), 1);
    assert!(rect_of(&rt, &row_at(&rt, 1)).is_some());
    assert!(live(&rt, "search"), "a list read after a fresh overview");
    frames(&mut rt);
    assert_eq!(list_reads().len(), 1, "drawing again reads nothing");
}

#[test]
fn two_windows_showing_the_same_plugin_read_its_tools_once() {
    let (mut rt, _) = listed();
    let page = rt.state.windows.get(None::<&str>).pages.shown.clone();
    rt.update(|s, _| s.open_test_window(B));
    rt.set_window_key(Some(B));
    rt.update(move |s, tx| {
        s.open_view(&page, tx);
        s.windows.get_mut(Some(B)).panes.catalog.pick = Some(Pick::Package(LINEAR.into()));
    });
    wait(&mut rt, "window B shows the rows", |rt| {
        shows(rt, "Remove an item")
    });
    rt.set_window_key(None);
    frames(&mut rt);
    assert_eq!(target_in(&rt, Some(B)), target(&rt));
    assert_eq!(list_reads().len(), 1, "one read for both windows");
}

/// A change to the window that `window` sets up, named for the failure.
type Case = (&'static str, fn(&mut App));

#[test]
fn nothing_is_read_for_another_screen_or_a_plugin_with_no_target() {
    let cases: [Case; 5] = [
        ("the remove screen", |s| {
            s.windows.first_mut().panes.catalog.open = Some(Open::Remove(LINEAR.into()));
        }),
        ("a plugin with counts", |s| {
            for package in s.data.cloud_catalog.packages.iter_mut().flatten() {
                if package.name == LINEAR {
                    package.plugin = Some(Plugin::Counts {
                        reads: 1,
                        writes: 1,
                    });
                }
            }
        }),
        ("another version installed", |s| {
            installed(s, |rows| {
                rows.retain(|row| row["name"] != LINEAR);
                add(rows, LINEAR, "plugin", "2.2.0");
            });
        }),
        ("another plugin picked", |s| {
            s.windows.first_mut().panes.catalog.pick =
                Some(Pick::Package("@cortexkit/plugin-notion".into()));
        }),
        ("Sign-ins & keys shown", |s| {
            s.show_view_keyed(crate::panes::sign_ins::TITLE);
        }),
    ];
    for (case, setup) in cases {
        let (mut rt, _) = window(|_| {}, setup);
        frames(&mut rt);
        assert!(list_reads().is_empty(), "{case}");
        assert!(target(&rt).is_none(), "{case}");
        assert!(!shows(&rt, TITLE), "{case}");
    }
}

#[test]
fn a_second_catalog_entry_at_the_installed_version_gives_no_target() {
    let (mut rt, _) = listed();
    let window = rt.state.windows.first_id();
    assert!(super::target(&rt.state, window).is_some());
    // Checked without drawing: the list would show the two entries alike.
    rt.update(|s, _| {
        let packages = Shown::quiet(&mut s.data.cloud_catalog)
            .packages
            .as_mut()
            .unwrap();
        let twin = packages
            .iter()
            .find(|package| package.name == LINEAR)
            .unwrap()
            .clone();
        packages.push(twin);
    });
    assert!(super::target(&rt.state, window).is_none());
}

/// The plugin version selected for every computer may not be running here
/// yet. Once the plugin stops here, even a return to the same version needs
/// a fresh list from its server.
#[test]
fn the_tool_list_tracks_local_readiness_and_drops_an_old_answer_after_reactivation() {
    fn local(s: &mut App, here: &str, previous: bool) {
        installed(s, |rows| {
            let selected = rows.iter_mut().find(|r| r["name"] == LINEAR).unwrap();
            selected["pinned"] = json!(true);
            selected["here"] = json!(here);
            if previous {
                add(rows, LINEAR, "plugin", "2.2.0");
                let old = rows.last_mut().unwrap();
                old["pinned"] = json!(false);
                old["here"] = json!("active");
            }
        });
    }
    let (mut rt, _) = window(
        |p| p.hold.push("connections.tools"),
        |s| local(s, "waiting", true),
    );
    frames(&mut rt);
    assert!(list_reads().is_empty());
    assert!(target(&rt).is_none());
    let activate = |s: &mut App| {
        installed(s, |rows| {
            rows.retain(|r| r["name"] != LINEAR || r["version"] == "2.3.0")
        });
        local(s, "active", false);
    };
    update(&mut rt, activate);
    let first = target(&rt).unwrap();
    assert_eq!(list_reads().len(), 1);
    update(&mut rt, |s| local(s, "skipped", false));
    assert!(target(&rt).is_none());
    update(&mut rt, activate);
    assert_eq!(target(&rt), Some(first));
    assert_eq!(list_reads().len(), 2);
    update(&mut rt, |s| {
        assert!(answer_held_for_test(
            s,
            "connections.tools",
            wrapped(&sample_tools())
        ));
    });
    assert!(!shows(&rt, "Remove an item"));
    assert!(!live(&rt, "search"));
    update(&mut rt, |s| {
        assert!(answer_held_for_test(
            s,
            "connections.tools",
            wrapped(&sample_tools())
        ));
    });
    assert!(shows(&rt, "Remove an item"));
    assert!(live(&rt, "search"));
    update(&mut rt, |s| local(s, "waiting", false));
    assert!(!shows(&rt, "Remove an item"));
    assert_eq!(list_reads().len(), 2);
}

#[test]
fn an_overview_row_that_might_be_linears_gives_no_target_while_its_health_shows() {
    let (mut rt, pane) = window(
        |plexus| {
            plexus.overview = overview(|body| {
                // A second row naming Linear that can't be read.
                body["connections"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({ "plugin": LINEAR, "connection_id": 7 }));
            });
        },
        |_| {},
    );
    wait(&mut rt, "the Connection section shows", |rt| {
        rect_of(rt, &format!("catalog-{pane}-connection")).is_some()
    });
    frames(&mut rt);
    assert!(list_reads().is_empty());
    assert!(target(&rt).is_none());
}

#[test]
fn the_remove_screen_hides_the_area_and_coming_back_reads_a_new_list() {
    let (mut rt, _) = listed();
    let first = target(&rt).unwrap();
    {
        let (open, reads) = (Open::Remove(LINEAR.into()), 2);
        update(&mut rt, move |s| {
            s.windows.first_mut().panes.catalog.open = Some(open);
        });
        assert!(super::super::manage::open_for(&rt.state, crate::state::FIRST, LINEAR).is_some());
        assert!(!shows(&rt, "Remove an item"));
        assert!(target(&rt).is_none());
        assert!(
            rt.state.data.connection_tools.shared.view(&first).is_none(),
            "no window shows it, so it is forgotten"
        );
        update(&mut rt, |s| s.windows.first_mut().panes.catalog.open = None);
        wait(&mut rt, "the rows show again", |rt| {
            shows(rt, "Remove an item")
        });
        assert_eq!(list_reads().len(), reads, "a new list on coming back");
    }
}

#[test]
fn an_overview_read_before_a_new_digest_never_frees_the_old_target() {
    let (mut rt, _) = listed();
    plexus(|plexus| plexus.hold = vec!["connections.overview"]);
    // A search count changed. The frame repeats the digest, and the
    // overview request stays unanswered.
    update(&mut rt, |s| frame_for_test(s, &digest()));
    assert_eq!(overview_reads(), 2);
    assert!(live(&rt, "search"), "a repeated digest changes nothing");
    // Linear signs in as another account while that read is out.
    plexus(|plexus| plexus.overview = another_account());
    update(&mut rt, |s| frame_for_test(s, CHANGED));
    assert!(!live(&rt, "search"), "a new digest holds every control");
    // The read sent before the frame answers, with what it saw then.
    update(&mut rt, |s| {
        answer_held_for_test(s, "connections.overview", wrapped(&overview(|_| {})));
    });
    assert_eq!(overview_reads(), 3, "the frame's own read follows");
    assert!(!live(&rt, "search"));
    assert_eq!(list_reads().len(), 1, "no list for the old target");
    // The frame's read answers late, naming the new account.
    plexus(|plexus| plexus.hold = vec!["connections.tools"]);
    update(&mut rt, |s| {
        answer_held_for_test(s, "connections.overview", wrapped(&another_account()));
    });
    let now = target(&rt).unwrap();
    assert_eq!(now.account.as_deref(), Some("someone@example.com"));
    assert_eq!(list_reads().len(), 2);
    assert!(
        !shows(&rt, "Remove an item"),
        "the old account's rows don't show under the new one"
    );
    update(&mut rt, |s| {
        answer_held_for_test(s, "connections.tools", wrapped(&sample_tools()));
    });
    assert!(shows(&rt, "Remove an item"));
    assert!(live(&rt, "search"));
}

#[test]
fn an_overview_read_that_fails_after_a_new_digest_leaves_the_list_out_of_date() {
    let (mut rt, pane) = listed();
    plexus(|plexus| plexus.hold = vec!["connections.overview"]);
    update(&mut rt, |s| frame_for_test(s, CHANGED));
    assert!(!live(&rt, "search"));
    update(&mut rt, |s| {
        answer_held_for_test(s, "connections.overview", Err(refused()));
    });
    assert!(shows(&rt, OUT_OF_DATE));
    assert!(rect_of(&rt, &try_again_key(pane)).is_some());
    assert!(
        shows(&rt, "Remove an item"),
        "the same target keeps its rows"
    );
    assert!(number_beside_heading(&rt).is_none());
    assert!(!live(&rt, "search"));
    assert_eq!(list_reads().len(), 1);
}

#[test]
fn a_repeated_digest_reads_the_counts_without_reading_tools_or_drawing_the_catalog() {
    let (mut rt, _) = listed();
    frames(&mut rt);
    plexus(|plexus| {
        plexus.overview = overview(|body| body["search"][1]["used_this_month"] = json!(7));
    });
    let catalog: Vec<u64> = rt
        .state
        .shown_panes(crate::state::FIRST)
        .iter()
        .filter(|(_, component)| matches!(component, Component::Catalog | Component::Package))
        .map(|(id, _)| *id)
        .collect();
    let (built, cells) = panes_built(&mut rt, |rt| {
        rt.update(|s, _| frame_for_test(s, &digest()));
        frames(rt);
    });
    assert_eq!(overview_reads(), 2, "the counts were read");
    assert_eq!(
        Shown::peek(&rt.state.data.connections)
            .overview
            .as_ref()
            .unwrap()
            .search[1]
            .used_this_month,
        Some(7)
    );
    assert_eq!(list_reads().len(), 1, "no tool list");
    assert!(
        !built.iter().any(|pane| catalog.contains(pane)),
        "the Catalog isn't drawn again: {built:?}"
    );
    assert!(
        !cells.iter().any(|cell| cell.contains("connection")),
        "{cells:?}"
    );
    assert!(live(&rt, "search"));

    // Sign-ins & keys, in another window, is told of the new count.
    let version = Shown::version(&rt.state.data.connections);
    rt.update(|s, _| s.open_test_window(B));
    rt.set_window_key(Some(B));
    rt.update(|s, _| s.show_view_keyed(crate::panes::sign_ins::TITLE));
    frames(&mut rt);
    assert!(
        Shown::version(&rt.state.data.connections) > version,
        "the count kept from it is drawn"
    );
    plexus(|plexus| {
        plexus.overview = overview(|body| body["search"][1]["used_this_month"] = json!(8));
    });
    let version = Shown::version(&rt.state.data.connections);
    rt.update(|s, _| frame_for_test(s, &digest()));
    frames(&mut rt);
    assert!(Shown::version(&rt.state.data.connections) > version);
    assert_eq!(list_reads().len(), 1);
}

#[test]
fn the_watch_ending_disables_the_tools_at_once_and_working_again_reads_one_pair() {
    let (mut rt, _) = listed();
    let held = digest();
    assert_eq!(watch_asked_for_test(&rt.state), std::slice::from_ref(&held));
    update(&mut rt, |s| {
        watch_ends_for_test(s, Err("the route closed".into()));
    });
    assert!(
        !live(&rt, "search"),
        "nothing can be trusted while it is down"
    );
    assert_eq!((overview_reads(), list_reads().len()), (1, 1));
    assert_eq!(
        watch_asked_for_test(&rt.state),
        [held.clone(), String::new()],
        "it opens again naming no digest"
    );
    // It works again: its first frame names the same digest.
    update(&mut rt, {
        let held = held.clone();
        move |s| frame_for_test(s, &held)
    });
    wait(&mut rt, "the tools are live again", |rt| live(rt, "search"));
    assert_eq!(
        (overview_reads(), list_reads().len()),
        (2, 2),
        "one overview and one list"
    );
    // Later frames repeating the digest read the counts alone.
    update(&mut rt, move |s| frame_for_test(s, &held));
    assert_eq!((overview_reads(), list_reads().len()), (3, 2));
}

#[test]
fn a_watch_refused_again_and_again_reads_nothing() {
    let (mut rt, _) = listed();
    for _ in 0..4 {
        update(&mut rt, |s| {
            watch_ends_for_test(s, Err("refused: code=\"caller_not_allowed\"".into()));
        });
    }
    // A frame naming no digest doesn't say the watch works.
    update(&mut rt, |s| frame_for_test(s, ""));
    assert_eq!((overview_reads(), list_reads().len()), (1, 1));
    assert!(!live(&rt, "search"));
    assert_eq!(watch_asked_for_test(&rt.state).len(), 5);
    assert!(
        watch_asked_for_test(&rt.state)[1..]
            .iter()
            .all(String::is_empty)
    );
}

#[test]
fn a_target_no_window_shows_is_not_read_when_the_watch_works_again() {
    let (mut rt, _) = listed();
    update(&mut rt, |s| {
        s.windows.first_mut().panes.catalog.pick =
            Some(Pick::Package("@cortexkit/plugin-notion".into()));
    });
    update(&mut rt, |s| watch_ends_for_test(s, Err("lost".into())));
    update(&mut rt, |s| frame_for_test(s, &digest()));
    assert_eq!(overview_reads(), 2, "the frame's count read");
    assert_eq!(list_reads().len(), 1, "no list for a target out of sight");
}

fn stopped_frame(recovering: bool) {
    let (mut rt, _) = listed();
    if recovering {
        update(&mut rt, |s| watch_ends_for_test(s, Err("lost".into())));
    }
    let mut delayed = None;
    rt.update(|s, _| {
        delayed = Some(crate::source::connections::delayed_frame_for_test(
            s,
            &digest(),
        ))
    });
    update(&mut rt, |s| s.show_view_keyed(ELSEWHERE));
    assert!(watch_asked_for_test(&rt.state).is_empty());
    update(&mut rt, delayed.unwrap());
    let hidden = (overview_reads(), list_reads().len());
    update(&mut rt, |s| {
        s.show_view_keyed(alfonso_core::panes::catalog::TITLE)
    });
    assert_eq!(watch_asked_for_test(&rt.state), [String::new()]);
    assert!(!live(&rt, "search"));
    assert_eq!(list_reads().len(), 1);
    update(&mut rt, |s| frame_for_test(s, &digest()));
    wait(&mut rt, "the new watch releases the list", |rt| {
        live(rt, "search")
    });
    assert_eq!(list_reads().len(), 2);
    assert_eq!(hidden, (1, 1), "hidden page");
}

#[test]
fn a_stopped_watch_frame_cannot_read_in_the_background() {
    stopped_frame(false);
}

#[test]
fn a_stopped_watch_recovery_cannot_restore_the_next_tool_list() {
    stopped_frame(true);
}

#[test]
fn coming_back_after_the_watch_stopped_waits_for_a_new_overview_and_list() {
    let (mut rt, _) = listed();
    update(&mut rt, |s| {
        s.show_view_keyed(ELSEWHERE);
    });
    assert!(
        watch_asked_for_test(&rt.state).is_empty(),
        "the watch stopped"
    );
    update(&mut rt, |s| {
        s.show_view_keyed(alfonso_core::panes::catalog::TITLE);
    });
    assert_eq!(overview_reads(), 2, "coming into sight reads the overview");
    assert_eq!(list_reads().len(), 1, "no list on what was held before");
    assert!(!shows(&rt, "Remove an item"));
    assert_eq!(watch_asked_for_test(&rt.state), [String::new()]);
    update(&mut rt, |s| frame_for_test(s, &digest()));
    wait(&mut rt, "the rows show again", |rt| {
        shows(rt, "Remove an item")
    });
    assert_eq!((overview_reads(), list_reads().len()), (3, 2));
    assert!(live(&rt, "search"));
}

#[test]
fn another_account_on_the_same_connection_drops_the_old_rows() {
    let (mut rt, _) = listed();
    let before = target(&rt).unwrap();
    plexus(|plexus| {
        plexus.overview = another_account();
        plexus.hold = vec!["connections.tools"];
    });
    update(&mut rt, |s| frame_for_test(s, CHANGED));
    let after = target(&rt).unwrap();
    assert_eq!(after.connection_id, before.connection_id);
    assert_ne!(after, before);
    assert!(!shows(&rt, "Remove an item"));
    assert!(
        rt.state
            .data
            .connection_tools
            .shared
            .view(&before)
            .is_none()
    );
    assert_eq!(list_reads().len(), 2);
    update(&mut rt, |s| {
        answer_held_for_test(s, "connections.tools", wrapped(&sample_tools()));
    });
    assert!(shows(&rt, "Remove an item"));
}

#[test]
fn a_first_list_that_fails_says_so_and_try_again_reads_it_once_more() {
    let (mut rt, pane) = window(|plexus| plexus.refuse_tools = true, |_| {});
    wait(&mut rt, "the area says the list couldn't be read", |rt| {
        shows(rt, LIST_UNREAD)
    });
    assert!(shows(&rt, TITLE));
    assert!(number_beside_heading(&rt).is_none());
    assert!(!shows(&rt, EXPLANATION));
    assert!(!live(&rt, "search"));
    frames(&mut rt);
    assert_eq!(list_reads().len(), 1, "never read again by itself");
    plexus(|plexus| plexus.refuse_tools = false);
    let rect = rect_of(&rt, &try_again_key(pane)).expect("Try again shows");
    click(&mut rt, rect);
    wait(&mut rt, "the rows show", |rt| shows(rt, "Remove an item"));
    assert_eq!(list_reads().len(), 2);
    assert!(!shows(&rt, LIST_UNREAD));
    assert!(live(&rt, "search"));
}

/// The list's Try again stands alone under the line that says the list
/// couldn't be read: a plain command at the form height, in the Ask
/// dialog's button style, whose hover and press only change its fill.
#[test]
fn a_failed_list_s_try_again_is_a_plain_command_at_the_form_height() {
    use crate::screen_tests::buttons::{FORM, assert_flat};

    let (mut rt, pane) = window(|plexus| plexus.refuse_tools = true, |_| {});
    wait(&mut rt, "the area says the list couldn't be read", |rt| {
        shows(rt, LIST_UNREAD)
    });
    let key = try_again_key(pane);
    let reveal = key.clone();
    rt.update(move |_, tx| tx.scroll_into_view(reveal));
    frames(&mut rt);
    assert_flat(&mut rt, &key, crate::ui::action::Weight::Plain, FORM);
    // The press was let go away from it, so nothing was read again.
    assert_eq!(list_reads().len(), 1);
}

#[test]
fn a_refresh_that_fails_keeps_the_rows_and_says_they_may_be_out_of_date() {
    let (mut rt, pane) = listed();
    plexus(|plexus| plexus.refuse_tools = true);
    update(&mut rt, |s| frame_for_test(s, CHANGED));
    wait(&mut rt, "the area says the list may be out of date", |rt| {
        shows(rt, OUT_OF_DATE)
    });
    assert_eq!(list_reads().len(), 2);
    assert!(shows(&rt, "Remove an item"));
    assert!(rect_of(&rt, &try_again_key(pane)).is_some());
    assert!(!live(&rt, "search"));
}

#[test]
fn rows_say_every_state_label_source_and_tag_in_words_and_never_a_raw_value() {
    let (mut rt, _) = window(
        |plexus| {
            let mut blocked = tool(
                "export_keys",
                "Export keys",
                "held",
                json!("credential_returning_tool"),
                "read",
                "reviewed",
            );
            blocked["tags"] = json!(["repeatable", "external"]);
            let mut off = tool(
                "archive",
                "Archive",
                "off",
                json!("tool_changed_requires_approval"),
                "write",
                "you",
            );
            off["description"] = json!("Archive an item");
            let mut odd = tool("odd", "Odd one", "paused", Value::Null, "spicy", "oracle");
            odd["tags"] = json!(["mystery"]);
            let unclassified = tool(
                "plain",
                "Plain",
                "active",
                Value::Null,
                "unclassified",
                "server",
            );
            let mut untitled = tool("untitled", "", "active", Value::Null, "read", "server");
            untitled["title"] = Value::Null;
            plexus.tools = json!({ "tools": [
                blocked,
                off,
                odd,
                unclassified,
                tool("search", "Search", "active", Value::Null, "read", "server"),
                tool("search_all", "Search", "active", Value::Null, "read", "server"),
                untitled,
            ]});
        },
        |_| {},
    );
    wait(&mut rt, "the rows show", |rt| shows(rt, "Export keys"));
    // Closed, a row says its name only where another row has its title.
    assert!(shows(&rt, "search") && shows(&rt, "search_all"));
    assert!(!shows(&rt, "export_keys"), "a unique title needs no name");
    open_all(&mut rt);
    for words in [
        rules::BLOCKED,
        rules::RETURNS_CREDENTIALS,
        rules::REVIEWED_LABEL,
        rules::REPEATABLE,
        rules::EXTERNAL,
        rules::OFF,
        rules::HELD_UNDERNEATH,
        rules::CHANGES_DATA,
        rules::YOUR_LABEL,
        rules::STATUS_UNAVAILABLE,
        rules::LABEL_UNAVAILABLE,
        rules::SOURCE_UNAVAILABLE,
        rules::SOME_DETAILS_UNAVAILABLE,
        rules::NOT_CLASSIFIED,
        "Archive an item",
        SOME_SKIPPED,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    for raw in [
        "paused",
        "spicy",
        "oracle",
        "mystery",
        "credential_returning_tool",
        "tool_changed_requires_approval",
    ] {
        let anywhere = rt.elements().iter().any(|e| {
            !e.exiting
                && (e.text.as_deref().is_some_and(|text| text.contains(raw))
                    || e.label.as_deref().is_some_and(|label| label.contains(raw)))
        });
        assert!(!anywhere, "{raw} is never shown");
    }
    // Two tools called Search are told apart by their names.
    assert_eq!(group(&rt, "Search (search)").len(), 1);
    assert_eq!(group(&rt, "Search (search_all)").len(), 1);
    assert!(shows(&rt, "export_keys"), "an open row says its name");
    assert_eq!(
        group(&rt, "Export keys (export_keys)"),
        [
            "Export keys (export_keys). Blocked. Read only, Reviewed label. Repeatable, External. This tool can return credentials. It can\u{2019}t be approved."
        ]
    );
    assert!(number_beside_heading(&rt).is_none(), "a row was left out");
    assert!(!shows(&rt, NO_TOOLS) && !shows(&rt, LISTED_NONE));
    // The row whose values this app doesn't know offers nothing, and no
    // row here waits for approval.
    assert!(!shows(&rt, rules::REVIEW));
    let pane = side_pane(&rt.state);
    for control in ["review", "turn-on", "turn-off", "change-label"] {
        let odd = super::actions::control_key(pane, &id_at(&rt, 2), control);
        assert!(rect_of(&rt, &odd).is_none(), "{control}");
    }
}

#[test]
fn an_empty_list_says_the_server_lists_none_and_a_list_left_out_whole_says_so() {
    let (mut rt, _) = window(
        |plexus| plexus.tools = json!({ "listing": "listed", "tools": [] }),
        |_| {},
    );
    wait(&mut rt, "the area shows", |rt| shows(rt, LISTED_NONE));
    assert!(!shows(&rt, CHECKING) && !shows(&rt, NO_TOOLS));
    assert!(!shows(&rt, SOME_SKIPPED));
    assert!(!shows(&rt, EXPLANATION));
    assert!(number_beside_heading(&rt).is_none());

    let (mut rt, _) = window(
        |plexus| {
            plexus.tools = json!({ "tools": [
                { "name": "", "title": "Nameless", "revision": "sha256:00" },
                { "name": "titleless", "title": " ", "revision": "sha256:00" },
            ]});
        },
        |_| {},
    );
    wait(&mut rt, "the area shows", |rt| shows(rt, SOME_SKIPPED));
    assert!(
        !shows(&rt, NO_TOOLS) && !shows(&rt, LISTED_NONE),
        "rows left out aren't no tools"
    );
    assert!(number_beside_heading(&rt).is_none());
    assert!(!shows(&rt, "Nameless"));
}

#[test]
fn hundreds_of_tools_build_only_the_rows_near_sight_and_scroll_to_the_last() {
    let (mut rt, pane) = window(
        |plexus| {
            let tools: Vec<Value> = (0..300)
                .map(|i| {
                    tool(
                        &format!("tool_{i}"),
                        &format!("Tool {i}"),
                        "active",
                        Value::Null,
                        "read",
                        "server",
                    )
                })
                .collect();
            plexus.tools = json!({ "tools": tools });
        },
        |_| {},
    );
    wait(&mut rt, "the first rows show", |rt| shows(rt, "Tool 0"));
    // Rows only: a row's controls carry keys under its own, which ends in
    // its tool's sixteen hexadecimal digits.
    let prefix = format!("catalog-{pane}-tool-");
    let mounted = rt
        .elements()
        .iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .and_then(|key| key.strip_prefix(&prefix))
                    .is_some_and(|rest| {
                        rest.len() == 16 && rest.bytes().all(|b| b.is_ascii_hexdigit())
                    })
        })
        .count();
    assert!((1..100).contains(&mounted), "{mounted} of 300 rows built");
    let side = super::super::side::scroll_key(pane);
    let last = slot_key(pane, &id_at(&rt, 299));
    rt.update(move |_, tx| tx.scroll_into_view_in(side, last));
    wait(&mut rt, "the last row shows", |rt| shows(rt, "Tool 299"));
    assert!(!shows(&rt, "Tool 0"));
}

mod approve_all;
mod approve_groups;
mod bind;
mod find;
mod recorded_sign_in;
mod stale;
mod writes;
