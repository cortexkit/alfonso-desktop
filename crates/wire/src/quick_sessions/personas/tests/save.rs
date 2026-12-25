use super::*;
use crate::wire::quick_sessions::{Refusal, RefusalCode};

fn chosen(personas: &mut Personas, owner: &OwnerKey, picks: [&str; 3]) -> SaveDraft {
    let mut draft = personas.edit(owner).unwrap();
    for (position, selector) in picks.into_iter().enumerate() {
        let candidate = candidate(personas, owner, selector);
        assert!(draft.choose(position, &candidate));
    }
    draft
}

fn answer(personas: &mut Personas, ticket: &SaveTicket, body: &Value) -> Option<SaveOutcome> {
    personas.save_reply(ticket, Ok(&bytes(body)))
}

/// A set-private.json receipt with one returned slot edited.
fn private_receipt(edit: impl FnOnce(&mut Value)) -> Value {
    let mut body = reply("set-private.json");
    edit(&mut body["result"]["slots"]);
    body
}

#[test]
fn set_private_serializes_exactly_and_verifies_the_reviewed_candidates() {
    let (mut personas, owner) = ready();
    let mut draft = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
    let press = personas.review(&mut draft).unwrap();
    let reviewed: Vec<&str> = press
        .reviewed()
        .iter()
        .map(|c| c.persona.as_str())
        .collect();
    assert_eq!(reviewed, [PRIVATE, WEB, CODE]);
    let (ticket, request) = personas.press(&mut draft, &press).unwrap();
    let recorded = &personas_recording("set-private.json")["request"];
    assert_eq!(request.op().name(), recorded["method"]);
    assert_eq!(request.params(), &recorded["params"]);
    assert!(personas.save_pending(&owner));
    let before = choices(&personas, &owner).revision();

    assert_eq!(
        answer(&mut personas, &ticket, &reply("set-private.json")),
        Some(SaveOutcome::Verified)
    );
    let applied = choices(&personas, &owner);
    assert!(applied.is_verified());
    assert!(applied.revision() > before);
    for (slot, candidate) in applied.slots().iter().zip(press.reviewed()) {
        assert_eq!(slot.paired.as_ref().map(|p| &p.candidate), Some(candidate));
        assert!(slot.is_sendable());
    }
    let pick = personas.pick(&owner, PRIVATE).unwrap();
    assert_eq!(pick.version(), DIGEST);
    assert!(!personas.save_pending(&owner));
    assert_eq!(
        answer(&mut personas, &ticket, &reply("set-private.json")),
        None
    );
}

#[test]
fn a_duplicated_slot_saves_only_after_it_is_chosen_explicitly() {
    let (mut personas, owner) = connected();
    read(&mut personas, &owner, &default_with_slots([0, 0, 1]));
    assert_eq!(personas.pick(&owner, CHAT), Err(PickBlock::SlotUnusable));
    let mut draft = personas.edit(&owner).unwrap();
    let web = candidate(&personas, &owner, WEB);
    draft.choose(1, &web);
    // Removing the collision elsewhere does not repair slot 0.
    assert_eq!(
        save(&mut personas, &mut draft).unwrap_err(),
        SaveBlock::UnusableSlot(0)
    );
    assert!(!personas.save_pending(&owner));
    let chat = candidate(&personas, &owner, CHAT);
    draft.choose(0, &chat);
    let (_, request) = save(&mut personas, &mut draft).unwrap();
    assert_eq!(saved_selectors(&request), json!([CHAT, WEB, CODE]));
}

#[test]
fn a_missing_slot_stays_visible_and_can_be_replaced() {
    let (mut personas, owner) = connected();
    read(&mut personas, &owner, &reply("read-not-installed.json"));
    let mut draft = personas.edit(&owner).unwrap();
    assert_eq!(draft.slot(0), Some(DraftChoice::Configured(0)));
    assert_eq!(
        save(&mut personas, &mut draft).unwrap_err(),
        SaveBlock::UnusableSlot(0)
    );
    let chat = candidate(&personas, &owner, CHAT);
    draft.choose(0, &chat);
    assert_eq!(draft.slot(0), Some(DraftChoice::Chosen(CHAT)));
    let (_, request) = save(&mut personas, &mut draft).unwrap();
    assert_eq!(saved_selectors(&request), json!([CHAT, WEB, CODE]));
}

