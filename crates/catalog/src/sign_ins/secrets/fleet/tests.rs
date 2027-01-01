//! Every recorded `secret.list` case of the vault's fleet-mode samples, read
//! as the Secrets page reads it, and the revoke a copy's press sends.

use serde_json::Value;

use super::*;
use crate::gate::{Gate, Press};
use crate::sign_ins::secrets::Listing;
use crate::wire::secrets::Kind;

/// The vault's tagged samples, read from the copy in `fixtures/`.
const CASES: &str = fixture!("secrets-page-fleet-v1/cases.json");
const REMOVALS: &str = fixture!("secret-fleet-readers-v1/removals.json");
/// The samples' clock: the local grants' last uses are just before it.
const NOW: i64 = 1_766_000_000_000;
const TRAVEL: &str = "fed-computer:2222bbbb2222bbbb2222bbbb2222bbbb";

fn case(name: &str) -> Value {
    let cases: Value = serde_json::from_str(CASES).unwrap();
    cases[name]["desktop"]["reply"].clone()
}

fn listing(name: &str) -> Listing {
    secrets::decode_list(&serde_json::to_vec(&case(name)).unwrap()).unwrap()
}

fn state(list: Listing) -> State {
    let home: Value =
        serde_json::from_str(fixture!("secret-home-desktop-v1/home.confirm.json")).unwrap();
    let mut state = State::default();
    state.set_home(secrets::decode_home(
        &serde_json::to_vec(&home["reply"]).unwrap(),
    ));
    state.set_list(Ok(list));
    assert!(state.writable());
    state
}

fn press(state: &State, revoke: &Revoke, gate: &mut Gate) -> Option<Request> {
    state.revoke_fleet(
        revoke,
        NOW,
        Input {
            gate,
            press: Press::Direct,
            now: std::time::Instant::now(),
        },
    )
}

#[test]
fn a_row_says_only_what_is_special_about_a_permission() {
    let book = state(listing("fleet_own_grants"));
    let entry = book.entry("deploy-key").expect("the sample key");
    let said = |grant: &FleetGrant| listed_use(grant, &Place::Own, NOW);
    let mut grant = book.own_grants(entry).unwrap()[0].clone();
    grant.duration = "permanent".into();
    grant.expires_at_ms = None;
    grant.last_use_ms = None;
    grant.methods.clear();
    assert_eq!(said(&grant), "Not used yet");
    grant.methods = vec!["GET".into(), "HEAD".into()];
    assert_eq!(said(&grant), "GET, HEAD only · Not used yet");
}

#[test]
fn a_report_receipt_marks_only_that_permission_until_the_vault_list_replaces_it() {
    let records: Value = serde_json::from_str(fixture!("shown-grants-v1/routes.json")).unwrap();
    let read = |reply: &Value| secrets::decode_list(&serde_json::to_vec(reply).unwrap());
    let mut state = state(read(&records["desktop"]["list"]["desktop"]).unwrap());
    let visible = |state: &State| state.reports("", |_| Some("Studio"), |_| None).remove(0).2;
    let initial = visible(&state);
    assert_eq!(waiting_note(&initial), None);
    let reviewed = &initial[0].report;
    let mut superseded = reviewed.clone();
    superseded.grant.record_digest = Some("b".repeat(64));
    state.took_report_revoke(&superseded);
    assert_eq!(visible(&state), initial);

    state.took_report_revoke(reviewed);
    let pending = visible(&state);
    assert_eq!(pending[1..], initial[1..]);
    assert!(!pending[0].report.can_revoke);
    let (shown, spoken) = pending[0].removing_words(crate::clock::Zone::Utc).unwrap();
    assert_eq!(shown, "Revoked · Not confirmed yet");
    assert_eq!(spoken, "Revoked, not confirmed yet.");
    assert_eq!(
        waiting_note(&pending).as_deref(),
        Some("Until Studio confirms a revocation, access may still work there.")
    );
    let local = state.entry("deploy-key").unwrap();
    assert_eq!(state.own_grants(local).unwrap().len(), 0);

    let pages = &records["desktop_checked_revoke"];
    state.set_list(read(&pages["restarted_page"]));
    let (shown, spoken) = visible(&state)[0]
        .removing_words(crate::clock::Zone::Utc)
        .unwrap();
    assert_eq!(shown, "Revoked 14 Nov, 22:13 · Not confirmed yet");
    assert_eq!(spoken, "Revoked 14 Nov, 22:13, not confirmed yet.");
    state.set_list(read(&pages["confirmed_page"]));
    assert!(!state.has_reports());
    assert!(state.reports("", |_| Some("Studio"), |_| None).is_empty());
}

