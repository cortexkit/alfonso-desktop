//! A program that changed and waits to be accepted: what the card says of the
//! changes that the recording (`super::recorded`) has no row for, and what the
//! page makes of late, lost and older answers. These rows' `change` is
//! invented in the recorded form.

use super::super::change::{
    CANT_TELL, CHANGED_AGAIN, Card, FOLDER, FOLDER_TOO, NOT_ACCEPTED, NOTHING_ACCEPTED, SETTINGS,
    VARIABLES, VARIABLES_TOO, WAITS,
};
use super::*;
use crate::panes::connections::tools::shared::Shared;
use crate::wire::connection_rules::{Listed, decode_policies};
use crate::wire::connections::Overview;
use crate::wire::connections::decode_overview;
use crate::wire::connections::local_server::{Answer as Written, Refusal};
use crate::wire::connections::tools::Listing;

const ID: &str = "plugin-added__notes";
const SCRIPT: &str = "/home/me/notes_server.py";
const DIGESTS: [&str; 2] = [
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
];

/// The overview whose server `notes` runs `/usr/bin/python3` and has `change`.
fn overview(change: Option<Value>, digest: &str) -> Overview {
    let mut body: Value =
        serde_json::from_slice(fixture_bytes!("connections-local-mcp-v1.6/overview.json")).unwrap();
    let row = &mut body["connections"][0];
    row["connection_id"] = json!(ID);
    row["server"] = json!("notes");
    row["command"] = json!("/usr/bin/python3");
    row["args"] = json!([SCRIPT]);
    row["server_digest"] = json!(digest);
    if let Some(change) = change {
        row["change"] = change;
        row["start_error"] = json!("server_changed");
    }
    decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap()
}

fn row(change: Value) -> Connection {
    overview(Some(change), DIGESTS[0]).connections[0].clone()
}

fn reviewed(command: &str, args: &[&str]) -> Value {
    json!({ "command": command, "args": args, "env_names": ["NOTES_DIR"] })
}

fn ready() -> Sides {
    sides(&list_with(FoldersOffline, &[NOTES]), &offline())
}

fn card(sides: &Sides, row: &Connection) -> Card {
    let side = sides.side(row, true, None).unwrap();
    assert_eq!(side.status, Some(WAITS));
    assert!(!side.retry, "it can't help");
    assert_eq!(side.problems, []);
    assert_eq!(side.change.unwrap().label, CHANGE);
    side.card.expect("the card")
}

/// Each command line of the card with its marked parts.
fn lines(card: &Card) -> Vec<(&str, &str, Vec<&str>)> {
    card.programs
        .iter()
        .map(|one| {
            let marks = one.marks.iter().map(|at| &one.line[at.clone()]).collect();
            (one.label, one.line.as_str(), marks)
        })
        .collect()
}

#[test]
fn the_card_shows_both_programs_and_marks_what_differs() {
    let sides = ready();
    let row = row(json!({
        "reviewed": reviewed("python3", &[SCRIPT]),
        "differs": ["command"],
    }));
    let card = card(&sides, &row);
    assert_eq!(
        lines(&card),
        [
            (
                "Accepted",
                "python3 /home/me/notes_server.py",
                vec!["python3"]
            ),
            (
                "Now",
                "/usr/bin/python3 /home/me/notes_server.py",
                vec!["/usr/bin/python3"]
            ),
        ]
    );
    assert!(card.also.is_empty() && card.said.is_none());
    assert_eq!(card.accept.label, "Accept the change\u{2026}");
    assert!(card.accept.enabled);
}

#[test]
fn only_the_arguments_that_differ_are_marked_and_two_never_read_as_one() {
    let sides = ready();
    let mut row = row(json!({
        "reviewed": reviewed("/usr/bin/python3", &["-u", SCRIPT, "a b", "--quiet"]),
        "differs": ["args"],
    }));
    row.args = [SCRIPT, "a", "b", "--quiet"].map(str::to_owned).to_vec();
    let card = card(&sides, &row);
    let lines = lines(&card);
    assert_eq!(lines[0].2, ["-u", "\"a b\""]);
    assert_eq!(lines[1].2, ["a", "b"]);
    assert!(lines[0].1.ends_with("notes_server.py \"a b\" --quiet"));
}

