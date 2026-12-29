//! Removing a server: the question, the one removal, the one plan that takes
//! its settings entry out, and what each lost or refused answer comes to.

use super::super::removal::{
    ENTRY_GOES, LEFT, MAYBE_LEFT, NOTHING_REMOVED, Question, REMOVED, Removing, TOOL_ANSWERS, USERS,
};
use super::*;
use crate::panes::connections::tools::shared::Shared;
use crate::wire::connections::Overview;
use crate::wire::connections::decode_overview;
use crate::wire::connections::local_server::{Answer as Written, Refusal};
use crate::wire::plugin_access::{self, Access as Use};

const ID: &str = "plugin-added__notes";

fn row_for(count: Option<u64>) -> Connection {
    Connection {
        name: Some("Notes index".into()),
        enabled_for: count,
        ..overview_row("notes")
    }
}

/// The recorded overview with the server `notes` in it, or without.
fn overview(there: bool) -> Overview {
    let mut body: Value =
        serde_json::from_slice(fixture_bytes!("connections-local-mcp-v1.6/overview.json")).unwrap();
    body["connections"][0]["server"] = json!(if there { "notes" } else { "another" });
    body["connections"][0]["connection_id"] = json!(if there { ID } else { "another" });
    decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap()
}

fn plugins(state: &str) -> Vec<Use> {
    let body = json!({ "plugins": [
        { "package": "@local/plugin-other", "state": "granted", "tag": "a", "title": "Other" },
        { "package": "@local/plugin-notes", "state": state, "tag": "b", "title": "Notes index" },
    ] });
    plugin_access::listed(&serde_json::to_vec(&body).unwrap()).unwrap()
}

fn ready() -> Sides {
    sides(&list_with(FoldersOffline, &[NOTES]), &offline())
}

/// Remove… pressed for `row`, with the reads it asks for.
fn ask(sides: &mut Sides, row: &Connection, agents: &[&str]) -> Vec<(u64, String)> {
    let agents = agents.iter().map(|agent| (*agent).to_owned()).collect();
    sides
        .ask_removal(row, agents)
        .expect("Remove… can be pressed")
        .into_iter()
        .map(|read| match read {
            Request::ReadUses { question, agent } => (question, agent),
            other => panic!("{other:?}"),
        })
        .collect()
}

fn shown(sides: &Sides, row: &Connection) -> Option<Removing> {
    sides.removal(ID, Some(row), |id| id.to_uppercase())
}

fn question(sides: &Sides, row: &Connection) -> Question {
    match shown(sides, row) {
        Some(Removing::Asking(question)) => question,
        other => panic!("{other:?}"),
    }
}

fn kept(sides: &Sides, row: &Connection) -> (String, bool) {
    match shown(sides, row) {
        Some(Removing::Kept { words, check }) => (words, check),
        other => panic!("{other:?}"),
    }
}

fn gone(sides: &Sides) -> (&'static str, bool) {
    match sides.removal(ID, None, str::to_owned) {
        Some(Removing::Gone {
            name,
            words,
            settings,
        }) => {
            assert_eq!(name, "Notes index");
            (words, settings)
        }
        other => panic!("{other:?}"),
    }
}

/// Remove pressed in the question: the number of the one removal sent.
fn press_remove(sides: &mut Sides, row: &Connection) -> u64 {
    let approval = sides.removal_approval(row).expect("Remove can be pressed");
    let Some(Request::Remove { press, connection }) = sides.press_removal(&approval) else {
        panic!("one removal goes");
    };
    assert_eq!(connection, ID);
    assert_eq!(sides.press_removal(&approval), None, "once");
    press
}

fn pressed(sides: &mut Sides, row: &Connection) -> u64 {
    ask(sides, row, &[]);
    press_remove(sides, row)
}

