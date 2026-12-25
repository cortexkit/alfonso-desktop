use super::*;

const READS: [&str; 4] = [
    "read-default.json",
    "read-stored.json",
    "read-not-installed.json",
    "read-unsupported.json",
];

#[test]
fn recorded_reads_pair_every_shared_selector_without_duplicates() {
    for name in READS {
        let (mut personas, owner) = connected();
        assert_eq!(
            read(&mut personas, &owner, &reply(name)),
            ReadOutcome::Applied
        );
        let applied = choices(&personas, &owner);
        assert!(applied.is_verified(), "{name}");
        for slot in applied.slots() {
            assert_ne!(slot.problem, Some(ItemProblem::Duplicate), "{name}");
            let shared = applied
                .candidates()
                .iter()
                .find(|c| c.candidate.persona == slot.slot.persona);
            assert_eq!(slot.paired.as_ref(), shared, "{name}");
        }
        for candidate in applied.candidates() {
            assert_eq!(candidate.problem, None, "{name}");
        }
        // The same private choice is offered, usable and eligible, in every read.
        let private = candidate(&personas, &owner, PRIVATE);
        assert_eq!(private.version, DIGEST);
        assert!(
            applied
                .candidates()
                .iter()
                .any(|c| c.candidate.persona == PRIVATE && c.is_pickable())
        );
    }

    let (mut personas, owner) = connected();
    read(&mut personas, &owner, &reply("read-not-installed.json"));
    let removed = &choices(&personas, &owner).slots()[0];
    assert_eq!(removed.slot.persona, CUSTOM);
    assert_eq!(removed.slot.state, SlotState::NotInstalled);
    assert_eq!(removed.problem, Some(ItemProblem::MissingVersion));
    assert_eq!(removed.paired, None);
    assert_eq!(personas.pick(&owner, CUSTOM), Err(PickBlock::SlotUnusable));
    assert!(personas.pick(&owner, WEB).is_ok());
    assert!(personas.pick(&owner, CODE).is_ok());
}

#[test]
fn restore_starters_equal_the_default_read_slots_in_order() {
    let slots = &reply("read-default.json")["result"]["slots"];
    let recorded: Vec<&str> = (0..3)
        .map(|i| slots[i]["persona"].as_str().unwrap())
        .collect();
    assert_eq!(recorded, STARTERS);
}

#[test]
fn malformed_local_selectors_make_only_that_candidate_unusable() {
    let digest = DIGEST;
    let malformed = [
        "local:persona-private-session".to_owned(),
        format!("local:persona-private-session@{}", &digest[..63]),
        format!("local:persona-private-session@{digest}a"),
        format!("local:persona-private-session@{}", digest.to_uppercase()),
        format!("local:persona-private-session@{}g", &digest[..63]),
        format!("local:persona-Private-session@{digest}"),
        format!("local:persona-private_session@{digest}"),
        format!("local:persona-private--session@{digest}"),
        format!("local:persona--private-session@{digest}"),
        format!("local:persona-private-session-@{digest}"),
        format!("local:persona-private-session@{digest}@{digest}"),
        format!("local:private-session@{digest}"),
        format!("local:persona-@{digest}"),
        format!("local:persona-{}@{digest}", "a".repeat(115)),
    ];
    let boundaries = [
        format!("local:persona-a@{digest}"),
        format!("local:persona-{}@{digest}", "a".repeat(114)),
    ];
    let mut body = reply("read-default.json");
    let candidates = body["result"]["candidates"].as_array_mut().unwrap();
    for selector in malformed.iter().chain(&boundaries) {
        candidates.push(json!({
            "description": "", "eligible": true, "persona": selector,
            "title": "Lookalike", "version": digest,
        }));
    }
    let (mut personas, owner) = connected();
    read(&mut personas, &owner, &body);
    let applied = choices(&personas, &owner);
    for c in applied.candidates() {
        let selector = c.candidate.persona.as_str();
        let expected = malformed
            .iter()
            .any(|bad| bad == selector)
            .then_some(ItemProblem::MalformedSelector);
        assert_eq!(c.problem, expected, "{selector}");
    }
    for slot in STARTERS {
        assert!(personas.pick(&owner, slot).is_ok());
    }
}

