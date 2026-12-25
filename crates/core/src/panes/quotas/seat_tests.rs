//! ChatGPT Business seats: several people's Codex allowances in one
//! workspace. insula serves them as rows with the same `account` and their
//! own `personId` (`fixtures/quota-wire-v4`); each is its own row in
//! the pane, with its own details and its own saved reset.

use super::*;
use crate::gate::{Gate, Press};
use crate::wire::quota::{Event, reply};

const SEATS: &[u8] = fixture_bytes!("quota-wire-v4/usage-get-seats.json");

fn read(bytes: &[u8]) -> Quotas {
    let mut quotas = Quotas::default();
    quotas.apply(Event::Read(reply(bytes).unwrap()));
    quotas
}

/// The dialog of the row whose sign-in is `email`, with `attempts`.
fn dialog_of(quotas: &Quotas, email: &str, attempts: &HashMap<String, Attempt>) -> AccountDialog {
    let id = seat(quotas, email);
    account_dialog(quotas, &id, attempts, 0, Zone::Utc).unwrap()
}

/// The row id of the seat whose sign-in is `email`.
fn seat(quotas: &Quotas, email: &str) -> AccountId {
    let entry = quotas
        .entries
        .iter()
        .find(|entry| {
            entry
                .account_info
                .as_ref()
                .and_then(|info| info.email.as_deref())
                == Some(email)
        })
        .unwrap_or_else(|| panic!("no row for {email}"));
    AccountId::from(entry)
}

fn reset_of(quotas: &Quotas, email: &str) -> Target {
    dialog_of(quotas, email, &HashMap::new())
        .first_control()
        .expect("the seat offers its saved reset")
        .target
        .clone()
}

#[test]
fn two_seats_in_one_workspace_are_two_rows_with_two_keys() {
    let quotas = read(SEATS);
    let rows = account_rows(&quotas);
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[0], rows[1], "the two seats share one row id");
    assert_ne!(rows[0].key(), rows[1].key(), "the two seats share one key");
    let first = dialog_of(&quotas, "first@example.com", &HashMap::new());
    let second = dialog_of(&quotas, "second@example.com", &HashMap::new());
    assert_eq!(first.name, "first@example.com");
    assert_eq!(second.name, "second@example.com");
    assert!(
        first.limits[0].limit.line.starts_with("40% used"),
        "{}",
        first.limits[0].limit.line
    );
    assert!(
        second.limits[0].limit.line.starts_with("75% used"),
        "{}",
        second.limits[0].limit.line
    );
}

#[test]
fn a_press_drawn_for_one_seat_cannot_spend_the_other_seats_reset() {
    let quotas = read(SEATS);
    let first = reset_of(&quotas, "first@example.com");
    let second = reset_of(&quotas, "second@example.com");
    assert_ne!(first, second);
    assert_ne!(
        first.key(),
        second.key(),
        "one attempt and id for two seats"
    );
    assert_ne!(first.operation(), second.operation());
    assert!(!seat(&quotas, "first@example.com").offers(&quotas, &second));
    assert!(!seat(&quotas, "second@example.com").offers(&quotas, &first));

    let now = std::time::Instant::now();
    let mut gate = Gate::settled(now);
    gate.authorize(first.operation(), Press::Direct, now)
        .unwrap();
    assert!(
        gate.consume(&second.operation(), now).is_err(),
        "a press on the first seat's reset authorised the second's"
    );
}

#[test]
fn a_saved_reset_result_shows_only_on_its_own_seat() {
    let quotas = read(SEATS);
    let first = reset_of(&quotas, "first@example.com");
    let attempts = HashMap::from([(
        first.key(),
        Attempt::Ended {
            text: "Reset. This account\u{2019}s usage starts over now.".into(),
            tone: ResetTone::Done,
        },
    )]);
    let shown = |email| {
        dialog_of(&quotas, email, &attempts)
            .first_control()
            .is_some_and(|control| control.result.is_some())
    };
    assert!(shown("first@example.com"));
    assert!(
        !shown("second@example.com"),
        "the first seat's result shows on the second"
    );

    // One seat resetting holds back neither the other seat's control nor
    // its press: insula keeps each seat's 30 minutes apart.
    let resetting = HashMap::from([(first.key(), Attempt::Resetting)]);
    let second = dialog_of(&quotas, "second@example.com", &resetting);
    let control = second.first_control();
    assert!(
        control.is_some_and(|control| !control.resetting && !control.held_back),
        "{control:?}"
    );
}

#[test]
fn an_update_for_one_seat_leaves_the_other_seats_row_and_saved_reset() {
    let mut quotas = read(SEATS);
    let mut update: serde_json::Value = serde_json::from_slice(SEATS).unwrap();
    // insula names only the first seat, which spent its saved reset, and
    // doesn't say the Codex list is whole.
    update.as_object_mut().unwrap().remove("completeProviders");
    let rows = update["result"].as_array_mut().unwrap();
    rows.retain(|row| row["accountInfo"]["email"] == "first@example.com");
    rows[0]["savedResets"] = serde_json::json!({"availableCount": 0, "credits": []});
    rows[0]["usage"]["primary"]["usedPercent"] = 100.0.into();
    quotas.apply(Event::Read(reply(update.to_string().as_bytes()).unwrap()));

    assert_eq!(account_rows(&quotas).len(), 2, "the other seat's row left");
    let first = dialog_of(&quotas, "first@example.com", &HashMap::new());
    assert!(
        first.limits[0].limit.line.starts_with("100% used"),
        "{}",
        first.limits[0].limit.line
    );
    assert!(first.first_control().is_none());
    let second = dialog_of(&quotas, "second@example.com", &HashMap::new());
    assert!(
        second.limits[0].limit.line.starts_with("75% used"),
        "{}",
        second.limits[0].limit.line
    );
    assert_eq!(second.saved[0].count, "1 saved reset");
    assert!(second.first_control().is_some());
}

/// The workspace's one row, which insula now serves as seats, with how the
/// reset on it ended kept under the one row's key when `ended` is set.
fn one_row_after(quotas: &Quotas, ended: bool) -> Option<AccountDialog> {
    let one_row = AccountId::named("codex", "workspace-synthetic-shared");
    let key = Target {
        provider: "codex".into(),
        account: "workspace-synthetic-shared".into(),
        person: None,
        kind: None,
    }
    .key();
    let attempts = if ended {
        HashMap::from([(
            key,
            Attempt::Ended {
                text: saved_reset::SEATS_SPLIT.into(),
                tone: ResetTone::Failed,
            },
        )])
    } else {
        HashMap::new()
    };
    account_dialog(quotas, &one_row, &attempts, 0, Zone::Utc)
}

#[test]
fn a_one_row_dialog_split_into_seats_keeps_how_its_reset_ended() {
    let shown = one_row_after(&read(SEATS), true).expect("the dialog still has its answer");
    assert_eq!(
        shown.result,
        Some(ResetResult {
            text: saved_reset::SEATS_SPLIT.into(),
            tone: ResetTone::Failed,
        })
    );
    assert!(shown.saved.is_empty() && shown.first_control().is_none());
    assert!(shown.limits.is_empty() && shown.note.is_none());
}

#[test]
fn a_one_row_dialog_split_into_seats_with_no_ended_reset_is_gone() {
    assert_eq!(one_row_after(&read(SEATS), false), None);
}

#[test]
fn a_one_row_dialog_whose_workspace_left_entirely_is_gone() {
    let empty = read(br#"{"completeProviders":["codex"],"result":[]}"#);
    assert_eq!(one_row_after(&empty, true), None);
}
