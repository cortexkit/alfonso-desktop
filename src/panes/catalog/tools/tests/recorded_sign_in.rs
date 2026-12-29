//! Replays Service Connections sign-in, discovery and listing states in a Catalog window.

use std::sync::Mutex;

use alfonso_core::wire::connections::{
    self as wire,
    tools::{Label, Listing},
};

use super::*;
use crate::source::connections::answer_nth_held_for_test;

const RECORDING: &str =
    include_str!("../../../../../fixtures/connections-app-v1.17/plugin-sign-in-watch.json");
const LISTINGS: &str =
    include_str!("../../../../../fixtures/connections-app-v1.17/plugin-tools-listing.json");
const PLUGIN: &str = "@cortexkit/plugin-demo-mcp";
const NEEDS_SIGN_IN: &str = "Demo MCP needs a sign-in. Until then, Fonsos can’t use it.";
const SIGNED_IN: &str = "Signed in as demo@example.invalid.";

fn catalog(s: &mut App) {
    level(s, Savviness::Technical);
    story(s, Chip::Plugins, Some(Pick::Package(PLUGIN.into())));
    let package = s
        .data
        .cloud_catalog
        .packages
        .iter_mut()
        .flatten()
        .find(|package| package.name == LINEAR)
        .unwrap();
    package.name = PLUGIN.into();
    package.title = Some("Demo MCP".into());
    package.summary = "A demo MCP server.".into();
    let version = package.version.clone();
    from_server(s, PLUGIN);
    installed(s, |rows| add(rows, PLUGIN, "plugin", &version));
}

/// The transport hands over the bare body, not the recording's frame envelope.
fn body(message: &Value, kind: &str) -> Vec<u8> {
    assert_eq!(message["type"], kind);
    serde_json::to_vec(&message["body"]).unwrap()
}

struct Replay {
    rt: Runtime<App>,
    requests: Arc<Mutex<Vec<Value>>>,
}

impl Replay {
    fn new() -> Self {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        let mut rt = window_of((1440., 1800.));
        rt.update(move |s, _| {
            s.data.connections.calls = Some(Arc::new(move |request| {
                seen.lock()
                    .unwrap()
                    .push(serde_json::from_slice(&request.2).unwrap());
                None
            }));
            catalog(s);
        });
        wait(&mut rt, "Catalog requests the initial overview", |_| {
            !requests.lock().unwrap().is_empty()
        });
        Self { rt, requests }
    }

    fn asked(&self, expected: &[&Value], reason: &str) {
        let seen = std::mem::take(&mut *self.requests.lock().unwrap());
        assert!(
            seen.iter().eq(expected.iter().copied()),
            "{reason}: expected {expected:?}; saw {seen:?}"
        );
    }

    fn overview(&mut self, response: &Value) {
        let bytes = body(response, "Response");
        update(&mut self.rt, move |s| {
            assert!(answer_held_for_test(s, "connections.overview", Ok(bytes)));
        });
        let digest = &response["body"]["digest"];
        wait(&mut self.rt, "Catalog takes the recorded overview", |rt| {
            Shown::peek(&rt.state.data.connections)
                .overview
                .as_ref()
                .is_some_and(|overview| digest.as_str() == Some(overview.digest.as_str()))
        });
    }

    fn frame(&mut self, frame: &Value, overview: &Value, reason: &str) {
        let digest = wire::frame_digest(&body(frame, "StreamData")).unwrap();
        update(&mut self.rt, move |s| frame_for_test(s, &digest));
        self.asked(&[overview], reason);
    }

    fn tools(&mut self, exchange: &Value, nth: usize) {
        let bytes = body(&exchange["reply"], "Response");
        update(&mut self.rt, move |s| {
            assert!(answer_nth_held_for_test(
                s,
                "connections.tools",
                nth,
                Ok(bytes),
            ));
        });
    }
}

fn listing(rt: &Runtime<App>) -> Option<Listing> {
    rt.state
        .data
        .connection_tools
        .shared
        .view(&target(rt)?)?
        .list()
        .map(|list| list.listing)
}

