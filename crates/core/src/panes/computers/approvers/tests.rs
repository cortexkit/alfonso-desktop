use super::*;
use crate::approval_registration::LocalState;
use crate::panes::approval_key::{self as words, Here, KeyState, RowAction, System, Tone};

const EPOCH: u64 = 4;
const JUNIPER: &str = "c8f193e678e762f9c4b28fc9e11a6e43d5cd792d2e1e376e56b80a76f22744ac";
const UNNAMED: &str = "77e8e22a3b5b0bd98c423dc4660dd188457c7003434e186ab7056ebdc0cc1b9b";
const OWN: &str = "d4d5a15e3311097ca196aac44f08fd16fc8bb621aae34e95c45d3f81647784c6";

fn own_list(status: &str, revision: &str) -> ApproverList {
    let mut list = reply(fixture!("approver-list-v1/two-devices.json"));
    list.keys
        .iter_mut()
        .find(|row| row.id == OWN)
        .unwrap()
        .state = status.into();
    list.revision = revision.into();
    list
}

fn here(state: LocalState) -> Here<'static> {
    Here {
        state,
        system: System::Mac,
        key: KeyState::Found {
            password_only: false,
        },
        note: None,
        typed: None,
        registered: true,
        vault: false,
    }
}

#[test]
fn own_approver_uses_only_this_copys_registered_key_and_only_refines_on() {
    let h = here(LocalState::On);
    for (state, line, tone, may_allow) in [
        ("waiting", words::HERE_WAITING, Tone::Warn, true),
        ("removed", words::HERE_REMOVED, Tone::Warn, true),
        ("taken", words::READY, Tone::On, false),
        ("unknown", words::READY, Tone::On, false),
    ] {
        let mut list = own_list(state, "1");
        let mut other_copy = list.keys.iter().find(|row| row.id == OWN).unwrap().clone();
        other_copy.id = UNNAMED.into();
        other_copy.state = "waiting".into();
        list.keys.insert(0, other_copy);
        let held = open(list);
        let own = held.own(OWN);
        let row = words::here_row_with_approver(&h, own.as_ref());
        assert_eq!((row.status.as_str(), row.tone), (line, tone), "{state}");
        assert_eq!(row.action, RowAction::TurnOff);
        assert_eq!(own.and_then(|own| own.allow).is_some(), may_allow);
        assert!(held.own("").is_none());
        assert!(
            held.own(JUNIPER).is_none(),
            "a remote row cannot be our own"
        );
        assert_eq!(
            rows(&held)
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>(),
            [JUNIPER]
        );
        let off = here(LocalState::Off);
        assert_eq!(
            words::here_row_with_approver(&off, held.own(OWN).as_ref()),
            words::here_row(&off)
        );
    }
    assert_eq!(
        words::here_row_with_approver(&h, List::default().own(OWN).as_ref()),
        words::here_row(&h)
    );
    let missing = open(reply(fixture!("approver-list-v1/empty.json")));
    assert_eq!(
        words::here_row_with_approver(&h, missing.own(OWN).as_ref()),
        words::here_row(&h)
    );
}

/// Two copies of the app on this computer, each with a key of its own: the
/// second one's was just allowed.
#[test]
fn the_recorded_yes_for_this_computer_makes_this_copys_row_ready() {
    const DEV: &str = "d8c6b0c7044fabbbfe6c30529fdea262f35a66bb454cd3235353f1dd3b5a4931";
    let h = here(LocalState::On);
    let held = open(reply(fixture!("approver-list-v1/allow-this-computer.json")));
    for key in [OWN, DEV] {
        assert_eq!(
            words::here_row_with_approver(&h, held.own(key).as_ref()),
            words::here_row(&h)
        );
    }
    assert!(
        rows(&held)
            .iter()
            .all(|row| ![OWN, DEV].contains(&row.id.as_str()))
    );
}

