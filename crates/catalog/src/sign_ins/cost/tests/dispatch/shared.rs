//! A key the vault keeps in step across the person's computers: its edit
//! names the versions of the row as it is at the press, and a refusal that
//! changed nothing is followed by what the list then says of the key.

use super::*;
use crate::sign_ins::cost::Reread;
use crate::wire::sync::{Candidate, Conflict, Synced};

const NOT_FOUND: &str = "not_found";
const OUTDATED: &str = "statement_outdated";

fn synced(versions: &[(&str, u64)]) -> Option<Synced> {
    let items = versions
        .iter()
        .map(|&(item, version)| Candidate {
            item_id: item.repeat(32),
            version,
            owner: COMPUTER.into(),
            created_at_ms: 1,
            in_use: true,
        })
        .collect();
    Some(Synced { items })
}

fn shared(versions: &[(&str, u64)]) -> Connector {
    Connector {
        sync: synced(versions),
        ..key(A)
    }
}

/// The vault's recorded refusal of an edit of a shared key.
fn refused(code: &str) -> Vec<u8> {
    let samples: Value =
        serde_json::from_slice(fixture_bytes!("sync-change-sets-v1.2/billing.json")).unwrap();
    body(&samples["allowance"][code]["response"])
}

fn params(ticket: &DispatchTicket) -> Value {
    serde_json::from_slice::<Value>(&ticket.request().2).unwrap()["params"].clone()
}

/// The list `rows` with the sequence `sequence`, accepted.
fn relist(coordinator: &mut Coordinator, rows: &[Connector], sequence: u64) {
    assert_eq!(
        accept(coordinator, snapshot(rows, sequence), demand(None, 0)),
        BalanceWork::None
    );
}

fn send(
    coordinator: &mut Coordinator,
    opening: &OpeningToken,
    current: Snapshot<'_>,
) -> DispatchTicket {
    let prepared = prepare(coordinator, WINDOW, opening, current);
    coordinator.admit(WINDOW, prepared).unwrap()
}

fn answer(
    coordinator: &mut Coordinator,
    ticket: &DispatchTicket,
    highest: u64,
    reply: &[u8],
) -> DispatchEffects {
    coordinator
        .complete_dispatch(
            ticket,
            5,
            InventorySequence(highest),
            EditDelivery::Delivered(reply),
        )
        .unwrap()
}

/// An opening of `row` at list 1 whose edit was refused with `code`. Its
/// answer came when list 2 had been asked for.
fn refusal(row: &Connector, code: &str) -> (Coordinator, OpeningToken) {
    let rows = [row.clone()];
    let first = snapshot(&rows, 1);
    let mut coordinator = setup(first);
    let opening = clear_opening(&mut coordinator, WINDOW, first, A).token;
    let ticket = send(&mut coordinator, &opening, first);
    let effects = answer(&mut coordinator, &ticket, 2, &refused(code));
    assert!(effects.openings_ended.is_empty() && effects.reread_required);
    assert_eq!(effects.barrier, Some(InventorySequence(2)));
    assert_eq!(
        coordinator.reread(WINDOW, &opening),
        Ok(Some(Reread::Waiting))
    );
    (coordinator, opening)
}

#[test]
fn a_new_key_s_edit_names_the_versions_it_got_while_the_dialog_was_open() {
    let rows = [key(A)];
    let first = snapshot(&rows, 1);
    let mut coordinator = setup(first);
    let opening = clear_opening(&mut coordinator, WINDOW, first, A).token;
    let before = prepare(&mut coordinator, WINDOW, &opening, first);
    let revision =
        |coordinator: &Coordinator| coordinator.editor_face(WINDOW, &opening).unwrap().takeovers;
    let drawn = revision(&coordinator);

    let rows = [shared(&[("2", 3), ("1", 1)])];
    relist(&mut coordinator, &rows, 2);
    assert_ne!(revision(&coordinator), drawn, "Save is drawn again");
    assert_eq!(
        coordinator.admit(WINDOW, before).unwrap_err(),
        EditRefusal::ExpiredReview,
        "a press over the row without versions sends nothing"
    );
    let ticket = send(&mut coordinator, &opening, snapshot(&rows, 2));
    assert_eq!(
        params(&ticket),
        json!({
            "op": "admin.set_charge_basis", "v": 3, "credential_id": A, "charge_basis": null,
            "items": [
                {"item_id": "1".repeat(32), "version": 1},
                {"item_id": "2".repeat(32), "version": 3},
            ],
        })
    );
}

#[test]
fn a_new_version_at_the_same_cost_keeps_the_choice_and_another_cost_ends_it() {
    let rows = [shared(&[("1", 1)])];
    let (mut coordinator, opening) = {
        let first = snapshot(&rows, 1);
        let mut coordinator = setup(first);
        let opening = clear_opening(&mut coordinator, WINDOW, first, A).token;
        (coordinator, opening)
    };
    let rows = [shared(&[("1", 2)])];
    relist(&mut coordinator, &rows, 2);
    let view = coordinator.editor(WINDOW, &opening).unwrap();
    assert_eq!(view.choice, &Choice::Default);
    let elsewhere = [Connector {
        cost: Metadata::Unknown,
        ..shared(&[("1", 3)])
    }];
    relist(&mut coordinator, &elsewhere, 3);
    assert_eq!(
        coordinator.editor(WINDOW, &opening).unwrap_err(),
        EditRefusal::EndedOpening
    );
}