#[test]
fn a_forwarded_list_has_no_fleet_members_and_keeps_todays_words() {
    let list = listing("forwarded");
    assert_eq!(list.fleet, None);
    assert_eq!(list.secrets[0].fleet_grants, None);
    let state = state(list);
    assert!(!state.catching_up());
    let entry = state.entry("deploy-key").unwrap();
    assert_eq!(
        state.summary(entry, NOW).as_deref(),
        Some("A Fonso may use it")
    );
    assert_eq!(state.own_grants(entry), None);
    assert!(state.copies("deploy-key").is_empty());
}

#[test]
fn saved_login_permissions_name_submission_only_when_the_vault_reports_it() {
    let cases: Vec<Value> =
        serde_json::from_str(fixture!("secret-sign-in-release-v1/samples.json")).unwrap();
    assert_eq!(cases.len(), 4);
    let mut with_submit = 0;
    for example in cases {
        let rows = example["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|step| step.get("rows_of_the_login"))
            .unwrap();
        let submits = example["case"] != "older_permission_for_the_use_alone";
        with_submit += usize::from(submits);
        let mut reply = case("fleet_own_grants");
        let entry = &mut reply["result"]["secrets"][0];
        entry["kind"] = Value::from("site_login");
        entry["fleet_grants"] = rows.clone();
        reply["result"]["other_computers"] = serde_json::json!([{
            "computer": TRAVEL,
            "secrets": [{"name":"review-login", "fleet_grants": rows}]
        }]);
        let list = secrets::decode_list(&serde_json::to_vec(&reply).unwrap()).unwrap();
        let own = &list.secrets[0].fleet_grants.as_ref().unwrap()[0];
        let other = &list
            .fleet
            .as_ref()
            .unwrap()
            .other_computers
            .as_ref()
            .unwrap()[0];
        let copy = &other.secrets[0].fleet_grants[0];
        for (grant, place) in [
            (own, Place::Own),
            (
                copy,
                Place::Copy {
                    computer: TRAVEL.into(),
                },
            ),
        ] {
            assert_eq!(grant.sign_in, submits);
            let line = permission_line(grant, &place, NOW);
            assert_eq!(line.starts_with("Fill in and sign in · "), submits);
            assert!(line.ends_with(&timing(grant, &place, NOW)));
        }
    }
    assert_eq!(with_submit, 3);
}

#[test]
fn this_computers_fleet_grants_read_with_their_holders_and_times() {
    let list = listing("fleet_own_grants");
    let fleet = list.fleet.clone().unwrap();
    assert!(fleet.caught_up);
    assert_eq!(fleet.other_computers, None);
    let ssh = fleet.ssh_keys.unwrap();
    assert_eq!(ssh[0].credential_id, "signing:deploy-ssh");
    let ssh_grants = ssh[0].fleet_grants.as_ref().unwrap();
    assert_eq!(ssh_grants.len(), 1);
    assert_eq!(
        ssh_grants[0].local_use,
        Some(secrets::LocalUse {
            program: "ssh".into(),
            purpose: "ssh_sign".into(),
            target: secrets::LocalTarget::Ssh {
                user: "alice".into(),
                host: "127.0.0.1".into(),
                port: 22,
            },
        })
    );
    let entry = &list.secrets[0];
    assert!(entry.grants.is_empty() && entry.flow_grants.is_empty());
    assert!(
        entry
            .fleet_grants
            .iter()
            .flatten()
            .all(|grant| grant.local_use.is_none()),
        "an API key's grants have no local use"
    );
    let sudo = &list.secrets[1];
    assert_eq!(
        (sudo.name.as_str(), sudo.kind),
        ("root-sudo", Kind::LocalProgram)
    );
    let sudo_grant = &sudo.fleet_grants.as_ref().unwrap()[0];
    assert_eq!(
        sudo_grant.local_use,
        Some(secrets::LocalUse {
            program: "sudo".into(),
            purpose: "sudo_password".into(),
            target: secrets::LocalTarget::Sudo {
                user: "root".into()
            },
        })
    );
    assert_eq!(
        timing(sudo_grant, &Place::Own, NOW),
        "Once · Ends in 5 min · Not used yet",
        "no local-use words of its own: the secret's use line says it"
    );
    let state = state(list.clone());
    assert_eq!(
        state.summary(sudo, NOW).as_deref(),
        Some("A Fonso may use it")
    );
    let grants = state.own_grants(&list.secrets[0]).unwrap();
    assert_eq!(grants.len(), 6);
    let words: Vec<(String, String)> = grants
        .iter()
        .map(|grant| (holder(grant, None), timing(grant, &Place::Own, NOW)))
        .collect();
    assert_eq!(
        words,
        [
            ("A Fonso", "Until you revoke it · Not used yet"),
            ("A Fonso", "Once · Ends in 5 min · Not used yet"),
            ("A Fonso", "For a day · Ends in 1 hour · Last used just now"),
            (
                "A Fonso and its workers",
                "Until you revoke it · Not used yet"
            ),
            ("A Fonso", "For an hour · Ends in 30 min · Not used yet"),
            (
                "The automation nightly-deploy may use it",
                "Version 3 · GET, POST only · Last used 2 min ago"
            ),
        ]
        .map(|(who, when)| (who.to_owned(), when.to_owned()))
    );
    assert!(grants.iter().all(|grant| own_state(grant.state).is_none()));
    assert_eq!(
        state.summary(&list.secrets[0], NOW).as_deref(),
        Some("5 may use it")
    );
    assert!(grants.iter().all(|grant| revocable(grant, NOW)));
}

#[test]
fn held_and_removed_grants_say_so_and_count_as_not_serving() {
    let mut reply = case("fleet_own_grants");
    let grants = &mut reply["result"]["secrets"][0]["fleet_grants"];
    for (i, grant) in grants.as_array_mut().unwrap().iter_mut().enumerate() {
        grant["state"] = Value::from(if i % 2 == 0 { "held" } else { "removed" });
    }
    let state = state(secrets::decode_list(&serde_json::to_vec(&reply).unwrap()).unwrap());
    let entry = state.entry("deploy-key").unwrap();
    let grants = state.own_grants(entry).unwrap();
    assert_eq!(own_state(grants[0].state), Some("Not active yet"));
    assert_eq!(own_state(grants[1].state), Some("Removing…"));
    assert!(revocable(&grants[0], NOW) && !revocable(&grants[1], NOW));
    assert_eq!(
        state.summary(entry, NOW).as_deref(),
        Some("No active Fonso permissions listed for this computer."),
        "pending and removed permissions must not be counted as active"
    );
}

#[test]
fn copies_say_what_their_computer_reported() {
    for (name, grant, state_words, reported) in [
        (
            "copy_live",
            "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a",
            "Allowed on Travel",
            true,
        ),
        (
            "copy_unconfirmed",
            "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b",
            "Not confirmed by Travel",
            false,
        ),
        (
            "copy_removed",
            "0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c",
            "Removed on Travel",
            false,
        ),
    ] {
        let state = state(listing(name));
        let copies = state.copies("deploy-key");
        let [(computer, copy)] = copies.as_slice() else {
            panic!("{name}: one copy, got {copies:?}");
        };
        assert_eq!(*computer, TRAVEL);
        assert_eq!(copy.reported(), reported, "{name}");
        assert_eq!(copy.fleet_grants[0].grant_id, grant);
        assert_eq!(
            copy_state(copy.fleet_grants[0].state, false, Some("Travel")),
            state_words
        );
        assert_eq!(
            revocable(&copy.fleet_grants[0], NOW),
            name != "copy_removed",
            "{name}"
        );
        assert!(state.elsewhere("").is_empty());
        // The vault sends no last use of a key on another computer.
        assert_eq!(copy.fleet_grants[0].last_use_ms, None);
        let there = Place::Copy {
            computer: TRAVEL.into(),
        };
        let words = timing(&copy.fleet_grants[0], &there, NOW);
        assert!(!words.is_empty() && !words.contains("sed"), "{words}");
        assert_eq!(
            timing(&copy.fleet_grants[0], &Place::Own, NOW),
            format!("{words} · Not used yet")
        );
    }
    assert_eq!(
        copy_state(GrantState::Held, false, None),
        "Not active yet on a computer that isn’t paired here"
    );
    assert_eq!(computer_heading(None), UNPAIRED);
}

#[test]
fn two_versions_of_one_grant_are_two_rows() {
    let state = state(listing("two_digests"));
    let copies = state.copies("deploy-key");
    let grants = &copies[0].1.fleet_grants;
    assert_eq!(grants.len(), 2);
    assert_eq!(grants[0].grant_id, grants[1].grant_id);
    assert_ne!(grants[0].record_digest, grants[1].record_digest);
    assert_eq!(
        [grants[0].state, grants[1].state].map(|state| copy_state(state, false, Some("Travel"))),
        ["Not confirmed by Travel", "Not active yet on Travel"]
    );
    assert!(
        copies[0].1.reported(),
        "the copy says it is that computer's own"
    );
}

#[test]
fn a_secret_only_on_other_computers_is_listed_by_its_name_alone() {
    let state = state(listing("copy_secret_missing_here"));
    assert_eq!(state.elsewhere(""), ["studio-only-key"]);
    assert_eq!(state.elsewhere("STUDIO"), ["studio-only-key"]);
    assert!(state.elsewhere("deploy").is_empty());
    let copies = state.copies("studio-only-key");
    assert_eq!(copies[0].0, "fed-computer:3333cccc3333cccc3333cccc3333cccc");
    assert_eq!(state.copies("deploy-key").len(), 1);
}

#[test]
fn while_catching_up_no_permission_is_listed_or_summed_up() {
    let state = state(listing("catch_up_incomplete"));
    assert!(state.catching_up());
    let entry = state.entry("deploy-key").unwrap();
    assert_eq!(state.own_grants(entry), None);
    assert_eq!(state.summary(entry, NOW), None);
    // Copies a vault listed anyway stay hidden until it has caught up.
    let mut reply = case("copy_live");
    reply["result"]["catch_up"]["complete"] = Value::Bool(false);
    let state = self::state(secrets::decode_list(&serde_json::to_vec(&reply).unwrap()).unwrap());
    assert!(state.copies("deploy-key").is_empty());
}

#[test]
fn a_reserved_mode_and_unreadable_rows_fail_closed() {
    let mut reply = case("copy_live");
    reply["result"]["mode"] = Value::from("sharded");
    assert_eq!(
        secrets::decode_list(&serde_json::to_vec(&reply).unwrap()),
        Err(secrets::Failure::Unreadable)
    );
    // A grant in a state this app doesn't know is left out; its neighbour
    // and the secrets stay.
    let mut reply = case("two_digests");
    reply["result"]["other_computers"][0]["secrets"][0]["fleet_grants"][0]["state"] =
        Value::from("paused");
    let list = secrets::decode_list(&serde_json::to_vec(&reply).unwrap()).unwrap();
    let computers = list.fleet.unwrap().other_computers.unwrap();
    assert_eq!(computers[0].secrets[0].fleet_grants.len(), 1);
    assert_eq!(list.secrets.len(), 1);
    // A local use in a shape this app can't read costs nothing but itself.
    let mut reply = case("fleet_own_grants");
    reply["result"]["secrets"][1]["fleet_grants"][0]["local_use"]["target"] = Value::from("root");
    let list = secrets::decode_list(&serde_json::to_vec(&reply).unwrap()).unwrap();
    let grants = list.secrets[1].fleet_grants.as_ref().unwrap();
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].local_use, None);
}

