use std::time::Instant;

use serde_json::{Value, json};

use super::*;
use crate::gate::{Gate, Press};
use crate::sign_ins::secrets::{HomeState, groups, state_line};
use crate::sign_ins::state::Input;
use crate::wire::computer_ids::Row;
use crate::wire::secrets as vault;

const STUDIO: &str = "fed-computer:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const LAPTOP: &str = "fed-computer:cccccccccccccccccccccccccccccccc";
const GONE: &str = "fed-computer:dddddddddddddddddddddddddddddddd";
const GONE_TOO: &str = "fed-computer:eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";

/// The vault's lists before and after it starts sharing permissions
/// across computers. In the second list this computer is still catching up.
fn recorded() -> [Value; 2] {
    let samples: Value = serde_json::from_str(fixture!(
        "secret-list-other-computers-v1-pretag/samples.json"
    ))
    .unwrap();
    [
        "before_the_switch_to_fleet_permissions",
        "fleet_permissions",
    ]
    .map(|name| samples["replies"][name].clone())
}

/// The recorded list with the other computer's password on each of
/// `computers`, under the names given.
fn listed(computers: &[(&str, &[&str])]) -> Value {
    let [mut reply, _] = recorded();
    let row = reply["programs_elsewhere"][0]["secrets"][0].clone();
    let named = |name: &&str| {
        let mut row = row.clone();
        row["name"] = json!(name);
        row
    };
    reply["programs_elsewhere"] = computers
        .iter()
        .map(|(computer, names)| {
            json!({"computer": computer, "secrets": names.iter().map(named).collect::<Vec<_>>()})
        })
        .collect();
    reply
}

fn state(reply: &Value) -> State {
    let home: Value =
        serde_json::from_str(fixture!("secret-home-desktop-v1/home.confirm.json")).unwrap();
    let mut state = State::default();
    state.set_home(vault::decode_home(home["reply"].to_string().as_bytes()));
    assert!(matches!(state.home, HomeState::Local(_)));
    state.set_list(vault::decode_list(reply.to_string().as_bytes()));
    assert!(state.writable());
    state
}

/// Connected Devices knows Mac Studio and Laptop as paired, and one more
/// computer without a name.
fn paired() -> Ids {
    let row = |digit: &str, machine: &str, name: Option<&str>| Row {
        machine: machine.repeat(32),
        fingerprint: digit.repeat(32),
        name: name.map(str::to_owned),
    };
    Ids {
        here: Some(row("b", "1", Some("This one"))),
        paired: vec![
            row("a", "2", Some("Mac Studio")),
            row("c", "3", Some("Laptop")),
            row("f", "4", None),
        ],
    }
}

fn label(id: &str) -> Option<String> {
    let paired = paired();
    let row = paired.rows().find(|row| row.fingerprint == id)?;
    row.name.clone()
}

fn whose(computer: &str) -> Owner {
    owner(computer, Some(&paired()), &label)
}

#[test]
fn every_recorded_list_puts_the_other_computers_password_in_a_group_of_its_own() {
    for reply in recorded() {
        let state = state(&reply);
        let own = groups(state.rows.as_deref().unwrap(), "");
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].1.len(), 1, "this computer's own sudo stands alone");

        let [group] = &state.there("", &whose)[..] else {
            panic!("one computer has a password");
        };
        assert_eq!(group.computer, STUDIO);
        assert_eq!(group.owner.heading(), "ON MAC STUDIO");
        assert_eq!(
            group.owner.line(),
            "Password for sudo · works only on Mac Studio"
        );
        assert_eq!(group.passwords[0].name, "sudo");
        assert_eq!(
            words::sudo_as(&group.passwords[0].targets),
            words::destinations(own[0].1[0]),
            "whom it is good for reads as on this computer's own row"
        );
    }
}

/// Before Connected Devices has said which computers are paired, no computer
/// may be called removed: its password can still be in use.
#[test]
fn a_computer_is_called_removed_only_once_the_paired_ones_are_known() {
    assert_eq!(owner(GONE, None, &label), Owner::Unnamed);
    assert_eq!(whose(GONE), Owner::Removed);
    assert_eq!(whose(STUDIO), Owner::Named("Mac Studio".into()));
    let nameless = format!("fed-computer:{}", "f".repeat(32));
    assert_eq!(whose(&nameless), Owner::Unnamed);
    // Just paired again: the vault still has it by its machine id.
    let by_machine = format!("fed-computer:{}", "3".repeat(32));
    assert_eq!(whose(&by_machine), Owner::Named("Laptop".into()));
}

