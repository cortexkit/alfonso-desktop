use serde_json::{Value, json};
use subc_client_rs::{PermissionSetupPermission as P, PermissionSetupProgram};

use super::test_support::requests;
use super::*;

/// The program behind each feature's permissions, as Subconscious lists it.
fn program(feature: &str) -> &'static str {
    match feature {
        "computer-use" => "ck-cerebellum",
        "mail" | "messages" => "ck-cerebellum-fda",
        _ => "ck-cerebellum-pim",
    }
}

/// One row of the sample: its feature, its permission, whether its program
/// is verified, and what the module answered for it, if it did.
type Sample<'a> = (&'a str, &'a str, bool, Option<Value>);

fn state(state: &str) -> Option<Value> {
    Some(json!({ "state": state }))
}

fn inventory(rows: &[Sample<'_>]) -> Value {
    json!({
        "module_id": "cerebellum",
        "target": {"incarnation": "d1", "spawn": 7},
        "rows": rows.iter().map(|(feature, permission, verified, _)| json!({
            "feature": feature, "permission": permission, "program": program(feature),
            "install_id": verified.then(|| program(feature)),
        })).collect::<Vec<_>>(),
    })
}

fn listed(modules: &[Value]) -> Reading {
    let body = json!({"op": "permission.setup_inventory", "modules": modules});
    Reading::listed(serde_json::from_value(body).unwrap())
}

/// What a check found of `rows`, as the client library reads both replies.
fn checked(rows: &[Sample<'_>]) -> Reading {
    let body = json!({"op": "permission.setup_inventory", "modules": [inventory(rows)]});
    let inventory: subc_client_rs::PermissionSetupInventoryReply =
        serde_json::from_value(body).unwrap();
    let answers = rows
        .iter()
        .filter_map(|(feature, permission, _, answer)| {
            let mut answer = answer.clone()?;
            answer["feature"] = json!(feature);
            answer["permission"] = json!(permission);
            Some(serde_json::from_value(answer).unwrap())
        })
        .collect();
    let module = &inventory.modules[0];
    let answers = vec![(module.module_id, module.target.clone(), answers)];
    Reading::checked(inventory, answers)
}

/// The one row of a page about `rows`, on macOS 27.
fn only(rows: &[Sample<'_>]) -> Row {
    let mut page = super::rows(&checked(rows), &Presses::default(), (27, 0));
    assert_eq!(page.len(), 1);
    page.remove(0)
}

fn computer_use(states: [Option<Value>; 3]) -> Row {
    let [a, b, c] = states;
    only(&[
        ("computer-use", "accessibility", true, a),
        ("computer-use", "screen-recording", true, b),
        ("computer-use", "input-monitoring", true, c),
    ])
}

/// The rows, the answer for them, the state it reads as, and its note.
type Case<'a> = (
    &'a [(&'a str, &'a str)],
    Option<Value>,
    State,
    Option<&'a str>,
);

/// Each answer a module can give for each permission, and what the page
/// makes of it: the word, its colour, its note, and whether the row offers
/// its buttons.
#[test]
fn each_answer_reads_as_its_state() {
    let pim = [
        ("calendar", "calendars"),
        ("reminders", "reminders"),
        ("contacts", "contacts"),
    ];
    let controls = [
        ("computer-use", "accessibility"),
        ("computer-use", "screen-recording"),
        ("computer-use", "input-monitoring"),
    ];
    let disk = [
        ("mail", "full-disk-access"),
        ("messages", "full-disk-access"),
    ];
    let after_restart = Some(json!({"state": "granted", "relaunch_required": true}));
    let running = Some(json!({"state": "granted", "relaunch_required": false}));
    let restarts = "Browser and Computer Use restarts by itself when no Fonso is using it.";
    let unavailable = "CortexKit couldn’t check this permission.";
    let cases: Vec<Case<'_>> = vec![
        (&controls, state("granted"), State::Allowed, None),
        (&pim, state("granted"), State::Allowed, None),
        (&controls, running, State::Allowed, None),
        (
            &controls,
            after_restart,
            State::AfterRestart,
            Some(restarts),
        ),
        (&controls, state("denied"), State::Off, None),
        (&pim, state("denied"), State::Off, None),
        (&controls, state("not_requested"), State::Off, None),
        (&pim, state("not_requested"), State::NotAsked, None),
        (
            &controls,
            state("unavailable"),
            State::NotAvailable,
            Some(unavailable),
        ),
        (
            &pim,
            state("unavailable"),
            State::NotAvailable,
            Some(unavailable),
        ),
        (&controls, state("unknown"), State::NotKnown, None),
        (&pim, state("unknown"), State::CheckedWhenUsed, None),
        (&disk, state("unknown"), State::CheckedWhenUsed, None),
        (&controls, None, State::NotKnown, None),
        (&pim, None, State::NotKnown, None),
        (&disk, None, State::NotKnown, None),
    ];
    for (rows, answer, expected, note) in cases {
        for (feature, permission) in rows {
            if *permission == "input-monitoring"
                && answer != state("denied")
                && expected != State::AfterRestart
            {
                let reading = checked(&[(feature, permission, true, answer.clone())]);
                assert!(super::rows(&reading, &Presses::default(), (27, 3)).is_empty());
                continue;
            }
            let row = only(&[(feature, permission, true, answer.clone())]);
            let line = &row.lines[0];
            let what = format!("{feature} {permission} {answer:?}");
            assert_eq!(line.state, expected, "{what}");
            assert_eq!(line.note.as_deref(), note, "{what}");
            // One permission: the row's own state is that permission's.
            assert_eq!(row.words, expected.words(), "{what}");
            assert_eq!(row.tone, expected.tone(), "{what}");
            let settings = matches!(
                expected,
                State::Off | State::CheckedWhenUsed | State::NotKnown
            );
            assert_eq!(line.press.is_some(), settings, "{what}");
            // Only a list with a + takes the file from Finder.
            let takes = !pim.contains(&(feature, permission));
            // What can be denied apart from control is in its list already.
            let takes = takes && *permission != "input-monitoring";
            assert_eq!(row.finder.is_some(), settings && takes, "{what}");
        }
    }
    let words = [
        (State::Allowed, "Allowed", Tone::Good),
        (
            State::AfterRestart,
            "Allowed after a restart",
            Tone::Neutral,
        ),
        (State::Off, "Off", Tone::Warning),
        (State::NotAsked, "Not asked yet", Tone::Neutral),
        (
            State::NotAvailable,
            "Not available on this Mac",
            Tone::Neutral,
        ),
        (State::CheckedWhenUsed, "Checked when used", Tone::Neutral),
        (State::NotKnown, "Not known", Tone::Neutral),
        (
            State::CantBeChecked,
            "Can\u{2019}t be checked",
            Tone::Neutral,
        ),
        (State::CantBeSetUp, "Can\u{2019}t be set up", Tone::Danger),
        (State::Checking, "Checking\u{2026}", Tone::Neutral),
    ];
    for (state, said, tone) in words {
        assert_eq!((state.words(), state.tone()), (said, tone));
    }
}

/// A program built on this Mac isn't one that Subconscious can verify, and
/// macOS can allow it all the same. Then nothing is left to set up.
#[test]
fn what_macos_allows_shows_for_a_program_that_is_not_verified_too() {
    let row = |answer| only(&[("computer-use", "accessibility", false, answer)]);
    let allowed = row(state("granted"));
    assert_eq!((allowed.words.as_str(), allowed.needs), ("Allowed", false));
    assert_eq!(unverified(std::slice::from_ref(&allowed)), None);
    assert_eq!(
        allowed.lines[0].sentence, None,
        "nothing to decide any more"
    );
    assert_eq!(allowed.lines[0].state, State::Allowed);
    assert_eq!(
        (&allowed.lines[0].press, &allowed.lines[0].note),
        (&None, &None)
    );
    for answer in ["denied", "not_requested", "unavailable"] {
        let row = row(state(answer));
        assert_eq!(row.lines[0].state, State::CantBeSetUp, "{answer}");
        assert_eq!(row.lines[0].press, None, "{answer}");
    }
    // The module doesn't look at this permission until a Fonso uses it.
    for answer in [state("unknown"), None] {
        let unknown = only(&[("mail", "full-disk-access", false, answer)]);
        assert_eq!(unknown.lines[0].state, State::CantBeChecked);
        assert_eq!((unknown.needs, unknown.tone), (false, Tone::Neutral));
        assert_eq!(
            (&unknown.lines[0].note, unknown.lines[0].sentence),
            (&None, None)
        );
        assert_eq!(
            unverified(&[unknown]),
            Some(
                "CortexKit couldn\u{2019}t verify Browser and Computer Use on this Mac, so it can\u{2019}t say what macOS allows."
            )
        );
    }
}

#[test]
fn a_program_that_is_not_verified_offers_nothing_to_press() {
    let row = only(&[("computer-use", "accessibility", false, state("denied"))]);
    let line = &row.lines[0];
    assert_eq!(line.state, State::CantBeSetUp);
    assert_eq!((&line.press, &row.finder), (&None, &None));
    assert_eq!((&line.note, line.sentence), (&None, None));
    assert_eq!(
        unverified(std::slice::from_ref(&row)),
        Some(
            "CortexKit couldn\u{2019}t verify Browser and Computer Use on this Mac. Run the check on the CortexKit page."
        )
    );
    assert!(row.needs);
}

/// The person looks in macOS's list for the name that stands there: the app's,
/// or the file's where a file stands there. A check that couldn't tell names
/// neither.
#[test]
fn the_way_without_the_card_names_what_the_list_shows() {
    let row = ("mail", "full-disk-access", true, state("unknown"));
    let says = |reading: &Reading| {
        let page = super::rows(reading, &Presses::default(), (27, 0));
        page[0].finder.clone().unwrap().words
    };
    let named = |name: &str| {
        let names = vec![(PermissionSetupProgram::CerebellumFda, name.to_owned())];
        checked(std::slice::from_ref(&row)).named(names)
    };
    assert_eq!(
        says(&named("Mail and Messages Reader")),
        "If Mail and Messages Reader isn\u{2019}t in the list, add it from Finder."
    );
    assert_eq!(
        says(&named("ck-cerebellum-fda")),
        "If ck-cerebellum-fda isn\u{2019}t in the list, add it from Finder."
    );
    assert_eq!(
        says(&checked(&[row])),
        "If the app isn\u{2019}t in the list, add it from Finder."
    );
}

#[test]
fn mac_27_3_explains_the_picker_and_the_scope_before_opening_settings() {
    let reading = checked(&[
        ("computer-use", "accessibility", true, state("denied")),
        ("mail", "full-disk-access", true, state("unknown")),
    ])
    .named(vec![
        (PermissionSetupProgram::Cerebellum, "Computer helper".into()),
        (PermissionSetupProgram::CerebellumFda, "Mail helper".into()),
    ]);
    let page = super::rows(&reading, &Presses::default(), (27, 3));
    assert_eq!(page.len(), 2);
    let line = &page[0].lines[0];
    assert_eq!(line.name, "System & App Protection Override");
    assert!(line.press.is_some());
    assert!(line.sentence.unwrap().contains("all your data"));
    assert_eq!(page[1].lines[0].name, "Mail folders");
    let finders = page.iter().map(|row| row.finder.as_ref().unwrap());
    for (finder, name) in finders.zip(["Computer helper", "Mail helper"]) {
        assert!(finder.words.contains(name), "{}", finder.words);
    }
    let earlier = super::rows(&reading, &Presses::default(), (27, 2));
    assert_eq!(earlier[1].lines[0].name, "Full Disk Access");
}

#[test]
fn the_two_folder_guides_still_require_their_own_verified_program() {
    let reading = checked(&[
        ("messages", "full-disk-access", true, state("unknown")),
        ("mail", "full-disk-access", false, state("unknown")),
    ]);
    let page = super::rows(&reading, &Presses::default(), (27, 3));
    let lines = &page[0].lines;
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].name, "Messages folders");
    assert_eq!(lines[0].state, State::CheckedWhenUsed);
    assert_eq!(
        lines[0].press.as_ref().unwrap().feature,
        PermissionSetupFeature::Messages
    );
    assert_eq!(lines[1].name, "Mail folders");
    assert_eq!(lines[1].state, State::CantBeChecked);
    assert!(lines[1].press.is_none());
    assert_eq!(
        super::rows(&reading, &Presses::default(), (27, 2))[0]
            .lines
            .len(),
        1
    );
}