#[test]
fn the_address_server_uses_the_same_removal_and_reads_back_a_lost_answer() {
    let mut row = row_for(Some(1));
    row.kind = None;
    row.server = None;
    row.origin = Some(crate::wire::connections::Origin::Added);
    row.url = Some("https://notes.example/mcp".into());
    row.plugin = Some("@local/plugin-notes".into());
    row.credential = Some("oauth:notes".into());
    let mut sides = ready();
    let reads = ask(&mut sides, &row, &["clio"]);
    assert!(sides.uses_answered(reads[0].0, "clio", Some(&plugins("granted"))));
    let shown = question(&sides, &row);
    assert_eq!(shown.title, "Remove Notes index?");
    assert_eq!(shown.users.unwrap().named, ["CLIO can’t use it any more."]);
    assert_eq!(
        shown.lines,
        [
            "The connection is removed from this computer.",
            TOOL_ANSWERS,
            "Its sign-in stays in Sign-ins & keys until you remove it there.",
        ]
    );
    assert!(shown.verify.is_some());

    let mut replacement = row.clone();
    replacement.url = Some("https://elsewhere.example/mcp".into());
    assert!(sides.removal_approval(&replacement).is_none());
    let press = press_remove(&mut sides, &row);
    assert!(!sides.busy(), "an address does not hold computer settings");
    assert_eq!(
        sides.removed(press, Written::Lost),
        [Request::ReadOverview(press)]
    );
    let at = Shared::default().overview_sent();
    sides.overview_sent(press, at, true);
    let (changed, next) = sides.overview_answered(at, Some(&overview(false)));
    assert!(changed);
    assert!(matches!(next.as_slice(), [Request::ReadOverview(_)]));
    assert_eq!(gone(&sides), (REMOVED, false));
}

/// The server removed, and its entry read: the number of the one plan.
fn planning(sides: &mut Sides, show: &Show) -> u64 {
    let row = row_for(Some(2));
    let press = pressed(sides, &row);
    let next = sides.removed(press, Written::Done);
    let [Request::Settle { check }, Request::ReadOverview(_)] = next.as_slice() else {
        panic!("{next:?}");
    };
    let next = sides.removal_settled(*check, Some(show)).unwrap();
    let [
        Request::Plan {
            press,
            bases,
            edits,
        },
    ] = next.as_slice()
    else {
        panic!("{next:?}");
    };
    assert_eq!(bases[MODULE_ID], GENERATION);
    assert_eq!(edits, &[remove("/servers/notes")], "by its exact key");
    *press
}

fn taken_out(path: &str, new: Value) -> PlanView {
    let mut row = changed(path, &offline().own.unwrap(), &Value::Null);
    row["new"] = new;
    plan_view(&[row], &json!({}))
}

#[test]
fn the_question_names_the_fonsos_once_all_have_answered_and_waits_for_none() {
    let mut sides = ready();
    let row = row_for(Some(5));
    let reads = ask(&mut sides, &row, &["ada", "bo", "cy", "di", "ed", "fi"]);
    assert_eq!(reads.len(), 6, "one read for each");
    let first = question(&sides, &row);
    assert_eq!(first.title, "Remove Notes index?");
    assert_eq!(first.lines, [TOOL_ANSWERS, ENTRY_GOES]);
    assert_eq!(first.verify, Some("Verify it\u{2019}s you"));
    assert_eq!(first.cancel, Some("Cancel"));
    assert_eq!(
        (first.confirm.label, first.confirm.enabled),
        ("Remove", true)
    );
    let users = first.users.unwrap();
    assert_eq!(users.counted, "5 Fonsos can\u{2019}t use it any more.");
    assert!(users.named.is_empty());
    for (at, (number, agent)) in reads.iter().enumerate() {
        let list = plugins(if agent == "bo" { "none" } else { "granted" });
        assert!(sides.uses_answered(*number, agent, Some(&list)));
        let named = question(&sides, &row).users.unwrap().named;
        assert_eq!(named.is_empty(), at + 1 < reads.len());
    }
    let users = question(&sides, &row).users.unwrap();
    assert_eq!(
        users.named,
        [
            "ADA, CY, DI and 2 more can\u{2019}t use it any more.",
            "ADA, CY and 3 more can\u{2019}t use it any more.",
            "ADA and 4 more can\u{2019}t use it any more.",
        ],
        "fewer where they don\u{2019}t fit"
    );
}