#[test]
fn missing_or_contradicting_versions_make_only_that_item_unusable() {
    let mut body = reply("read-default.json");
    let candidates = body["result"]["candidates"].as_array_mut().unwrap();
    // The private candidate's version disagrees with its digest, and a
    // Catalog candidate reports no version at all.
    candidates[6]["version"] = json!("0".repeat(64));
    candidates[3]["version"] = json!("");
    body["result"]["slots"][1]["version"] = json!("");
    let (mut personas, owner) = connected();
    read(&mut personas, &owner, &body);
    let applied = choices(&personas, &owner);
    let problems: Vec<_> = applied.candidates().iter().map(|c| c.problem).collect();
    let mismatch = Some(ItemProblem::VersionMismatch);
    assert_eq!(problems, [None, None, None, mismatch, None, None, mismatch]);
    assert_eq!(applied.slots()[1].problem, mismatch);
    assert_eq!(personas.pick(&owner, CODE), Err(PickBlock::SlotUnusable));
    // A valid ready slot can still be used alongside the bad items.
    assert!(personas.pick(&owner, CHAT).is_ok());
    assert!(personas.pick(&owner, WEB).is_ok());
}

#[test]
fn duplicates_are_judged_within_slots_and_within_candidates() {
    let mut body = default_with_slots([0, 0, 1]);
    let candidates = body["result"]["candidates"].as_array_mut().unwrap();
    let mut second_web = candidates[2].clone();
    second_web["title"] = json!("Another title");
    candidates.push(second_web);
    let (mut personas, owner) = connected();
    read(&mut personas, &owner, &body);
    let applied = choices(&personas, &owner);
    let slot_problems: Vec<_> = applied.slots().iter().map(|s| s.problem).collect();
    let duplicate = Some(ItemProblem::Duplicate);
    assert_eq!(slot_problems, [duplicate, duplicate, None]);
    let duplicated: Vec<_> = applied
        .candidates()
        .iter()
        .filter(|c| c.problem == duplicate)
        .map(|c| c.candidate.persona.as_str())
        .collect();
    assert_eq!(duplicated, [WEB, WEB]);
    assert_eq!(personas.pick(&owner, CHAT), Err(PickBlock::SlotUnusable));
    assert!(personas.pick(&owner, CODE).is_ok());
}

#[test]
fn a_pick_must_be_a_ready_chosen_slot_with_an_eligible_same_version_candidate() {
    let (mut personas, owner) = connected();
    read(&mut personas, &owner, &reply("read-unsupported.json"));
    assert_eq!(personas.pick(&owner, CUSTOM), Err(PickBlock::SlotNotReady));
    // Eligible and offered, but not one of the three choices.
    assert_eq!(personas.pick(&owner, PRIVATE), Err(PickBlock::NotChosen));

    let mut body = reply("read-default.json");
    let candidates = body["result"]["candidates"].as_array_mut().unwrap();
    candidates[0]["eligible"] = json!(false);
    candidates[1]["version"] = json!("1.1.0");
    candidates.remove(2);
    read(&mut personas, &owner, &body);
    assert_eq!(personas.pick(&owner, CHAT), Err(PickBlock::Ineligible));
    assert_eq!(personas.pick(&owner, CODE), Err(PickBlock::VersionDiffers));
    assert_eq!(personas.pick(&owner, WEB), Err(PickBlock::NoCandidate));

    read(&mut personas, &owner, &reply("read-default.json"));
    let pick = personas.pick(&owner, CHAT).unwrap();
    assert_eq!(pick.selector(), CHAT);
    assert_eq!(pick.version(), "1.0.0");
    assert_eq!(Some(pick.token()), personas.token(&owner, CHAT));
    assert_eq!(personas.check_pick(&owner, &pick), Ok(()));
    let other = OwnerKey::new("another-computer");
    assert_eq!(personas.pick(&other, CHAT), Err(PickBlock::Unverified));
}