#[test]
fn control_comes_first_and_only_an_explicit_denial_adds_input_monitoring() {
    for (response, denied) in [
        (
            fixture!("permission-status-v1-pretag/desktop-computer-use-nothing-yet-response.json"),
            false,
        ),
        (
            fixture!("permission-status-v1-pretag/desktop-input-monitoring-off-response.json"),
            true,
        ),
    ] {
        let reply: Value = serde_json::from_str(response).unwrap();
        let answers = reply["result"]["rows"].as_array().unwrap();
        let reversed: Vec<Sample<'_>> = answers
            .iter()
            .rev()
            .map(|a| {
                (
                    a["feature"].as_str().unwrap(),
                    a["permission"].as_str().unwrap(),
                    true,
                    Some(a.clone()),
                )
            })
            .collect();
        let reading = checked(&reversed);
        for version in [(15, 0), (26, 0), (27, 2), (27, 3)] {
            let page = super::rows(&reading, &Presses::default(), version);
            let row = &page[0];
            assert_eq!(row.lines[0].permission, P::Accessibility);
            assert_eq!(row.lines[1].permission, P::ScreenRecording);
            assert_eq!(row.lines.len(), if denied { 3 } else { 2 });
            if denied {
                assert_eq!(row.words, "1 of 3 off");
                assert!(row.needs);
                assert_eq!(row.lines[2].permission, P::InputMonitoring);
                assert!(row.lines[2].press.is_some());
            } else {
                assert_eq!(row.words, "Not known");
                assert!(!row.needs);
            }
        }
    }
}

