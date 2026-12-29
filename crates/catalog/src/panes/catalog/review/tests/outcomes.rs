//! How each recorded way a review or its approval can end moves the dialog
//! on: its words, what recovers, whether the next review names the one
//! that ended, and that its key is never sent again.

use super::lifetime::{absent, current, keys, press, shown};
use super::*;
use crate::wire::projects::review::{apply_reply, compare_reply, status_reply};

/// A module's refusal with `code` and no detail, as the service sends one.
fn refusal(code: &str) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(
        serde_json::from_value(json!({"code": code, "detail": null, "message": "refused"}))
            .unwrap(),
    ))
}

/// The id a recording names.
fn id(text: &str) -> ReviewId {
    ReviewId::try_from(text.to_owned()).unwrap()
}

/// The request for a review of the recorded prepare `case`'s change,
/// naming `replaces`.
fn prepare_of(name: &str, case: &str, replaces: Option<&str>) -> String {
    body(&opened(name, case).prepare(replaces.map(id).as_ref()))
}

/// The line the dialog shows in place of a review.
fn point(dialog: &Opened, attempts: &Attempts) -> Point {
    let installed = absent();
    dialog
        .view(attempts, &current(&installed, 1))
        .point
        .expect("a line in place of a review")
}

/// The hello-skill review, approved under `key`, and the session holding
/// its approval.
fn approved(key: &str) -> (Opened, Attempts) {
    let mut attempts = Attempts::default();
    let mut dialog = shown(
        "states.json",
        "phone-prepare",
        result("states.json", "phone-prepare"),
        &attempts,
        key,
    );
    let installed = absent();
    press(&mut dialog, &mut attempts, &current(&installed, 1)).unwrap();
    (dialog, attempts)
}

/// Whether the key of an approval that ended can ever be sent, or read by,
/// again.
fn retired(attempts: &mut Attempts, key: &str) -> bool {
    let attempt = attempts.get(key).unwrap().clone();
    !attempts.bind(attempt) && attempts.check_status(key).is_none()
}

