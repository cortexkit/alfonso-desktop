mod lifetime;
mod units;

use super::*;
use crate::sign_ins::cost::BalanceWork;
use crate::sign_ins::cost::tests::{A, FIRST, accept, cost, demand, key, recorded_key, snapshot};
use crate::wire::catalog::charge_units::decode_reply;
use crate::wire::connectors::cost::{Basis, Metadata, Source};
use serde_json::{Value, json};

pub(super) const WINDOW: Owner = Owner(1);
pub(super) const OTHER: Owner = Owner(2);

pub(super) fn opened(snapshot: Snapshot<'_>) -> (Coordinator, OpeningCreated) {
    let mut coordinator = Coordinator::new(snapshot.generation);
    assert_eq!(
        accept(&mut coordinator, snapshot, demand(None, 0)),
        BalanceWork::None
    );
    let opening = coordinator
        .open(WINDOW, snapshot, &snapshot.rows[0].id)
        .unwrap();
    (coordinator, opening)
}

pub(super) fn metered(amount: &str, unit: Unit) -> Choice {
    Choice::PayPerUse(Some(AllowanceInput {
        amount: amount.into(),
        unit,
    }))
}

fn request_rates(ticket: &LookupTicket) -> Lookup {
    let body = br#"{"result":{"models":{"openai/sample":{"rate.lookup.per_request":{"state":"priced","units":12}}}}}"#;
    decode_reply(ticket.provider_id(), Ok(body))
}

pub(super) fn authorize_requests(coordinator: &mut Coordinator, ticket: &LookupTicket) {
    assert_eq!(ticket.provider_id(), "openai");
    assert!(coordinator.complete_units(ticket, request_rates(ticket)));
}

fn request_body(prepared: &Prepared) -> Value {
    assert_eq!(
        prepared.request.0,
        RouteTarget::ManagementSurface {
            module_id: "claustrum".into()
        }
    );
    serde_json::from_slice(&prepared.request.2).unwrap()
}

#[test]
fn seed_table_and_unchanged_review_rules() {
    for (metadata, expected) in [
        (Metadata::Unknown, Choice::Default),
        (
            Metadata::Known {
                basis: Basis::MeteredApi,
                source: Source::Method,
                allowance: None,
            },
            Choice::Default,
        ),
        (
            Metadata::Known {
                basis: Basis::SubscriptionIncluded,
                source: Source::Plan,
                allowance: None,
            },
            Choice::Default,
        ),
        (
            Metadata::Known {
                basis: Basis::MeteredApi,
                source: Source::Override,
                allowance: None,
            },
            Choice::PayPerUse(None),
        ),
        (
            cost("05.00", Unit::Usd, Source::Override),
            metered("05.00", Unit::Usd),
        ),
        (
            Metadata::Known {
                basis: Basis::SubscriptionIncluded,
                source: Source::Override,
                allowance: None,
            },
            Choice::CoveredByPlan,
        ),
    ] {
        let rows = [Connector {
            cost: metadata,
            ..key(A)
        }];
        let (mut coordinator, opening) = opened(snapshot(&rows, 17));
        let view = coordinator.editor(WINDOW, &opening.token).unwrap();
        assert_eq!(view.seed_sequence, InventorySequence(17));
        assert_eq!(view.choice, &expected);
        assert_eq!(view.proposal, Proposal::Blocked(ProposalRefusal::Unchanged));
        assert_eq!(
            coordinator.review(WINDOW, &opening.token),
            Err(EditRefusal::Proposal(ProposalRefusal::Unchanged))
        );
    }
}

#[test]
fn an_inherited_allowance_does_not_make_an_edit_subject() {
    for source in [Source::Plan, Source::Method] {
        let rows = [Connector {
            cost: cost("1000", Unit::Request, source),
            ..key(A)
        }];
        let snapshot = snapshot(&rows, 1);
        let mut coordinator = Coordinator::new(FIRST);
        assert!(matches!(
            accept(&mut coordinator, snapshot, demand(Some(A), 0)),
            BalanceWork::Read(_)
        ));
        assert_eq!(
            coordinator.open(WINDOW, snapshot, A).unwrap_err(),
            EditRefusal::IneligibleSubject
        );
    }
}