#[test]
fn a_refused_edit_goes_again_only_by_a_new_press_over_the_new_versions() {
    for (row, code) in [
        (shared(&[("1", 1)]), NOT_FOUND),
        (shared(&[("1", 1)]), OUTDATED),
        // The key began to sync after its last list.
        (key(A), OUTDATED),
    ] {
        let (mut coordinator, opening) = refusal(&row, code);
        // A list asked for before the refusal can show the old row, and
        // decides nothing.
        relist(&mut coordinator, std::slice::from_ref(&row), 2);
        assert_eq!(
            coordinator.reread(WINDOW, &opening),
            Ok(Some(Reread::Waiting))
        );
        // Another value under the same name at the same cost.
        let now = [Connector {
            incarnation: "00000000000000000000000000000002".into(),
            ..shared(&[("3", 1)])
        }];
        relist(&mut coordinator, &now, 3);
        assert_eq!(
            coordinator.reread(WINDOW, &opening),
            Ok(Some(Reread::SameCost))
        );
        let view = coordinator.editor(WINDOW, &opening).unwrap();
        assert_eq!(view.choice, &Choice::Default, "the choice is kept");
        let ticket = send(&mut coordinator, &opening, snapshot(&now, 3));
        assert_eq!(
            params(&ticket)["items"],
            json!([{"item_id": "3".repeat(32), "version": 1}])
        );
    }
}

#[test]
fn a_cost_changed_elsewhere_is_what_the_refused_edit_goes_on_from() {
    for code in [NOT_FOUND, OUTDATED] {
        let (mut coordinator, opening) = refusal(&shared(&[("1", 1)]), code);
        let now = [Connector {
            cost: cost("5.00", Unit::Usd, Source::Override),
            ..shared(&[("1", 2)])
        }];
        relist(&mut coordinator, &now, 3);
        assert_eq!(
            coordinator.reread(WINDOW, &opening),
            Ok(Some(Reread::OtherCost))
        );
        let view = coordinator.editor(WINDOW, &opening).unwrap();
        assert_eq!(
            view.choice,
            &Choice::PayPerUse(Some(AllowanceInput {
                amount: "5.00".into(),
                unit: Unit::Usd,
            }))
        );
        assert_eq!(
            view.proposal,
            Proposal::Blocked(ProposalRefusal::Unchanged),
            "the new cost is not a change to send"
        );
    }
}

#[test]
fn a_refused_edit_ends_with_a_key_that_can_t_be_edited_any_more() {
    let conflict = Connector {
        sync: None,
        sync_conflict: Some(Conflict {
            candidates: synced(&[("1", 2), ("2", 1)]).unwrap().items,
        }),
        ..key(A)
    };
    // Not a synced key any more, so no other computer changed this cost.
    let here_alone = Connector {
        cost: Metadata::Unknown,
        ..key(A)
    };
    for now in [vec![], vec![conflict], vec![here_alone]] {
        let (mut coordinator, opening) = refusal(&shared(&[("1", 1)]), NOT_FOUND);
        relist(&mut coordinator, &now, 3);
        assert_eq!(
            coordinator.reread(WINDOW, &opening),
            Err(EditRefusal::EndedOpening)
        );
    }
    // The list failed: nothing says what the key is now.
    let (mut coordinator, opening) = refusal(&shared(&[("1", 1)]), NOT_FOUND);
    coordinator.withdraw_inventory();
    assert_eq!(
        coordinator.reread(WINDOW, &opening),
        Err(EditRefusal::EndedOpening)
    );
}

/// The vault's watch can bring the new row before the refusal arrives.
#[test]
fn a_list_that_outruns_the_answer_waits_for_what_the_answer_says() {
    let before = [shared(&[("1", 1)])];
    let changed = [Connector {
        cost: cost("7.00", Unit::Usd, Source::Override),
        ..shared(&[("1", 2)])
    }];
    for (reply, comes_to) in [
        (refused(NOT_FOUND), Ok(Some(Reread::Waiting))),
        (DECLINED.to_vec(), Err(EditRefusal::EndedOpening)),
    ] {
        let first = snapshot(&before, 1);
        let mut coordinator = setup(first);
        let opening = clear_opening(&mut coordinator, WINDOW, first, A).token;
        let ticket = send(&mut coordinator, &opening, first);
        relist(&mut coordinator, &changed, 2);
        assert!(coordinator.editor(WINDOW, &opening).is_ok());
        let _ = answer(&mut coordinator, &ticket, 2, &reply);
        assert_eq!(coordinator.reread(WINDOW, &opening), comes_to);
        if comes_to.is_ok() {
            relist(&mut coordinator, &changed, 3);
            assert_eq!(
                coordinator.reread(WINDOW, &opening),
                Ok(Some(Reread::OtherCost))
            );
        }
    }
}

#[test]
fn a_conflict_or_an_older_computer_ends_the_opening_with_its_own_words() {
    let rows = [shared(&[("1", 1)])];
    for (code, sentence) in [
        ("sync_conflict_unresolved", None),
        ("sync_update_needed", Some("Update CortexKit on Studio.")),
    ] {
        let first = snapshot(&rows, 1);
        let mut coordinator = setup(first);
        let opening = clear_opening(&mut coordinator, WINDOW, first, A).token;
        let ticket = send(&mut coordinator, &opening, first);
        let reply = json!({"result": {"error": {
            "code": code, "message": "Update CortexKit on Studio."
        }}});
        let effects = answer(&mut coordinator, &ticket, 1, &body(&reply));
        assert_eq!(effects.sentence.as_deref(), sentence);
        assert_eq!(effects.openings_ended, [opening]);
        assert!(effects.reread_required);
    }
}
