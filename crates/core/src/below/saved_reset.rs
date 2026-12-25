//! Tests of `crate::wire::saved_reset` that need a page: its words, rows or controls.

use crate::clock::Zone;
use crate::wire::Op;
use crate::wire::saved_reset::params;
use crate::wire::saved_reset::*;
use serde_json::Value;
use std::collections::HashMap;
use subc_client_rs::CallError;

/// A press 30 s after the Claude sample's reset was decided
/// (2026-07-14T12:00:30Z).
const PRESSED: i64 = 1784030430000;

fn vector(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

/// The result of an error vector for `target`, as the client delivers a
/// refusal.
fn refused_for(target: &Target, bytes: &[u8]) -> Settled {
    outcome(
        target,
        Err(CallError::Module(serde_json::from_slice(bytes).unwrap())),
        PRESSED,
        crate::clock::Zone::Local,
    )
}

/// The saved reset each row of a `usage.get` reply offers, as the Usage
/// pane draws its control, in the reply's order.
fn offered(usage: &[u8]) -> Vec<Target> {
    use crate::panes::quotas::{AccountId, account_dialog};
    let mut quotas = crate::wire::quota::Quotas::default();
    quotas.apply(crate::wire::quota::Event::Read(
        crate::wire::quota::reply(usage).unwrap(),
    ));
    quotas
        .entries
        .iter()
        .map(|entry| {
            let id = AccountId::from(entry);
            account_dialog(&quotas, &id, &HashMap::new(), 0, Zone::Utc)
                .and_then(|dialog| dialog.first_control().map(|c| c.target.clone()))
                .expect("each row offers its saved reset")
        })
        .collect()
}

/// A seat's reset sends exactly that seat's person, as insula recorded
/// it; the workspace served as one row sends none, as before seats.
#[test]
fn a_seats_request_names_exactly_its_person() {
    let recorded = vector(fixture_bytes!("quota-wire-v4/use-saved-reset-request.json"));
    assert_eq!(recorded["method"], Op::InsulaUseSavedReset.name());
    let seats = offered(fixture_bytes!("quota-wire-v4/usage-get-seats.json"));
    assert_eq!(seats.len(), 2);
    assert_eq!(params(&seats[0], "phone-seat-0001"), recorded["params"]);
    let mut second = recorded["params"].clone();
    second["person_id"] = "person-synthetic-second".into();
    assert_eq!(params(&seats[1], "phone-seat-0001"), second);

    let merged = offered(fixture_bytes!("quota-wire-v4/usage-get-merged.json"));
    let mut one_row = recorded["params"].clone();
    one_row.as_object_mut().unwrap().remove("person_id");
    assert_eq!(params(&merged[0], "phone-seat-0001"), one_row);
}

/// insula's answers to a seat's reset: the reset itself, a request
/// without the person while the workspace has two, and a person the
/// workspace doesn't serve. A refusal ends the attempt and closes its
/// id, so the app never sends the reset again on its own; the refusal of
/// a request without the person also asks for one fresh read of the
/// quotas, whose rows it shows are out of date.
#[test]
fn a_seats_answers_read_as_a_reset_or_a_refusal() {
    let seats = offered(fixture_bytes!("quota-wire-v4/usage-get-seats.json"));
    let reset = outcome(
        &seats[0],
        Ok(fixture_bytes!("quota-wire-v4/success-reset.json").to_vec()),
        PRESSED,
        Zone::Utc,
    );
    assert_eq!(
        (reset.text.as_str(), reset.tone, reset.keep_id),
        (
            "Reset. This account\u{2019}s usage starts over now.",
            Tone::Done,
            false
        )
    );
    let required = refused_for(
        &seats[0],
        fixture_bytes!("quota-wire-v4/error-person_required.json"),
    );
    assert_eq!(
        (
            required.text.as_str(),
            required.tone,
            required.keep_id,
            required.reread()
        ),
        (
            "This workspace now has a row for each person. No saved reset was used. Use the reset on your own row.",
            Tone::Failed,
            false,
            true
        )
    );
    let unknown = refused_for(
        &seats[0],
        fixture_bytes!("quota-wire-v4/error-unknown_account.json"),
    );
    assert_eq!(
        (
            unknown.text.as_str(),
            unknown.tone,
            unknown.keep_id,
            unknown.reread()
        ),
        (
            "This computer no longer has a Codex login for this account.",
            Tone::Failed,
            false,
            false
        )
    );
}