/// A row says Allowed only when the required permissions were just granted.
#[test]
fn a_row_never_says_allowed_while_one_of_its_permissions_is_not_known() {
    let granted = || state("granted");
    let said = |states| {
        let row = computer_use(states);
        (row.words, row.tone, row.needs)
    };
    assert_eq!(
        said([granted(), granted(), granted()]),
        ("Allowed".into(), Tone::Good, false)
    );
    assert_eq!(
        said([granted(), granted(), None]),
        ("Allowed".into(), Tone::Good, false)
    );
    assert_eq!(
        said([None, granted(), granted()]),
        ("Not known".into(), Tone::Neutral, false)
    );
    assert_eq!(
        said([granted(), state("unknown"), granted()]),
        ("Not known".into(), Tone::Neutral, false)
    );
    assert_eq!(
        said([state("denied"), granted(), granted()]),
        ("1 of 2 off".into(), Tone::Warning, true)
    );
    assert_eq!(
        said([state("denied"), state("not_requested"), None]),
        ("2 of 2 off".into(), Tone::Warning, true)
    );
    // Without one that is off, the first in the table's order that isn't
    // allowed.
    let restart = Some(json!({"state": "granted", "relaunch_required": true}));
    let changing = computer_use([granted(), granted(), restart.clone()]);
    assert_eq!(changing.words, "Allowed after a restart");
    let monitoring = &changing.lines[2];
    assert_eq!(monitoring.permission, P::InputMonitoring);
    assert!(monitoring.press.is_none());
    assert!(
        monitoring
            .note
            .as_deref()
            .unwrap()
            .contains("restarts by itself")
    );
    assert_eq!(
        said([restart, state("unavailable"), None]),
        ("Allowed after a restart".into(), Tone::Neutral, false)
    );
    assert_eq!(
        said([None, state("unavailable"), granted()]),
        ("Not available on this Mac".into(), Tone::Neutral, false)
    );
}