#[test]
fn untouched_unusable_slots_and_repeated_choices_block_saving() {
    let (mut personas, owner) = connected();
    read(&mut personas, &owner, &reply("read-unsupported.json"));
    let mut draft = personas.edit(&owner).unwrap();
    assert_eq!(
        save(&mut personas, &mut draft).unwrap_err(),
        SaveBlock::UnusableSlot(0)
    );
    // An ineligible candidate cannot be chosen into a position.
    let custom = candidate(&personas, &owner, CUSTOM);
    draft.choose(0, &custom);
    assert_eq!(
        save(&mut personas, &mut draft).unwrap_err(),
        SaveBlock::UnusableSlot(0)
    );
    let code = candidate(&personas, &owner, CODE);
    draft.choose(0, &code);
    assert_eq!(
        save(&mut personas, &mut draft).unwrap_err(),
        SaveBlock::DuplicateChoice
    );
    assert!(!personas.save_pending(&owner));
}

#[test]
fn restored_starters_save_like_any_pick_and_an_ineligible_starter_blocks() {
    let (mut personas, owner) = connected();
    read(&mut personas, &owner, &reply("read-stored.json"));
    let mut draft = personas.edit(&owner).unwrap();
    draft.restore_starters();
    assert_eq!(
        (0..3).map(|i| draft.slot(i).unwrap()).collect::<Vec<_>>(),
        STARTERS.map(DraftChoice::Chosen)
    );
    let (_, request) = save(&mut personas, &mut draft).unwrap();
    assert_eq!(saved_selectors(&request), json!(STARTERS));

    let (mut personas, owner) = connected();
    let mut body = reply("read-stored.json");
    body["result"]["candidates"][1]["eligible"] = json!(false);
    read(&mut personas, &owner, &body);
    let mut draft = personas.edit(&owner).unwrap();
    draft.restore_starters();
    assert_eq!(
        save(&mut personas, &mut draft).unwrap_err(),
        SaveBlock::UnusableSlot(1)
    );
    assert!(!personas.save_pending(&owner));
}

#[test]
fn local_save_blocks_send_nothing_and_keep_the_draft() {
    let (mut personas, owner) = ready();
    let mut first = chosen(&mut personas, &owner, [CUSTOM, WEB, CODE]);
    let mut second = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
    let kept = draft_slots(&second);

    let (ticket, _) = save(&mut personas, &mut first).unwrap();
    assert_eq!(
        save(&mut personas, &mut second).unwrap_err(),
        SaveBlock::SaveInFlight
    );
    answer(&mut personas, &ticket, &reply("set-accepted.json"));
    assert_eq!(
        save(&mut personas, &mut second).unwrap_err(),
        SaveBlock::RevisionChanged
    );
    assert_eq!(draft_slots(&second), kept);

    // The stale press of a fresh editor, the lost link, and Unverified choices.
    let mut third = personas.edit(&owner).unwrap();
    let press = personas.review(&mut third).unwrap();
    third.cancel_review();
    assert_eq!(
        personas.press(&mut third, &press).unwrap_err(),
        SaveBlock::StalePress
    );
    personas.link_lost(&owner, Generation::new(1));
    assert_eq!(
        save(&mut personas, &mut third).unwrap_err(),
        SaveBlock::LinkUnusable
    );
    personas.connect(&owner, Generation::new(2));
    assert_eq!(
        save(&mut personas, &mut third).unwrap_err(),
        SaveBlock::Unverified
    );
    assert!(!personas.save_pending(&owner));
    assert_eq!(draft_slots(&second), kept);
}