#[test]
fn a_changed_review_shows_what_changed_and_needs_a_new_press_and_key() {
    let mut attempts = Attempts::default();
    let installed = absent();
    let now = current(&installed, 1);
    let mut dialog = shown(
        "refusals.json",
        "prepare-flow",
        result("refusals.json", "prepare-flow"),
        &attempts,
        "changed",
    );
    let before = dialog.drawn(&attempts, &now);
    let sent = press(&mut dialog, &mut attempts, &now).unwrap();
    assert_eq!(
        body(&sent.request),
        request("refusals.json", "apply-changed")
    );
    assert!(attempts.apply_answered(
        "changed",
        apply_reply(result("refusals.json", "apply-changed"))
    ));
    // Until the poll step moves the dialog on, it already says so.
    assert_eq!(point(&dialog, &attempts).label, "The review changed");
    let mut keys = keys(&["fresh"]);
    assert_eq!(dialog.poll(&attempts, &now, &mut keys), None);
    let view = dialog.view(&attempts, &now);
    assert_eq!(
        view.banner,
        Some(Banner {
            label: "The review changed".into(),
            facts: vec![
                "New warning for @example/flow-remind-at 1.0.0: Now also posts to the team channel."
                    .into()
            ],
            closing: Some("Check the revised list before continuing."),
        })
    );
    assert_eq!(view.heading, "Install this automation?");
    assert_eq!(
        dialog.reviewed().unwrap().review().review_id,
        id("<review-2>")
    );
    // No approval goes out on its own, and a press drawn before the change
    // approves nothing.
    assert_eq!(
        dialog.dispatch(&before, &now, &mut attempts, |_| true),
        Err(Held::Stale)
    );
    assert!(retired(&mut attempts, "changed"));
    // A fresh press approves the changed review under its own key; under
    // the old one, the service refuses it as a conflict (as recorded).
    let sent = press(&mut dialog, &mut attempts, &now).unwrap();
    assert_eq!(sent.key, "fresh");
    assert_eq!(
        body(&sent.request),
        request("refusals.json", "request-key-conflict")
            .replace(r#""request_key":"changed""#, r#""request_key":"fresh""#)
    );
}

#[test]
fn what_changed_is_a_typed_difference_between_the_two_reviews() {
    let first = reviewed("refusals.json", "prepare-flow");
    let detail = answer("refusals.json", "apply-changed")["detail"].clone();
    let revised = Reviewed::new(
        opened("refusals.json", "prepare-flow"),
        &here(),
        decoded(&json!({ "result": detail })),
    );
    // The review's id, its digest and its script's handle differ, and are
    // never a difference.
    assert_eq!(
        differences(first.assessment(), revised.assessment()),
        vec![Difference::Warning {
            package: "@example/flow-remind-at".into(),
            version: "1.0.0".into(),
            warning: "Now also posts to the team channel.".into(),
        }]
    );
    let skill = reviewed("states.json", "phone-prepare");
    let installed = changed("states.json", "phone-prepare", |review| {
        review["packages"][0]["status"] = json!("present");
        review["packages"][0]["publisher"]["scope"] = json!("@other");
    });
    let found = differences(skill.assessment(), installed.assessment());
    assert_eq!(
        found.iter().map(Difference::words).collect::<Vec<_>>(),
        [
            "@example/hello-skill 1.0.0 is already installed.",
            "The publisher information for @example/hello-skill 1.0.0 changed.",
        ]
    );
    let moved = changed("states.json", "phone-prepare", |review| {
        review["packages"][0]["version"] = json!("1.0.1");
    });
    assert_eq!(
        differences(skill.assessment(), moved.assessment()),
        vec![
            Difference::Added {
                package: "@example/hello-skill".into(),
                version: "1.0.1".into(),
            },
            Difference::Dropped {
                package: "@example/hello-skill".into(),
                version: "1.0.0".into(),
            },
        ]
    );
    assert!(differences(skill.assessment(), skill.assessment()).is_empty());
}

#[test]
fn each_difference_reads_as_one_sentence() {
    let package = || "@example/flow".to_owned();
    let version = || "2.0.0".to_owned();
    let warning = || "Posts to the team channel.".to_owned();
    let cases = [
        (
            Difference::Added {
                package: package(),
                version: version(),
            },
            "Now includes @example/flow 2.0.0.",
        ),
        (
            Difference::Dropped {
                package: package(),
                version: version(),
            },
            "No longer includes @example/flow 2.0.0.",
        ),
        (
            Difference::Change {
                package: package(),
                version: version(),
                before: Some(FleetChange::AlreadyInstalled),
                after: Some(FleetChange::Added),
            },
            "@example/flow 2.0.0 will be installed.",
        ),
        (
            Difference::Change {
                package: package(),
                version: version(),
                before: Some(FleetChange::Added),
                after: Some(FleetChange::Updated {
                    from: "1.0.0".into(),
                }),
            },
            "@example/flow will be updated from 1.0.0 to 2.0.0.",
        ),
        (
            Difference::Publisher {
                package: package(),
                version: version(),
            },
            "The publisher information for @example/flow 2.0.0 changed.",
        ),
        (
            Difference::Warning {
                package: package(),
                version: version(),
                warning: warning(),
            },
            "New warning for @example/flow 2.0.0: Posts to the team channel.",
        ),
        (
            Difference::WarningDropped {
                package: package(),
                version: version(),
                warning: warning(),
            },
            "Warning removed for @example/flow 2.0.0: Posts to the team channel.",
        ),
        (
            Difference::Access {
                package: package(),
                version: version(),
            },
            "The permissions for @example/flow 2.0.0 changed.",
        ),
        (
            Difference::Described {
                package: package(),
                version: version(),
            },
            "The description of @example/flow 2.0.0 changed.",
        ),
        (
            Difference::Script {
                package: package(),
                version: version(),
            },
            "The source code of @example/flow 2.0.0 changed.",
        ),
        (
            Difference::Report {
                label: "Flows (Automations)".into(),
            },
            "The report from Flows (Automations) changed.",
        ),
        (
            Difference::Archives { package: package() },
            "The update files for @example/flow changed.",
        ),
        (Difference::Uses, "The number of uses changed."),
    ];
    for (difference, words) in cases {
        assert_eq!(difference.words(), words);
    }
}

#[test]
fn a_replaced_review_is_read_by_its_id_and_shown_with_a_new_key() {
    let mut attempts = Attempts::default();
    let installed = absent();
    let now = current(&installed, 1);
    let mut dialog = shown(
        "refusals.json",
        "prepare-first",
        result("refusals.json", "prepare-first"),
        &attempts,
        "first",
    );
    let sent = press(&mut dialog, &mut attempts, &now).unwrap();
    assert_eq!(
        body(&sent.request),
        request("refusals.json", "apply-replaced-first")
    );
    assert!(attempts.apply_answered(
        "first",
        apply_reply(result("refusals.json", "apply-replaced-first"))
    ));
    let mut keys = keys(&["second"]);
    let get = dialog.poll(&attempts, &now, &mut keys).unwrap();
    assert_eq!(get.route, ROUTE);
    assert_eq!(
        body(&get.request),
        r#"{"method":"catalog.review_get","params":{"review_id":"<review-4>"}}"#
    );
    let view = dialog.view(&attempts, &now);
    assert_eq!(view.heading, "Review installation");
    // The replacement has the same digest: the same content under a new
    // id. It is shown as changed all the same, and needs its own press.
    let reply = review_reply(
        Op::CatalogReviewGet,
        result("refusals.json", "prepare-replacement"),
    );
    assert_eq!(
        dialog.prepared(&here(), get.ticket, reply, &attempts, &mut keys),
        None
    );
    let view = dialog.view(&attempts, &now);
    assert_eq!(
        view.banner,
        Some(Banner {
            label: "The review changed".into(),
            facts: Vec::new(),
            closing: Some("Check the revised list before continuing."),
        })
    );
    assert!(retired(&mut attempts, "first"));
    let sent = press(&mut dialog, &mut attempts, &now).unwrap();
    assert_eq!(
        body(&sent.request),
        request("refusals.json", "apply-expired")
            .replace(r#""request_key":"expired""#, r#""request_key":"second""#)
    );
}

#[test]
fn a_replacement_pointing_to_itself_does_not_keep_reading() {
    let mut attempts = Attempts::default();
    let inventory = absent();
    let now = current(&inventory, 1);
    let mut dialog = shown(
        "refusals.json",
        "prepare-first",
        result("refusals.json", "prepare-first"),
        &attempts,
        "first",
    );
    press(&mut dialog, &mut attempts, &now).unwrap();
    assert!(attempts.apply_answered(
        "first",
        apply_reply(result("refusals.json", "apply-replaced-first"))
    ));
    let mut keys = keys(&[]);
    let get = dialog.poll(&attempts, &now, &mut keys).unwrap();
    assert!(body(&get.request).contains("<review-4>"));
    let same = Reply::Refused(wire::Refusal::ReviewReplaced(Ok(id("<review-4>"))));
    assert_eq!(
        dialog.prepared(&here(), get.ticket, same, &attempts, &mut keys),
        None
    );
    assert_eq!(dialog.drawn(&attempts, &now).tuple(), None);
    assert!(dialog.again(&attempts).is_some());
}

/// Makes one answer to a read of a review by its id.
type ReadById = Box<dyn Fn() -> Reply<Review>>;

#[test]
fn a_read_by_id_that_names_or_carries_yet_another_review_is_never_followed() {
    // A read by id answers with the review, or says the service no longer
    // has it. The refusals below that say the review changed or was
    // replaced can't come from it, and an unreadable answer is no review:
    // none of them leads to another read or a review shown, and neither
    // does the service saying it has no such review.
    let carried = || {
        wire::Refusal::ReviewChanged(Ok(Box::new(decoded(&answer(
            "refusals.json",
            "prepare-replacement",
        )))))
    };
    let cases: [(&str, ReadById, &str); 6] = [
        (
            "the recorded refusal naming the same review",
            Box::new(|| {
                review_reply(
                    Op::CatalogReviewGet,
                    result("refusals.json", "apply-replaced-first"),
                )
            }),
            "The review changed",
        ),
        (
            "naming another review",
            Box::new(|| Reply::Refused(wire::Refusal::ReviewReplaced(Ok(id("<review-5>"))))),
            "The review changed",
        ),
        (
            "carrying a review",
            Box::new(move || Reply::Refused(carried())),
            "The review changed",
        ),
        (
            "changed with nothing readable",
            Box::new(|| {
                Reply::Refused(wire::Refusal::ReviewChanged(Err(Failure::Malformed(
                    "no detail".into(),
                ))))
            }),
            "The review changed",
        ),
        (
            "no such review",
            Box::new(|| {
                review_reply(
                    Op::CatalogReviewGet,
                    result("refusals.json", "apply-expired"),
                )
            }),
            "This review has expired.",
        ),
        (
            "unreadable",
            Box::new(|| review_reply(Op::CatalogReviewGet, Ok(b"{}".to_vec()))),
            "Some packages couldn\u{2019}t be checked.",
        ),
    ];
    for (why, reply, label) in cases {
        let mut attempts = Attempts::default();
        let installed = absent();
        let now = current(&installed, 1);
        let mut dialog = shown(
            "refusals.json",
            "prepare-first",
            result("refusals.json", "prepare-first"),
            &attempts,
            "first",
        );
        press(&mut dialog, &mut attempts, &now).unwrap();
        attempts.apply_answered(
            "first",
            apply_reply(result("refusals.json", "apply-replaced-first")),
        );
        // The refused approval leads to exactly one read, of the review
        // named.
        let mut keys = keys(&[]);
        let mut requests = vec![dialog.poll(&attempts, &now, &mut keys).unwrap()];
        assert_eq!(
            body(&requests[0].request),
            r#"{"method":"catalog.review_get","params":{"review_id":"<review-4>"}}"#
        );
        // Its impossible answer leads to none: no further read, and no
        // review taken from it.
        requests.extend(dialog.prepared(
            &here(),
            requests[0].ticket,
            reply(),
            &attempts,
            &mut keys,
        ));
        requests.extend(dialog.poll(&attempts, &now, &mut keys));
        assert_eq!(requests.len(), 1, "{why}");
        assert!(dialog.reviewed().is_none(), "{why}");
        assert_eq!(dialog.drawn(&attempts, &now).tuple(), None);
        assert_eq!(
            point(&dialog, &attempts),
            Point {
                busy: false,
                label: label.into(),
                aside: None,
                act: Some(Act::ReviewAgain),
            },
            "{why}"
        );
        // Review again: one request, naming neither the replaced review nor
        // the one read.
        requests.extend(dialog.again(&attempts));
        assert_eq!(requests.len(), 2, "{why}");
        assert_eq!(
            body(&requests[1].request),
            request("refusals.json", "prepare-first"),
            "{why}"
        );
    }
}

#[test]
fn a_replacement_for_another_change_or_not_the_one_named_is_never_shown() {
    for wrong in ["prepare-first", "prepare-flow"] {
        let mut attempts = Attempts::default();
        let installed = absent();
        let now = current(&installed, 1);
        let mut dialog = shown(
            "refusals.json",
            "prepare-flow",
            result("refusals.json", "prepare-flow"),
            &attempts,
            "replaced",
        );
        let sent = press(&mut dialog, &mut attempts, &now).unwrap();
        assert_eq!(
            body(&sent.request),
            request("refusals.json", "apply-replaced")
        );
        attempts.apply_answered(
            "replaced",
            apply_reply(result("refusals.json", "apply-replaced")),
        );
        let mut keys = keys(&[]);
        let get = dialog.poll(&attempts, &now, &mut keys).unwrap();
        assert!(body(&get.request).contains("<review-2>"));
        // Another package's review, or the replaced review itself.
        let reply = review_reply(Op::CatalogReviewGet, result("refusals.json", wrong));
        dialog.prepared(&here(), get.ticket, reply, &attempts, &mut keys);
        assert!(dialog.reviewed().is_none(), "{wrong}");
        assert_eq!(
            point(&dialog, &attempts),
            Point {
                busy: false,
                label: "The review changed".into(),
                aside: None,
                act: Some(Act::ReviewAgain),
            }
        );
        // The replaced review is retired already: the new one names none.
        let again = dialog.again(&attempts).unwrap();
        assert_eq!(
            body(&again.request),
            request("refusals.json", "prepare-flow")
        );
    }
}

#[test]
fn a_conflicting_key_attributes_nothing_and_reads_nothing() {
    let (mut dialog, mut attempts) = approved("changed");
    assert!(attempts.apply_answered(
        "changed",
        apply_reply(result("refusals.json", "request-key-conflict"))
    ));
    assert_eq!(
        attempts.get("changed").unwrap().state,
        AttemptState::Conflict
    );
    assert_eq!(attempts.check_status("changed"), None);
    let installed = absent();
    let now = current(&installed, 1);
    let mut keys = keys(&[]);
    assert_eq!(dialog.poll(&attempts, &now, &mut keys), None);
    let view = dialog.view(&attempts, &now);
    assert_eq!(
        view.point,
        Some(Point {
            busy: false,
            label: "We couldn\u{2019}t match this reply to your request.".into(),
            aside: None,
            act: None,
        })
    );
    assert_eq!(
        (view.heading.as_str(), view.close),
        ("Installation", "Close")
    );
    assert_eq!((view.saved, view.confirm), (None, None));
    assert_eq!(dialog.again(&attempts), None);
    assert_eq!(dialog.check_status(&mut attempts), None);
    assert_eq!(dialog.escape(), Leave::Dismiss);
    assert_eq!(attempts.saved_fleet(ROUTE, "@example/hello-skill"), None);
    // Nothing of it holds the package: the next opening asks afresh.
    assert!(
        attempts
            .unresolved(&ReviewKey::fleet(ROUTE, "@example/hello-skill"))
            .is_none()
    );
}

#[test]
fn an_expired_review_is_learned_from_the_service_and_reviewed_again_by_name() {
    let mut attempts = Attempts::default();
    let installed = absent();
    let now = current(&installed, 1);
    let mut dialog = shown(
        "refusals.json",
        "prepare-first",
        result("refusals.json", "prepare-replacement"),
        &attempts,
        "expired",
    );
    let sent = press(&mut dialog, &mut attempts, &now).unwrap();
    assert_eq!(
        body(&sent.request),
        request("refusals.json", "apply-expired")
    );
    attempts.apply_answered(
        "expired",
        apply_reply(result("refusals.json", "apply-expired")),
    );
    let mut keys = keys(&["next"]);
    assert_eq!(dialog.poll(&attempts, &now, &mut keys), None);
    assert_eq!(
        point(&dialog, &attempts),
        Point {
            busy: false,
            label: "This review has expired.".into(),
            aside: None,
            act: Some(Act::ReviewAgain),
        }
    );
    assert!(retired(&mut attempts, "expired"));
    // Review again, in the same opening, names the review it replaces.
    let again = dialog.again(&attempts).unwrap();
    assert_eq!(
        body(&again.request),
        prepare_of("refusals.json", "prepare-first", Some("<review-4>"))
    );
    // A new opening never does.
    let (_, fresh) = Opened::open(
        opened("refusals.json", "prepare-first"),
        Noun::Flow,
        &attempts,
    );
    assert_eq!(
        body(&fresh.unwrap().request),
        request("refusals.json", "prepare-first")
    );
}

#[test]
fn each_refusal_of_a_review_request_has_its_words_and_way_on() {
    let cases = [
        (
            "prepare-too-large",
            result("refusals.json", "prepare-too-large"),
            "The review is too large to show in full.",
            None,
            Some(Act::ReviewAgain),
        ),
        (
            "prepare-wrong-script",
            result("refusals.json", "prepare-wrong-script"),
            "A service returned an invalid package review.",
            None,
            Some(Act::ReviewAgain),
        ),
        (
            "source_mismatch",
            refusal("source_mismatch"),
            "These files don\u{2019}t match the review.",
            None,
            Some(Act::ReviewAgain),
        ),
        (
            "prepare-old-flow-consumer",
            result("refusals.json", "prepare-old-flow-consumer"),
            "A required service isn\u{2019}t available.",
            None,
            Some(Act::TryAgain),
        ),
        (
            "unknown method",
            refusal("unknown_method"),
            "Update CortexKit on this computer to review packages.",
            None,
            None,
        ),
        (
            "unrecorded code",
            refusal("something_new"),
            "Some packages couldn\u{2019}t be checked.",
            None,
            Some(Act::ReviewAgain),
        ),
        (
            "unreadable",
            Ok(br#"{"result":{"state":"review"}}"#.to_vec()),
            "Some packages couldn\u{2019}t be checked.",
            None,
            Some(Act::ReviewAgain),
        ),
        (
            "no answer",
            Err(CallError::OutcomeUnknown("timed out".into())),
            "Couldn\u{2019}t check the publisher.",
            Some("Nothing was installed. Check your connection."),
            Some(Act::TryAgain),
        ),
    ];
    for (why, reply, label, aside, act) in cases {
        let attempts = Attempts::default();
        let (mut dialog, asked) = Opened::open(
            opened("refusals.json", "prepare-first"),
            Noun::Flow,
            &attempts,
        );
        let mut keys = keys(&[]);
        let reply = review_reply(Op::CatalogReviewPrepare, reply);
        assert_eq!(
            dialog.prepared(&here(), asked.unwrap().ticket, reply, &attempts, &mut keys),
            None
        );
        let installed = absent();
        let view = dialog.view(&attempts, &current(&installed, 1));
        assert_eq!(
            view.point.unwrap(),
            Point {
                busy: false,
                label: label.into(),
                aside: aside.map(str::to_owned),
                act,
            },
            "{why}"
        );
        assert_eq!(view.heading, "Review installation");
        assert_eq!(view.close, "Cancel");
        assert!(!view.confirm.unwrap().enabled);
        // No review was shown, so a new one names none.
        match dialog.again(&attempts) {
            Some(again) => assert_eq!(
                body(&again.request),
                request("refusals.json", "prepare-first"),
                "{why}"
            ),
            None => assert_eq!(act, None, "{why}"),
        }
    }
}

#[test]
fn a_replace_that_loses_a_race_follows_the_review_named_and_a_mismatch_names_none() {
    let attempts = Attempts::default();
    let mut keys = keys(&[]);
    let (mut dialog, asked) = Opened::open(
        opened("refusals.json", "prepare-first"),
        Noun::Flow,
        &attempts,
    );
    let reply = review_reply(
        Op::CatalogReviewPrepare,
        result("refusals.json", "prepare-replace-race"),
    );
    let get = dialog
        .prepared(&here(), asked.unwrap().ticket, reply, &attempts, &mut keys)
        .unwrap();
    assert_eq!(
        body(&get.request),
        r#"{"method":"catalog.review_get","params":{"review_id":"<review-4>"}}"#
    );
    let (mut dialog, asked) = Opened::open(
        opened("refusals.json", "prepare-flow"),
        Noun::Flow,
        &attempts,
    );
    let reply = review_reply(
        Op::CatalogReviewPrepare,
        result("refusals.json", "prepare-replace-mismatch"),
    );
    dialog.prepared(&here(), asked.unwrap().ticket, reply, &attempts, &mut keys);
    assert_eq!(point(&dialog, &attempts).label, "The review changed");
    assert_eq!(
        body(&dialog.again(&attempts).unwrap().request),
        request("refusals.json", "prepare-flow")
    );
}

#[test]
fn a_review_being_applied_elsewhere_is_kept_and_only_closed() {
    let attempts = Attempts::default();
    let (mut dialog, asked) = Opened::open(
        opened("states.json", "phone-prepare"),
        Noun::Skill,
        &attempts,
    );
    let mut keys = keys(&[]);
    let reply = review_reply(
        Op::CatalogReviewPrepare,
        result("states.json", "replace-while-applying"),
    );
    dialog.prepared(&here(), asked.unwrap().ticket, reply, &attempts, &mut keys);
    let installed = absent();
    let view = dialog.view(&attempts, &current(&installed, 1));
    assert_eq!(
        view.point,
        Some(Point {
            busy: true,
            label: "Saving your choice for your computers\u{2026}".into(),
            aside: Some("You can close this window.".into()),
            act: None,
        })
    );
    assert_eq!(
        (view.heading.as_str(), view.close, view.confirm),
        ("Installation", "Close", None)
    );
    assert_eq!(dialog.escape(), Leave::Dismiss);
    assert_eq!(dialog.again(&attempts), None);
}

#[test]
fn our_approval_being_applied_keeps_its_review_and_is_checked_by_its_key() {
    let (mut dialog, mut attempts) = approved("ours");
    assert!(attempts.apply_answered("ours", apply_reply(refusal("review_applying"))));
    assert_eq!(attempts.get("ours").unwrap().state, AttemptState::Applying);
    let installed = absent();
    let now = current(&installed, 1);
    let mut keys = keys(&["never"]);
    assert_eq!(dialog.poll(&attempts, &now, &mut keys), None);
    assert_eq!(
        point(&dialog, &attempts),
        Point {
            busy: true,
            label: "Saving your choice for your computers\u{2026}".into(),
            aside: Some("You can close this window.".into()),
            act: Some(Act::CheckStatus),
        }
    );
    // Not proof of success, and no new review while it stands.
    assert_eq!(attempts.saved_fleet(ROUTE, "@example/hello-skill"), None);
    assert!(
        attempts
            .unresolved(&ReviewKey::fleet(ROUTE, "@example/hello-skill"))
            .is_some()
    );
    let status = dialog.check_status(&mut attempts).unwrap();
    assert_eq!(
        body(&status.request),
        r#"{"method":"catalog.review_status","params":{"request_key":"ours"}}"#
    );
    attempts.status_answered(
        "ours",
        status_reply(result("states.json", "status-after-lost-reply")),
    );
    assert!(
        attempts
            .saved_fleet(ROUTE, "@example/hello-skill")
            .is_some()
    );
}

#[test]
fn each_refusal_of_an_approval_retires_its_key_with_its_own_words() {
    let cases = [
        (
            // The recorded refusal names the package that couldn't be
            // checked; its line stands under the words.
            "review_incomplete",
            result("states.json", "apply-incomplete"),
            "Some packages couldn\u{2019}t be checked.",
            Some("No module on this computer can run @example/flow-board-tidy 1.0.0."),
            Some(Act::ReviewAgain),
            true,
        ),
        (
            "review_incomplete naming nothing",
            refusal("review_incomplete"),
            "Some packages couldn\u{2019}t be checked.",
            None,
            Some(Act::ReviewAgain),
            true,
        ),
        (
            "review_too_large",
            refusal("review_too_large"),
            "The review is too large to show in full.",
            None,
            Some(Act::ReviewAgain),
            true,
        ),
        (
            "consumer_contract_violation",
            refusal("consumer_contract_violation"),
            "A service returned an invalid package review.",
            None,
            Some(Act::ReviewAgain),
            true,
        ),
        (
            "source_unknown",
            refusal("source_unknown"),
            "These files don\u{2019}t match the review.",
            None,
            Some(Act::ReviewAgain),
            true,
        ),
        (
            "source_mismatch",
            refusal("source_mismatch"),
            "These files don\u{2019}t match the review.",
            None,
            Some(Act::ReviewAgain),
            true,
        ),
        (
            "not_in_review",
            refusal("not_in_review"),
            "These files don\u{2019}t match the review.",
            None,
            Some(Act::ReviewAgain),
            true,
        ),
        (
            "review_changed without its review",
            refusal("review_changed"),
            "The review changed",
            None,
            Some(Act::ReviewAgain),
            false,
        ),
        (
            "review_replaced without its replacement",
            refusal("review_replaced"),
            "The review changed",
            None,
            Some(Act::ReviewAgain),
            false,
        ),
        (
            "replace_mismatch",
            refusal("replace_mismatch"),
            "The review changed",
            None,
            Some(Act::ReviewAgain),
            false,
        ),
        (
            "consumer_unavailable",
            refusal("consumer_unavailable"),
            "A required service isn\u{2019}t available.",
            None,
            Some(Act::TryAgain),
            false,
        ),
        (
            "review_bound_to_proposal",
            refusal("review_bound_to_proposal"),
            "Review this skill on the hiring proposal.",
            None,
            None,
            false,
        ),
        (
            "unknown_method",
            refusal("unknown_method"),
            "Update CortexKit on this computer to review packages.",
            None,
            None,
            false,
        ),
        (
            "an unrecorded code",
            refusal("something_new"),
            "Your choice wasn\u{2019}t saved.",
            None,
            Some(Act::ReviewAgain),
            true,
        ),
    ];
    for (why, reply, label, aside, act, names) in cases {
        let (mut dialog, mut attempts) = approved("k");
        assert!(attempts.apply_answered("k", apply_reply(reply)), "{why}");
        let installed = absent();
        let mut keys = keys(&[]);
        assert_eq!(
            dialog.poll(&attempts, &current(&installed, 1), &mut keys),
            None
        );
        assert_eq!(
            point(&dialog, &attempts),
            Point {
                busy: false,
                label: label.into(),
                aside: aside.map(str::to_owned),
                act,
            },
            "{why}"
        );
        assert!(retired(&mut attempts, "k"), "{why}");
        assert!(
            attempts
                .unresolved(&ReviewKey::fleet(ROUTE, "@example/hello-skill"))
                .is_none()
        );
        match dialog.again(&attempts) {
            Some(again) => assert_eq!(
                body(&again.request),
                prepare_of(
                    "states.json",
                    "phone-prepare",
                    names.then_some("<review-1>")
                ),
                "{why}"
            ),
            None => assert_eq!(act, None, "{why}"),
        }
    }
}

#[test]
fn a_refused_status_needs_a_fresh_review_press_and_key() {
    let (mut dialog, mut attempts) = approved("lost");
    attempts.apply_answered("lost", no_answer());
    dialog.check_status(&mut attempts).unwrap();
    assert!(attempts.status_answered(
        "lost",
        status_reply(result("refusals.json", "status-changed"))
    ));
    let installed = absent();
    let now = current(&installed, 1);
    let mut keys = keys(&["next"]);
    assert_eq!(dialog.poll(&attempts, &now, &mut keys), None);
    assert_eq!(
        point(&dialog, &attempts),
        Point {
            busy: false,
            label: "Your choice wasn\u{2019}t saved.".into(),
            aside: Some("The review changed.".into()),
            act: Some(Act::ReviewAgain),
        }
    );
    assert!(retired(&mut attempts, "lost"));
    assert_eq!(attempts.saved_fleet(ROUTE, "@example/hello-skill"), None);
    // The service settled the lost approval as changed, with no successor
    // to show: that is a refusal for good, never another apply. Review
    // again asks afresh for the same change, naming no review it replaces.
    assert_eq!(dialog.check_status(&mut attempts), None);
    let again = dialog.again(&attempts).unwrap();
    assert_eq!(
        body(&again.request),
        prepare_of("states.json", "phone-prepare", None)
    );
    let reply = review_reply(
        Op::CatalogReviewPrepare,
        result("states.json", "phone-prepare"),
    );
    dialog.prepared(&here(), again.ticket, reply, &attempts, &mut keys);
    assert_eq!(dialog.key(), Some("next"));
    assert_eq!(press(&mut dialog, &mut attempts, &now).unwrap().key, "next");
}

#[test]
fn a_read_the_service_refuses_ends_the_review_or_follows_its_replacement() {
    let installed = absent();
    let now = current(&installed, 1);
    // A script that no longer matches: Review again, naming the review.
    let attempts = Attempts::default();
    let mut keys = keys(&[]);
    let mut dialog = shown(
        "refusals.json",
        "prepare-flow",
        result("refusals.json", "prepare-flow"),
        &attempts,
        "flow",
    );
    let read = dialog.open_script(&source_ref("<source-1>")).unwrap();
    let reply = source_reply(result("refusals.json", "source-mismatch"));
    assert_eq!(
        dialog.script_answered(&here(), read.ticket, reply, &mut keys),
        None
    );
    assert_eq!(
        point(&dialog, &attempts).label,
        "These files don\u{2019}t match the review."
    );
    assert_eq!(
        body(&dialog.again(&attempts).unwrap().request),
        prepare_of("refusals.json", "prepare-flow", Some("<review-1>"))
    );
    // A script or a comparison of an expired review.
    for compare in [false, true] {
        let mut dialog = shown(
            "states.json",
            "prepare-update",
            result("states.json", "prepare-update"),
            &attempts,
            "update",
        );
        if compare {
            let read = dialog.open_comparison("@example/flow-board-tidy").unwrap();
            let reply = compare_reply(result("states.json", "compare-expired"));
            dialog.comparison_answered(&here(), read.ticket, reply, &mut keys);
        } else {
            let read = dialog.open_script(&source_ref("<source-1>")).unwrap();
            let reply = source_reply(result("states.json", "source-expired"));
            dialog.script_answered(&here(), read.ticket, reply, &mut keys);
        }
        assert_eq!(point(&dialog, &attempts).label, "This review has expired.");
        assert_eq!(
            body(&dialog.again(&attempts).unwrap().request),
            prepare_of("states.json", "prepare-update", Some("<review-3>"))
        );
    }
    // A script or a comparison of a replaced review: its replacement is
    // read, and shown with none of the old review's disclosures open.
    for compare in [false, true] {
        let mut dialog = shown(
            "states.json",
            "prepare-update",
            result("states.json", "prepare-update"),
            &attempts,
            "update",
        );
        let get = if compare {
            let read = dialog.open_comparison("@example/flow-board-tidy").unwrap();
            let reply = compare_reply(result("states.json", "compare-replaced"));
            dialog.comparison_answered(&here(), read.ticket, reply, &mut keys)
        } else {
            let read = dialog.open_script(&source_ref("<source-1>")).unwrap();
            let reply = source_reply(result("states.json", "source-replaced"));
            dialog.script_answered(&here(), read.ticket, reply, &mut keys)
        }
        .unwrap();
        assert_eq!(
            body(&get.request),
            r#"{"method":"catalog.review_get","params":{"review_id":"<review-4>"}}"#
        );
        let reply = review_reply(
            Op::CatalogReviewGet,
            result("states.json", "replace-update"),
        );
        dialog.prepared(&here(), get.ticket, reply, &attempts, &mut keys);
        let reviewed = dialog.reviewed().unwrap();
        assert_eq!(reviewed.review().review_id, id("<review-4>"));
        assert_eq!(
            reviewed.script(&source_ref("<source-2>")),
            Disclosure::Closed
        );
        assert_eq!(
            reviewed.comparison("@example/flow-board-tidy"),
            Disclosure::Closed
        );
        assert_eq!(
            dialog.view(&attempts, &now).banner.unwrap().label,
            "The review changed"
        );
    }
}

#[test]
fn a_review_for_a_hiring_proposal_is_never_approvable_here() {
    let mut attempts = Attempts::default();
    let mut json = answer("states.json", "phone-prepare");
    json["result"]["requested_by"] = json!({"agent_id": "agent_0000000000000001"});
    let mut dialog = shown(
        "states.json",
        "phone-prepare",
        Ok(serde_json::to_vec(&json).unwrap()),
        &attempts,
        "proposal",
    );
    let installed = absent();
    let now = current(&installed, 1);
    assert!(blocked(dialog.reviewed().unwrap(), &Blocker::Proposal));
    assert!(!dialog.view(&attempts, &now).confirm.unwrap().enabled);
    assert_eq!(press(&mut dialog, &mut attempts, &now), Err(Held::NotShown));
    assert!(attempts.get("proposal").is_none());
}

#[test]
fn every_ending_says_the_words_for_its_kind_and_change() {
    let persona = Noun::of_catalog(crate::wire::cloud_catalog::browse::Kind::Persona);
    let cases = [
        (
            Ending::NoAnswer,
            "Couldn\u{2019}t check the publisher.",
            Some("Nothing was installed. Check your connection."),
            Some("Nothing was updated. Check your connection."),
            Some("Try again"),
        ),
        (
            Ending::Unsupported,
            "Update CortexKit on this computer to review packages.",
            None,
            None,
            None,
        ),
        (
            Ending::AppTooOld,
            "Update Alfonso to review this.",
            None,
            None,
            None,
        ),
        (
            Ending::ServiceUnavailable,
            "A required service isn\u{2019}t available.",
            None,
            None,
            Some("Try again"),
        ),
        (
            Ending::NotChecked(Vec::new()),
            "Some packages couldn\u{2019}t be checked.",
            None,
            None,
            Some("Review again"),
        ),
        (
            Ending::TooLarge,
            "The review is too large to show in full.",
            None,
            None,
            Some("Review again"),
        ),
        (
            Ending::Mismatch,
            "These files don\u{2019}t match the review.",
            None,
            None,
            Some("Review again"),
        ),
        (
            Ending::Expired,
            "This review has expired.",
            None,
            None,
            Some("Review again"),
        ),
        (
            Ending::Changed,
            "The review changed",
            None,
            None,
            Some("Review again"),
        ),
        (
            Ending::Proposal,
            "Review this persona on the hiring proposal.",
            None,
            None,
            None,
        ),
        (
            Ending::Unverified,
            "Check the installed version before continuing.",
            None,
            None,
            Some("Review again"),
        ),
        (
            Ending::Applying,
            "Saving your choice for your computers\u{2026}",
            Some("You can close this window."),
            Some("You can close this window."),
            None,
        ),
        (
            Ending::NotSaved(Code::ReviewExpired),
            "Your choice wasn\u{2019}t saved.",
            Some("This review has expired."),
            Some("This review has expired."),
            Some("Review again"),
        ),
        (
            Ending::NotSaved(Code::Unrecognized("something_new".into())),
            "Your choice wasn\u{2019}t saved.",
            None,
            None,
            Some("Review again"),
        ),
        (
            Ending::Conflict,
            "We couldn\u{2019}t match this reply to your request.",
            None,
            None,
            None,
        ),
    ];
    for (ending, label, add, update, act) in cases {
        assert_eq!(ending.label(persona), label);
        assert_eq!(ending.aside(Operation::Add), add, "{label}");
        assert_eq!(ending.aside(Operation::Update), update, "{label}");
        assert_eq!(ending.act().map(Act::words), act, "{label}");
    }
    assert_eq!(Act::CheckStatus.words(), "Check status");
    let memory = Noun::of_review("memory-profile");
    assert_eq!(
        words::review_heading(Operation::Add, memory),
        "Install this memory pack?"
    );
    assert_eq!(
        words::review_heading(Operation::Update, Noun::of_review("flow")),
        "Update this automation?"
    );
    assert_eq!(
        words::checking(persona),
        "Checking this persona and its packages\u{2026}"
    );
    assert_eq!(words::attempt_heading(Operation::Update), "Update");
    assert_eq!(
        words::confirm(Operation::Update, "2.0.0"),
        "Update to 2.0.0"
    );
    assert_eq!(Noun::of_review("a-kind-from-later"), Noun::Package);
}
