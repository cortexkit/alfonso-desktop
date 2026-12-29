//! Service Connections' own recording of a changed program and its
//! acceptance (`fixtures/connections-local-mcp-v1.6/
//! accept-change.json`), played whole: every row, every answer and every
//! refusal, in the words the page shows. The adapter's list and the settings
//! are written here, because the recording holds only what Service
//! Connections says.

use super::super::change::{self, Card, UNCHANGED, VARIABLES, WAITS};
use super::*;
use crate::panes::connections::tools::shared::{Shared, Stamp};
use crate::wire::connections::local_server::accept_reply;
use crate::wire::connections::tools::Listing;
use crate::wire::connections::{Overview, decode_overview};

const ID: &str = "plugin-added__acme_files";
const ARGS: &str = "-y @acme/mcp-files /home/example/notes";

fn recorded() -> Value {
    serde_json::from_str(fixture!("connections-local-mcp-v1.6/accept-change.json")).unwrap()
}

fn keys(value: &Value) -> Vec<&str> {
    value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

/// An overview whose one installed server is `row`.
fn overview(row: &Value) -> Overview {
    let mut body: Value =
        serde_json::from_slice(fixture_bytes!("connections-local-mcp-v1.6/overview.json")).unwrap();
    body["connections"][0] = row.clone();
    decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap()
}

fn row(row: &Value) -> Connection {
    overview(row).connections[0].clone()
}

/// The adapter holds the recorded server, in `state` for `reason`.
fn ready(state: &str, reason: Option<&str>) -> Sides {
    let mut list = recorded_list();
    let held = &mut list["rows"][1];
    held["id"] = json!("mcp:acme-files");
    held["name"] = json!("acme-files");
    held["settings"]["path"] = json!("/servers/acme-files");
    held["access"] = json!({ "effective": "folders_offline", "folders": [NOTES] });
    held["status"] = json!({ "state": state });
    if let Some(reason) = reason {
        held["status"]["reason"] = json!(reason);
    }
    let servers = json!({ "acme-files": entry_with(FoldersOffline, &[NOTES]) });
    let show = json!({
        "base_generation": GENERATION,
        "effective": { "servers": servers },
        "layers": [{ "document": { "servers": servers }, "layer": "user" }],
        "module_id": "mcp-stdio-adapter",
        "op": "config.show",
        "sources": {},
        "stamped": true,
    });
    let mut sides = Sides::default();
    sides.link_changed(Some(1));
    read_list(&mut sides, Some(&list_of(&list)));
    let show = decode_show(&serde_json::to_vec(&show).unwrap()).unwrap();
    read_settings(&mut sides, Some(&show));
    sides
}

fn page<'a>(sides: &'a Sides, row: &Connection) -> Side<'a> {
    sides.side(row, true, None).unwrap()
}

/// The card of a page that says that the server waits.
fn card(sides: &Sides, row: &Connection) -> Card {
    let side = page(sides, row);
    assert_eq!(side.status, Some(WAITS));
    assert_eq!(
        (side.problems, side.retry, side.accepted, side.unchanged),
        (Vec::new(), false, false, false)
    );
    side.card.expect("the card")
}

/// Each command line of the card, with its marked parts.
fn lines(card: &Card) -> Vec<(&'static str, String, Vec<String>)> {
    card.programs
        .iter()
        .map(|one| {
            let marked = |at: &std::ops::Range<usize>| one.line[at.clone()].to_owned();
            let marks = one.marks.iter().map(marked).collect();
            (one.label, one.line.clone(), marks)
        })
        .collect()
}

fn line(label: &'static str, command: &str, marked: bool) -> (&'static str, String, Vec<String>) {
    let marks = marked.then(|| command.to_owned()).into_iter().collect();
    (label, format!("{command} {ARGS}"), marks)
}