#[test]
fn a_digestless_not_installed_slot_is_stale_and_gets_no_digest() {
    let stale = "local:persona-private-session";
    let mut body = reply("read-default.json");
    body["result"]["slots"][0] = json!({
        "description": "Not installed on this computer.",
        "persona": stale, "state": "not_installed", "title": stale,
    });
    let (mut personas, owner) = connected();
    read(&mut personas, &owner, &body);
    let applied = choices(&personas, &owner);
    let slot = &applied.slots()[0];
    assert_eq!(slot.slot.persona, stale);
    assert_eq!(slot.problem, Some(ItemProblem::StaleSelector));
    // The same-name private candidate does not pair with it.
    assert_eq!(slot.paired, None);
    assert_eq!(personas.pick(&owner, stale), Err(PickBlock::SlotUnusable));
    assert!(personas.pick(&owner, CODE).is_ok());
    assert!(personas.pick(&owner, WEB).is_ok());

    let mut draft = personas.edit(&owner).unwrap();
    assert_eq!(
        save(&mut personas, &mut draft).unwrap_err(),
        SaveBlock::UnusableSlot(0)
    );
    assert!(!personas.save_pending(&owner));
    let private = candidate(&personas, &owner, PRIVATE);
    draft.choose(0, &private);
    let (_, request) = save(&mut personas, &mut draft).unwrap();
    assert_eq!(saved_selectors(&request), json!([PRIVATE, CODE, WEB]));

    // The display rule never relaxes a session receipt.
    let mut open = recording("quick-sessions-v1.3", "open-chat.json")["reply"].clone();
    open["result"]["session"]["persona"] = json!(stale);
    assert!(matches!(
        crate::wire::quick_sessions::decode_open(&bytes(&open)),
        Err(crate::wire::quick_sessions::RowError::PersonaSelector)
    ));
}

#[test]
fn change_tokens_ignore_order_and_text_but_follow_state_and_usability() {
    let (mut personas, owner) = ready();
    let tokens = |p: &Personas| STARTERS.map(|s| p.token(&owner, s).unwrap());
    let first = tokens(&personas);
    let revision = choices(&personas, &owner).revision();
    let chat = personas.pick(&owner, CHAT).unwrap();

    read(&mut personas, &owner, &default_with_slots([2, 0, 1]));
    let mut retitled = reply("read-default.json");
    retitled["result"]["slots"][0]["title"] = json!("Chat");
    retitled["result"]["candidates"][0]["description"] = json!("Talk it over.");
    read(&mut personas, &owner, &retitled);
    assert_eq!(tokens(&personas), first);
    assert!(choices(&personas, &owner).revision() > revision);
    assert_eq!(personas.check_pick(&owner, &chat), Ok(()));

    // A second identical Chat candidate, then the original read again: Chat's
    // token moves twice and never returns, while the other selectors keep theirs.
    let mut doubled = reply("read-default.json");
    let copy = doubled["result"]["candidates"][0].clone();
    doubled["result"]["candidates"]
        .as_array_mut()
        .unwrap()
        .push(copy);
    read(&mut personas, &owner, &doubled);
    let middle = tokens(&personas);
    read(&mut personas, &owner, &reply("read-default.json"));
    let last = tokens(&personas);
    assert_ne!(middle[0], first[0]);
    assert_ne!(last[0], middle[0]);
    assert_ne!(last[0], first[0]);
    assert_eq!(&last[1..], &first[1..]);
    assert_eq!(personas.check_pick(&owner, &chat), Err(PickBlock::Changed));
    assert_eq!(
        personas.check_pick(&owner, &personas.pick(&owner, CHAT).unwrap()),
        Ok(())
    );

    // State and version changes advance the token, even when undone.
    read(&mut personas, &owner, &reply("read-stored.json"));
    let custom = personas.pick(&owner, CUSTOM).unwrap();
    let stored = personas.token(&owner, CUSTOM).unwrap();
    let web = personas.token(&owner, WEB).unwrap();
    read(&mut personas, &owner, &reply("read-unsupported.json"));
    let unsupported = personas.token(&owner, CUSTOM).unwrap();
    read(&mut personas, &owner, &reply("read-stored.json"));
    let again = personas.token(&owner, CUSTOM).unwrap();
    assert!(stored != unsupported && unsupported != again && again != stored);
    assert_eq!(personas.token(&owner, WEB), Some(web));
    assert_eq!(
        personas.check_pick(&owner, &custom),
        Err(PickBlock::Changed)
    );
    // Removal from the slots advances the removed selector's token.
    assert_ne!(personas.token(&owner, CHAT), Some(last[0]));
}