#[test]
fn a_count_that_is_missing_or_a_read_that_fails_leaves_a_line_without_names() {
    for (count, line) in [
        (Some(1), "1 Fonso can\u{2019}t use it any more."),
        (None, USERS),
    ] {
        let mut sides = ready();
        let row = row_for(count);
        let reads = ask(&mut sides, &row, &["ada", "bo"]);
        sides.uses_answered(reads[0].0, "ada", Some(&plugins("granted")));
        sides.uses_answered(reads[1].0, "bo", None);
        let users = question(&sides, &row).users.unwrap();
        assert_eq!((users.counted.as_str(), users.named), (line, Vec::new()));
    }
    let mut sides = ready();
    let row = row_for(Some(0));
    assert!(ask(&mut sides, &row, &["ada"]).is_empty(), "nothing to ask");
    assert_eq!(question(&sides, &row).users, None);
    // The answer to an earlier question counts for nothing.
    assert!(!sides.uses_answered(1000, "ada", Some(&plugins("granted"))));
}

#[test]
fn one_press_removes_the_server_and_then_its_entry() {
    let mut sides = ready();
    let row = row_for(Some(2));
    assert!(sides.can_remove("notes") && !sides.busy());
    let press = planning(&mut sides, &offline().show());
    assert!(sides.busy() && sides.held("notes") && !sides.can_remove("notes"));
    assert_eq!(button(&sides), DISABLED, "nor can its sandbox be changed");
    let Some(Removing::Running(question)) = shown(&sides, &row) else {
        panic!("it says that it is under way");
    };
    assert_eq!(
        (question.confirm.label, question.cancel),
        ("Removing\u{2026}", None)
    );
    let plan = taken_out("/servers/notes", json!({ "kind": "absent" }));
    let next = sides.planned(press, Planned::Plans(vec![plan]));
    assert_eq!(
        next,
        [Request::Apply {
            press,
            digest: DIGEST.into()
        }]
    );
    assert!(matches!(
        sides
            .applied(press, Answer::Applied(GENERATION + 1))
            .as_slice(),
        [Request::ReadSettings(_)]
    ));
    assert_eq!(gone(&sides), (REMOVED, false));
    assert!(!sides.busy());
}

#[test]
fn a_server_without_an_entry_is_only_removed() {
    let none = Held {
        own: None,
        effective: None,
        ..offline()
    };
    let mut sides = sides(&list_with(FoldersOffline, &[NOTES]), &none);
    let row = row_for(Some(0));
    assert!(sides.entry_missing(&row));
    assert_eq!(side_of(&sides, &row).notes, [Note::Missing]);
    assert_eq!(
        Note::Missing.words(),
        "Its entry is missing in this computer\u{2019}s MCP server settings."
    );
    ask(&mut sides, &row, &[]);
    assert_eq!(question(&sides, &row).lines, [TOOL_ANSWERS]);
    let press = press_remove(&mut sides, &row);
    assert!(matches!(
        sides.removed(press, Written::Done).as_slice(),
        [Request::ReadOverview(_)]
    ));
    assert_eq!(gone(&sides), (REMOVED, false));

    // Settings that can't be read say nothing; the overview's code does.
    let mut unread = Sides::default();
    unread.link_changed(Some(1));
    read_settings(&mut unread, None);
    assert!(!unread.entry_missing(&row));
    let named = Connection {
        start_error: Some("server_not_configured".into()),
        ..row
    };
    assert!(unread.entry_missing(&named));
    let side = side_of(&unread, &named);
    assert!(side.notes.contains(&Note::Missing));
}

#[test]
fn a_removal_that_was_declined_or_refused_leaves_the_page_and_the_settings() {
    for (answer, words) in [
        (Written::Declined, NOTHING_REMOVED.to_owned()),
        (
            Written::NotSent("Why.".into()),
            format!("{NOTHING_REMOVED} Why."),
        ),
        (
            Written::Refused(Refusal::NotRunning),
            format!(
                "{NOTHING_REMOVED} Service Connections isn\u{2019}t running right now. Try again in a moment."
            ),
        ),
    ] {
        let mut sides = ready();
        let row = row_for(Some(2));
        let press = pressed(&mut sides, &row);
        let next = sides.removed(press, answer);
        assert!(
            next.iter()
                .all(|one| matches!(one, Request::ReadOverview(_))),
            "{next:?}"
        );
        assert_eq!(kept(&sides, &row), (words, false));
        assert!(sides.can_remove("notes") && !sides.busy());
        assert_eq!(side_of(&sides, &row).change, ENABLED);
    }
}

