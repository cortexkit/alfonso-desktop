use super::{Permissions, Restored, inventory};
use serde_json::Value;

fn sample(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn notice(list: &Permissions) -> Option<Restored> {
    list.inventory.as_ref().unwrap().restored
}

#[test]
fn a_restore_and_its_acknowledgement_change_the_list_even_with_the_same_grants() {
    let local = sample(fixture!(
        "permissions-went-back-v1-pretag/list-local-desktop.json"
    ));
    let unchanged = sample(fixture!("permissions-went-back-v1-pretag/unchanged.json"));
    let older = sample(fixture!("permissions-went-back-v1-pretag/seen-again.json"));
    let seen = sample(fixture!("permissions-went-back-v1-pretag/seen.json"));
    let after = sample(fixture!(
        "permissions-went-back-v1-pretag/list-after-seen.json"
    ));
    let mut list = Permissions::default();
    assert!(list.apply_read(inventory(&local["reply"])));
    let expected = Restored {
        to_ms: 1_797_796_800_000,
        noticed_at_ms: 1_798_059_600_000,
    };
    assert_eq!(notice(&list), Some(expected));
    assert_eq!(
        list.begin_read().unwrap(),
        unchanged["request"]["since_version"]
    );
    assert!(!list.apply_read(inventory(&unchanged["reply"])));
    assert_eq!(notice(&list), Some(expected));
    let _ = list.apply_read(inventory(&older["still_open_after_older"]["reply"]));
    assert_eq!(notice(&list), Some(expected));
    assert_eq!(seen["request"]["noticed_at_ms"], expected.noticed_at_ms);
    assert_eq!(seen["request"], expected.seen_params());
    assert_eq!(local["reply"]["modules"], after["reply"]["modules"]);
    assert!(list.apply_read(inventory(&after["reply"])));
    assert_eq!(notice(&list), None);
}

#[test]
fn two_restores_keep_the_earliest_date_but_not_the_old_acknowledgement() {
    let two = sample(fixture!(
        "permissions-went-back-v1-pretag/two-restores.json"
    ));
    let mut list = Permissions::default();
    assert!(list.apply_read(inventory(&two["first_notice"]["reply"])));
    let first = notice(&list).unwrap();
    let mut second = two["after_second_restore"]["reply"].clone();
    assert!(list.apply_read(inventory(&second)));
    let next = notice(&list).unwrap();
    assert_eq!(first.to_ms, next.to_ms);
    assert_ne!(first.noticed_at_ms, next.noticed_at_ms);
    second["went_back"]["noticed_at_ms"] = (-1).into();
    assert!(inventory(&second).is_err());
    list.apply_read(inventory(&second));
    assert_eq!(notice(&list), Some(next));
}