#[test]
fn only_the_latest_read_on_the_current_link_applies() {
    let (mut personas, owner) = connected();
    let (older, _) = personas.request_read(&owner).unwrap();
    let (newer, _) = personas.request_read(&owner).unwrap();
    let unsupported = bytes(&reply("read-unsupported.json"));
    assert_eq!(
        personas.read_reply(&newer, Ok(&unsupported)),
        Some(ReadOutcome::Applied)
    );
    let revision = choices(&personas, &owner).revision();
    let stored = bytes(&reply("read-stored.json"));
    assert_eq!(personas.read_reply(&older, Ok(&stored)), None);
    assert_eq!(personas.read_reply(&newer, Ok(&stored)), None);
    assert_eq!(choices(&personas, &owner).revision(), revision);
    assert_eq!(
        choices(&personas, &owner).slots()[0].slot.state,
        SlotState::Unsupported
    );
}

#[test]
fn failed_reads_change_nothing_and_never_verify() {
    let (mut personas, owner) = ready();
    let before = choices(&personas, &owner).clone();
    let tokens = STARTERS.map(|s| personas.token(&owner, s));
    let failures = [
        Err(module_error("invalid_params", None)),
        Err(CallError::DaemonTooOld {
            daemon_ver: "0.38.0".into(),
        }),
        Err(CallError::OutcomeUnknown("lost reply".into())),
        Ok(json!([{"slots": [], "candidates": []}])),
        Ok(json!({"result": {"slots": []}})),
    ];
    let expected = [
        Failure::Refused(crate::wire::quick_sessions::Refusal {
            code: crate::wire::quick_sessions::RefusalCode::InvalidParams,
            slot: crate::wire::quick_sessions::RefusalSlot::Absent,
            capability: None,
            package: None,
            version: None,
        }),
        Failure::NotSent,
        Failure::Ambiguous,
        Failure::Malformed,
        Failure::Malformed,
    ];
    for (result, failure) in failures.into_iter().zip(expected) {
        let (ticket, _) = personas.request_read(&owner).unwrap();
        let outcome = match &result {
            Ok(body) => personas.read_reply(&ticket, Ok(&bytes(body))),
            Err(error) => personas.read_reply(&ticket, Err(error)),
        };
        assert_eq!(outcome, Some(ReadOutcome::Failed(failure)));
        assert!(!personas.read_pending(&owner));
        assert_eq!(choices(&personas, &owner), &before);
        assert_eq!(STARTERS.map(|s| personas.token(&owner, s)), tokens);
    }
}

#[test]
fn link_loss_unverifies_and_no_old_read_applies() {
    let (mut personas, owner) = ready();
    let (pending, _) = personas.request_read(&owner).unwrap();
    let mut draft = personas.edit(&owner).unwrap();
    personas.link_lost(&owner, Generation::new(1));
    assert!(!choices(&personas, &owner).is_verified());
    assert!(!personas.read_pending(&owner));
    assert!(personas.request_read(&owner).is_none());
    assert_eq!(personas.pick(&owner, CHAT), Err(PickBlock::Unverified));
    let body = bytes(&reply("read-default.json"));
    assert_eq!(personas.read_reply(&pending, Ok(&body)), None);

    // A new link authorizes nothing until a read on it applies.
    personas.connect(&owner, Generation::new(2));
    assert_eq!(personas.pick(&owner, CHAT), Err(PickBlock::Unverified));
    assert_eq!(
        save(&mut personas, &mut draft).unwrap_err(),
        SaveBlock::Unverified
    );
    assert_eq!(personas.read_reply(&pending, Ok(&body)), None);
    assert!(!choices(&personas, &owner).is_verified());
    read(&mut personas, &owner, &reply("read-default.json"));
    assert!(personas.pick(&owner, CHAT).is_ok());
    // Reconnecting with the lost generation does not restore anything.
    personas.link_lost(&owner, Generation::new(2));
    personas.connect(&owner, Generation::new(2));
    assert!(personas.request_read(&owner).is_none());
}

#[test]
fn no_read_is_started_without_a_caller_request() {
    let (mut personas, owner) = connected();
    assert!(!personas.read_pending(&owner));
    personas.link_lost(&owner, Generation::new(1));
    personas.connect(&owner, Generation::new(2));
    assert!(!personas.read_pending(&owner));
    read(&mut personas, &owner, &reply("read-default.json"));
    let mut draft = personas.edit(&owner).unwrap();
    let (ticket, _) = save(&mut personas, &mut draft).unwrap();
    personas.save_reply(&ticket, Err(&CallError::OutcomeUnknown("lost".into())));
    assert!(!personas.read_pending(&owner));
    assert_eq!(personas.pick(&owner, CHAT), Err(PickBlock::Unverified));
}