#[test]
fn whatever_stops_the_second_step_says_that_the_entry_is_left() {
    let path = "/servers/notes";
    let absent = json!({ "kind": "absent" });
    let other = json!({ "kind": "future" });
    for (what, plans) in [
        ("a value it hides", vec![taken_out(path, other)]),
        (
            "another server",
            vec![taken_out("/servers/notes-2", absent.clone())],
        ),
        ("no change", vec![plan_view(&[], &json!({}))]),
        (
            "two plans",
            vec![
                taken_out(path, absent.clone()),
                taken_out(path, absent.clone()),
            ],
        ),
    ] {
        let mut sides = ready();
        let press = planning(&mut sides, &offline().show());
        let count = plans.len();
        let next = sides.planned(press, Planned::Plans(plans));
        assert_eq!(next, vec![Request::Discard(DIGEST.into()); count], "{what}");
        assert_eq!(gone(&sides), (LEFT, true), "{what}");
    }
    for answer in [Planned::Changed, Planned::Lost] {
        let mut sides = ready();
        let press = planning(&mut sides, &offline().show());
        assert!(sides.planned(press, answer).is_empty());
        assert_eq!(gone(&sides), (LEFT, true));
    }
    for answer in [
        Answer::Declined,
        Answer::Changed,
        Answer::Failed("no".into()),
    ] {
        let mut sides = ready();
        let press = planning(&mut sides, &offline().show());
        sides.planned(press, Planned::Plans(vec![taken_out(path, absent.clone())]));
        assert_eq!(
            sides.applied(press, answer),
            [Request::Discard(DIGEST.into())]
        );
        assert_eq!(gone(&sides), (LEFT, true));
        // The person takes it out in Settings.
        let none = Held {
            own: None,
            effective: None,
            ..offline()
        };
        read_settings(&mut sides, Some(&none.show()));
        assert_eq!(gone(&sides), (REMOVED, false));
    }
    // An entry that is another one by now is left alone.
    let mut sides = ready();
    let row = row_for(Some(2));
    let press = pressed(&mut sides, &row);
    let next = sides.removed(press, Written::Done);
    let Request::Settle { check } = next[0] else {
        panic!("{next:?}");
    };
    let edited = Held::new(&entry_with(Full, &[]));
    assert_eq!(
        sides.removal_settled(check, Some(&edited.show())),
        Some(Vec::new())
    );
    assert_eq!(gone(&sides), (LEFT, true));
}

#[test]
fn after_a_lost_apply_the_settings_say_whether_the_entry_is_left() {
    let none = Held {
        own: None,
        effective: None,
        ..offline()
    };
    for (show, said) in [
        (Some(none.show()), (REMOVED, false)),
        (Some(offline().show()), (LEFT, true)),
        (None, (MAYBE_LEFT, true)),
    ] {
        let mut sides = ready();
        let press = planning(&mut sides, &offline().show());
        let plan = taken_out("/servers/notes", json!({ "kind": "absent" }));
        sides.planned(press, Planned::Plans(vec![plan]));
        let next = sides.applied(press, Answer::Lost);
        let [Request::Settle { check }] = next.as_slice() else {
            panic!("only a read: {next:?}");
        };
        assert_eq!(
            sides.removal_settled(*check, show.as_ref()),
            Some(Vec::new()),
            "nothing is planned again"
        );
        assert_eq!(gone(&sides), said);
    }
}