fn replay(discovery_while_tools_out: bool) {
    let recording: Value = serde_json::from_str(RECORDING).unwrap();
    let [bind, discovery] = recording["steps"].as_array().unwrap().as_slice() else {
        panic!("expected a sign-in followed by discovery");
    };
    let overview = &recording["overview"]["request"];
    let mut replay = Replay::new();
    replay.asked(&[overview], "opening Catalog reads the overview");
    replay.overview(&recording["overview"]["reply"]);
    wait(&mut replay.rt, "the plugin needs a sign-in", |rt| {
        shows(rt, NEEDS_SIGN_IN)
    });
    let watch = watch_asked_for_test(&replay.rt.state);
    assert_eq!(watch.len(), 1);
    let request: Value = serde_json::from_slice(&wire::watch(&watch[0]).2).unwrap();
    assert_eq!(
        request, recording["watch"],
        "the watch opens from the overview"
    );
    replay.asked(
        &[&bind["tools"]["request"]],
        "Desktop asks for a list when the unsigned plugin's side opens",
    );
    assert!(
        !shows(&replay.rt, NO_TOOLS) && !shows(&replay.rt, LISTED_NONE),
        "the list hasn't answered"
    );

    // The vault response is an input to Service Connections, not a Desktop
    // reply. Give Catalog the corresponding row so it can name the sign-in.
    let credential = &bind["credential.list_scoped"]["result"]["credentials"][0];
    let row = account(
        credential["id"].as_str().unwrap(),
        "Demo MCP",
        credential["email"].as_str().unwrap(),
    );
    update(&mut replay.rt, move |s| hold_rows(s, vec![row]));
    replay.asked(&[], "the vault row alone doesn't refresh connections");
    replay.frame(
        &bind["frame"],
        overview,
        "the sign-in frame reads the overview",
    );
    replay.overview(&bind["overview"]);
    wait(
        &mut replay.rt,
        "the Connection section shows the sign-in",
        |rt| shows(rt, "Working") && shows(rt, SIGNED_IN) && !shows(rt, NEEDS_SIGN_IN),
    );
    replay.asked(
        &[&bind["tools"]["request"]],
        "the sign-in overview reads tools",
    );
    assert!(
        !shows(&replay.rt, NO_TOOLS) && !shows(&replay.rt, LISTED_NONE),
        "the signed-in list is still out"
    );
    // The unsigned connection's tools read was not part of the recording.
    // Leave it unanswered while replaying the exchanges after sign-in.
    if !discovery_while_tools_out {
        replay.tools(&bind["tools"], 1);
        wait(&mut replay.rt, "the signed-in list is pending", |rt| {
            shows(rt, CHECKING)
        });
        assert_eq!(listing(&replay.rt), Some(Listing::Pending));
        assert!(!shows(&replay.rt, LISTED_NONE) && !shows(&replay.rt, NO_TOOLS));
        replay.asked(&[], "a pending reply doesn't start another read");
    }

    replay.frame(
        &discovery["frame"],
        overview,
        "the discovery frame reads the overview",
    );
    replay.overview(&discovery["overview"]);
    if discovery_while_tools_out {
        replay.asked(&[], "discovery must wait for the signed-in list still out");
        replay.tools(&bind["tools"], 1);
        wait(
            &mut replay.rt,
            "the earlier pending reply shows while discovery is read",
            |rt| shows(rt, CHECKING),
        );
    }
    replay.asked(
        &[&discovery["tools"]["request"]],
        "the discovery frame schedules a fresh tools read",
    );
    replay.tools(&discovery["tools"], 1);
    wait(&mut replay.rt, "both discovered tools appear", |rt| {
        shows(rt, "Search notes")
            && shows(rt, "Create a note")
            && number_beside_heading(rt).as_deref() == Some("2")
    });
    assert_eq!(listing(&replay.rt), Some(Listing::Listed));
    assert!(shows(&replay.rt, SIGNED_IN));
    assert!(
        !shows(&replay.rt, CHECKING)
            && !shows(&replay.rt, NO_TOOLS)
            && !shows(&replay.rt, LISTED_NONE)
    );
    let tools = listed_tools(&replay.rt);
    let mut labels: Vec<_> = tools
        .iter()
        .map(|tool| (tool.name.as_str(), tool.label))
        .collect();
    labels.sort_unstable_by_key(|(name, _)| *name);
    assert_eq!(
        labels,
        [("create_note", Label::Write), ("search_notes", Label::Read)]
    );
    assert_eq!(
        watch_asked_for_test(&replay.rt.state),
        watch,
        "both frames came on one watch"
    );
    replay.asked(&[], "showing the discovered tools doesn't ask for more");

    // The producer observed a clean StreamEnd after cancellation; the JSON
    // records only data frames. An end alone must not trigger more reads.
    update(&mut replay.rt, |s| watch_ends_for_test(s, Ok(())));
    replay.asked(&[], "a clean stream end supplies no change");
}

#[test]
fn recorded_sign_in_then_discovery_reads_both_lists() {
    replay(false);
}

#[test]
fn recorded_discovery_while_sign_in_tools_are_out_reads_the_new_list() {
    replay(true);
}