#[test]
fn what_else_changed_is_said_in_words_and_the_programs_only_where_they_differ() {
    let sides = ready();
    let same = reviewed("/usr/bin/python3", &[SCRIPT]);
    for (differs, rows, also) in [
        (json!(["command", "env"]), 2, vec![VARIABLES_TOO]),
        (
            json!(["args", "cwd", "env"]),
            2,
            vec![VARIABLES_TOO, FOLDER_TOO],
        ),
        (json!(["env"]), 0, vec![VARIABLES]),
        (json!(["cwd"]), 0, vec![FOLDER]),
        (json!(["env", "cwd"]), 0, vec![VARIABLES, FOLDER]),
        (json!(["a_later_word"]), 0, vec![SETTINGS]),
        (json!(["command", "a_later_word"]), 2, Vec::new()),
        (json!([]), 1, Vec::new()),
    ] {
        let card = card(
            &sides,
            &row(json!({ "reviewed": same, "differs": differs })),
        );
        assert_eq!((card.programs.len(), card.also), (rows, also), "{differs}");
    }
}

/// A server whose program was accepted before Service Connections said what
/// differs, or before it kept the program at all.
#[test]
fn nothing_is_said_or_compared_that_service_connections_doesnt_tell() {
    let sides = ready();
    let older = card(
        &sides,
        &row(json!({ "reviewed": { "command": "python33", "args": [SCRIPT] } })),
    );
    assert_eq!(lines(&older)[0].2, ["python33"]);
    assert!(older.also.is_empty());
    let same = card(
        &sides,
        &row(json!({ "reviewed": { "command": "/usr/bin/python3", "args": [SCRIPT] } })),
    );
    assert_eq!(lines(&same).len(), 1, "only the one there is now");

    let now = (
        "Now",
        "/usr/bin/python3 /home/me/notes_server.py",
        Vec::new(),
    );
    let empty = card(&sides, &row(json!({})));
    assert_eq!(lines(&empty), std::slice::from_ref(&now));
    assert!(empty.also.is_empty() && empty.accept.enabled);
    let unknown = card(&sides, &row(json!({ "differs": ["command", "env"] })));
    assert_eq!(lines(&unknown), [now]);
    assert_eq!(unknown.also, [VARIABLES_TOO]);
}

/// An older Service Connections holds the tools and doesn't say what changed.
/// The page keeps the sentence it always had.
#[test]
fn without_word_of_the_change_the_page_only_says_that_the_tools_wait() {
    let sides = ready();
    let row = Connection {
        change: None,
        ..row(json!({ "reviewed": reviewed("python3", &[SCRIPT]) }))
    };
    let side = side_of(&sides, &row);
    assert!(side.card.is_none() && !side.accepted && side.retry);
    assert_eq!(side.problems[0].words, TOOLS_WAIT);
    assert_eq!(side.change.unwrap().label, REVIEW);
}

/// Presses Accept the change… for `row`, and gives the press's number.
fn press_accept(sides: &mut Sides, row: &Connection) -> u64 {
    let approval = sides.acceptance(row).expect("it can be accepted");
    assert_eq!(approval.operation.kind, "connections.accept_mcp_change");
    let Request::Accept {
        press,
        connection,
        digest,
    } = sides.press_acceptance(&approval)
    else {
        panic!("one acceptance goes");
    };
    assert_eq!((connection.as_str(), digest.as_str()), (ID, DIGESTS[0]));
    assert_eq!(sides.acceptance(row), None, "one press at a time");
    press
}

