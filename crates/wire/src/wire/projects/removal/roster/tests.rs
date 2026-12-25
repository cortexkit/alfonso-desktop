use serde_json::{Value, json};

use super::super::{Target, preview, selection};
use super::*;

const HERE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const PAIRED: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// Still a member of the hub, but no longer on the pairing roster.
const LEFT_PAIRING: &str = "cccccccccccccccccccccccccccccccc";
const REMOVED: &str = "dddddddddddddddddddddddddddddddd";

const CURRENT: &[u8] = include_bytes!("../../../../../../../fixtures/hub-members-v1/current.json");
const STALE: &[u8] = include_bytes!("../../../../../../../fixtures/hub-members-v1/stale.json");
const SHARING_OFF: &[u8] =
    include_bytes!("../../../../../../../fixtures/hub-members-v1/sharing-disabled.json");

fn plan(shared: bool, folders_on: &[&str]) -> Plan {
    let computers: Vec<_> = folders_on
        .iter()
        .map(|id| json!({"machine_id": id, "name": null, "folders": 1}))
        .collect();
    let body = json!({"result": {
        "project": {"project_id": "one", "name": "Atlas"},
        "shared": shared,
        "computers": computers,
        "effects": [{"code": "registration_removed"}, {"code": "folders_kept"}],
        "plan_digest": "a6".repeat(32),
    }});
    preview(
        &Target::Project("one".into()),
        Ok(serde_json::to_vec(&body).unwrap()),
    )
    .unwrap()
}

fn workspace_plan() -> Plan {
    let body = json!({"result": {
        "workspace": {"workspace_id": "space", "name": "Studio"},
        "shared": true,
        "computers": [],
        "projects": [],
        "projects_total": 0,
        "effects": [{"code": "workspace_removed"}],
        "plan_digest": "0f".repeat(32),
    }});
    preview(
        &Target::Workspace("space".into()),
        Ok(serde_json::to_vec(&body).unwrap()),
    )
    .unwrap()
}

fn current() -> Value {
    serde_json::from_slice(CURRENT).unwrap()
}

/// The recorded current reply, changed by `change` inside its envelope.
fn changed(change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut reply = current();
    change(&mut reply["result"]);
    serde_json::to_vec(&reply).unwrap()
}

fn shared(bytes: &[u8]) -> Result<Roster, Problem> {
    roster(&plan(true, &[HERE, PAIRED]), HERE, Some(bytes))
}

fn member(id: &str, on_roster: bool, removed: bool) -> Value {
    json!({"machine_id": id, "on_roster": on_roster, "removed": removed, "writer_episode": 0})
}

#[test]
fn the_members_read_is_hub_members_with_no_parameters_and_only_for_a_shared_project() {
    let request = members_read(&plan(true, &[HERE])).unwrap().unwrap();
    assert_eq!(request.op(), Op::HubMembers);
    assert_eq!(request.params(), &json!({}));
    assert_eq!(
        serde_json::from_slice::<Value>(&request.body()).unwrap(),
        json!({"method": "hub.members", "params": {}})
    );
    assert_eq!(members_read(&plan(false, &[HERE])), Ok(None));
    assert_eq!(members_read(&workspace_plan()), Err(Problem::NotProject));
}

#[test]
fn a_shared_project_reviews_every_current_member_even_one_off_the_pairing_roster() {
    // Two computers report folders, but the roster is every member not
    // removed: the member that left the pairing is reviewed too, and the
    // removed one is not.
    let roster = shared(CURRENT).unwrap();
    assert_eq!(roster.computers(), [HERE, PAIRED, LEFT_PAIRING]);
    assert_eq!(roster.this_computer(), HERE);
    let hub = roster.hub().unwrap();
    assert_eq!((hub.id(), hub.verified_through()), ("fixture-hub", 2));

    // Members with no folders for the project are reviewed all the same.
    for folders_on in [&[][..], &[HERE][..], &[LEFT_PAIRING][..]] {
        let same = super::roster(&plan(true, folders_on), HERE, Some(CURRENT));
        assert_eq!(same, Ok(roster.clone()), "{folders_on:?}");
    }

    let (_, queries) = selection::Reading::start("one", roster.computers()).unwrap();
    let asked: BTreeSet<_> = queries.iter().map(|q| q.computer().to_owned()).collect();
    assert_eq!(
        asked,
        BTreeSet::from([HERE, PAIRED, LEFT_PAIRING].map(String::from))
    );
}