#[test]
fn a_save_press_is_single_use_and_bound_to_its_review() {
    let (mut personas, owner) = ready();
    let mut draft = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
    let chat = candidate(&personas, &owner, CHAT);
    let edits: [fn(&mut SaveDraft, &Candidate); 4] = [
        |draft, chat| assert!(draft.choose(0, chat)),
        |draft, _| draft.restore_starters(),
        |draft, _| assert!(draft.swap(0, 2)),
        |draft, _| draft.cancel_review(),
    ];
    for edit in edits {
        let press = personas.review(&mut draft).unwrap();
        edit(&mut draft, &chat);
        assert_eq!(
            personas.press(&mut draft, &press).unwrap_err(),
            SaveBlock::StalePress
        );
        assert!(!personas.save_pending(&owner));
    }

    // Another editor's press, a refused save's press and a used press.
    let mut other = personas.edit(&owner).unwrap();
    let press = personas.review(&mut draft).unwrap();
    assert_eq!(
        personas.press(&mut other, &press).unwrap_err(),
        SaveBlock::StalePress
    );
    let (ticket, _) = personas.press(&mut draft, &press).unwrap();
    let refused = recorded_refusal("set-not-installed.json");
    assert!(matches!(
        personas.save_reply(&ticket, Err(&refused)),
        Some(SaveOutcome::Refused { .. })
    ));
    assert_eq!(
        personas.press(&mut draft, &press).unwrap_err(),
        SaveBlock::StalePress
    );
    assert!(!personas.save_pending(&owner));
    let (_, request) = save(&mut personas, &mut draft).unwrap();
    // The edits above left the editor holding Code-web, Code and Chat.
    assert_eq!(saved_selectors(&request), json!([WEB, CODE, CHAT]));
}

#[test]
fn a_press_for_another_review_leaves_the_open_review_usable() {
    let (mut personas, owner) = ready();
    let mut draft = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
    let mut other = chosen(&mut personas, &owner, [CUSTOM, WEB, CODE]);
    let older = personas.review(&mut draft).unwrap();
    let current = personas.review(&mut draft).unwrap();
    let others = personas.review(&mut other).unwrap();

    // A queued press for an earlier review of the same editor, and presses
    // crossed between editors, are stale and must not use up an open review.
    let stale = [
        personas.press(&mut draft, &older),
        personas.press(&mut draft, &others),
        personas.press(&mut other, &current),
    ];
    for result in stale {
        assert_eq!(result.unwrap_err(), SaveBlock::StalePress);
    }
    assert!(!personas.save_pending(&owner));
    let sent = personas.press(&mut draft, &current);
    assert!(
        sent.is_ok(),
        "a stale press used up the open review: {sent:?}"
    );
    let (_, request) = sent.unwrap();
    assert_eq!(saved_selectors(&request), json!([PRIVATE, WEB, CODE]));
    assert_eq!(
        personas.press(&mut draft, &current).unwrap_err(),
        SaveBlock::StalePress
    );
    // The other editor's review was still open: its press is used up by the
    // save-in-flight block, and cannot be replayed afterwards.
    assert_eq!(
        personas.press(&mut other, &others).unwrap_err(),
        SaveBlock::SaveInFlight
    );
    assert_eq!(
        personas.press(&mut other, &others).unwrap_err(),
        SaveBlock::StalePress
    );
}

/// An edit of a recorded JSON body, applied before it is replayed.
type Edit = fn(&mut Value);

/// The current read's candidates edited, with the slots the computer holds
/// after storing set-private.json.
fn after_private_save(edit: Edit) -> Value {
    let mut body = reply("read-default.json");
    edit(&mut body["result"]["candidates"]);
    body["result"]["slots"] = reply("set-private.json")["result"]["slots"].clone();
    body
}

#[test]
fn a_read_during_the_save_that_changes_a_reviewed_candidate_leaves_choices_unverified() {
    // Candidate 2 of read-default.json is Code-web, reviewed for position 1.
    let changes: [(Edit, PickBlock); 4] = [
        (
            |candidates| {
                candidates.as_array_mut().unwrap().remove(2);
            },
            PickBlock::NoCandidate,
        ),
        (
            |candidates| {
                let copy = candidates[2].clone();
                candidates.as_array_mut().unwrap().push(copy);
            },
            PickBlock::CandidateUnusable,
        ),
        (
            |candidates| candidates[2]["eligible"] = json!(false),
            PickBlock::Ineligible,
        ),
        (
            |candidates| candidates[2]["version"] = json!("1.1.0"),
            PickBlock::VersionDiffers,
        ),
    ];
    for (change, block) in changes {
        let (mut personas, owner) = ready();
        let code = personas.token(&owner, CODE);
        let mut draft = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
        let (ticket, _) = save(&mut personas, &mut draft).unwrap();
        let latest = after_private_save(change);
        assert_eq!(read(&mut personas, &owner, &latest), ReadOutcome::Applied);
        assert_eq!(
            answer(&mut personas, &ticket, &reply("set-private.json")),
            Some(SaveOutcome::CandidatesChanged),
            "{block:?}"
        );
        let applied = choices(&personas, &owner);
        assert_eq!(slot_selectors(&personas, &owner), [PRIVATE, WEB, CODE]);
        assert!(!applied.is_verified(), "{block:?}");
        assert!(!applied.slots()[1].is_sendable(), "{block:?}");
        assert_eq!(personas.pick(&owner, WEB), Err(PickBlock::Unverified));

        // A fresh read verifies again, and only the changed choice is blocked.
        read(&mut personas, &owner, &latest);
        assert_eq!(personas.pick(&owner, WEB), Err(block));
        assert!(personas.pick(&owner, PRIVATE).is_ok(), "{block:?}");
        assert!(personas.pick(&owner, CODE).is_ok(), "{block:?}");
        assert_eq!(personas.token(&owner, CODE), code, "{block:?}");
    }
}