/// An accepted change, its press answered: the page waits.
fn waiting(clock: &mut Shared) -> (Sides, Connection) {
    let mut sides = ready();
    let row = row(json!({}));
    let press = press_accept(&mut sides, &row);
    sides.acceptance_answered(press, Written::Done);
    sides.overview_sent(press, clock.overview_sent(), true);
    (sides, row)
}

fn waits(sides: &Sides, row: &Connection) -> bool {
    sides.side(row, true, None).unwrap().accepted
}

#[test]
fn only_a_list_read_after_the_new_overview_ends_the_wait() {
    let mut clock = Shared::default();
    let old = clock.overview_sent();
    let (mut sides, row) = waiting(&mut clock);
    let now = overview(None, DIGESTS[0]);
    sides.overview_answered(old, Some(&now));
    let list = clock.overview_sent();
    assert!(!sides.acceptance_listed(ID, list, Some(Listing::Failed)));
    assert!(waits(&sides, &row), "both are of the time before");
    let (shown, _) = sides.overview_answered(clock.overview_sent(), Some(&now));
    assert!(shown);
    let after = &now.connections[0];
    assert!(!sides.acceptance_listed(ID, old, Some(Listing::Listed)));
    let list = clock.overview_sent();
    assert!(!sides.acceptance_listed(ID, list, Some(Listing::Pending)));
    assert!(!sides.acceptance_listed("another", list, None));
    assert!(waits(&sides, after));
    // An older service names no state, and a read can fail: both end it.
    for listing in [Some(Listing::Unreported), Some(Listing::Failed), None] {
        let (mut sides, _) = waiting(&mut clock);
        sides.overview_answered(clock.overview_sent(), Some(&now));
        assert!(sides.acceptance_listed(ID, clock.overview_sent(), listing));
        assert!(!waits(&sides, after));
    }
}

#[test]
fn a_new_change_wins_over_the_wait() {
    let mut clock = Shared::default();
    let (mut sides, _) = waiting(&mut clock);
    sides.overview_answered(clock.overview_sent(), Some(&overview(None, DIGESTS[0])));
    let again = overview(Some(json!({})), DIGESTS[1]);
    let (shown, _) = sides.overview_answered(clock.overview_sent(), Some(&again));
    assert!(shown);
    assert!(card(&sides, &again.connections[0]).accept.enabled);
}

/// The answer to `policies.list` with rules of these effects and actions.
fn rules(rules: &[(&str, &str)]) -> Listed {
    let rules: Vec<Value> = rules
        .iter()
        .enumerate()
        .map(|(at, (effect, action))| {
            json!({ "id": at.to_string(), "action": action, "effect": effect,
                "holder": { "kind": "any_local" } })
        })
        .collect();
    let body = json!({ "policies": [], "rules": rules });
    decode_policies(&serde_json::to_vec(&body).unwrap()).unwrap()
}

#[test]
fn the_card_says_that_always_allow_ends_only_where_a_rule_names_a_tool() {
    let row = row(json!({}));
    for (listed, ends) in [
        (Some(rules(&[("deny", "*"), ("allow", "read_note")])), true),
        (Some(rules(&[("deny", "read_note"), ("allow", "*")])), false),
        (Some(rules(&[])), false),
        (None, false),
    ] {
        let mut sides = ready();
        let Some(Request::ReadRules { number, connection }) = sides.ask_rules(&row) else {
            panic!("the rules are read");
        };
        assert_eq!(connection, ID);
        assert_eq!(sides.ask_rules(&row), None, "once for the entry");
        assert!(!card(&sides, &row).rules_end, "nothing before it answers");
        assert_eq!(sides.rules_answered(number, listed.as_ref()), ends);
        let card = card(&sides, &row);
        assert_eq!(card.rules_end, ends);
        assert!(card.accept.enabled);
        let newer = overview(Some(json!({})), DIGESTS[1]);
        assert!(sides.ask_rules(&newer.connections[0]).is_some());
    }
    let without = overview(None, DIGESTS[0]);
    assert_eq!(ready().ask_rules(&without.connections[0]), None);
}

