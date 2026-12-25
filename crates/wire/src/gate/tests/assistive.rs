//! A press that isn't the person's own pointer or keyboard passes only for
//! what the computer has just confirmed.

use super::*;

fn press(gate: &mut Gate, operation: &Operation, now: Instant) -> Result<(), Refusal> {
    gate.press(operation, Press::Assistive, now)
}

#[test]
fn an_unconfirmed_assistive_press_is_noted_once_and_changes_nothing() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    assert_eq!(
        press(&mut gate, &answer("Yes"), now),
        Err(Refusal::Unconfirmed)
    );
    assert!(!gate.authorized(&answer("Yes"), now));
    assert!(gate.wants_confirmation());
    assert_eq!(gate.take_unconfirmed(), [answer("Yes")]);
    assert_eq!(gate.take_unconfirmed(), []);
    // The person's own press goes through, and nothing is left to ask.
    let _ = press(&mut gate, &answer("Yes"), now);
    assert_eq!(gate.press(&answer("Yes"), Press::Direct, now), Ok(()));
    assert!(!gate.wants_confirmation());
}

/// Presses that don't count at all ask nothing: a second click, or any
/// press in a window that hasn't settled or that a script drives.
#[test]
fn a_press_that_does_not_count_asks_nothing() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let _ = gate.press(&answer("Yes"), Press::Refused, now);
    assert!(!gate.wants_confirmation());
    gate.look_only();
    assert_eq!(
        press(&mut gate, &answer("Yes"), now),
        Err(Refusal::NotAPress)
    );
    assert!(!gate.wants_confirmation());
    let mut gate = Gate::just_activated(now);
    assert_eq!(press(&mut gate, &answer("Yes"), now), Err(Refusal::TooSoon));
    assert!(!gate.wants_confirmation());
}

#[test]
fn a_confirmation_is_for_one_operation_and_ten_seconds() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    gate.confirm_assistive(vec![answer("Yes")], now);
    assert!(gate.confirms(&answer("Yes"), now));
    assert!(!gate.confirms(&answer("No"), now));
    // Another operation doesn't pass, and ends it.
    assert_eq!(
        press(&mut gate, &answer("No"), now),
        Err(Refusal::Unconfirmed)
    );
    assert_eq!(
        press(&mut gate, &answer("Yes"), now),
        Err(Refusal::Unconfirmed)
    );
    // So does the person's own press on another control.
    gate.confirm_assistive(vec![answer("Yes")], now);
    assert_eq!(gate.press(&answer("No"), Press::Direct, now), Ok(()));
    assert!(!gate.holds_confirmation());

    gate.confirm_assistive(vec![answer("Yes")], now);
    assert_eq!(press(&mut gate, &answer("Yes"), now + EXPIRY), Ok(()));
    gate.confirm_assistive(vec![answer("Yes")], now);
    assert_eq!(
        press(
            &mut gate,
            &answer("Yes"),
            now + EXPIRY + Duration::from_millis(1)
        ),
        Err(Refusal::Unconfirmed)
    );
}

#[test]
fn a_confirmation_ends_with_the_window_it_was_for() {
    let start = Instant::now();
    let now = start + DWELL * 2;
    let changes: [fn(&mut Gate, Instant); 6] = [
        |gate, now| gate.set_active(1, false, now),
        |gate, now| gate.moved(1, now),
        |gate, _| gate.unsettle(),
        |gate, _| gate.drop_unused(),
        |gate, _| gate.drop_confirmation(),
        |gate, _| gate.look_only(),
    ];
    for (at, change) in changes.into_iter().enumerate() {
        let mut gate = Gate::default();
        gate.set_active(1, true, start);
        gate.confirm_assistive(vec![answer("Yes")], now);
        assert!(gate.holds_confirmation());
        change(&mut gate, now);
        assert!(!gate.holds_confirmation(), "change {at}");
    }
}

/// One press that makes several operations is asked about once, as a whole,
/// and passes only for exactly that list.
#[test]
fn a_press_with_several_operations_is_confirmed_as_a_list() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let list = [answer("one"), answer("two")];
    assert_eq!(
        gate.check_all(&list, Press::Assistive, now),
        Err(Refusal::Unconfirmed)
    );
    assert_eq!(gate.take_unconfirmed(), list);
    assert_eq!(gate.check_all(&list, Press::Direct, now), Ok(()));

    gate.confirm_assistive(list.to_vec(), now);
    let longer = [answer("one"), answer("two"), answer("three")];
    assert_eq!(
        gate.check_all(&longer, Press::Assistive, now),
        Err(Refusal::Unconfirmed),
        "the list changed"
    );
    assert_eq!(gate.take_unconfirmed(), longer);

    // One of the list alone isn't what was confirmed.
    gate.confirm_assistive(list.to_vec(), now);
    assert_eq!(
        press(&mut gate, &answer("one"), now),
        Err(Refusal::Unconfirmed)
    );

    gate.confirm_assistive(list.to_vec(), now);
    assert_eq!(gate.check_all(&list, Press::Assistive, now), Ok(()));
    for operation in &list {
        assert_eq!(press(&mut gate, operation, now), Ok(()));
    }
    assert!(!gate.holds_confirmation());
    assert_eq!(
        press(&mut gate, &answer("one"), now),
        Err(Refusal::Unconfirmed)
    );
}

/// The key a request gets anew at each press is no part of the change the
/// person confirmed. Everything else in the request is.
#[test]
fn a_new_request_key_is_the_same_change() {
    let now = Instant::now();
    let rename = |name: &str, key: &str| Operation {
        kind: "register",
        target: "pj-one".into(),
        choice: format!(
            "{{\"method\":\"register\",\"params\":{{\"name\":\"{name}\",\"requestKey\":\"{key}\"}}}}\nthen"
        ),
    };
    let mut gate = Gate::settled(now);
    gate.confirm_assistive(vec![rename("Plain", "a")], now);
    assert_eq!(press(&mut gate, &rename("Plain", "b"), now), Ok(()));
    gate.confirm_assistive(vec![rename("Plain", "a")], now);
    assert_eq!(
        press(&mut gate, &rename("Other", "b"), now),
        Err(Refusal::Unconfirmed)
    );
}

#[test]
fn a_press_that_opens_the_picker_is_confirmed_too() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let open =
        |gate: &mut Gate| gate.authorize_pick("folder.set", "one".into(), Press::Assistive, now);
    assert_eq!(open(&mut gate), Err(Refusal::Unconfirmed));
    let asked = gate.take_unconfirmed();
    assert_eq!(asked[0].choice, PICKED_LATER);
    gate.confirm_assistive(asked, now);
    let token = open(&mut gate).unwrap();
    let picked = Operation {
        kind: "folder.set",
        target: "one".into(),
        choice: "/work".into(),
    };
    assert_eq!(gate.consume_pick(token, &picked, now), Ok(()));
}

/// Starting the service is unasked only while the app has no connection to
/// ask through, as it stands at the press.
#[test]
fn starting_the_service_is_unasked_only_without_a_connection() {
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let start = crate::stack::start_operation();
    assert_eq!(press(&mut gate, &start, now), Err(Refusal::Unconfirmed));
    gate.set_connected(false);
    assert_eq!(press(&mut gate, &start, now), Ok(()));
    assert_eq!(
        press(&mut gate, &answer("Yes"), now),
        Err(Refusal::Unconfirmed),
        "any other change still asks"
    );
    gate.set_connected(true);
    assert_eq!(press(&mut gate, &start, now), Err(Refusal::Unconfirmed));
}
