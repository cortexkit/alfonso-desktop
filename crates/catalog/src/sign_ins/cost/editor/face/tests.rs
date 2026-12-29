use super::super::tests::{OTHER, WINDOW, authorize_requests, metered, opened};
use super::*;
use crate::sign_ins::cost::tests::{A, FIRST, accept, cost, demand, key, snapshot};
use crate::sign_ins::cost::{EditDelivery, InventorySequence, SAVE_COST, Snapshot};
use crate::wire::connectors::cost::{Metadata, Source};
use crate::wire::connectors::{Connector, Kind};

/// DeepSeek's key, listed for models and web search, labelled "work", with
/// a five-dollar allowance the person set.
fn deepseek() -> Connector {
    Connector {
        name: "DeepSeek".into(),
        label: Some("work".into()),
        groups: vec!["llm-provider".into(), "web-search".into()],
        cost: cost("5.00", Unit::Usd, Source::Override),
        ..key(A)
    }
}

fn face(coordinator: &Coordinator, token: &OpeningToken) -> Face {
    coordinator.editor_face(WINDOW, token).unwrap()
}

const BOTH: &str = "This setting applies to both AI models and Search. It doesn\u{2019}t change your plan with the provider.";

#[test]
fn the_face_words_each_approved_dollar_state() {
    let rows = [deepseek()];
    let (mut coordinator, opening) = opened(snapshot(&rows, 1));
    let token = &opening.token;
    let dollars = UnitChoice {
        unit: Unit::Usd,
        name: "US dollars",
    };
    let shown = face(&coordinator, token);
    assert_eq!(
        shown,
        Face {
            title: "Cost of DeepSeek \u{b7} work".into(),
            choice: metered("5.00", Unit::Usd),
            units: vec![dollars],
            unit_name: Some("US dollars"),
            amount_note: Some(AmountNote::Quiet(
                "One allowance across all computers, reset each calendar month."
            )),
            removal: None,
            counts_only: true,
            applies: BOTH.into(),
            everywhere: None,
            withdrawn: None,
            can_save: false,
            takeovers: 0,
        },
        "the saved setting is drawn as it is and can't be saved again"
    );

    let removes = Some("Saving removes the $5.00 monthly allowance.".to_owned());
    for choice in [
        Choice::PayPerUse(None),
        Choice::CoveredByPlan,
        Choice::Default,
    ] {
        coordinator
            .set_choice(WINDOW, token, choice.clone())
            .unwrap();
        let shown = face(&coordinator, token);
        assert_eq!(shown.choice, choice);
        assert_eq!(shown.removal, removes, "{choice:?} drops the allowance");
        assert!(!shown.counts_only, "{choice:?} keeps no allowance");
        assert_eq!(shown.amount_note, None);
        assert_eq!(shown.unit_name, None);
        assert!(shown.can_save, "{choice:?} differs from the saved setting");
    }

    coordinator
        .set_choice(WINDOW, token, metered("0.001", Unit::Usd))
        .unwrap();
    let shown = face(&coordinator, token);
    assert_eq!(
        shown.amount_note,
        Some(AmountNote::Invalid(
            "Enter a positive amount with at most two decimal places."
        ))
    );
    assert_eq!(shown.removal, None);
    assert!(shown.counts_only);
    assert!(
        !shown.can_save,
        "an amount the vault can't take can't be saved"
    );

    // Nothing typed yet is not yet a mistake.
    coordinator
        .set_choice(WINDOW, token, metered("", Unit::Usd))
        .unwrap();
    let shown = face(&coordinator, token);
    assert_eq!(shown.amount_note, Some(AmountNote::Quiet(ALLOWANCE_WORDS)));
    assert!(!shown.can_save);

    coordinator
        .set_choice(WINDOW, token, metered("7.5", Unit::Usd))
        .unwrap();
    let shown = face(&coordinator, token);
    assert_eq!(shown.amount_note, Some(AmountNote::Quiet(ALLOWANCE_WORDS)));
    assert!(shown.can_save);
    assert_eq!(
        coordinator.editor_face(OTHER, token),
        Err(EditRefusal::WrongOwner),
        "another window can't read this window's opening"
    );
}