#[test]
fn each_kind_of_computer_has_its_words() {
    let studio = Owner::Named("Mac Studio".into());
    let said = |owner: &Owner| [owner.heading(), owner.line(), owner.explanation()];
    assert_eq!(
        said(&studio),
        [
            "ON MAC STUDIO",
            "Password for sudo · works only on Mac Studio",
            "This computer can’t use it. It’s good on Mac Studio alone.",
        ]
    );
    assert_eq!(
        said(&Owner::Removed),
        [
            "ON A COMPUTER THAT WAS REMOVED",
            "Password for sudo · works only on a computer that was removed",
            "This computer can’t use it. It’s good only on a computer that was removed.",
        ]
    );
    assert_eq!(
        said(&Owner::Unnamed),
        [
            "ON ANOTHER COMPUTER",
            "Password for sudo · works only on another computer",
            "This computer can’t use it. It’s good on another computer alone.",
        ]
    );
}

/// Named computers stand in the order of their names, whatever order the
/// vault lists their ids in, and each removed one has a group of its own.
#[test]
fn the_groups_go_by_name_and_two_removed_computers_stay_apart() {
    let names: &[&str] = &["sudo"];
    let state = state(&listed(&[
        (STUDIO, &["sudo", "Admin"]),
        (LAPTOP, names),
        (GONE, names),
        (GONE_TOO, names),
    ]));
    let groups = state.there("", &whose);
    let shown: Vec<_> = groups
        .iter()
        .map(|group| (group.owner.heading(), group.computer))
        .collect();
    assert_eq!(
        shown,
        [
            ("ON LAPTOP".into(), LAPTOP),
            ("ON MAC STUDIO".into(), STUDIO),
            ("ON A COMPUTER THAT WAS REMOVED".into(), GONE),
            ("ON A COMPUTER THAT WAS REMOVED".into(), GONE_TOO),
        ]
    );
    let names: Vec<_> = groups[1].passwords.iter().map(|one| &one.name).collect();
    assert_eq!(names, ["Admin", "sudo"]);
}

#[test]
fn the_search_finds_them_by_name_by_computer_and_by_sudo() {
    let state = state(&listed(&[
        (STUDIO, &["maintenance"]),
        (LAPTOP, &["night-job"]),
        (GONE, &["old-one"]),
    ]));
    let found = |typed: &str| -> Vec<String> {
        state
            .there(typed, &whose)
            .iter()
            .flat_map(|group| &group.passwords)
            .map(|password| password.name.clone())
            .collect()
    };
    assert_eq!(found(" MAINT "), ["maintenance"]);
    assert_eq!(found("mac studio"), ["maintenance"]);
    assert_eq!(found("removed"), ["old-one"]);
    assert_eq!(found("sudo"), ["night-job", "maintenance", "old-one"]);
    assert_eq!(found("as root").len(), 3);
    assert!(found("nothing of this").is_empty());
}

#[test]
fn a_list_without_the_member_has_no_group() {
    for mut reply in recorded() {
        reply
            .as_object_mut()
            .unwrap()
            .remove("programs_elsewhere")
            .unwrap();
        let state = state(&reply);
        assert!(state.there("", &whose).is_empty());
        assert!(state.entry("sudo").is_some());
    }
}

/// A password kept on another computer alone, in a vault that was restored
/// here: its row says why it can't be used, and offers no other computers.
#[test]
fn an_own_password_of_another_computer_says_so_and_cannot_be_shared() {
    let [mut reply, _] = recorded();
    let row = &mut reply["secrets"][0];
    row.as_object_mut().unwrap().remove("sync");
    row["state"] = json!("corrupt");
    row["unusable_reason"] = json!("other_computer");
    row["this_computer_only"] = json!(true);
    let state = state(&reply);
    let entry = state.entry("sudo").unwrap();
    let line = state_line(entry, &|_| None).unwrap();
    assert_eq!(
        (line.words.as_str(), line.warns),
        (
            "This password belongs to another computer and can’t be used here. Delete it and store it again.",
            true
        )
    );
    assert_eq!(state.summary(entry, 0), None, "said once");
    assert!(state.may_delete());
    assert!(!crate::sign_ins::secrets::may_share(entry));
    let mut gate = Gate::settled(Instant::now());
    fn input(gate: &mut Gate) -> Input<'_> {
        Input {
            gate,
            press: Press::Direct,
            now: Instant::now(),
        }
    }
    assert!(
        state
            .set_this_computer_only(entry, false, true, input(&mut gate))
            .is_none()
    );
    assert!(state.delete_preview(entry, input(&mut gate)).is_some());
}

/// One name on two computers: each is found under its own computer only.
#[test]
fn a_password_is_found_by_its_computer_and_its_name_together() {
    let mut reply = listed(&[(STUDIO, &["sudo"]), (GONE, &["sudo"])]);
    reply["programs_elsewhere"][1]["secrets"][0]["targets"] = json!([{"user": "admin"}]);
    let state = state(&reply);
    let user = |computer: &str| {
        state.password(computer, "sudo").unwrap().targets[0]
            .user
            .clone()
    };
    assert_eq!((user(STUDIO), user(GONE)), ("root".into(), "admin".into()));
    assert!(state.password(LAPTOP, "sudo").is_none());
}