#[test]
fn a_copys_revoke_is_the_recorded_request_once_the_gate_allows_it() {
    let removals: Value = serde_json::from_str(REMOVALS).unwrap();
    let recorded = removals
        .as_array()
        .unwrap()
        .iter()
        .find(|vault| vault["vault"] == "fleet-not-home")
        .and_then(|vault| {
            vault["calls"]
                .as_array()?
                .iter()
                .find(|call| call["call"] == "admin.secret_revoke_grant")
        })
        .map(|call| call["steps"][0].clone())
        .expect("the recorded Desktop revoke");
    // The copy, listed with the recorded revoke's grant id and still
    // waiting on its computer's report.
    let mut reply = case("copy_unconfirmed");
    let grant_id = recorded["params"]["grant_id"].as_str().unwrap();
    reply["result"]["other_computers"][0]["secrets"][0]["fleet_grants"][0]["grant_id"] =
        Value::from(grant_id);
    let state = state(secrets::decode_list(&serde_json::to_vec(&reply).unwrap()).unwrap());
    let grant = state.copies("deploy-key")[0].1.fleet_grants[0].clone();
    let revoke = Revoke {
        name: "deploy-key".into(),
        place: Place::Copy {
            computer: TRAVEL.into(),
        },
        grant,
    };
    let mut gate = Gate::settled(std::time::Instant::now());
    let (_, _, body) = press(&state, &revoke, &mut gate).expect("the press sends the revoke");
    let expected = serde_json::to_vec(&serde_json::json!({
        "method": recorded["method"],
        "params": recorded["params"],
    }))
    .unwrap();
    assert_eq!(
        String::from_utf8(body).unwrap(),
        String::from_utf8(expected).unwrap()
    );

    // The same grant said to sit on another computer, or a grant the list
    // no longer shows, sends nothing.
    let elsewhere = Revoke {
        place: Place::Copy {
            computer: "fed-computer:3333cccc3333cccc3333cccc3333cccc".into(),
        },
        ..revoke.clone()
    };
    assert!(press(&state, &elsewhere, &mut gate).is_none());
    let own = Revoke {
        place: Place::Own,
        ..revoke.clone()
    };
    assert!(press(&state, &own, &mut gate).is_none());
    // A copy that is gone can't be revoked again.
    let removed = self::state(listing("copy_removed"));
    let grant = removed.copies("deploy-key")[0].1.fleet_grants[0].clone();
    assert!(
        press(
            &removed,
            &Revoke {
                grant,
                ..revoke.clone()
            },
            &mut gate
        )
        .is_none()
    );
}