#[test]
fn the_signing_keys_in_the_reply_are_not_kept() {
    let roster = shared(CURRENT).unwrap();
    let kept = format!("{roster:?}");
    for key in [
        "197f6b23e16c8532",
        "b600306cfa76723f",
        "4508a07aa941707f",
        "26f3cfc4e47f7036",
    ] {
        assert!(!kept.contains(key), "{kept}");
    }
}

#[test]
fn a_stale_or_hubless_reply_is_no_roster() {
    assert_eq!(shared(STALE), Err(Problem::Stale));
    assert_eq!(shared(SHARING_OFF), Err(Problem::NoHub));
    // Fresh again but otherwise as recorded stale: nobody is on the pairing
    // roster, and every member not removed is still reviewed.
    let caught_up = {
        let mut reply: Value = serde_json::from_slice(STALE).unwrap();
        reply["result"]["stale"] = json!(false);
        serde_json::to_vec(&reply).unwrap()
    };
    assert_eq!(
        shared(&caught_up).unwrap().computers(),
        [HERE, PAIRED, LEFT_PAIRING]
    );
}

#[test]
fn a_project_on_this_computer_alone_reviews_only_this_computer() {
    for folders_on in [&[][..], &[HERE][..]] {
        let roster = roster(&plan(false, folders_on), HERE, None).unwrap();
        assert_eq!(roster.computers(), [HERE]);
        assert_eq!(roster.this_computer(), HERE);
        assert_eq!(roster.hub(), None);
    }
    assert_eq!(
        roster(&plan(false, &[HERE]), HERE, Some(CURRENT)),
        Err(Problem::NotShared)
    );
    // Folders on another computer mean the plan isn't this computer's alone.
    assert_eq!(
        roster(&plan(false, &[PAIRED]), HERE, None),
        Err(Problem::UnknownFolderComputer)
    );
}

#[test]
fn a_shared_project_needs_the_members_and_a_workspace_has_no_roster() {
    assert_eq!(
        roster(&plan(true, &[HERE]), HERE, None),
        Err(Problem::NoMembers)
    );
    assert_eq!(
        roster(&workspace_plan(), HERE, Some(CURRENT)),
        Err(Problem::NotProject)
    );
    assert_eq!(
        roster(&workspace_plan(), HERE, None),
        Err(Problem::NotProject)
    );
}

#[test]
fn this_computer_must_be_named_alike_by_node_self_and_hub_members() {
    for unknown in [
        "",
        "A".repeat(32).as_str(),
        &HERE[1..],
        " aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ] {
        assert_eq!(
            roster(&plan(true, &[]), unknown, Some(CURRENT)),
            Err(Problem::NoThisComputer),
            "{unknown:?}"
        );
        assert_eq!(
            roster(&plan(false, &[]), unknown, None),
            Err(Problem::NoThisComputer),
            "{unknown:?}"
        );
    }
    // node.self names another member than the one hub.members speaks for.
    assert_eq!(
        roster(&plan(true, &[]), PAIRED, Some(CURRENT)),
        Err(Problem::DifferentComputer)
    );
    assert_eq!(
        shared(&changed(|r| r["this_machine_id"] = json!(PAIRED))),
        Err(Problem::DifferentComputer)
    );
    // This computer removed from the hub, or missing from its members.
    assert_eq!(
        shared(&changed(|r| r["members"][0]["removed"] = json!(true))),
        Err(Problem::NotAMember)
    );
    assert_eq!(
        shared(&changed(|r| {
            r["members"].as_array_mut().unwrap().remove(0);
        })),
        Err(Problem::NotAMember)
    );
    assert_eq!(
        roster(
            &plan(true, &[]),
            "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
            Some(&changed(
                |r| r["this_machine_id"] = json!("eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee")
            ))
        ),
        Err(Problem::NotAMember)
    );
}

