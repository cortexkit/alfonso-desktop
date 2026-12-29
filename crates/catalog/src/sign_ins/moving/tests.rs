use serde_json::{Value, json};

use super::*;
use crate::wire::connectors::decode_list;
use crate::wire::connectors::moving::{Reply, decode_reply};

const STUDIO: Option<&str> = Some("Mac Studio");

fn samples() -> Value {
    serde_json::from_str(fixture!("login-move-v1-pretag/vectors.json")).unwrap()
}

fn read(row: &Value) -> Connector {
    let body = json!({"result": {"rows": [row]}});
    decode_list(&serde_json::to_vec(&body).unwrap())
        .unwrap()
        .remove(0)
}

/// The recorded row with its move taken off it: the sign-in as this computer
/// keeps it at rest.
fn at_rest() -> Value {
    let mut row = samples()["connectors_list_row"].clone();
    row.as_object_mut().unwrap().remove("moving").unwrap();
    row
}

fn refused(reply: &Value) -> Refusal {
    match decode_reply(&serde_json::to_vec(reply).unwrap()) {
        Reply::Refused(refusal) => refusal,
        other => panic!("not a refusal: {other:?}"),
    }
}

fn coded(code: &str) -> Refusal {
    Refusal {
        code: code.into(),
        message: None,
        check: None,
    }
}

fn computer(member: &str, name: &str, reach: Reach) -> Computer {
    Computer {
        member: format!("fed-computer:{member}"),
        name: name.into(),
        system: Some("macOS".into()),
        reach,
    }
}

fn off() -> Reach {
    Reach::Off("Not connected".into())
}

#[test]
fn only_a_working_sign_in_that_this_computer_keeps_can_be_moved() {
    assert!(movable(&read(&at_rest())));
    assert!(
        !movable(&read(&samples()["connectors_list_row"])),
        "one on its way already"
    );
    for (why, member, value) in [
        ("a key", "kind", json!("api_key")),
        ("a kind this app doesn't know", "kind", json!("later")),
        (
            "a copy",
            "home_computer",
            json!("fed-computer:cccccccccccccccccccccccccccccccc"),
        ),
        (
            "one that has ended",
            "status",
            json!({"state": "needs_sign_in"}),
        ),
        ("one signed out", "status", json!({"state": "signed_out"})),
        ("one kept here alone", "this_computer_only", json!(true)),
    ] {
        let mut row = at_rest();
        row[member] = value;
        assert!(!movable(&read(&row)), "{why}");
    }
}