/// A copy the vault marks `removing: true` says "Removing…" in place of the
/// state its computer still reports, and offers no second revoke — even
/// though nobody in this window pressed Revoke.
#[test]
fn a_copy_marked_removing_by_the_vault_says_removing_and_refuses_a_second_revoke() {
    let state = state(listing("copy_removal_pending"));
    let grant = state.copies("deploy-key")[0].1.fleet_grants[0].clone();
    assert_eq!(grant.state, GrantState::Live);
    assert!(grant.removing);
    assert!(state.is_removing(TRAVEL, &grant));
    assert!(!revocable(&grant, NOW));
    assert_eq!(
        copy_state(
            grant.state,
            state.is_removing(TRAVEL, &grant),
            Some("Travel")
        ),
        REMOVING
    );
    let revoke = Revoke {
        name: "deploy-key".into(),
        place: Place::Copy {
            computer: TRAVEL.into(),
        },
        grant: grant.clone(),
    };
    let mut gate = Gate::settled(std::time::Instant::now());
    assert!(press(&state, &revoke, &mut gate).is_none());

    for state in [GrantState::Live, GrantState::Held, GrantState::Unconfirmed] {
        assert_eq!(copy_state(state, true, Some("Travel")), REMOVING);
    }
    assert_eq!(
        copy_state(GrantState::Removed, true, Some("Travel")),
        "Removed on Travel"
    );

    // Once its computer reports it gone, `state` is `removed`, `removing` is
    // absent and the row says removed.
    let removed = self::state(listing("copy_removed"));
    let gone = removed.copies("deploy-key")[0].1.fleet_grants[0].clone();
    assert!(!gone.removing);
    assert!(!removed.is_removing(TRAVEL, &gone));
    assert_eq!(
        copy_state(
            gone.state,
            removed.is_removing(TRAVEL, &gone),
            Some("Travel")
        ),
        "Removed on Travel"
    );
}