#[test]
fn every_other_answer_leaves_the_card_and_says_why() {
    let row = row(json!({}));
    let mut sides = ready();
    let press = press_accept(&mut sides, &row);
    assert!(
        sides
            .acceptance_answered(press, Written::Declined)
            .is_empty()
    );
    assert_eq!(card(&sides, &row).said, None, "as before");

    for (refusal, words) in [
        (Refusal::ServerChanged, CHANGED_AGAIN.to_owned()),
        (
            Refusal::ServerNotConfigured,
            format!("{NOTHING_ACCEPTED} {MISSING}"),
        ),
        (
            Refusal::AdapterUnavailable,
            format!(
                "{NOTHING_ACCEPTED} The program that runs local servers isn\u{2019}t answering. Try again in a moment."
            ),
        ),
        (
            Refusal::NeedsThisComputer,
            format!("{NOTHING_ACCEPTED} This is done on the computer that runs the server."),
        ),
    ] {
        let mut sides = ready();
        let press = press_accept(&mut sides, &row);
        assert_eq!(
            sides.acceptance_answered(press, Written::Refused(refusal)),
            [Request::ReadOverview(press)]
        );
        let card = card(&sides, &row);
        assert_eq!(card.said, Some(words), "{refusal:?}");
        assert!(card.accept.enabled, "a fresh press may go");
    }
}

/// The card shows the newest entry, still with the words that ask for another
/// look, and the next press is for that entry.
#[test]
fn an_entry_that_changed_again_is_shown_and_accepted_as_it_is_now() {
    let mut sides = ready();
    let mut clock = Shared::default();
    let press = press_accept(&mut sides, &row(json!({})));
    sides.acceptance_answered(press, Written::Refused(Refusal::ServerChanged));
    let newest = overview(Some(json!({})), DIGESTS[1]);
    sides.overview_answered(clock.overview_sent(), Some(&newest));
    let row = &newest.connections[0];
    assert_eq!(card(&sides, row).said.as_deref(), Some(CHANGED_AGAIN));
    let approval = sides.acceptance(row).unwrap();
    assert!(approval.operation.choice.contains(DIGESTS[1]));
}

#[test]
fn a_lost_acceptance_is_read_back_from_the_overview() {
    let still = overview(Some(json!({})), DIGESTS[0]);
    let row = &still.connections[0];
    for (read, said) in [
        (Some(still.clone()), Some(NOT_ACCEPTED)),
        (None, Some(CANT_TELL)),
        (Some(overview(None, DIGESTS[0])), None),
    ] {
        let mut sides = ready();
        let mut clock = Shared::default();
        let press = press_accept(&mut sides, row);
        assert_eq!(
            sides.acceptance_answered(press, Written::Lost),
            [Request::ReadOverview(press)]
        );
        assert_eq!(sides.acceptance(row), None, "not while it is read");
        sides.overview_sent(press, clock.overview_sent(), true);
        let (shown, next) = sides.overview_answered(clock.overview_sent(), read.as_ref());
        assert!(shown && next.is_empty());
        if said.is_some() {
            assert_eq!(card(&sides, row).said.as_deref(), said);
        } else {
            assert!(waits(&sides, row), "it was accepted: its tools are read");
        }
    }
}

#[test]
fn nothing_is_accepted_unseen_or_while_the_server_is_removed() {
    let mut sides = ready();
    let row = row(json!({}));
    for odd in [
        Connection {
            command: None,
            ..row.clone()
        },
        Connection {
            server_digest: Some("short".into()),
            ..row.clone()
        },
        Connection {
            change: None,
            ..row.clone()
        },
    ] {
        assert_eq!(sides.acceptance(&odd), None);
    }
    sides.ask_removal(&row, Vec::new()).unwrap();
    let approval = sides.removal_approval(&row).unwrap();
    sides.press_removal(&approval).unwrap();
    assert_eq!(sides.acceptance(&row), None);
    sides.link_changed(None);
    assert_eq!(sides.acceptance(&row), None);
}