#[test]
fn recorded_empty_listing_is_distinct_from_pending_and_resets_at_a_new_address() {
    let sign_in: Value = serde_json::from_str(RECORDING).unwrap();
    let listings: Value = serde_json::from_str(LISTINGS).unwrap();
    let empty = &listings["empty_success"];
    let replacement = &listings["address_change"];
    let overview_request = &sign_in["overview"]["request"];
    let mut replay = Replay::new();
    replay.asked(&[overview_request], "opening Catalog reads the overview");
    // The sign-in overview is the starting digest of the empty-list watch.
    replay.overview(&sign_in["steps"][0]["overview"]);
    let watch = watch_asked_for_test(&replay.rt.state);
    assert_eq!(watch.len(), 1);
    let request: Value = serde_json::from_slice(&wire::watch(&watch[0]).2).unwrap();
    assert_eq!(request, empty["watch"]);
    replay.asked(&[&empty["before"]["request"]], "read the first list");
    assert_eq!(listing(&replay.rt), None);
    assert!(!shows(&replay.rt, LISTED_NONE) && !shows(&replay.rt, NO_TOOLS));
    replay.tools(&empty["before"], 0);
    wait(&mut replay.rt, "no successful listing yet", |rt| {
        shows(rt, CHECKING)
    });
    assert_eq!(listing(&replay.rt), Some(Listing::Pending));
    assert!(!shows(&replay.rt, LISTED_NONE) && !shows(&replay.rt, NO_TOOLS));
    assert_eq!(number_beside_heading(&replay.rt), None);
    replay.asked(&[], "pending alone does not reread");

    replay.frame(
        &empty["frame"],
        overview_request,
        "empty success is a change",
    );
    replay.overview(&empty["overview"]);
    replay.asked(&[&empty["tools"]["request"]], "read the completed list");
    replay.tools(&empty["tools"], 0);
    wait(&mut replay.rt, "the completed list has no tools", |rt| {
        shows(rt, LISTED_NONE)
    });
    assert_eq!(listing(&replay.rt), Some(Listing::Listed));
    assert!(!shows(&replay.rt, CHECKING) && !shows(&replay.rt, NO_TOOLS));
    assert_eq!(number_beside_heading(&replay.rt), None);
    replay.asked(&[], "completed alone does not reread");

    // The recording supplies only the replacement URL and tools exchange.
    // Present the URL in a fresh overview for the same connection id.
    let mut moved = empty["overview"].clone();
    moved["body"]["connections"][0]["url"] = replacement["url"].clone();
    moved["body"]["digest"] = json!(CHANGED);
    let frame = json!({"type": "StreamData", "body": {"digest": CHANGED}});
    replay.frame(
        &frame,
        overview_request,
        "the address change reads the overview",
    );
    replay.overview(&moved);
    wait(
        &mut replay.rt,
        "the replacement is the current target",
        |rt| target(rt).is_some_and(|target| target.url.as_deref() == replacement["url"].as_str()),
    );
    replay.asked(
        &[&replacement["tools"]["request"]],
        "read tools at the new address",
    );
    assert_eq!(listing(&replay.rt), None);
    assert!(!shows(&replay.rt, LISTED_NONE));
    replay.tools(&replacement["tools"], 0);
    wait(
        &mut replay.rt,
        "discovery starts over at the new address",
        |rt| shows(rt, CHECKING),
    );
    assert_eq!(listing(&replay.rt), Some(Listing::Pending));
    assert!(!shows(&replay.rt, LISTED_NONE) && !shows(&replay.rt, NO_TOOLS));
    assert_eq!(number_beside_heading(&replay.rt), None);
    replay.asked(&[], "there are no further reads until a new change");
}

#[test]
fn recorded_first_listing_failure_shows_the_connection_problem_not_an_empty_list() {
    let sign_in: Value = serde_json::from_str(RECORDING).unwrap();
    let listings: Value = serde_json::from_str(LISTINGS).unwrap();
    let failure = &listings["first_failure"];
    let mut replay = Replay::new();
    replay.asked(
        &[&sign_in["overview"]["request"]],
        "opening Catalog reads the overview",
    );
    replay.overview(&failure["overview"]);
    replay.asked(
        &[&failure["tools"]["request"]],
        "read tools for the degraded connection",
    );
    replay.tools(&failure["tools"], 0);
    wait(&mut replay.rt, "the failed listing has answered", |rt| {
        listing(rt) == Some(Listing::Failed)
            && shows(
                rt,
                "Demo MCP can’t be reached, or its last check failed. It’s checked again by itself.",
            )
    });
    for words in [TITLE, CHECKING, LISTED_NONE, NO_TOOLS] {
        assert!(!shows(&replay.rt, words), "unexpected tools text: {words}");
    }
    assert_eq!(number_beside_heading(&replay.rt), None);
    replay.asked(&[], "a first listing failure does not start another read");
}