/// The vault lists a revoked copy as it was until its computer has reported it
/// gone. When a vault lists it without `removing`, a revoke this app sent still
/// keeps the page saying so all that time and offering no second Revoke.
#[test]
fn a_revoke_this_app_sent_is_removing_until_the_computer_reports_it_gone() {
    let pending_without_mark = |state: &mut State| {
        let mut reply = case("copy_removal_pending");
        reply["result"]["other_computers"][0]["secrets"][0]["fleet_grants"][0]
            .as_object_mut()
            .unwrap()
            .remove("removing");
        state.set_list(Ok(secrets::decode_list(
            &serde_json::to_vec(&reply).unwrap(),
        )
        .unwrap()));
    };

    let mut state = state(listing("copy_removal_pending"));
    pending_without_mark(&mut state);
    let grant = state.copies("deploy-key")[0].1.fleet_grants[0].clone();
    assert_eq!(grant.state, GrantState::Live);
    assert!(!grant.removing);
    let revoke = Revoke {
        name: "deploy-key".into(),
        place: Place::Copy {
            computer: TRAVEL.into(),
        },
        grant: grant.clone(),
    };
    let mut gate = Gate::settled(std::time::Instant::now());
    assert!(!state.is_removing(TRAVEL, &grant));
    assert!(press(&state, &revoke, &mut gate).is_some());

    state.took_revoke(&revoke);
    // Read again, the vault goes on listing it without `removing`.
    pending_without_mark(&mut state);
    let listed = state.copies("deploy-key")[0].1.fleet_grants[0].clone();
    assert!(state.is_removing(TRAVEL, &listed));
    assert!(!listed.removing);
    assert!(press(&state, &revoke, &mut gate).is_none());
    assert_eq!(
        copy_state(
            listed.state,
            state.is_removing(TRAVEL, &listed),
            Some("Travel")
        ),
        REMOVING
    );
    // While this computer catches up, no copy is listed, and that says nothing.
    state.set_list(Ok(listing("catch_up_incomplete")));
    pending_without_mark(&mut state);
    assert!(state.is_removing(TRAVEL, &grant));

    state.set_list(Ok(listing("copy_removed")));
    let gone = state.copies("deploy-key")[0].1.fleet_grants[0].clone();
    assert!(!state.is_removing(TRAVEL, &gone));
    assert_eq!(
        copy_state(gone.state, state.is_removing(TRAVEL, &gone), Some("Travel")),
        "Removed on Travel"
    );
    // A vault that marks it and then doesn't any more had the removal
    // refused: it may be started again.
    state.took_revoke(&revoke);
    state.set_list(Ok(listing("copy_removal_pending")));
    assert!(state.is_removing(TRAVEL, &grant));
    pending_without_mark(&mut state);
    assert!(!state.is_removing(TRAVEL, &grant));
    assert!(
        press(
            &state,
            &revoke,
            &mut Gate::settled(std::time::Instant::now())
        )
        .is_some()
    );
    // Allowed anew under the same id, it is a grant like any other.
    pending_without_mark(&mut state);
    assert!(!state.is_removing(TRAVEL, &grant));
}

