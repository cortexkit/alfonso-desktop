use super::*;
use serde_json::{Value, json};
use std::time::Instant;

const SINCE: i64 = 10_000_000;
const STARTING: &str = "studio is still starting, so some of its permissions may be missing here.";
const LATE: &str =
    "studio hasn’t started everything yet, so some of its permissions may be missing here.";

fn vectors() -> Value {
    serde_json::from_str(fixture!("permissions-catalog-state-v1/cases.json")).unwrap()
}

fn read(held: &mut Permissions, reply: &Value) {
    held.apply_read_at(permissions::inventory(reply), Instant::now(), SINCE);
}

fn shown(names: &ModuleNames) -> Shown<'_> {
    Shown {
        computer: Some("studio"),
        ..everyone(names)
    }
}

#[test]
fn permissions_wait_for_the_whole_catalog_before_calling_an_empty_list_empty() {
    let vectors = vectors();
    for (case, rows) in [
        ("no-module-local-desktop", "0"),
        ("one-module-local-desktop", "1"),
    ] {
        let mut held = Permissions::default();
        read(&mut held, &vectors["cases"][case][0]["reply"]);
        assert_eq!(count_for(&held, "agent-alf"), None);
        let names = ModuleNames::default();
        let model = Model::sample(SINCE);
        for (now, line) in [(SINCE + 299_999, STARTING), (SINCE + 300_000, LATE)] {
            let View::List(list) =
                view(&held, &model, shown(&names), Workers::default(), None, now)
            else {
                panic!("a list")
            };
            assert!(list.catalog_incomplete);
            assert!(list.empty.is_none());
            assert_eq!(list.count, rows);
            assert_eq!(list.missing, [line]);
        }
        read(&mut held, &json!({"version": "complete", "modules": []}));
        assert_eq!(count_for(&held, "agent-alf"), Some(0));
        let View::List(list) = view(
            &held,
            &model,
            shown(&names),
            Workers::default(),
            None,
            SINCE,
        ) else {
            panic!("a list")
        };
        assert!(list.empty.is_some());
        assert!(list.missing.is_empty());
    }
}

#[test]
fn permissions_name_a_starting_paired_computer_once_even_in_fonso_details() {
    use elsewhere::{Here, Reach, There};
    let mut local = Permissions::default();
    read(&mut local, &json!({"version": "local", "modules": []}));
    let mut remote = Permissions::default();
    let vectors = vectors();
    read(
        &mut remote,
        &vectors["cases"]["no-module-paired-desktop"][0]["reply"],
    );
    let removals = Removals::default();
    let one = There {
        machine: "box",
        name: "studio",
        reach: Reach::Ready,
        held: &remote,
        removals: &removals,
        read_at: Some(SINCE),
    };
    let names = ModuleNames::default();
    let model = Model::sample(SINCE);
    let here = Here {
        held: &local,
        removals: &removals,
        machine: None,
        everywhere: None,
    };
    let combined = elsewhere::view(
        &here,
        std::slice::from_ref(&one),
        &model,
        everyone(&names),
        Workers::default(),
        None,
        SINCE,
    );
    let details = elsewhere::view_on(
        &one,
        None,
        None,
        &model,
        Shown {
            alfonso: Some("agent-alf"),
            ..everyone(&names)
        },
        Workers::default(),
        SINCE,
    );
    for result in [combined, details] {
        let View::List(list) = result else {
            panic!("a list")
        };
        assert!(list.catalog_incomplete);
        assert!(list.empty.is_none());
        assert_eq!(list.missing, [STARTING]);
    }
}

#[test]
fn permissions_keep_an_omitted_row_read_only_without_settling_its_revoke() {
    let vectors = vectors();
    let steps = &vectors["cases"]["one-module-local-desktop"];
    let mut held = Permissions::default();
    read(&mut held, &steps[3]["reply"]);
    let row = held
        .inventory
        .as_ref()
        .unwrap()
        .grants
        .iter()
        .find(|row| row.module == "plexus")
        .unwrap()
        .clone();
    held.revoked(&row, Revoke::Unknown, None);
    read(&mut held, &steps[0]["reply"]);
    assert!(!held.settle_lost());
    assert_eq!(held.revoke_of(&row), Some(&Revoke::Unknown));
    assert!(!permissions::revocable(&held, &row));
    let names = ModuleNames::default();
    let model = Model::sample(SINCE);
    let View::List(list) = view(
        &held,
        &model,
        shown(&names),
        Workers::default(),
        None,
        SINCE,
    ) else {
        panic!("a list")
    };
    let kept = list
        .given
        .iter()
        .flat_map(|group| &group.rows)
        .find(|card| card.subject.contains("Hire helpers"))
        .unwrap();
    assert!(kept.unchecked.is_some());
    assert!(kept.revoke.is_none());
    let since = held.begin_read().unwrap();
    read(&mut held, &json!({"version": since, "unchanged": true}));
    assert!(
        !held
            .inventory
            .as_ref()
            .unwrap()
            .shown()
            .any(|grant| grant == &row)
    );
    assert!(held.revoke_of(&row).is_none());
}