#[test]
fn a_lost_removal_is_read_back_and_never_sent_again() {
    let row = row_for(Some(2));
    let mut clock = Shared::default();
    let mut lost = |sides: &mut Sides, went: bool| {
        let press = pressed(sides, &row);
        let next = sides.removed(press, Written::Lost);
        assert_eq!(next, [Request::ReadOverview(press)]);
        let old = clock.overview_sent();
        let at = clock.overview_sent();
        sides.overview_sent(press, at, went);
        assert_eq!(
            sides.overview_answered(old, Some(&overview(false))),
            (false, Vec::new()),
            "sent before the answer was lost"
        );
        (press, clock.overview_sent())
    };
    // Still there.
    let mut sides = ready();
    let (_, sent) = lost(&mut sides, true);
    assert_eq!(
        sides.overview_answered(sent, Some(&overview(true))),
        (true, Vec::new())
    );
    assert_eq!(
        kept(&sides, &row),
        (
            "No answer came. Notes index is still installed.".into(),
            false
        )
    );
    // Gone: the entry goes, too.
    let mut sides = ready();
    let (_, sent) = lost(&mut sides, true);
    let (changed, next) = sides.overview_answered(sent, Some(&overview(false)));
    assert!(changed);
    assert!(matches!(
        next.as_slice(),
        [Request::Settle { .. }, Request::ReadOverview(_)]
    ));
    // It can't be told, until the next read that answers.
    for went in [true, false] {
        let mut sides = ready();
        let (press, sent) = lost(&mut sides, went);
        if went {
            assert_eq!(sides.overview_answered(sent, None), (true, Vec::new()));
        }
        assert_eq!(
            kept(&sides, &row),
            (
                "Couldn\u{2019}t tell whether Notes index was removed.".into(),
                true
            )
        );
        assert_eq!(sides.check_removal(ID), Some(Request::ReadOverview(press)));
        assert_eq!(sides.check_removal(ID), None, "one read");
    }
    // A row that couldn't be read might be this one.
    let mut sides = ready();
    let (_, sent) = lost(&mut sides, true);
    let mut unclear = overview(false);
    unclear.connections_complete = false;
    sides.overview_answered(sent, Some(&unclear));
    assert!(kept(&sides, &row).1);
}

#[test]
fn the_page_of_a_removed_server_ends_when_it_is_installed_again() {
    let mut sides = ready();
    let mut clock = Shared::default();
    let row = row_for(Some(2));
    let press = pressed(&mut sides, &row);
    let next = sides.removed(press, Written::Done);
    let [Request::Settle { check }, Request::ReadOverview(number)] = next[..] else {
        panic!("{next:?}");
    };
    let old = clock.overview_sent();
    sides.overview_sent(number, clock.overview_sent(), true);
    sides.removal_settled(check, None);
    assert_eq!(gone(&sides), (MAYBE_LEFT, true));
    sides.overview_answered(old, Some(&overview(true)));
    assert_eq!(gone(&sides), (MAYBE_LEFT, true), "an older overview");
    sides.overview_answered(clock.overview_sent(), Some(&overview(false)));
    assert_eq!(gone(&sides), (MAYBE_LEFT, true));
    sides.overview_answered(clock.overview_sent(), Some(&overview(true)));
    assert_eq!(shown(&sides, &row), None);
}

#[test]
fn a_press_is_for_the_question_and_the_entry_it_was_drawn_for() {
    let mut sides = ready();
    let row = row_for(Some(2));
    ask(&mut sides, &row, &[]);
    let drawn = sides.removal_approval(&row).unwrap();
    assert_eq!(drawn.operation.kind, "connections.remove_mcp");
    assert_eq!(drawn.operation.target, ID);
    read_settings(&mut sides, Some(&Held::new(&entry_with(Full, &[])).show()));
    assert_ne!(
        sides.removal_approval(&row).unwrap().operation,
        drawn.operation,
        "the entry is another"
    );
    ask(&mut sides, &row, &[]);
    assert_eq!(sides.press_removal(&drawn), None, "another question");
    assert!(sides.close_removal(ID));
    assert_eq!(sides.removal_approval(&row), None);
    sides.link_changed(None);
    assert!(!sides.can_remove("notes"));
    assert_eq!(sides.ask_removal(&row, Vec::new()), None);
}