/// Every case in the pinned set replays: each `secret.list` reply on both the
/// desktop and the phone route through the list reader, and the recorded
/// revoke reply through the revoke reader. Only `copy_removal_pending` lists
/// a grant being removed. (`grant_states` is a member-to-member federation
/// route, which this app doesn't call or read.)
#[test]
fn every_case_in_the_pinned_set_replays() {
    let cases: Value = serde_json::from_str(CASES).unwrap();
    let map = cases.as_object().unwrap();
    let mut list_cases = 0;
    for (name, case) in map {
        if case["desktop"]["request"]["method"] == "secret.list" {
            list_cases += 1;
            let desktop =
                secrets::decode_list(&serde_json::to_vec(&case["desktop"]["reply"]).unwrap())
                    .unwrap();
            let phone = secrets::decode_list(&serde_json::to_vec(&case["phone"]["reply"]).unwrap())
                .unwrap();
            assert_eq!(desktop, phone, "{name}: desktop and phone replies");
            let removing_ids: Vec<&str> = desktop
                .fleet
                .as_ref()
                .and_then(|fleet| fleet.other_computers.as_ref())
                .into_iter()
                .flatten()
                .flat_map(|computer| &computer.secrets)
                .flat_map(|copy| &copy.fleet_grants)
                .filter(|grant| grant.removing)
                .map(|grant| grant.grant_id.as_str())
                .collect();
            if name == "copy_removal_pending" {
                assert_eq!(removing_ids, ["0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c"], "{name}");
            } else {
                assert!(removing_ids.is_empty(), "{name}: {removing_ids:?}");
            }
            assert!(
                desktop
                    .secrets
                    .iter()
                    .flat_map(|entry| entry.fleet_grants.iter().flatten())
                    .all(|grant| !grant.removing),
                "{name}: no own grant is marked removing"
            );
        }
    }
    assert_eq!(list_cases, 9, "every secret.list case was replayed");

    let revoke = &map["copy_removed_revoke"]["phone"]["reply"];
    assert_eq!(
        secrets::decode_revoke(&serde_json::to_vec(revoke).unwrap()),
        Ok(secrets::Revoked::Now)
    );
}