#[test]
fn a_read_during_the_save_with_unchanged_facts_still_verifies() {
    let (mut personas, owner) = ready();
    let code = personas.token(&owner, CODE);
    let mut draft = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
    let (ticket, _) = save(&mut personas, &mut draft).unwrap();
    read(
        &mut personas,
        &owner,
        &after_private_save(|candidates| {
            candidates[2]["title"] = json!("Code on the web");
            candidates[2]["description"] = json!("Another description.");
        }),
    );
    assert_eq!(
        answer(&mut personas, &ticket, &reply("set-private.json")),
        Some(SaveOutcome::Verified)
    );
    assert!(choices(&personas, &owner).is_verified());
    assert!(personas.pick(&owner, WEB).is_ok());
    assert!(personas.pick(&owner, PRIVATE).is_ok());
    assert_eq!(personas.token(&owner, CODE), code);
}

#[test]
fn a_receipt_on_another_version_or_state_commits_but_leaves_choices_unverified() {
    let version: fn(&mut Value) = |slots| slots[1]["version"] = json!("1.1.0");
    let state: fn(&mut Value) = |slots| slots[2]["state"] = json!("unsupported");
    for (edit, name) in [(version, "version"), (state, "state")] {
        let (mut personas, owner) = ready();
        let mut draft = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
        let (ticket, _) = save(&mut personas, &mut draft).unwrap();
        assert_eq!(
            answer(&mut personas, &ticket, &private_receipt(edit)),
            Some(SaveOutcome::ChangedOnSave),
            "{name}"
        );
        assert!(!choices(&personas, &owner).is_verified(), "{name}");
        assert_eq!(slot_selectors(&personas, &owner), [PRIVATE, WEB, CODE]);
        assert_eq!(personas.pick(&owner, PRIVATE), Err(PickBlock::Unverified));
    }
}

#[test]
fn a_receipt_for_another_triple_commits_nothing() {
    let (mut personas, owner) = ready();
    let revision = choices(&personas, &owner).revision();
    let mut draft = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
    let (ticket, _) = save(&mut personas, &mut draft).unwrap();
    let reordered = private_receipt(|slots| slots.as_array_mut().unwrap().swap(1, 2));
    assert_eq!(
        answer(&mut personas, &ticket, &reordered),
        Some(SaveOutcome::OtherTriple)
    );
    assert_eq!(choices(&personas, &owner).revision(), revision);
    assert_eq!(slot_selectors(&personas, &owner), STARTERS);
    assert!(!choices(&personas, &owner).is_verified());
    assert_eq!(personas.pick(&owner, CHAT), Err(PickBlock::Unverified));
    assert_eq!(
        save(&mut personas, &mut draft).unwrap_err(),
        SaveBlock::Unverified
    );
    read(&mut personas, &owner, &reply("read-default.json"));
    assert!(personas.pick(&owner, CHAT).is_ok());
}

#[test]
fn a_save_not_sent_changes_nothing_and_a_fresh_press_sends_once() {
    let (mut personas, owner) = ready();
    let before = choices(&personas, &owner).clone();
    let mut draft = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
    let kept = draft_slots(&draft);
    let press = personas.review(&mut draft).unwrap();
    let (ticket, _) = personas.press(&mut draft, &press).unwrap();
    let not_sent = CallError::DaemonTooOld {
        daemon_ver: "0.38.0".into(),
    };
    assert_eq!(
        personas.save_reply(&ticket, Err(&not_sent)),
        Some(SaveOutcome::NotSent)
    );
    assert_eq!(choices(&personas, &owner), &before);
    assert_eq!(draft_slots(&draft), kept);
    // The press already sent once; its NotSent result does not reopen it.
    assert_eq!(
        personas.press(&mut draft, &press).unwrap_err(),
        SaveBlock::StalePress
    );
    assert!(!personas.save_pending(&owner));
    let (_, request) = save(&mut personas, &mut draft).unwrap();
    assert_eq!(saved_selectors(&request), json!([PRIVATE, WEB, CODE]));
    assert_eq!(
        save(&mut personas, &mut draft).unwrap_err(),
        SaveBlock::SaveInFlight
    );
}