/// Presses Accept the change… on the page of `row`, sends what `case`
/// recorded, and gives its recorded answer to the press.
fn play(sides: &mut Sides, clock: &mut Shared, row: &Connection, case: &Value) -> Stamp {
    let approval = sides.acceptance(row).expect("it can be accepted");
    let Request::Accept {
        press,
        connection,
        digest,
    } = sides.press_acceptance(&approval)
    else {
        panic!("one acceptance goes");
    };
    let params = &case["request"]["params"];
    assert_eq!(params["connection_id"], connection.as_str());
    assert_eq!(params["server_digest"], digest.as_str());
    let reply = &case["reply"];
    let answer = accept_reply(if reply["type"] == "Error" {
        Err(CallError::Module(
            serde_json::from_value(reply["body"].clone()).unwrap(),
        ))
    } else {
        Ok(serde_json::to_vec(&json!({ "result": reply["body"] })).unwrap())
    });
    let next = sides.acceptance_answered(press, answer);
    let read = reply["body"]["outcome"] != "declined";
    assert_eq!(
        next,
        read.then_some(Request::ReadOverview(press))
            .into_iter()
            .collect::<Vec<_>>()
    );
    let at = clock.overview_sent();
    sides.overview_sent(press, at, true);
    at
}

fn listing(tools: &Value) -> Listing {
    let body = serde_json::to_vec(tools).unwrap();
    tools::list_reply(Ok(body)).unwrap().listing
}

/// The step `step` arrives: its overview, then its tool list. Whether the page
/// still waits for the tools.
fn step(sides: &mut Sides, clock: &mut Shared, step: &Value) -> bool {
    let (shown, next) =
        sides.overview_answered(clock.overview_sent(), Some(&overview(&step["row"])));
    assert!(next.is_empty() && (shown || step["row"].get("change").is_none()));
    sides.acceptance_listed(ID, clock.overview_sent(), Some(listing(&step["tools"])));
    page(sides, &row(&step["row"])).accepted
}

#[test]
fn the_recording_has_nothing_that_isnt_played_here() {
    let recorded = recorded();
    assert_eq!(
        keys(&recorded),
        [
            "accepted_program_does_not_start",
            "approving_one_tool",
            "corrected_after_tools_were_listed",
            "corrected_before_the_first_list",
            "declined",
            "refusals",
            "rows",
            "unchanged",
        ]
    );
    let steps = [
        "after",
        "before",
        "check",
        "reply",
        "request",
        "while_reading",
    ];
    let (listed, first) = (
        &recorded["corrected_after_tools_were_listed"],
        &recorded["corrected_before_the_first_list"],
    );
    assert_eq!(keys(listed), steps);
    let mut with_first = steps.to_vec();
    with_first.insert(2, "before_the_correction");
    assert_eq!(keys(first), with_first);
}

#[test]
fn a_corrected_program_is_accepted_and_its_tools_are_waited_for() {
    let recorded = recorded();
    for (case, was, now) in [
        ("corrected_after_tools_were_listed", "npx", "/usr/bin/npx"),
        ("corrected_before_the_first_list", "npxx", "npx"),
    ] {
        let case = &recorded[case];
        let mut sides = ready("ready", None);
        let mut clock = Shared::default();
        let before = row(&case["before"]["row"]);
        let shown = card(&sides, &before);
        assert_eq!(
            lines(&shown),
            [line("Accepted", was, true), line("Now", now, true)]
        );
        assert!(shown.also.is_empty() && shown.said.is_none() && shown.accept.enabled);
        assert_eq!(listing(&case["before"]["tools"]), Listing::Failed);

        play(&mut sides, &mut clock, &before, case);
        assert!(
            page(&sides, &before).accepted,
            "before the overview is read"
        );
        assert!(step(&mut sides, &mut clock, &case["while_reading"]));
        let side = page(&sides, &row(&case["while_reading"]["row"]));
        assert_eq!((side.status, side.problems.len()), (None, 0));
        assert_eq!(change::READING_TOOLS, "Accepted. Reading its tools\u{2026}");

        assert!(!step(&mut sides, &mut clock, &case["after"]));
        let side = page(&sides, &row(&case["after"]["row"]));
        assert_eq!(side.status, Some("Starts when a Fonso uses it"));
        assert!(side.card.is_none() && side.problems.is_empty());
    }
}