#[test]
fn own_approver_only_allows_the_current_revision_and_waits_for_the_read_back() {
    let h = here(LocalState::On);
    let recorded = reply(fixture!("approver-list-v1/two-devices.json"));
    for (state, result, after_read, message, line) in [
        (
            "waiting",
            Ok(own_list("taken", "new")),
            "taken",
            None,
            words::READY,
        ),
        (
            "removed",
            Ok(own_list("removed", "new")),
            "removed",
            None,
            NOT_VERIFIED,
        ),
        (
            "waiting",
            Err(Failure::Refused),
            "waiting",
            Some("This computer refused the change."),
            words::HERE_WAITING,
        ),
        (
            "waiting",
            Err(Failure::LostAnswer),
            "taken",
            None,
            words::READY,
        ),
    ] {
        let mut held = open(own_list(state, &recorded.revision));
        let allow = held.own(OWN).unwrap().allow.unwrap();
        assert_eq!(
            allow.decision,
            Decision {
                id: OWN.into(),
                allow: true,
                revision: recorded.revision.clone()
            }
        );
        assert!(held.permits(&allow));
        for action in [Action::Remove, Action::DontAllow] {
            let mut denied = allow.clone();
            denied.action = action;
            denied.decision.allow = false;
            assert!(!held.permits(&denied));
        }
        held.deciding(allow.clone());
        let own = held.own(OWN).unwrap();
        let waiting = words::here_row_with_approver(&h, Some(&own));
        assert_eq!(waiting.status, VERIFYING);
        assert_eq!(waiting.action, RowAction::Busy);
        assert!(waiting.button.is_empty() && own.allow.is_none());
        assert!(!held.permits(&allow));
        assert!(held.decided(&allow, result));
        assert_eq!(held.message(), message);
        assert!(!held.permits(&allow));
        assert_eq!(held.read_due(false), Some(EPOCH));
        land(&mut held, own_list(after_read, "new"));
        assert_eq!(
            words::here_row_with_approver(&h, held.own(OWN).as_ref()).status,
            line
        );
        assert!(!held.permits(&allow));
        assert_eq!(held.read_due(true), None);
        if after_read != "taken" {
            assert!(held.permits(&held.own(OWN).unwrap().allow.unwrap()));
        }
    }
}

fn reply(recorded: &str) -> ApproverList {
    let recorded: serde_json::Value = serde_json::from_str(recorded).unwrap();
    serde_json::from_value(recorded["response"].clone()).unwrap()
}

fn land(state: &mut List, list: ApproverList) {
    let serial = state.reading();
    assert!(state.read(EPOCH, serial, Ok(list)));
}

fn open(list: ApproverList) -> List {
    let mut held = List::default();
    assert!(held.offer(Some(EPOCH)));
    assert_eq!(held.read_due(true), Some(EPOCH));
    land(&mut held, list);
    held
}

fn rows(held: &List) -> Vec<Row> {
    held.rows(Zone::Utc)
}

fn press(held: &List, id: &str, action: Action) -> Press {
    rows(held)
        .into_iter()
        .find(|row| row.id == id)
        .unwrap()
        .actions
        .into_iter()
        .find(|press| press.action == action)
        .unwrap()
}

#[test]
fn only_other_devices_show_sorted_with_plain_names_and_actions() {
    let mut list = reply(fixture!("approver-list-v1/unnamed.json"));
    let mut extra =
        |id: &str, name: Option<&str>, kind: Option<&str>, state: &str, device_id: &str| {
            let mut row = list.keys[0].clone();
            row.id = id.into();
            row.device.id = device_id.into();
            row.device.name = name.map(str::to_owned);
            row.device.kind = kind.map(str::to_owned);
            row.state = state.into();
            list.keys.push(row);
        };
    extra("vault", Some("Aardvark"), Some("vault"), "waiting", "vault");
    extra("old", None, None, "removed", "old");
    extra("new", Some("**Unknown**"), Some("computer"), "other", "new");
    extra("fern", None, Some("computer"), "taken", "fern");
    extra(
        "fern-new",
        Some("Fern Laptop"),
        Some("computer"),
        "waiting",
        "fern",
    );

    let held = open(list);
    let shown = rows(&held);
    assert_eq!(
        shown
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        [
            "A phone",
            "Fern Laptop",
            "Juniper Phone",
            "**Unknown**",
            "A computer",
            "A device",
            "Aardvark",
        ]
    );
    assert_eq!(shown[1].line, "Wants to approve with a new key");
    assert_eq!(shown[3].line, "Needs a newer Alfonso");
    assert!(shown[3].actions.is_empty());
    assert_eq!(shown[4].line, "May approve since 28 December");
    assert_eq!(shown[4].actions[0].action, Action::Remove);
    assert_eq!(shown[5].line, "May not approve");
    assert_eq!(shown[5].actions[0].action, Action::Allow);
    assert_eq!(shown[6].line, "Can’t approve: its key is held by the vault");
    assert!(shown[6].actions.is_empty());
    assert!(rows(&open(reply(fixture!("approver-list-v1/empty.json")))).is_empty());
}