#[test]
fn unclear_saves_leave_the_choices_unverified() {
    let lost = CallError::OutcomeUnknown("lost reply".into());
    for result in [
        Err(&lost),
        Ok(&json!({"result": [[]]})),
        Ok(&json!({"result": {}})),
    ] {
        let (mut personas, owner) = ready();
        let mut draft = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
        let (ticket, _) = save(&mut personas, &mut draft).unwrap();
        let outcome = match result {
            Err(error) => personas.save_reply(&ticket, Err(error)),
            Ok(body) => answer(&mut personas, &ticket, body),
        };
        let expected = if result.is_err() {
            SaveOutcome::Ambiguous
        } else {
            SaveOutcome::Malformed
        };
        assert_eq!(outcome, Some(expected));
        assert!(!choices(&personas, &owner).is_verified());
        assert_eq!(personas.pick(&owner, CHAT), Err(PickBlock::Unverified));
        // A failed read afterwards does not verify them again.
        let (read, _) = personas.request_read(&owner).unwrap();
        personas.read_reply(&read, Err(&lost));
        assert!(!choices(&personas, &owner).is_verified());
    }

    // Loss before the reply: Unverified, and the late receipt applies nothing.
    let (mut personas, owner) = ready();
    let mut draft = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
    let (ticket, _) = save(&mut personas, &mut draft).unwrap();
    personas.link_lost(&owner, Generation::new(1));
    assert!(!personas.save_pending(&owner));
    personas.connect(&owner, Generation::new(2));
    assert_eq!(
        answer(&mut personas, &ticket, &reply("set-private.json")),
        None
    );
    assert!(!choices(&personas, &owner).is_verified());
    assert_eq!(slot_selectors(&personas, &owner), STARTERS);
}

#[test]
fn refusals_mark_a_slot_or_the_whole_draft_and_keep_everything() {
    let slot = |value: Value| Some(json!({ "slot": value }));
    let cases = [
        (
            recorded_refusal("set-delivery-unsupported.json"),
            RefusalTarget::Slot(0),
        ),
        (
            recorded_refusal("set-not-a-session.json"),
            RefusalTarget::Slot(1),
        ),
        (
            recorded_refusal("set-not-installed.json"),
            RefusalTarget::Slot(2),
        ),
        (
            recorded_refusal("set-wrong-count.json"),
            RefusalTarget::WholeDraft,
        ),
        (
            module_error("persona_not_installed", slot(json!(-1))),
            RefusalTarget::MalformedDetail,
        ),
        (
            module_error("persona_not_installed", slot(json!(3))),
            RefusalTarget::MalformedDetail,
        ),
        (
            module_error("persona_not_installed", slot(json!(1.5))),
            RefusalTarget::MalformedDetail,
        ),
    ];
    for (error, target) in cases {
        let (mut personas, owner) = ready();
        let before = choices(&personas, &owner).clone();
        let mut draft = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
        let kept = draft_slots(&draft);
        let (ticket, _) = save(&mut personas, &mut draft).unwrap();
        let Some(SaveOutcome::Refused { target: actual, .. }) =
            personas.save_reply(&ticket, Err(&error))
        else {
            panic!("expected a refusal for {target:?}");
        };
        assert_eq!(actual, target);
        assert_eq!(choices(&personas, &owner), &before);
        assert_eq!(draft_slots(&draft), kept);
        assert!(!personas.save_pending(&owner));
    }
}