#[test]
fn a_counted_allowance_is_worded_by_the_rows_formatter_and_names_only_one_use() {
    let rows = [key(A)];
    let (mut coordinator, opening) = opened(snapshot(&rows, 1));
    let token = &opening.token;
    let shown = face(&coordinator, token);
    assert_eq!(shown.title, "Cost of OpenAI \u{b7} charge-basis-sample");
    assert_eq!(
        shown.applies, "It doesn\u{2019}t change your plan with the provider.",
        "a key listed for models and media, not search, isn't said to apply to both"
    );
    assert_eq!(shown.unit_name, Some("Requests"));
    assert_eq!(
        shown.units.iter().map(|unit| unit.name).collect::<Vec<_>>(),
        ["US dollars"],
        "a unit the catalog hasn't priced isn't offered"
    );

    authorize_requests(&mut coordinator, opening.lookup.as_ref().unwrap());
    assert_eq!(
        face(&coordinator, token)
            .units
            .iter()
            .map(|unit| unit.name)
            .collect::<Vec<_>>(),
        ["US dollars", "Requests"]
    );

    coordinator
        .set_choice(WINDOW, token, Choice::Default)
        .unwrap();
    assert_eq!(
        face(&coordinator, token).removal.as_deref(),
        Some("Saving removes the monthly allowance of 1,000 requests.")
    );

    coordinator
        .set_choice(WINDOW, token, metered("1.5", Unit::Request))
        .unwrap();
    assert_eq!(
        face(&coordinator, token).amount_note,
        Some(AmountNote::Invalid("Enter a positive whole number."))
    );
}

#[test]
fn a_withdrawn_list_is_worded_by_what_saving_would_do() {
    let rows = [deepseek()];
    let (mut coordinator, opening) = opened(snapshot(&rows, 1));
    let token = &opening.token;
    let trusted = face(&coordinator, token);
    assert_eq!(trusted.withdrawn, None);
    assert_eq!(
        trusted.default_words(),
        "Let the vault use the plan or the type of key."
    );

    coordinator.set_model_list_withdrawn(true);
    let set = "CortexKit no longer trusts its list of AI models and prices. You can still set the cost and enter an allowance in US dollars.";
    let removed = "If you remove this setting, the cost will be unknown until CortexKit has a verified model list.";
    for (choice, notice) in [
        (metered("7.50", Unit::Usd), set),
        (Choice::PayPerUse(None), set),
        (Choice::CoveredByPlan, set),
        (Choice::Default, removed),
    ] {
        coordinator
            .set_choice(WINDOW, token, choice.clone())
            .unwrap();
        let shown = face(&coordinator, token);
        assert_eq!(shown.withdrawn, Some(notice), "{choice:?}");
        assert_eq!(
            shown.default_words(),
            "Remove the cost setting for this key."
        );
        assert!(shown.can_save, "{choice:?}");
    }

    coordinator.set_model_list_withdrawn(false);
    assert_eq!(face(&coordinator, token).withdrawn, None);
}

#[test]
fn a_shared_key_says_that_the_change_travels() {
    let samples: serde_json::Value =
        serde_json::from_slice(fixture_bytes!("sync-conflict-listing-v1.3/cases.json")).unwrap();
    let inventory = samples["duplicate_merge"]["inventory"].clone();
    let rows = [Connector {
        sync: Some(serde_json::from_value(inventory).unwrap()),
        ..key(A)
    }];
    let (coordinator, opening) = opened(snapshot(&rows, 1));
    assert_eq!(
        face(&coordinator, &opening.token).everywhere,
        Some("This also changes it on your other computers.")
    );
}

#[test]
fn a_key_with_no_label_is_titled_by_its_name_alone() {
    for label in [None, Some("  ".to_owned())] {
        let rows = [Connector {
            label: label.clone(),
            ..key(A)
        }];
        let (coordinator, opening) = opened(snapshot(&rows, 1));
        assert_eq!(
            face(&coordinator, &opening.token).title,
            "Cost of OpenAI",
            "{label:?}"
        );
    }
}

#[test]
fn each_save_outcome_has_its_words_and_only_a_refused_check_stays_open() {
    use DispatchOutcome::*;
    let ended = |words: &'static str| Some(Notice { words, ended: true });
    let open = |words: &'static str| {
        Some(Notice {
            words,
            ended: false,
        })
    };
    let unconfirmed = "The vault didn\u{2019}t confirm the change. Check the key\u{2019}s current cost before trying again.";
    for (outcome, notice) in [
        (Acknowledged, None),
        (UnknownOutcome, ended(unconfirmed)),
        (MalformedOrMismatched, ended(unconfirmed)),
        (
            StaleName,
            ended("This key is no longer available. Close this window and check the list."),
        ),
        (
            Refused(Refusal::StatementOutdated),
            ended("The saved versions changed. Close this window and review the current key."),
        ),
        (
            Refused(Refusal::Conflict),
            ended("The saved versions changed. Close this window and review the current key."),
        ),
        (
            Refused(Refusal::SyncConflictUnresolved),
            ended(
                "This key\u{2019}s copies differ between your computers. Close this window and choose which copy to keep first.",
            ),
        ),
        (
            Refused(Refusal::InvalidParams),
            ended("The vault couldn\u{2019}t save this cost setting."),
        ),
        (
            Refused(Refusal::Unknown),
            ended("The vault couldn\u{2019}t save this cost setting."),
        ),
        (
            Refused(Refusal::ApprovalDeclined),
            open("The change was declined. Nothing changed."),
        ),
        (
            Refused(Refusal::ApprovalUnavailable),
            open(
                "This computer couldn\u{2019}t ask you to verify it\u{2019}s you. Nothing changed.",
            ),
        ),
    ] {
        assert_eq!(dispatch_notice(outcome), notice, "{outcome:?}");
    }
}