/// Until the changed program's own list was read, nobody knows what a tool of
/// the same name does there, so none has a review to offer. The same holds
/// when reading it failed, and the tool then doesn't say that it's being read.
#[test]
fn no_tool_can_be_reviewed_before_the_changed_programs_list_was_read() {
    use crate::panes::connections::tools::{BEING_READ, NOT_READ, ON, face};
    let recorded = recorded();
    let tools = |list: &Value| {
        let body = serde_json::to_vec(list).unwrap();
        tools::list_reply(Ok(body)).unwrap().tools
    };
    let case = &recorded["corrected_after_tools_were_listed"];
    for (list, status) in [
        (&case["before"]["tools"], NOT_READ),
        (&case["while_reading"]["tools"], BEING_READ),
        (
            &recorded["approving_one_tool"]["tools_while_reading"],
            BEING_READ,
        ),
        (
            &recorded["accepted_program_does_not_start"]["tools"],
            NOT_READ,
        ),
    ] {
        let tools = tools(list);
        assert_eq!(tools.len(), 2);
        for face in tools.iter().map(face) {
            assert_eq!((face.status, face.offer.review), (status, false));
        }
    }
    let after = tools(&case["after"]["tools"]);
    assert!(!after.is_empty() && after.iter().all(|tool| face(tool).status == ON));
}

/// The mistyped program, before it was corrected, and one that was accepted
/// and doesn't start: both say why, and Retry helps again.
#[test]
fn a_program_that_doesnt_start_says_so_and_ends_the_wait() {
    let recorded = recorded();
    let mut sides = ready("failed", Some("exec"));
    let words = "The program wasn\u{2019}t found, or this computer can\u{2019}t run it.";
    let first = &recorded["corrected_before_the_first_list"];
    let mistyped = row(&first["before_the_correction"]["row"]);
    let side = page(&sides, &mistyped);
    assert!(side.card.is_none() && side.retry);
    assert_eq!(side.problems[0].words, words);
    assert_eq!(mistyped.start_error.as_deref(), Some("start_failed"));

    let case = &recorded["corrected_after_tools_were_listed"];
    let mut clock = Shared::default();
    play(&mut sides, &mut clock, &row(&case["before"]["row"]), case);
    let failed = &recorded["accepted_program_does_not_start"];
    assert_eq!(listing(&failed["tools"]), Listing::Failed);
    assert!(!step(&mut sides, &mut clock, failed));
    let side = page(&sides, &row(&failed["row"]));
    assert!(side.card.is_none() && side.retry);
    assert_eq!(side.problems[0].words, words);
}

#[test]
fn declined_leaves_the_card_and_unchanged_says_that_nothing_changed() {
    let recorded = recorded();
    let mut clock = Shared::default();
    // The row that the declined request was for isn't recorded; its digest is.
    let mut declined = recorded["corrected_after_tools_were_listed"]["before"]["row"].clone();
    declined["server_digest"] = recorded["declined"]["request"]["params"]["server_digest"].clone();
    let mut sides = ready("ready", None);
    play(
        &mut sides,
        &mut clock,
        &row(&declined),
        &recorded["declined"],
    );
    assert_eq!(card(&sides, &row(&declined)).said, None);

    let case = &recorded["corrected_after_tools_were_listed"];
    let before = row(&case["before"]["row"]);
    let mut sides = ready("ready", None);
    play(&mut sides, &mut clock, &before, &recorded["unchanged"]);
    for row in [&before, &row(&case["after"]["row"])] {
        let side = page(&sides, row);
        assert!(side.unchanged && !side.accepted && side.card.is_none());
        assert!(side.problems.is_empty());
        sides.overview_answered(
            clock.overview_sent(),
            Some(&overview(&case["after"]["row"])),
        );
    }
    assert_eq!(
        UNCHANGED,
        "Nothing changed. This is the program you accepted before."
    );
    // Another change gets its card.
    sides.overview_answered(
        clock.overview_sent(),
        Some(&overview(&case["before"]["row"])),
    );
    assert!(card(&sides, &before).accept.enabled);
}