#[test]
fn the_hub_and_its_verified_position_are_required() {
    for (hub, problem) in [
        (None, Problem::NoHub),
        (Some(json!(null)), Problem::NoHub),
        (Some(json!("")), Problem::NoHub),
        (Some(json!("  ")), Problem::NoHub),
        (Some(json!(7)), Problem::Unreadable),
    ] {
        let bytes = changed(|r| match hub {
            Some(hub) => r["installed_hub_id"] = hub,
            None => {
                r.as_object_mut().unwrap().remove("installed_hub_id");
            }
        });
        assert_eq!(shared(&bytes), Err(problem));
    }
    for (position, problem) in [
        (None, Problem::NoPosition),
        (Some(json!(null)), Problem::NoPosition),
        (Some(json!(-1)), Problem::Unreadable),
        (Some(json!("2")), Problem::Unreadable),
    ] {
        let bytes = changed(|r| match position {
            Some(position) => r["verified_through"] = position,
            None => {
                r.as_object_mut().unwrap().remove("verified_through");
            }
        });
        assert_eq!(shared(&bytes), Err(problem));
    }
}

#[test]
fn only_named_fields_can_establish_membership() {
    let active = current()["result"].clone();
    let positional = json!(["fixture-hub", active["members"], false, HERE, 2]);
    let cases = [
        serde_json::to_vec(&json!([active])).unwrap(),
        serde_json::to_vec(&json!({"result": positional})).unwrap(),
        changed(|r| r["members"][1] = json!([PAIRED, true, false, null, 0])),
        serde_json::to_vec(&json!({"result": active, "error": {"code": "refused"}})).unwrap(),
    ];
    let rejected = cases.map(|bytes| matches!(shared(&bytes), Err(Problem::Unreadable)));
    assert_eq!(
        rejected, [true; 4],
        "wrapper, result, member, error alongside success"
    );
    assert_eq!(
        shared(CURRENT).unwrap().computers(),
        [HERE, PAIRED, LEFT_PAIRING]
    );
}

#[test]
fn malformed_replies_lists_and_members_are_unreadable() {
    let unreadable: [&dyn Fn(&mut Value); 14] = [
        &|r| r["members"] = json!({"a": 1}),
        &|r| r["members"] = json!(null),
        &|r| {
            r.as_object_mut().unwrap().remove("members");
        },
        &|r| r["members"][1] = json!(PAIRED),
        &|r| r["members"][1]["machine_id"] = json!(7),
        &|r| {
            r["members"][1]
                .as_object_mut()
                .unwrap()
                .remove("machine_id");
        },
        &|r| r["members"][1]["on_roster"] = json!("true"),
        &|r| r["members"][1]["removed"] = json!(0),
        &|r| {
            r["members"][1].as_object_mut().unwrap().remove("removed");
        },
        &|r| {
            r["members"][1].as_object_mut().unwrap().remove("on_roster");
        },
        &|r| r["members"][1]["name"] = json!("Studio"),
        &|r| r["stale"] = json!("false"),
        &|r| {
            r.as_object_mut().unwrap().remove("stale");
        },
        &|r| {
            r.as_object_mut().unwrap().remove("this_machine_id");
        },
    ];
    for (i, change) in unreadable.iter().enumerate() {
        assert_eq!(shared(&changed(change)), Err(Problem::Unreadable), "{i}");
    }
    // The handler answers inside `{"result": …}`, so a bare reply did not
    // come from it.
    let bare = serde_json::to_vec(&current()["result"]).unwrap();
    assert_eq!(shared(&bare), Err(Problem::Unreadable));
    assert_eq!(shared(b"not json"), Err(Problem::Unreadable));
}

