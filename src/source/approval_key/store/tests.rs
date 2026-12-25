use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

const SUMMARY: &str = "Set the shared daily limit for all paid usage to $20.00";

fn memory() -> Opener {
    Opener::Memory(Default::default(), KeyForm::P256, GuardKind::PasswordOnly)
}

fn shared_action() -> AppConfirmAction {
    AppConfirmAction::ApproveGrant {
        targets: AppConfirmTargets::EveryComputer,
        summary: SUMMARY.into(),
    }
}

#[test]
fn shared_prompt_reaches_the_memory_check_once_with_the_typed_scope() {
    for outcome in [
        CheckOutcome::Approved,
        CheckOutcome::CancelledOrDeclined,
        CheckOutcome::Unavailable,
    ] {
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let store = Store {
            check_in_memory: Some(Arc::new(move |action| {
                assert!(
                    matches!(
                        action,
                        AppConfirmAction::ApproveGrant {
                            targets: AppConfirmTargets::EveryComputer,
                            summary,
                        } if summary == SUMMARY
                    ),
                    "the check must see the shared limit action for every computer"
                );
                count.fetch_add(1, Ordering::SeqCst);
                outcome
            })),
            ..Store::default()
        };
        let signer = Signer::new(store, memory(), System::Linux, None, shared_action(), None)
            .expect("shared approval prompt");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(signer.daemon_check(), outcome);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn paired_prompt_keeps_the_named_computer_and_summary() {
    let name = "Test workshop";
    let summary = "Run this command";
    let store = Store {
        check_in_memory: Some(Arc::new(move |action| {
            assert!(
                matches!(
                    action,
                    AppConfirmAction::ApproveForComputer { computer, summary: shown }
                        if computer == name && shown == summary
                ),
                "the check must see the paired computer's approval action"
            );
            CheckOutcome::Approved
        })),
        ..Store::default()
    };
    let signer = Signer::new(
        store,
        memory(),
        System::Linux,
        None,
        app_confirm::approve_for_computer(name, summary),
        Some((name, summary)),
    )
    .expect("paired approval prompt");
    assert_eq!(signer.daemon_check(), CheckOutcome::Approved);
}

#[test]
fn shared_native_reason_is_scoped_without_opening_a_system_store() {
    for system in [System::Mac, System::Windows] {
        let signer = Signer::new(
            Store::default(),
            memory(),
            system,
            None,
            shared_action(),
            None,
        )
        .expect("shared approval prompt");
        assert_eq!(
            signer.reason,
            "Set the shared daily limit for all paid usage to $20.00 on all computers."
        );
    }
}

#[test]
fn incompatible_prompts_are_refused_before_any_check() {
    for (action, paired) in [
        (AppConfirmAction::DeleteAccount, None),
        (
            AppConfirmAction::ApproveGrant {
                targets: AppConfirmTargets::ThisComputer,
                summary: SUMMARY.into(),
            },
            None,
        ),
        (shared_action(), Some(("Test workshop", "Run this command"))),
        (
            app_confirm::approve_for_computer("Test workshop", "Run this command"),
            None,
        ),
        (
            app_confirm::approve_for_computer("Test workshop", "Run this command"),
            Some(("Test studio", "Run this command")),
        ),
    ] {
        let store = Store {
            check_in_memory: Some(Arc::new(|_| {
                panic!("a refused prompt cannot ask for approval")
            })),
            ..Store::default()
        };
        assert!(Signer::new(store, memory(), System::Linux, None, action, paired).is_none());
    }
}

#[test]
fn bot_prompt_names_only_the_fixed_set_in_the_review() {
    let prompt = |targets| {
        Signer::new(
            Store::default(),
            memory(),
            System::Mac,
            None,
            AppConfirmAction::ApproveGrant {
                targets,
                summary: "Allow this access? (1 permission)".into(),
            },
            None,
        )
        .map(|signer| signer.reason)
    };
    use AppConfirmTargets::{Count, Names};
    for (targets, labels) in [
        (Names(vec!["Studio".into()]), "Studio"),
        (
            Names(vec!["Lounge".into(), "Studio".into()]),
            "Lounge and Studio",
        ),
        (
            Names(["Z", "Y", "X", "W", "V", "U"].map(String::from).to_vec()),
            "Z, Y, X, W, V and U",
        ),
        (Count { count: 7 }, "the 7 computers listed in the app"),
        (Count { count: 64 }, "the 64 computers listed in the app"),
    ] {
        assert_eq!(
            prompt(targets),
            Some(format!(
                "Approve on {labels}: Allow this access? (1 permission)"
            ))
        );
    }
    for targets in [
        Names(vec![]),
        Names(vec!["Studio".into(); 7]),
        Count { count: 6 },
        Count { count: 65 },
    ] {
        assert_eq!(prompt(targets), None);
    }
}

/// The check for a card with several records keeps its whole question, so
/// names that leave it no room give way to their number.
#[test]
fn the_check_of_several_records_counts_computers_whose_names_leave_no_room() {
    let reason = |names: &[&str]| {
        let action = AppConfirmAction::ApproveGrant {
            targets: AppConfirmTargets::Names(names.iter().map(|&name| name.into()).collect()),
            summary: "Keep these permissions? (32 permissions)".into(),
        };
        let check =
            Signer::new(Store::default(), memory(), System::Mac, None, action, None).unwrap();
        fitted(check.reason, &check.action, names.len())
    };
    assert_eq!(
        reason(&["Studio", "Laptop"]),
        "Approve on Studio and Laptop: Keep these permissions? (32 permissions)"
    );
    let long = "é".repeat(64);
    let one = reason(&[&long]);
    assert!(one.contains(&long) && one.chars().count() <= CHECK_TEXT);
    let counted = reason(&[&long, &long, &long]);
    assert_eq!(
        counted,
        "Approve on the 3 computers listed in the app: \
         Keep these permissions? (32 permissions)"
    );
}