/// The inventory alone says which rows there are and nothing of their
/// states, whatever an earlier check said.
#[test]
fn before_a_check_answers_no_state_is_claimed() {
    let sample = [
        ("computer-use", "accessibility", true, state("granted")),
        ("calendar", "calendars", true, state("denied")),
        ("mail", "full-disk-access", false, None),
    ];
    let reading = checked(&sample).without_states();
    let rows = super::rows(&reading, &Presses::default(), (27, 0));
    let said: Vec<_> = rows.iter().map(|row| row.words.as_str()).collect();
    assert_eq!(
        said,
        ["Checking\u{2026}", "Checking\u{2026}", "Checking\u{2026}"]
    );
    assert!(rows.iter().all(|row| row.lines[0].press.is_none()));
}

/// The rows stand in the page's order, with Mail and Messages as one, and a
/// feature that isn't served has none.
#[test]
fn the_rows_keep_the_pages_order_and_leave_out_what_is_not_served() {
    let unknown = || state("unknown");
    let page = super::rows(
        &checked(&[
            ("messages", "full-disk-access", true, unknown()),
            ("mail", "full-disk-access", true, unknown()),
            ("contacts", "contacts", true, unknown()),
            ("computer-use", "accessibility", true, unknown()),
        ]),
        &Presses::default(),
        (27, 0),
    );
    let names: Vec<_> = page.iter().map(|row| row.feature.name()).collect();
    assert_eq!(names, ["Computer Use", "Contacts", "Mail and Messages"]);
    assert_eq!(page[2].lines.len(), 1, "one permission for both");
    assert_eq!(page[2].spoken(), "Mail and Messages, Checked when used");
}