/// Opens the editor wherever `can_open` says it may, so the two never
/// disagree, including on a snapshot the coordinator hasn't accepted.
fn agrees(coordinator: &mut Coordinator, snapshot: Snapshot<'_>, key: &str) -> bool {
    let can = coordinator.can_open(snapshot, key);
    let opened = coordinator.open(WINDOW, snapshot, key);
    assert_eq!(can, opened.is_ok(), "{opened:?}");
    if let Ok(opened) = opened {
        coordinator.close(WINDOW, &opened.token).unwrap();
    }
    can
}

#[test]
fn can_open_says_exactly_what_open_would_do_and_opens_nothing() {
    let remote = Connector {
        id: "remote".into(),
        home_computer: Some("studio".into()),
        ..key(A)
    };
    let account = Connector {
        id: "account".into(),
        kind: Kind::Account,
        ..key(A)
    };
    let unreadable = Connector {
        id: "unreadable".into(),
        cost: Metadata::Unreadable,
        ..key(A)
    };
    let twice = Connector {
        id: "twice".into(),
        ..key(A)
    };
    let rows = [key(A), remote, account, unreadable, twice.clone(), twice];
    let accepted = snapshot(&rows, 3);
    let mut coordinator = Coordinator::new(FIRST);
    assert!(
        !coordinator.can_open(accepted, A),
        "an inventory not yet accepted opens nothing"
    );
    let _ = accept(&mut coordinator, accepted, demand(None, 0));
    assert!(agrees(&mut coordinator, accepted, A));
    for ineligible in ["remote", "account", "unreadable", "twice", "missing", " "] {
        assert!(
            !agrees(&mut coordinator, accepted, ineligible),
            "{ineligible}"
        );
    }
    assert!(
        !agrees(&mut coordinator, snapshot(&rows, 2), A),
        "an older inventory opens nothing"
    );

    // A save whose answer was lost bars the key until a fresh list.
    let opening = coordinator.open(WINDOW, accepted, A).unwrap();
    coordinator
        .set_choice(WINDOW, &opening.token, Choice::Default)
        .unwrap();
    let review = coordinator.review(WINDOW, &opening.token).unwrap();
    let prepared = coordinator.prepare(WINDOW, &review, accepted).unwrap();
    let ticket = coordinator.admit(WINDOW, prepared).unwrap();
    let effects = coordinator
        .complete_dispatch(&ticket, 0, InventorySequence(3), EditDelivery::NotDelivered)
        .unwrap();
    assert_eq!(effects.barrier, Some(InventorySequence(3)));
    assert!(!agrees(&mut coordinator, accepted, A));
}

#[test]
fn a_saves_operation_names_its_exact_request_by_digest_alone() {
    let rows = [deepseek()];
    let accepted = snapshot(&rows, 1);
    let prepared = |choice: Choice| {
        let (mut coordinator, opening) = opened(accepted);
        coordinator
            .set_choice(WINDOW, &opening.token, choice)
            .unwrap();
        let review = coordinator.review(WINDOW, &opening.token).unwrap();
        coordinator.prepare(WINDOW, &review, accepted).unwrap()
    };
    let seven = prepared(metered("7.25", Unit::Usd));
    let operation = seven.operation();
    assert_eq!(operation.kind, SAVE_COST);
    assert_eq!(operation.choice, "");
    assert_eq!(operation.target.len(), 64);
    assert!(operation.target.bytes().all(|b| b.is_ascii_hexdigit()));
    let spoken = format!("{operation:?}");
    for private in [A, "7.25", "00000000000000000000000000000001"] {
        assert!(!spoken.contains(private), "{private} in {spoken}");
    }
    assert_eq!(prepared(metered("7.25", Unit::Usd)).operation(), operation);
    for other in [
        metered("7.26", Unit::Usd),
        Choice::PayPerUse(None),
        Choice::Default,
    ] {
        assert_ne!(prepared(other.clone()).operation(), operation, "{other:?}");
    }
}