/// The vault refuses these while the sign-in is on its way, so the row doesn't
/// offer them. A new sign-in is allowed.
#[test]
fn a_sign_in_on_its_way_offers_no_change_the_vault_refuses() {
    let labels = |row: &Value| {
        super::super::rows::row_buttons(&read(row), true, None)
            .into_iter()
            .map(|button| button.label.into_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        labels(&at_rest()),
        ["Sign in again", "Sign out", "Remove\u{2026}"]
    );
    assert_eq!(labels(&samples()["connectors_list_row"]), ["Sign in again"]);
    let mut signed_out = at_rest();
    signed_out["status"]["state"] = json!("signed_out");
    assert!(labels(&signed_out).contains(&"Turn back on".to_owned()));
    signed_out["moving"] = samples()["connectors_list_row"]["moving"].clone();
    assert_eq!(labels(&signed_out), ["Sign in again"]);
}

#[test]
fn every_recorded_refusal_reads_as_the_page_words_it() {
    let expected = [
        (
            "unknown_computer",
            "Mac Studio isn\u{2019}t one of your paired computers any more.",
            false,
        ),
        (
            "older_vault",
            "Update CortexKit on Mac Studio first.",
            false,
        ),
        (
            "computer_away",
            "Mac Studio isn\u{2019}t on right now, or doesn\u{2019}t share sign-ins with this computer.",
            false,
        ),
        ("declined", "You said no, so nothing changed.", false),
        (
            "nothing_to_stop",
            "It isn\u{2019}t on its way any more.",
            true,
        ),
        ("moved_already", "It\u{2019}s kept on Desk already.", true),
    ];
    let samples = samples();
    let cases: Vec<_> = samples["operator_op"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|case| case["reply"].get("error").is_some())
        .collect();
    assert_eq!(cases.len(), expected.len());
    for (case, (name, words, reads_again)) in cases.into_iter().zip(expected) {
        assert_eq!(case["name"], name);
        let refusal = refused(&case["reply"]);
        assert_eq!(super::refusal(&refusal, STUDIO, Some("Desk")), words);
        assert_eq!(rereads(&refusal.code), reads_again, "{name}");
    }
}

/// What the other computer's vault refuses comes back under its own code.
/// The recordings have these only between the two vaults.
#[test]
fn the_other_refusals_have_their_words_too() {
    let recorded: Vec<_> = samples()["calls"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|call| Some(call["reply"]["error"]["code"].as_str()?.to_owned()))
        .collect();
    for (code, words) in [
        (
            "login_move_no_copy",
            "Mac Studio can\u{2019}t take it: it doesn\u{2019}t have this sign-in yet.",
        ),
        (
            "login_move_sharing_off",
            "Mac Studio can\u{2019}t take it: it doesn\u{2019}t share it.",
        ),
        (
            "credential_id_is_local",
            "Mac Studio can\u{2019}t take it: it has a sign-in of its own with this name.",
        ),
    ] {
        assert!(recorded.iter().any(|recorded| recorded == code), "{code}");
        assert_eq!(refusal(&coded(code), STUDIO, None), words);
    }
    assert_eq!(
        refusal(&coded("needs_reauth"), STUDIO, None),
        "This sign-in has ended. Sign in again, then move it."
    );
    assert_eq!(
        refusal(&coded("credential_moving"), STUDIO, None),
        "It\u{2019}s already on its way to another computer."
    );
    assert!(rereads("credential_moving"));
}

#[test]
fn anything_else_is_the_vaults_own_sentence_where_it_is_one() {
    let said = |message: &str| {
        let refusal = Refusal {
            message: Some(message.into()),
            ..coded("store_error")
        };
        super::refusal(&refusal, STUDIO, None).into_owned()
    };
    assert_eq!(
        said("That computer has no key to receive it yet."),
        "That computer has no key to receive it yet."
    );
    let own = "The vault couldn\u{2019}t do this. Try again.";
    for no_sentence in [
        "",
        "store_error",
        "store error",
        "Failed at login_move_take.",
        "Gone: fed-computer:bbbb is not there.",
        "Two\nlines.",
    ] {
        assert_eq!(said(no_sentence), own, "{no_sentence:?}");
    }
    assert_eq!(
        refusal(&coded("a_later_code"), STUDIO, None),
        "The vault refused this."
    );
}

/// "You said no" is only for a person who did. A check that ran out of time,
/// or that asked too often, says that.
#[test]
fn a_check_nobody_answered_is_never_called_a_no() {
    for (code, reason) in [
        ("approval_declined", "backoff"),
        ("approval_declined", "route_closed"),
        ("approval_unavailable", "timeout"),
    ] {
        let reply = json!({"error": {"class": "transient", "code": code, "reason": reason}});
        let words = refusal(&refused(&reply), STUDIO, None);
        assert!(!words.contains("You said no"), "{reason}: {words}");
        assert!(words.ends_with('.'), "{reason}: {words}");
        assert_ne!(words, "The vault refused this.", "{reason}");
    }
    let no = json!({"error": {"code": "approval_declined", "reason": "person"}});
    assert_eq!(
        refusal(&refused(&no), STUDIO, None),
        "You said no, so nothing changed."
    );
}

#[test]
fn a_computer_without_a_name_is_still_spoken_of() {
    assert_eq!(on_its_way(None), "On its way to another of your computers");
    assert_eq!(
        waits(None),
        "The other computer hasn\u{2019}t answered yet. The sign-in goes on working for now."
    );
    assert_eq!(
        moved(None),
        "Moved. The other computer keeps it from now on."
    );
    assert_eq!(move_from(None), "Move it from the computer that keeps it.");
    assert_eq!(
        refusal(&coded("vault_update_needed"), None, None),
        "Update CortexKit on the other computer first."
    );
    assert_eq!(
        refusal(&coded("manage_home_elsewhere"), None, None),
        "It\u{2019}s kept on another of your computers already."
    );
}

#[test]
fn a_computers_line_says_its_system_its_connection_and_why_it_cant_be_chosen() {
    let line = |reach| computer("a", "Desk", reach).line();
    assert_eq!(line(Reach::Connected), "macOS \u{b7} Connected");
    assert_eq!(line(Reach::Unknown), "macOS");
    assert_eq!(
        line(off()),
        "macOS \u{b7} Not connected. Has to be on for the move."
    );
    assert_eq!(
        line(Reach::Off("Connecting\u{2026}".into())),
        "macOS \u{b7} Connecting\u{2026} Has to be on for the move."
    );
    let unknown_system = Computer {
        system: None,
        ..computer("a", "Desk", Reach::Connected)
    };
    assert_eq!(unknown_system.line(), "Connected");
}

fn face(computers: &[Computer], picked: Option<&str>) -> Face {
    let stands = Stands {
        name: "Claude",
        picked,
        movable: true,
        ready: true,
        ..Stands::default()
    };
    Face::new(stands, in_order(computers.to_vec()))
}

#[test]
fn the_only_computer_that_can_take_it_is_chosen_and_named_on_the_button() {
    let one = [computer("a", "Mac Studio", Reach::Connected)];
    let only = face(&one, None);
    assert_eq!(only.button, "Move to Mac Studio");
    assert_eq!(only.target(), Some(&one[0]));

    let beside_one_that_is_off = [one[0].clone(), computer("b", "Attic", off())];
    let face_of_two = face(&beside_one_that_is_off, None);
    assert_eq!(face_of_two.button, "Move to Mac Studio");
    assert_eq!(
        face_of_two
            .computers
            .iter()
            .map(|one| one.name.as_str())
            .collect::<Vec<_>>(),
        ["Attic", "Mac Studio"],
        "by name, whichever is on"
    );
    let off = &face_of_two.computers[0];
    assert!(!face_of_two.can_pick(off));

    let choice = [one[0].clone(), computer("c", "Desk", Reach::Connected)];
    let open = face(&choice, None);
    assert_eq!((open.button.as_str(), open.target()), ("Move", None));
    let picked = face(&choice, Some("fed-computer:c"));
    assert_eq!(picked.button, "Move to Desk");
    assert_eq!(picked.target(), Some(&choice[1]));
}

#[test]
fn a_chosen_computer_that_goes_off_or_away_is_no_target() {
    let mut choice = [
        computer("a", "Mac Studio", Reach::Connected),
        computer("c", "Desk", Reach::Connected),
    ];
    let picked = Some("fed-computer:c");
    choice[1].reach = off();
    let went_off = face(&choice, picked);
    assert_eq!(went_off.button, "Move to Desk");
    assert_eq!(
        went_off.target(),
        None,
        "the other one never takes its place by itself"
    );
    assert_eq!(face(&choice[..1], picked).target(), None, "unpaired");
}

#[test]
fn nothing_can_be_chosen_or_pressed_while_the_vault_makes_the_move() {
    let one = [computer("a", "Mac Studio", Reach::Connected)];
    let sent = Face::new(
        Stands {
            name: "Claude",
            sent_to: Some(&one[0].member),
            movable: true,
            ready: true,
            ..Stands::default()
        },
        one.to_vec(),
    );
    assert_eq!(sent.button, "Moving\u{2026}");
    assert_eq!(sent.target(), None);
    assert!(!sent.can_pick(&one[0]));

    let mut stale = face(&one, None);
    stale.ready = false;
    assert_eq!(stale.target(), None, "a list that is out of date");
    assert!(stale.can_pick(&one[0]), "choosing sends nothing");
}

#[test]
fn a_long_name_is_cut_in_the_rows_line_alone() {
    assert_eq!(row_name("Mac Studio"), "Mac Studio");
    let long = "The Windows computer in the workshop upstairs";
    let cut = row_name(long);
    assert_eq!(cut, "The Windows computer in the\u{2026}");
    assert_eq!(
        moving_to(Some(&cut)),
        "Moving to The Windows computer in the\u{2026}"
    );
    assert_eq!(moving_to(STUDIO), "Moving to Mac Studio\u{2026}");
    assert!(waits(Some(long)).starts_with(long));
}