/// While a module is replaced, two of its processes can list the same
/// permission. It is allowed only when both say so, and a press acts on the
/// one that isn't.
#[test]
fn two_processes_of_one_program_must_agree() {
    let sample = ("computer-use", "accessibility", true, None);
    let mut newer = inventory(std::slice::from_ref(&sample));
    newer["target"]["spawn"] = json!(8);
    let body = json!({
        "op": "permission.setup_inventory",
        "modules": [inventory(&[sample]), newer],
    });
    let inventory: subc_client_rs::PermissionSetupInventoryReply =
        serde_json::from_value(body).unwrap();
    let answer = |state: &str| {
        serde_json::from_value(
            json!({"feature": "computer-use", "permission": "accessibility", "state": state}),
        )
        .unwrap()
    };
    let page = |states: [&str; 2]| {
        let answers = inventory
            .modules
            .iter()
            .zip(states)
            .map(|(module, state)| {
                let rows = vec![answer(state)];
                (module.module_id, module.target.clone(), rows)
            })
            .collect();
        let reading = Reading::checked(inventory.clone(), answers);
        super::rows(&reading, &Presses::default(), (27, 0)).remove(0)
    };
    assert_eq!(page(["granted", "granted"]).words, "Allowed");
    for states in [["granted", "denied"], ["denied", "granted"]] {
        let row = page(states);
        assert_eq!((row.words.as_str(), row.lines.len()), ("Off", 1));
        let at = states.iter().position(|state| *state == "denied").unwrap();
        let module = &inventory.modules[at];
        assert_eq!(row.lines[0].press, VerifiedRow::of(module, &module.rows[0]));
    }
}

/// Several permissions of one program share the one line about Finder.
#[test]
fn a_row_says_once_how_its_program_gets_into_a_list() {
    let row = computer_use([state("denied"), None, state("denied")]);
    assert_eq!(row.lines.len(), 3);
    assert!(row.lines.iter().all(|line| line.press.is_some()));
    assert_eq!(
        row.finder.unwrap().press,
        row.lines[0].press.clone().unwrap()
    );
    // The monitoring list shows its switch only for a program it holds.
    let row = computer_use([state("granted"), state("granted"), state("denied")]);
    assert_eq!(row.finder, None);
}

/// What a press came to shows on its own permission only, except that its
/// program couldn't be verified.
#[test]
fn a_press_that_did_nothing_shows_where_it_was_made() {
    let reading = checked(&[
        ("computer-use", "accessibility", true, state("denied")),
        ("computer-use", "screen-recording", true, state("denied")),
    ]);
    let page = super::rows(&reading, &Presses::default(), (27, 0));
    let pressed = page[0].lines[1].press.clone().unwrap();
    let failed = Presses {
        failed: Some(pressed.clone()),
        ..Presses::default()
    };
    let lines = super::rows(&reading, &failed, (27, 0)).remove(0).lines;
    assert_eq!([lines[0].failed, lines[1].failed], [false, true]);
    let unverified = Presses {
        unverified: vec![pressed],
        ..Presses::default()
    };
    let lines = super::rows(&reading, &unverified, (27, 0)).remove(0).lines;
    // The two are for the same program, and what couldn't be verified is that.
    assert_eq!(
        [lines[0].state, lines[1].state],
        [State::CantBeSetUp, State::CantBeSetUp]
    );
}