#[test]
fn member_ids_are_machine_ids_and_unique_even_among_removed_members() {
    for bad in [
        "",
        "C".repeat(32).as_str(),
        &LEFT_PAIRING[1..],
        "cccccccccccccccccccccccccccccccg",
    ] {
        assert_eq!(
            shared(&changed(|r| r["members"][2]["machine_id"] = json!(bad))),
            Err(Problem::InvalidMember),
            "{bad:?}"
        );
    }
    for again in [member(PAIRED, true, false), member(HERE, false, true)] {
        assert_eq!(
            shared(&changed(|r| r["members"]
                .as_array_mut()
                .unwrap()
                .push(again))),
            Err(Problem::DuplicateMember)
        );
    }
}

#[test]
fn a_folder_computer_outside_the_current_members_is_refused() {
    for stray in [REMOVED, "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"] {
        assert_eq!(
            roster(&plan(true, &[HERE, stray]), HERE, Some(CURRENT)),
            Err(Problem::UnknownFolderComputer),
            "{stray}"
        );
    }
}

#[test]
fn an_empty_or_too_long_membership_is_refused() {
    assert_eq!(
        shared(&changed(|r| r["members"] = json!([]))),
        Err(Problem::Empty)
    );
    assert_eq!(
        shared(&changed(|r| {
            for member in r["members"].as_array_mut().unwrap() {
                member["removed"] = json!(true);
            }
        })),
        Err(Problem::Empty)
    );

    // The limit is the longest roster a review can start with. Removed
    // members don't count towards it.
    let members = |count: usize| {
        changed(|r| {
            let mut members = vec![member(HERE, true, false), member(REMOVED, false, true)];
            members.extend((1..count).map(|i| member(&format!("{i:032x}"), i % 2 == 0, false)));
            r["members"] = json!(members);
        })
    };
    let full = roster(&plan(true, &[]), HERE, Some(&members(MAX_COMPUTERS))).unwrap();
    assert_eq!(full.computers().len(), MAX_COMPUTERS);
    assert!(selection::Reading::start("one", full.computers()).is_ok());
    assert_eq!(
        roster(&plan(true, &[]), HERE, Some(&members(MAX_COMPUTERS + 1))),
        Err(Problem::TooMany)
    );
    let mut longer = full.computers().to_vec();
    longer.push("f".repeat(32));
    assert!(matches!(
        selection::Reading::start("one", &longer),
        Err(selection::Problem::TooLarge)
    ));
}

/// Synthetic replies in the shape Entorhinal serves: `box_id` beside the
/// members of the recorded `fixtures/agent-sessions-v1/node-self.json`,
/// which predate it.
#[test]
fn node_self_names_this_computer_by_its_box_id_alone() {
    let reply = |node: Value| serde_json::to_vec(&json!({"result": node})).unwrap();
    let named = json!({
        "author": "1111111111111111", "display_name": "Desk", "sharing": "enabled", "box_id": HERE,
    });
    let here = this_computer(&reply(named.clone())).unwrap();
    assert_eq!(
        (here.id.as_str(), here.name.as_deref()),
        (HERE, Some("Desk"))
    );
    let mut unnamed = named.clone();
    unnamed["display_name"] = Value::Null;
    assert_eq!(this_computer(&reply(unnamed)).unwrap().name, None);

    let recorded: Vec<Value> = serde_json::from_slice(include_bytes!(
        "../../../../../../../fixtures/agent-sessions-v1/node-self.json"
    ))
    .unwrap();
    for sample in recorded {
        let body = serde_json::to_vec(&sample["reply"]).unwrap();
        assert!(
            this_computer(&body).err() == Some(Problem::NoThisComputer),
            "an author id is not a machine id"
        );
    }
    let mut short = named;
    short["box_id"] = json!("1111111111111111");
    assert!(this_computer(&reply(short)).is_err());
    assert!(this_computer(b"{}").is_err());
}