#[test]
fn allow_binds_the_recorded_request_and_no_verification_leaves_the_row_waiting() {
    let mut held = open(reply(fixture!("approver-list-v1/unnamed.json")));
    let allow = press(&held, UNNAMED, Action::Allow);
    let recorded: serde_json::Value =
        serde_json::from_str(fixture!("approver-list-v1/allow-no-answer.json")).unwrap();
    let request = &recorded["request"];
    assert_eq!(allow.decision.id, request["id"].as_str().unwrap());
    assert!(allow.decision.allow && request["allow"].as_bool().unwrap());
    assert_eq!(
        allow.decision.revision,
        request["revision"].as_str().unwrap()
    );
    assert!(held.permits(&allow));
    held.deciding(allow.clone());
    assert_eq!(rows(&held)[0].line, VERIFYING);
    assert!(rows(&held)[0].actions.is_empty());
    assert!(!held.permits(&allow));
    assert!(held.decided(
        &allow,
        Ok(serde_json::from_value(recorded["response"].clone()).unwrap())
    ));
    assert_eq!(
        held.read_due(false),
        Some(EPOCH),
        "even a closed page owes a read after an answer"
    );
    land(&mut held, reply(fixture!("approver-list-v1/unnamed.json")));
    assert_eq!(rows(&held)[0].line, NOT_VERIFIED);
    assert_eq!(rows(&held)[0].actions.len(), 2);
    assert_eq!(
        held.read_due(true),
        None,
        "a quiet open page does not keep reading"
    );
}

#[test]
fn stale_refused_and_lost_answers_only_owe_a_read() {
    for (failure, message) in [
        (Failure::OldRevision, Some(CHANGED)),
        (
            Failure::MissingDevice,
            Some("That device is no longer in the list."),
        ),
        (Failure::LostAnswer, None),
    ] {
        let mut held = open(reply(fixture!("approver-list-v1/unnamed.json")));
        let old = press(&held, JUNIPER, Action::Allow);
        held.deciding(old.clone());
        assert!(held.decided(&old, Err(failure)));
        assert_eq!(held.message(), message);
        assert_eq!(held.read_due(true), Some(EPOCH));
        assert!(!held.permits(&old));
        // The read can show that the write took effect despite a lost reply.
        land(
            &mut held,
            reply(fixture!("approver-list-v1/allow-yes.json")),
        );
        assert!(
            !held.permits(&old),
            "the old control cannot spend the newer revision"
        );
        assert_eq!(held.read_due(true), None);

        let remove = press(&held, JUNIPER, Action::Remove);
        assert!(!remove.decision.allow);
        assert_eq!(remove.operation().target, JUNIPER);
        held.deciding(remove.clone());
        assert!(held.decided(&remove, Ok(reply(fixture!("approver-list-v1/remove.json")))));
        assert_eq!(rows(&held)[1].line, "May not approve");
        assert!(!held.permits(&remove));
    }
}

#[test]
fn a_failed_read_keeps_rows_but_no_buttons_or_automatic_retry() {
    let mut held = open(reply(fixture!("approver-list-v1/two-devices.json")));
    held.request_read();
    assert_eq!(held.read_due(false), None);
    assert_eq!(held.read_due(true), Some(EPOCH));
    let serial = held.reading();
    assert!(held.read(EPOCH, serial, Err(Failure::Refused)));
    assert!(held.can_check_again());
    let shown = rows(&held);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].name, "Juniper Phone");
    assert!(shown[0].actions.is_empty());
    assert!(held.read_due(true).is_none());
    assert!(held.offer(None));
    assert!(!held.read(
        EPOCH,
        serial,
        Ok(reply(fixture!("approver-list-v1/two-devices.json")))
    ));
    assert!(rows(&held).is_empty());
    assert!(!held.unread());
}

#[test]
fn a_passive_refresh_leaves_the_buttons_in_place_but_cannot_settle_a_write() {
    let mut held = open(reply(fixture!("approver-list-v1/unnamed.json")));
    let old = press(&held, JUNIPER, Action::Allow);
    let serial = held.reading();
    assert!(held.permits(&old));
    held.deciding(old.clone());
    assert!(held.decided(&old, Err(Failure::LostAnswer)));
    let readback = held.reading();
    assert!(!held.read(
        EPOCH,
        serial,
        Ok(reply(fixture!("approver-list-v1/unnamed.json")))
    ));
    assert!(!held.permits(&old));
    assert!(held.read(
        EPOCH,
        readback,
        Ok(reply(fixture!("approver-list-v1/allow-yes.json")))
    ));
    assert_eq!(rows(&held)[1].actions[0].action, Action::Remove);
}