#[test]
fn the_names_are_the_ones_this_macos_uses() {
    let names = |permission| {
        [
            (14, 0),
            (15, 0),
            (26, 6),
            (27, 0),
            (27, 2),
            (27, 3),
            (28, 0),
        ]
        .map(|version| permission_name(permission, version))
    };
    let (old, middle, new) = (
        "Accessibility",
        "Device Control and Data Access",
        "System & App Protection Override",
    );
    assert_eq!(
        names(P::Accessibility),
        [old, old, old, middle, middle, new, new]
    );
    let (old, new) = ("Screen Recording", "Screen & System Audio Recording");
    assert_eq!(
        names(P::ScreenRecording),
        [old, new, new, new, new, new, new]
    );
    assert_eq!(names(P::FullDiskAccess), ["Full Disk Access"; 7]);
}

fn words(hints: &Hints) -> Vec<String> {
    hints.shown().iter().map(Hint::words).collect()
}

#[test]
fn requests_for_the_same_feature_show_once() {
    let mut hints = Hints::default();
    assert!(!hints.known());
    let open = requests(&[
        ("r1", "messages", &["full-disk-access"]),
        ("r2", "mail", &["full-disk-access"]),
        ("r3", "computer-use", &["accessibility"]),
    ]);
    assert!(hints.take(Some(&open)));
    assert!(
        !hints.take(Some(&open)),
        "the same list again changes nothing"
    );
    assert_eq!(
        words(&hints),
        [
            "Computer Use needs a permission on this Mac",
            "Mail and Messages need a permission on this Mac"
        ]
    );
    // The permissions of every request count, each once.
    hints.take(Some(&requests(&[
        ("r3", "computer-use", &["accessibility"]),
        ("r4", "computer-use", &["screen-recording", "accessibility"]),
    ])));
    assert_eq!(
        words(&hints),
        ["Computer Use needs 2 permissions on this Mac"]
    );
}

/// A closed hint stays closed for its requests, through a lost watch too,
/// and comes back only for a new one.
#[test]
fn a_closed_hint_comes_back_only_for_a_new_request() {
    let first = ("r1", "computer-use", ["accessibility"].as_slice());
    let again = ("r2", "computer-use", ["accessibility"].as_slice());
    let mut hints = Hints::default();
    assert!(!hints.close(Feature::ComputerUse), "nothing to close");
    hints.take(Some(&requests(&[first])));
    assert!(hints.close(Feature::ComputerUse));
    assert!(hints.shown().is_empty());
    assert!(!hints.take(Some(&requests(&[first]))), "still closed");
    // The watch is lost: nothing is known, and nothing shows.
    hints.take(None);
    assert!(!hints.known() && hints.shown().is_empty());
    hints.take(Some(&requests(&[first])));
    assert!(hints.shown().is_empty(), "the same request stays closed");
    assert!(hints.take(Some(&requests(&[first, again]))));
    assert_eq!(hints.shown().len(), 1);
    // The service withdraws both: the hint goes.
    assert!(hints.take(Some(&requests(&[]))));
    assert!(hints.known() && hints.shown().is_empty());
}

/// A lost watch takes a hint away, rather than leaving one the service may
/// no longer list.
#[test]
fn a_lost_watch_shows_no_hint() {
    let mut hints = Hints::default();
    hints.take(Some(&requests(&[("r1", "calendar", &["calendars"])])));
    assert_eq!(words(&hints), ["Calendar needs a permission on this Mac"]);
    assert!(hints.take(None));
    assert!(hints.shown().is_empty());
}

#[test]
fn every_reason_for_no_rows_has_its_line() {
    let lines = [Gone::NoLink, Gone::TooOld, Gone::Unreadable, Gone::Empty].map(gone);
    let one: std::collections::HashSet<_> = lines.iter().collect();
    assert_eq!(one.len(), 4);
    assert_eq!(listed(&[]).rows().count(), 0);
}