#[test]
fn default_seed_can_pin_either_basis_and_review_preserves_typed_digits() {
    let rows = [Connector {
        cost: Metadata::Known {
            basis: Basis::SubscriptionIncluded,
            source: Source::Plan,
            allowance: None,
        },
        ..key(A)
    }];
    let snapshot = snapshot(&rows, 1);
    let (mut coordinator, opening) = opened(snapshot);
    for (choice, basis, allowance) in [
        (Choice::CoveredByPlan, "subscription_included", None),
        (Choice::PayPerUse(None), "metered_api", None),
        (
            metered("005.00", Unit::Usd),
            "metered_api",
            Some(json!({"amount": "005.00", "unit": "usd"})),
        ),
    ] {
        coordinator
            .set_choice(WINDOW, &opening.token, choice)
            .unwrap();
        assert_eq!(
            coordinator.editor(WINDOW, &opening.token).unwrap().proposal,
            Proposal::Changed {
                removes_previous_allowance: false
            }
        );
        let review = coordinator.review(WINDOW, &opening.token).unwrap();
        let prepared = coordinator.prepare(WINDOW, &review, snapshot).unwrap();
        let mut params = json!({
            "op": "admin.set_charge_basis", "v": 3,
            "credential_id": A, "incarnation": "00000000000000000000000000000001",
            "charge_basis": basis
        });
        if let Some(allowance) = allowance {
            params["allowance"] = allowance;
        }
        assert_eq!(
            request_body(&prepared),
            json!({"method": "operator.op", "params": params})
        );
    }
}

#[test]
fn rejects_invalid_amounts_without_replacing_input_or_accepting_a_review() {
    let rows = [Connector {
        cost: Metadata::Unknown,
        ..key(A)
    }];
    let (mut coordinator, opening) = opened(snapshot(&rows, 1));
    authorize_requests(&mut coordinator, opening.lookup.as_ref().unwrap());
    for choice in [
        metered("0.001", Unit::Usd),
        metered("1.5", Unit::Request),
        metered("0.00", Unit::Usd),
        metered("", Unit::Usd),
    ] {
        coordinator
            .set_choice(WINDOW, &opening.token, choice.clone())
            .unwrap();
        let view = coordinator.editor(WINDOW, &opening.token).unwrap();
        assert_eq!(view.choice, &choice);
        assert_eq!(
            view.proposal,
            Proposal::Blocked(ProposalRefusal::InvalidAmount)
        );
        assert_eq!(
            coordinator.review(WINDOW, &opening.token),
            Err(EditRefusal::Proposal(ProposalRefusal::InvalidAmount))
        );
    }
}

#[test]
fn recorded_post_set_row_rejects_unchanged_and_prepares_recorded_clear() {
    let rows = [recorded_key()];
    let snapshot = snapshot(&rows, 1);
    let (mut coordinator, opening) = opened(snapshot);
    authorize_requests(&mut coordinator, opening.lookup.as_ref().unwrap());
    assert_eq!(
        coordinator.editor(WINDOW, &opening.token).unwrap().choice,
        &metered("1000", Unit::Request)
    );
    assert_eq!(
        coordinator.review(WINDOW, &opening.token),
        Err(EditRefusal::Proposal(ProposalRefusal::Unchanged))
    );
    for choice in [
        Choice::PayPerUse(None),
        Choice::CoveredByPlan,
        Choice::Default,
    ] {
        coordinator
            .set_choice(WINDOW, &opening.token, choice)
            .unwrap();
        assert_eq!(
            coordinator.editor(WINDOW, &opening.token).unwrap().proposal,
            Proposal::Changed {
                removes_previous_allowance: true
            }
        );
    }
    let review = coordinator.review(WINDOW, &opening.token).unwrap();
    let prepared = coordinator.prepare(WINDOW, &review, snapshot).unwrap();
    assert_recorded(&prepared, "clear");
}

#[test]
fn in_memory_pre_set_row_prepares_recorded_set() {
    let rows = [Connector {
        cost: Metadata::Unknown,
        ..recorded_key()
    }];
    let snapshot = snapshot(&rows, 1);
    let (mut coordinator, opening) = opened(snapshot);
    authorize_requests(&mut coordinator, opening.lookup.as_ref().unwrap());
    coordinator
        .set_choice(WINDOW, &opening.token, metered("1000", Unit::Request))
        .unwrap();
    let review = coordinator.review(WINDOW, &opening.token).unwrap();
    let prepared = coordinator.prepare(WINDOW, &review, snapshot).unwrap();
    assert_recorded(&prepared, "set");
}

fn assert_recorded(prepared: &Prepared, case: &str) {
    let fixture: Value =
        serde_json::from_slice(fixture_bytes!("charge-allowance-v1/admin.json")).unwrap();
    assert_eq!(
        request_body(prepared),
        json!({"method": fixture[case]["method"], "params": fixture[case]["op"]})
    );
}