#[test]
fn every_refusal_leaves_the_card_and_says_why() {
    let recorded = recorded();
    let nothing = "Nothing was accepted.";
    let mut expected = BTreeMap::from([
        (
            "adapter_protocol_error",
            format!(
                "{nothing} The program that runs local servers gave an answer that can\u{2019}t be used."
            ),
        ),
        (
            "adapter_unavailable",
            format!(
                "{nothing} The program that runs local servers isn\u{2019}t answering. Try again in a moment."
            ),
        ),
        (
            "local_server_needs_this_computer",
            format!("{nothing} This is done on the computer that runs the server."),
        ),
        (
            "not_added_server",
            format!("{nothing} Service Connections didn\u{2019}t take it."),
        ),
        (
            "server_changed",
            "The program changed again. Look at it once more.".into(),
        ),
        (
            "server_changed_while_asking",
            "The program changed again. Look at it once more.".into(),
        ),
        (
            "server_not_configured",
            format!(
                "{nothing} Its entry is missing in this computer\u{2019}s MCP server settings."
            ),
        ),
        (
            "unknown_connection",
            format!("{nothing} Service Connections no longer has this server."),
        ),
    ]);
    for (name, case) in recorded["refusals"].as_object().unwrap() {
        let params = &case["request"]["params"];
        let mut shown = recorded["corrected_after_tools_were_listed"]["before"]["row"].clone();
        shown["connection_id"] = params["connection_id"].clone();
        shown["server_digest"] = params["server_digest"].clone();
        let shown = row(&shown);
        let mut sides = ready("ready", None);
        if name == "invalid_digest" {
            assert_eq!(sides.acceptance(&shown), None, "the app never sends it");
            continue;
        }
        let mut clock = Shared::default();
        play(&mut sides, &mut clock, &shown, case);
        let card_now = card(&sides, &shown);
        assert_eq!(card_now.said, expected.remove(name.as_str()), "{name}");
        assert!(card_now.accept.enabled, "{name}: a fresh press may go");
        if let Some(newest) = case.get("row_after") {
            sides.overview_answered(clock.overview_sent(), Some(&overview(newest)));
            let newest = row(newest);
            let shown = card(&sides, &newest);
            assert_eq!(lines(&shown)[1], line("Now", "/opt/npx", true));
            assert_eq!(shown.said.as_deref(), Some(change::CHANGED_AGAIN));
            assert!(shown.accept.enabled);
        }
    }
    assert!(expected.is_empty(), "not recorded: {expected:?}");
}

#[test]
fn each_recorded_row_shows_what_is_known_of_its_change() {
    let recorded = recorded();
    let sides = ready("ready", None);
    let mut seen = Vec::new();
    for (name, recorded) in recorded["rows"].as_object().unwrap() {
        seen.push(name.as_str());
        let card = card(&sides, &row(recorded));
        assert!(card.accept.enabled, "{name}");
        let (rows, also) = match name.as_str() {
            "added_by_an_older_version" => (
                vec![
                    line("Accepted", "npx", true),
                    line("Now", "/usr/bin/npx", true),
                ],
                Vec::new(),
            ),
            "changed_under_an_older_version" => {
                (vec![line("Now", "/usr/bin/npx", false)], Vec::new())
            }
            "only_a_variable_changed" => (Vec::new(), vec![VARIABLES]),
            other => panic!("a row without words here: {other}"),
        };
        assert_eq!((lines(&card), card.also), (rows, also), "{name}");
    }
    assert_eq!(seen.len(), 3);
}

/// A server that a paired computer runs shows no side here, so it offers no
/// acceptance either.
#[test]
fn a_paired_computers_server_offers_nothing() {
    let recorded = recorded();
    let sides = ready("ready", None);
    let before = row(&recorded["corrected_after_tools_were_listed"]["before"]["row"]);
    assert!(sides.side(&before, false, None).is_none());
}