#[test]
fn eligibility_and_refusal_details_are_kept_as_given() {
    let mut body = reply("read-default.json");
    body["result"]["candidates"][5]["reason"] = json!({
        "code": "persona_not_installed", "package": "@example/base", "version": "2.0.0",
    });
    let (mut personas, owner) = connected();
    read(&mut personas, &owner, &body);
    let search = candidate(&personas, &owner, "@example/session-search");
    assert!(!search.eligible);
    let reason = search.reason.unwrap();
    assert_eq!(reason.code, RefusalCode::PersonaNotInstalled);
    assert_eq!(reason.package.as_deref(), Some("@example/base"));
    assert_eq!(reason.version.as_deref(), Some("2.0.0"));

    let mut draft = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
    let (ticket, _) = save(&mut personas, &mut draft).unwrap();
    let detail = json!({"slot": 0, "package": "@example/base", "version": "2.0.0"});
    let error = module_error("persona_not_installed", Some(detail));
    assert_eq!(
        personas.save_reply(&ticket, Err(&error)),
        Some(SaveOutcome::Refused {
            refusal: Refusal {
                code: RefusalCode::PersonaNotInstalled,
                slot: crate::wire::quick_sessions::RefusalSlot::Index(0),
                capability: None,
                package: Some("@example/base".into()),
                version: Some("2.0.0".into()),
            },
            target: RefusalTarget::Slot(0),
        })
    );
}

#[test]
fn two_windows_never_overwrite_each_other_silently() {
    let (mut personas, owner) = ready();
    let mut a = chosen(&mut personas, &owner, [CUSTOM, WEB, CODE]);
    let mut b = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
    let kept = draft_slots(&b);
    let (older_read, _) = personas.request_read(&owner).unwrap();
    let (ticket, request) = save(&mut personas, &mut a).unwrap();
    assert_eq!(
        request.params(),
        &personas_recording("set-accepted.json")["request"]["params"]
    );
    assert_eq!(
        save(&mut personas, &mut b).unwrap_err(),
        SaveBlock::SaveInFlight
    );
    assert_eq!(
        answer(&mut personas, &ticket, &reply("set-accepted.json")),
        Some(SaveOutcome::Verified)
    );
    // A read issued before the save's result cannot replace it.
    let stale = bytes(&reply("read-default.json"));
    assert_eq!(personas.read_reply(&older_read, Ok(&stale)), None);
    assert_eq!(slot_selectors(&personas, &owner), [CUSTOM, WEB, CODE]);
    // B was based on read-default.json and must start again from the new choices.
    assert_eq!(
        save(&mut personas, &mut b).unwrap_err(),
        SaveBlock::RevisionChanged
    );
    assert_eq!(draft_slots(&b), kept);
    assert!(!personas.save_pending(&owner));

    // An unclear save blocks every window until a fresh read.
    let mut c = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
    let (ticket, _) = save(&mut personas, &mut c).unwrap();
    let lost = CallError::OutcomeUnknown("lost reply".into());
    personas.save_reply(&ticket, Err(&lost));
    assert_eq!(personas.pick(&owner, WEB), Err(PickBlock::Unverified));
    let mut d = personas.edit(&owner).unwrap();
    assert_eq!(
        save(&mut personas, &mut d).unwrap_err(),
        SaveBlock::Unverified
    );
    read(&mut personas, &owner, &reply("read-stored.json"));
    assert!(personas.pick(&owner, WEB).is_ok());
}

#[test]
fn an_old_read_or_save_after_a_link_replacement_releases_nothing() {
    let (mut personas, owner) = ready();
    let mut draft = chosen(&mut personas, &owner, [CUSTOM, WEB, CODE]);
    let (old_save, _) = save(&mut personas, &mut draft).unwrap();
    let (old_read, _) = personas.request_read(&owner).unwrap();
    personas.connect(&owner, Generation::new(2));
    read(&mut personas, &owner, &reply("read-default.json"));
    let revision = choices(&personas, &owner).revision();
    let mut fresh = chosen(&mut personas, &owner, [PRIVATE, WEB, CODE]);
    let (new_save, _) = save(&mut personas, &mut fresh).unwrap();
    let (new_read, _) = personas.request_read(&owner).unwrap();

    assert_eq!(
        answer(&mut personas, &old_save, &reply("set-accepted.json")),
        None
    );
    let stored = bytes(&reply("read-stored.json"));
    assert_eq!(personas.read_reply(&old_read, Ok(&stored)), None);
    assert!(personas.save_pending(&owner));
    assert!(personas.read_pending(&owner));
    assert_eq!(choices(&personas, &owner).revision(), revision);
    assert_eq!(
        answer(&mut personas, &new_save, &reply("set-private.json")),
        Some(SaveOutcome::Verified)
    );
    assert!(!personas.read_pending(&owner));
    assert_eq!(personas.read_reply(&new_read, Ok(&stored)), None);
}
