//! One opening of the review dialog from its first frame to the press that
//! approves it, replayed on the service's recorded reviews: what the press
//! is checked against when it is handled, the keys approvals go out under,
//! an approval whose ending isn't known across windows and reconnects, and
//! the keyboard.

use std::collections::VecDeque;

use super::*;
use crate::wire::projects::kinds::{Answer, Installed};
use crate::wire::projects::review::{apply_reply, status_reply};

/// Makes the keys the tests' reviews get, `names` first, in order.
pub(super) fn keys(names: &[&str]) -> impl FnMut() -> String + use<> {
    let mut names: VecDeque<String> = names.iter().map(|name| (*name).to_owned()).collect();
    let mut made = 0;
    move || {
        names.pop_front().unwrap_or_else(|| {
            made += 1;
            format!("key-{made}")
        })
    }
}

/// One row of an installed list, as `catalog.installed` sends it; a row
/// from before readiness leaves out `pinned` and `here`.
pub(super) fn row_of(name: &str, version: &str, pinned: Option<bool>, here: Option<&str>) -> Value {
    let mut row = json!({
        "kind": "skill", "name": name, "version": version,
        "publisher": {"scope": "@example"},
        "used_by": {"agents": [], "projects": []},
    });
    if let Some(pinned) = pinned {
        row["pinned"] = json!(pinned);
    }
    if let Some(here) = here {
        row["here"] = json!(here);
    }
    row
}

/// An installed list read with `rows`.
pub(super) fn listed(rows: Vec<Value>) -> Answer<Vec<Installed>> {
    Answer::Read(serde_json::from_value(Value::Array(rows)).unwrap())
}

/// A list that doesn't have the package.
pub(super) fn absent() -> Answer<Vec<Installed>> {
    listed(Vec::new())
}

/// The moment of a press: connection 1 up, and `answer` read over it at
/// `revision`, with no change reported since.
pub(super) fn current(answer: &Answer<Vec<Installed>>, revision: u64) -> Now<'_> {
    Now {
        origin: None,
        connection: Some(1),
        inventory: Inventory {
            answer: Some(answer),
            current: true,
            revision,
        },
    }
}

/// Opens the dialog for the recorded prepare `case` of `name`, checks that
/// the one request it sends is the recorded one, and takes `reply` as its
/// answer, the review getting `key`.
pub(super) fn shown(
    name: &str,
    case: &str,
    reply: Result<Vec<u8>, CallError>,
    attempts: &Attempts,
    key: &str,
) -> Opened {
    let (mut dialog, asked) = Opened::open(opened(name, case), Noun::Package, attempts);
    let asked = asked.expect("the request for a review");
    assert_eq!(asked.route, ROUTE);
    assert_eq!(body(&asked.request), request(name, case));
    let mut keys = keys(&[key]);
    let reply = review_reply(Op::CatalogReviewPrepare, reply);
    assert_eq!(
        dialog.prepared(&here(), asked.ticket, reply, attempts, &mut keys),
        None
    );
    assert!(dialog.reviewed().is_some(), "{name}: {case}");
    dialog
}

/// A press of Install on what a frame drawn now draws, which the input
/// gate lets through.
pub(super) fn press(
    dialog: &mut Opened,
    attempts: &mut Attempts,
    now: &Now<'_>,
) -> Result<Sent, Held> {
    let drawn = dialog.drawn(attempts, now);
    dialog.dispatch(&drawn, now, attempts, |_| true)
}

/// The hello-skill review recorded for the phone, shown under `key`.
fn skill(attempts: &Attempts, key: &str) -> Opened {
    shown(
        "states.json",
        "phone-prepare",
        result("states.json", "phone-prepare"),
        attempts,
        key,
    )
}

/// An apply whose call failed before it left this computer.
fn never_left<T>() -> Reply<T> {
    Reply::NoAnswer(CallError::DaemonTooOld {
        daemon_ver: "0.1.0".into(),
    })
}

#[test]
fn the_first_frame_names_the_package_and_version_while_one_request_checks_it() {
    let attempts = Attempts::default();
    let (dialog, asked) = Opened::open(
        opened("states.json", "phone-prepare"),
        Noun::Skill,
        &attempts,
    );
    // The one request: the review, never an install or an approval.
    let asked = asked.unwrap();
    assert_eq!(asked.request.op(), Op::CatalogReviewPrepare);
    assert_eq!(
        body(&asked.request),
        request("states.json", "phone-prepare")
    );
    let installed = absent();
    let view = dialog.view(&attempts, &current(&installed, 1));
    assert_eq!(
        (
            view.heading.as_str(),
            view.package.as_str(),
            view.version.as_str()
        ),
        ("Review installation", "@example/hello-skill", "1.0.0")
    );
    assert_eq!(
        view.point,
        Some(Point {
            busy: true,
            label: "Checking this skill and its packages\u{2026}".into(),
            aside: Some("Nothing has been installed.".into()),
            act: None,
        })
    );
    assert_eq!(
        view.confirm,
        Some(Confirm {
            words: "Install".into(),
            enabled: false,
            held: None,
        })
    );
    assert_eq!((view.close, view.review), ("Cancel", false));
    assert_eq!(dialog.escape(), Leave::Cancel);
    assert_eq!(
        dialog.drawn(&attempts, &current(&installed, 1)).tuple(),
        None
    );
}

#[test]
fn an_update_opens_with_its_own_words() {
    let attempts = Attempts::default();
    let (dialog, _) = Opened::open(
        opened("states.json", "prepare-update"),
        Noun::Flow,
        &attempts,
    );
    let installed = absent();
    let view = dialog.view(&attempts, &current(&installed, 1));
    assert_eq!(view.heading, "Review update");
    let point = view.point.unwrap();
    assert_eq!(
        (point.label.as_str(), point.aside.as_deref()),
        (
            "Checking this automation and its packages\u{2026}",
            Some("Nothing has been updated.")
        )
    );
    assert_eq!(view.confirm.unwrap().words, "Update to 2.0.0");
}

#[test]
fn cancel_and_closing_while_checking_send_nothing_and_take_no_late_answer() {
    let mut attempts = Attempts::default();
    let (mut dialog, asked) = Opened::open(
        opened("states.json", "phone-prepare"),
        Noun::Skill,
        &attempts,
    );
    let asked = asked.unwrap();
    assert_eq!(dialog.escape(), Leave::Cancel);
    // An answer for another opening, or another read, is not this one's.
    let mut keys = keys(&["never"]);
    for (answered, ticket) in [
        (
            Answered {
                route: ROUTE.into(),
                opening: OPENING + 1,
            },
            asked.ticket,
        ),
        (
            Answered {
                route: "workshop".into(),
                opening: OPENING,
            },
            asked.ticket,
        ),
    ] {
        let reply = review_reply(
            Op::CatalogReviewPrepare,
            result("states.json", "phone-prepare"),
        );
        assert_eq!(
            dialog.prepared(&answered, ticket, reply, &attempts, &mut keys),
            None
        );
        assert!(dialog.reviewed().is_none());
    }
    // Cancel closes the dialog; the review that answers later has no
    // dialog to open, and nothing was approved or sent under a key. A
    // review shown and then cancelled sends nothing either.
    drop(dialog);
    let shown_then_cancelled = skill(&attempts, "after-cancel");
    assert_eq!(shown_then_cancelled.escape(), Leave::Cancel);
    drop(shown_then_cancelled);
    assert!(attempts.get("never").is_none());
    assert!(attempts.get("after-cancel").is_none());
    assert!(
        attempts
            .unresolved(&ReviewKey::fleet(ROUTE, "@example/hello-skill"))
            .is_none()
    );
    assert!(attempts.check_status("after-cancel").is_none());
}

#[test]
fn a_checked_review_is_approved_once_with_exactly_what_was_drawn() {
    let mut attempts = Attempts::default();
    let mut dialog = skill(&attempts, "skill-apply");
    let installed = absent();
    let now = current(&installed, 1);
    let view = dialog.view(&attempts, &now);
    assert_eq!(view.heading, "Install this skill?");
    assert!(view.review);
    assert_eq!(
        view.confirm,
        Some(Confirm {
            words: "Install".into(),
            enabled: true,
            held: None,
        })
    );
    let drawn = dialog.drawn(&attempts, &now);
    let mut authorized = Vec::new();
    let sent = dialog
        .dispatch(&drawn, &now, &mut attempts, |operation| {
            authorized.push(operation.clone());
            true
        })
        .unwrap();
    // The recorded apply of this review, under the key the review got.
    assert_eq!(sent.route, ROUTE);
    assert_eq!(sent.key, "skill-apply");
    assert_eq!(
        body(&sent.request),
        request("plain-skill.json", "phone-apply")
    );
    // The gate authorized this approval and no other: its computer, change,
    // package and version, its key, review and digest.
    let [operation] = authorized.as_slice() else {
        panic!("one authorization: {authorized:?}");
    };
    assert_eq!(operation.kind, "catalog.review_apply");
    assert_eq!(
        operation.target,
        "6:studio3:add20:@example/hello-skill5:1.0.0"
    );
    assert_eq!(
        operation.choice,
        "11:skill-apply10:<review-1>64:1e4dc90ad12f10d6d7e1a116991d0d7f0769e11c51ebac46b2026461e2088b7d"
    );
    // The same press again, or one drawn before it, sends nothing.
    assert_eq!(
        dialog.dispatch(&drawn, &now, &mut attempts, |_| true),
        Err(Held::Stale)
    );
    assert_eq!(press(&mut dialog, &mut attempts, &now), Err(Held::NotShown));
    let view = dialog.view(&attempts, &now);
    assert_eq!(view.heading, "Installation");
    assert_eq!(
        view.point.unwrap().label,
        "Saving your choice for your computers\u{2026}"
    );
    assert_eq!((view.confirm, view.close), (None, "Close"));
    assert_eq!(dialog.escape(), Leave::Dismiss);
    // Saved: the fleet's selection, not proof any computer is ready.
    assert!(attempts.apply_answered(
        "skill-apply",
        apply_reply(result("plain-skill.json", "phone-apply"))
    ));
    let view = dialog.view(&attempts, &now);
    assert_eq!(
        view.saved.as_deref(),
        Some("Version 1.0.0 is selected for your computers.")
    );
    assert_eq!((view.point, view.close), (None, "Done"));
    assert_eq!(
        attempts
            .saved_fleet(ROUTE, "@example/hello-skill")
            .unwrap()
            .state,
        AttemptState::Applied { generation: 7 }
    );
    // The service's answer to a retry is never asked for.
    assert!(!attempts.apply_answered(
        "skill-apply",
        apply_reply(result("plain-skill.json", "phone-apply-again"))
    ));
    assert_eq!(attempts.check_status("skill-apply"), None);
}

#[test]
fn the_gate_refusing_a_press_sends_nothing_and_keeps_the_review() {
    let mut attempts = Attempts::default();
    let mut dialog = skill(&attempts, "gated");
    let installed = absent();
    let now = current(&installed, 1);
    let drawn = dialog.drawn(&attempts, &now);
    assert_eq!(
        dialog.dispatch(&drawn, &now, &mut attempts, |_| false),
        Err(Held::Gate)
    );
    assert!(attempts.get("gated").is_none());
    assert!(dialog.view(&attempts, &now).confirm.unwrap().enabled);
    // The next press that passes the gate sends it, under the same key.
    let sent = press(&mut dialog, &mut attempts, &now).unwrap();
    assert_eq!(sent.key, "gated");
}

#[test]
fn a_change_after_the_draw_holds_the_press_even_when_it_changed_back() {
    let mut attempts = Attempts::default();
    let mut dialog = skill(&attempts, "drawn");
    let installed = absent();
    let drawn = dialog.drawn(&attempts, &current(&installed, 1));
    // The installed list was read again (or reported a change and was read
    // again) after the draw, with the same rows: the press acts on nothing
    // the frame didn't rest on.
    let later = current(&installed, 3);
    assert_eq!(
        dialog.dispatch(&drawn, &later, &mut attempts, |_| true),
        Err(Held::Stale)
    );
    // A reconnect, or no connection at all, holds it too.
    for connection in [Some(2), None] {
        let now = Now {
            connection,
            ..current(&installed, 1)
        };
        assert_eq!(
            dialog.dispatch(&drawn, &now, &mut attempts, |_| true),
            Err(Held::Stale)
        );
    }
    // A press drawn for another opening of this window is not this one's.
    let (other, _) = Opened::open(
        Opening {
            id: OPENING + 1,
            ..opened("states.json", "phone-prepare")
        },
        Noun::Skill,
        &attempts,
    );
    let other_drawn = other.drawn(&attempts, &current(&installed, 1));
    assert_eq!(
        dialog.dispatch(&other_drawn, &current(&installed, 1), &mut attempts, |_| {
            true
        }),
        Err(Held::NotShown)
    );
    assert!(attempts.get("drawn").is_none());
    // Each frame drawn after the change carries what stands now.
    let now = Now {
        origin: None,
        connection: Some(2),
        ..later
    };
    assert_eq!(
        press(&mut dialog, &mut attempts, &now).unwrap().key,
        "drawn"
    );
}

#[test]
fn adding_needs_the_package_known_to_be_absent() {
    let installed = absent();
    let selected = listed(vec![row_of(
        "@example/hello-skill",
        "1.0.0",
        Some(true),
        Some("active"),
    )]);
    let removing = listed(vec![row_of(
        "@example/hello-skill",
        "1.0.0",
        Some(false),
        Some("active"),
    )]);
    let unclear = listed(vec![
        row_of("@example/hello-skill", "1.0.0", Some(true), Some("active")),
        row_of("@example/hello-skill", "1.0.0", Some(true), Some("waiting")),
    ]);
    let recorded = listed(vec![row_of("@example/other", "1.0.0", None, None)]);
    let failed = Answer::Failed;
    let not_yet = Answer::NotYet;
    let inventory = |answer, current| Inventory {
        answer,
        current,
        revision: 2,
    };
    let blocked = [
        ("unread", inventory(None, true)),
        ("failed", inventory(Some(&failed), true)),
        ("not offered", inventory(Some(&not_yet), true)),
        ("stale or lost", inventory(Some(&installed), false)),
        ("selected", inventory(Some(&selected), true)),
        ("removal pending", inventory(Some(&removing), true)),
        ("ambiguous", inventory(Some(&unclear), true)),
    ];
    // An unrelated row from before readiness doesn't block it.
    assert!(inventory(Some(&recorded), true).allows(Operation::Add, "@example/hello-skill", None));
    for (why, inventory) in blocked {
        let mut attempts = Attempts::default();
        let mut dialog = skill(&attempts, why);
        let drawn = dialog.drawn(&attempts, &current(&installed, 1));
        assert!(drawn.tuple().is_some());
        let now = Now {
            origin: None,
            connection: Some(1),
            inventory,
        };
        // Drawn now, Install is held with the reason.
        let view = dialog.view(&attempts, &now);
        assert_eq!(
            view.confirm.unwrap().held,
            Some("Check the installed version before continuing."),
            "{why}"
        );
        // Pressed on what was drawn before, nothing goes out, and the review
        // can't be approved any more, even once the list is known again.
        assert_eq!(
            dialog.dispatch(&drawn, &now, &mut attempts, |_| true),
            Err(Held::Unverified),
            "{why}"
        );
        assert!(attempts.get(why).is_none(), "{why}");
        let fine = current(&installed, 3);
        let view = dialog.view(&attempts, &fine);
        assert_eq!(
            view.point.unwrap(),
            Point {
                busy: false,
                label: "Check the installed version before continuing.".into(),
                aside: None,
                act: Some(Act::ReviewAgain),
            },
            "{why}"
        );
        assert_eq!(
            press(&mut dialog, &mut attempts, &fine),
            Err(Held::NotShown)
        );
        // Review again asks for a fresh review, naming this one as replaced.
        let again = dialog.again(&attempts).unwrap();
        assert_eq!(
            body(&again.request),
            body(
                &opened("states.json", "phone-prepare")
                    .prepare(Some(&ReviewId::try_from("<review-1>".to_owned()).unwrap()))
            )
        );
    }
}

#[test]
fn a_list_the_poll_finds_unknown_ends_the_review_before_any_press() {
    let attempts = Attempts::default();
    let mut dialog = skill(&attempts, "polled");
    let unread = Now {
        origin: None,
        connection: Some(1),
        inventory: Inventory {
            answer: None,
            current: false,
            revision: 4,
        },
    };
    let mut keys = keys(&[]);
    assert_eq!(dialog.poll(&attempts, &unread, &mut keys), None);
    let installed = absent();
    let view = dialog.view(&attempts, &current(&installed, 5));
    assert_eq!(
        view.point.unwrap().label,
        "Check the installed version before continuing."
    );
    assert!(dialog.reviewed().is_none());
}

#[test]
fn updating_needs_the_version_it_moves_from_to_be_the_selection() {
    let board = "@example/flow-board-tidy";
    let cases = [
        // The version moved from is the fleet's selection: it can go out.
        (
            "selected",
            listed(vec![row_of(board, "1.0.0", Some(true), Some("active"))]),
            true,
        ),
        // Still ready here but no longer the selection.
        (
            "only active",
            listed(vec![
                row_of(board, "1.0.0", Some(false), Some("active")),
                row_of(board, "2.0.0", Some(true), Some("waiting")),
            ]),
            false,
        ),
        // Another version is selected.
        (
            "another version",
            listed(vec![row_of(board, "1.5.0", Some(true), Some("active"))]),
            false,
        ),
        // A row that doesn't say whether it is the selection.
        (
            "no selection",
            listed(vec![row_of(board, "1.0.0", None, None)]),
            false,
        ),
        ("absent", absent(), false),
    ];
    for (why, installed, allowed) in cases {
        let mut attempts = Attempts::default();
        let mut dialog = shown(
            "states.json",
            "prepare-update",
            {
                let mut reply = answer("states.json", "prepare-update");
                with_flow_comparison(&mut reply["result"]);
                Ok(serde_json::to_vec(&reply).unwrap())
            },
            &attempts,
            why,
        );
        let now = current(&installed, 1);
        let view = dialog.view(&attempts, &now);
        assert_eq!(view.heading, "Update this automation?", "{why}");
        assert_eq!(view.confirm.as_ref().unwrap().words, "Update to 2.0.0");
        assert_eq!(view.confirm.unwrap().enabled, allowed, "{why}");
        let drawn = dialog.drawn(&attempts, &now);
        if allowed {
            let sent = dialog
                .dispatch(&drawn, &now, &mut attempts, |_| true)
                .unwrap();
            assert_eq!(sent.key, why);
        } else {
            assert_eq!(drawn.tuple(), None, "{why}");
            assert!(attempts.get(why).is_none());
        }
    }
}

#[test]
fn expiry_is_only_what_the_service_says() {
    // Whatever the review says of when it expires, the app's own clock
    // never ends it.
    for expiry in [0, u64::MAX] {
        let mut attempts = Attempts::default();
        let mut json = answer("states.json", "phone-prepare");
        json["result"]["expires_at_ms"] = json!(expiry);
        let mut dialog = shown(
            "states.json",
            "phone-prepare",
            Ok(serde_json::to_vec(&json).unwrap()),
            &attempts,
            "late",
        );
        let installed = absent();
        assert!(press(&mut dialog, &mut attempts, &current(&installed, 1)).is_ok());
    }
}

#[test]
fn a_lost_answer_is_checked_by_its_own_key_until_the_service_says() {
    let mut attempts = Attempts::default();
    let mut dialog = shown(
        "states.json",
        "phone-prepare",
        result("states.json", "prepare-lost-reply"),
        &attempts,
        "lost-reply",
    );
    let installed = absent();
    let now = current(&installed, 1);
    let sent = press(&mut dialog, &mut attempts, &now).unwrap();
    assert_eq!(
        body(&sent.request),
        request("states.json", "apply-reply-lost")
    );
    assert!(attempts.apply_answered("lost-reply", no_answer()));
    let lost = |dialog: &Opened, attempts: &Attempts| dialog.view(attempts, &now).point.unwrap();
    assert_eq!(
        lost(&dialog, &attempts),
        Point {
            busy: false,
            label: "We haven\u{2019}t heard back yet.".into(),
            aside: Some("Check the status before trying again.".into()),
            act: Some(Act::CheckStatus),
        }
    );
    // Nothing is sent again on the app's own, whatever the poll sees.
    let mut keys = keys(&[]);
    assert_eq!(dialog.poll(&attempts, &now, &mut keys), None);
    assert_eq!(dialog.again(&attempts), None);
    assert_eq!(press(&mut dialog, &mut attempts, &now), Err(Held::NotShown));
    // Check status: by the key alone, never by the review's id.
    let status = dialog.check_status(&mut attempts).unwrap();
    assert_eq!(
        body(&status.request),
        request("states.json", "status-after-lost-reply")
    );
    assert!(!body(&status.request).contains("review_id"));
    assert_eq!(
        dialog.check_status(&mut attempts),
        None,
        "one read at a time"
    );
    // The service has no record of the key: still unknown, never success, as
    // nothing shows that what it went out over is gone.
    assert!(attempts.status_answered(
        "lost-reply",
        status_reply(result("plain-skill.json", "phone-status-unknown"))
    ));
    assert_eq!(lost(&dialog, &attempts).act, Some(Act::CheckStatus));
    assert_eq!(attempts.saved_fleet(ROUTE, "@example/hello-skill"), None);
    // An answer that isn't a recorded status, or no answer, keeps it unknown.
    for reply in [
        status_reply(Ok(br#"{"result":{"state":"pending"}}"#.to_vec())),
        no_answer(),
    ] {
        dialog.check_status(&mut attempts).unwrap();
        assert!(attempts.status_answered("lost-reply", reply));
        assert_eq!(
            attempts.get("lost-reply").unwrap().state,
            AttemptState::Lost
        );
    }
    // Saved, as the service says.
    dialog.check_status(&mut attempts).unwrap();
    assert!(attempts.status_answered(
        "lost-reply",
        status_reply(result("states.json", "status-after-lost-reply"))
    ));
    let view = dialog.view(&attempts, &now);
    assert_eq!(
        view.saved.as_deref(),
        Some("Version 1.0.0 is selected for your computers.")
    );
    assert_eq!(dialog.check_status(&mut attempts), None);
}

/// The connection the tests' approvals go out over, and the ones after it.
fn link(connection: u64, incarnation: &str) -> AttemptOrigin {
    AttemptOrigin {
        connection,
        epoch: 1,
        service: Some(ServiceContinuity {
            incarnation: incarnation.into(),
            watch: connection,
        }),
        computer: Some("studio-id".into()),
    }
}

/// An approval that never reached the service doesn't hold its package for
/// good: once what it went out over is gone, no record of its key ends it, and
/// Review again asks for the same change under a new key.
#[test]
fn an_approval_the_service_never_got_ends_once_its_connection_is_gone() {
    let sent_over = link(1, "first start");
    let mut same_start = sent_over.clone();
    same_start.service.as_mut().unwrap().watch = 2;
    let mut elsewhere = link(2, "first start");
    elsewhere.computer = Some("another-id".into());
    let mut silent = sent_over.clone();
    silent.service = None;
    for (asked_over, ends, why) in [
        (sent_over.clone(), false, "it may still be on its way"),
        (same_start, false, "only the list's watch opened again"),
        (silent, false, "nothing says that the service started again"),
        (elsewhere, false, "another computer never heard of it"),
        (link(2, "first start"), true, "a newer connection"),
        (link(1, "second start"), true, "the service started again"),
    ] {
        let mut attempts = Attempts::default();
        let mut dialog = shown(
            "states.json",
            "phone-prepare",
            result("states.json", "prepare-lost-reply"),
            &attempts,
            "lost-reply",
        );
        let installed = absent();
        let now = Now {
            origin: Some(&sent_over),
            ..current(&installed, 1)
        };
        press(&mut dialog, &mut attempts, &now).unwrap();
        assert!(attempts.apply_answered("lost-reply", no_answer()));
        let read = dialog.check_status_on(&mut attempts, Some(&asked_over));
        assert!(read.is_some(), "{why}");
        assert!(attempts.status_answered(
            "lost-reply",
            status_reply(result("plain-skill.json", "phone-status-unknown"))
        ));
        let state = &attempts.get("lost-reply").unwrap().state;
        assert_eq!(state.unresolved(), !ends, "{why}");
        let point = dialog.view(&attempts, &now).point.unwrap();
        if !ends {
            assert_eq!(point.act, Some(Act::CheckStatus), "{why}");
            continue;
        }
        assert_eq!(point.label, "Your choice wasn\u{2019}t saved.", "{why}");
        assert_eq!(point.act, Some(Act::ReviewAgain), "{why}");
        // The same after the poll step moved the dialog on.
        assert_eq!(dialog.poll(&attempts, &now, &mut keys(&[])), None);
        let point = dialog.view(&attempts, &now).point.unwrap();
        assert_eq!(point.label, "Your choice wasn\u{2019}t saved.", "{why}");
        let asked = dialog.again(&attempts).expect("a new review is asked for");
        assert_eq!(asked.request.op(), Op::CatalogReviewPrepare);
        // Every other opening of the package is free again as well.
        let opening = opened("states.json", "phone-prepare");
        let (_, asked) = Opened::open(opening, Noun::Skill, &attempts);
        assert!(asked.is_some(), "{why}");
    }
}

#[test]
fn an_unknown_approval_is_what_every_opening_of_its_package_shows() {
    let mut attempts = Attempts::default();
    let installed = absent();
    let now = current(&installed, 1);
    // A second window opened the same package before the first one's press.
    let mut second = skill(&attempts, "second");
    let before = second.drawn(&attempts, &now);
    assert!(before.tuple().is_some());
    let mut first = skill(&attempts, "first");
    press(&mut first, &mut attempts, &now).unwrap();
    assert!(attempts.apply_answered("first", no_answer()));
    // The first window closes; closing cancels nothing and sends nothing.
    assert_eq!(first.escape(), Leave::Dismiss);
    drop(first);
    // The second window's frame no longer draws Install, and its press
    // drawn before sends nothing.
    assert_eq!(second.drawn(&attempts, &now).tuple(), None);
    assert_eq!(
        second.dispatch(&before, &now, &mut attempts, |_| true),
        Err(Held::Pending)
    );
    assert!(attempts.get("second").is_none());
    let mut keys = keys(&["never"]);
    assert_eq!(second.poll(&attempts, &now, &mut keys), None);
    assert_eq!(second.key(), Some("first"));
    assert_eq!(
        second.view(&attempts, &now).point.unwrap().label,
        "We haven\u{2019}t heard back yet."
    );
    // The package now shows as installed, and the person opens it again,
    // after a reconnect: still that approval's status, with no request for
    // a review and no new key.
    let listed_now = listed(vec![row_of(
        "@example/hello-skill",
        "1.0.0",
        Some(true),
        Some("waiting"),
    )]);
    let reconnected = Now {
        origin: None,
        connection: Some(2),
        ..current(&listed_now, 2)
    };
    let (mut reopened, asked) = Opened::open(
        Opening {
            id: OPENING + 2,
            ..opened("states.json", "phone-prepare")
        },
        Noun::Skill,
        &attempts,
    );
    assert_eq!(asked, None);
    assert_eq!(reopened.poll(&attempts, &reconnected, &mut keys), None);
    assert_eq!(reopened.again(&attempts), None);
    assert_eq!(reopened.key(), Some("first"));
    // Its status is read with the original key from any of them.
    let status = reopened.check_status(&mut attempts).unwrap();
    assert_eq!(
        body(&status.request),
        r#"{"method":"catalog.review_status","params":{"request_key":"first"}}"#
    );
    assert!(attempts.status_answered(
        "first",
        status_reply(result("states.json", "status-after-lost-reply"))
    ));
    assert_eq!(
        second.view(&attempts, &now).saved.as_deref(),
        Some("Version 1.0.0 is selected for your computers.")
    );
    // Only once it ended can a new opening ask for a review.
    let (_, asked) = Opened::open(
        Opening {
            id: OPENING + 3,
            ..opened("states.json", "phone-prepare")
        },
        Noun::Skill,
        &attempts,
    );
    assert!(asked.is_some());
    assert!(attempts.get("never").is_none());
}

#[test]
fn a_newer_version_cannot_take_credit_for_the_original_installation() {
    let mut attempts = Attempts::default();
    let installed = absent();
    let now = current(&installed, 1);
    let mut original = skill(&attempts, "first");
    let original_version = original.view(&attempts, &now).version;
    assert_eq!(original_version, "1.0.0");
    press(&mut original, &mut attempts, &now).unwrap();
    assert!(attempts.apply_answered("first", no_answer()));
    drop(original);
    let (other, prepare) = Opened::open(
        Opening {
            version: "2.0.0".into(),
            operation: Operation::Update,
            id: OPENING + 1,
            ..opened("states.json", "phone-prepare")
        },
        Noun::Skill,
        &attempts,
    );
    assert!(prepare.is_none());
    let waiting = other.view(&attempts, &now);
    assert_eq!(other.check_status(&mut attempts).unwrap().key, "first");
    assert!(attempts.status_answered(
        "first",
        status_reply(result("states.json", "status-after-lost-reply"))
    ));
    let saved = other.view(&attempts, &now);
    assert_eq!(
        saved.saved.as_deref(),
        Some("Version 1.0.0 is selected for your computers.")
    );
    assert_eq!(waiting.version, original_version);
    assert_eq!(saved.version, original_version);
    assert_eq!(waiting.heading, words::attempt_heading(Operation::Add));
    assert_eq!(saved.heading, waiting.heading);
    assert_eq!(other.drawn(&attempts, &now).tuple(), None);
}

#[test]
fn an_approval_shown_in_another_window_keeps_its_own_change_until_a_fresh_review() {
    let mut attempts = Attempts::default();
    let installed = absent();
    let now = current(&installed, 1);
    let mut keys = keys(&["fresh"]);
    let mut first = skill(&attempts, "first");
    press(&mut first, &mut attempts, &now).unwrap();
    // A second window opens the package's later version while the install
    // is out: it asks for nothing and shows the install, as its own
    // opening, on its own connection.
    let later = Opening {
        version: "2.0.0".into(),
        operation: Operation::Update,
        id: OPENING + 1,
        ..opened("states.json", "phone-prepare")
    };
    let (mut second, asked) = Opened::open(later, Noun::Skill, &attempts);
    assert_eq!(asked, None);
    assert_eq!(
        (second.opening().route.as_str(), second.opening().id),
        (ROUTE, OPENING + 1)
    );
    let pending = second.view(&attempts, &now);
    assert_eq!(
        (pending.heading.as_str(), pending.version.as_str()),
        ("Installation", "1.0.0")
    );
    assert_eq!(
        pending.point,
        Some(Point {
            busy: true,
            label: "Saving your choice for your computers\u{2026}".into(),
            aside: Some("You can close this window.".into()),
            act: None,
        })
    );
    // The service says it is still being saved: the status is read by the
    // original key, from the window that only shows it.
    assert!(attempts.apply_answered(
        "first",
        Reply::Refused(wire::Refusal::Code(Code::ReviewApplying))
    ));
    assert_eq!(second.poll(&attempts, &now, &mut keys), None);
    let applying = second.view(&attempts, &now);
    assert_eq!(applying.version, "1.0.0");
    assert_eq!(applying.point.unwrap().act, Some(Act::CheckStatus));
    assert_eq!(second.check_status(&mut attempts).unwrap().key, "first");
    assert!(attempts.status_answered(
        "first",
        status_reply(result("refusals.json", "status-changed"))
    ));
    // Refused: each window says so for the install it was.
    assert_eq!(second.poll(&attempts, &now, &mut keys), None);
    assert_eq!(first.poll(&attempts, &now, &mut keys), None);
    let refused = second.view(&attempts, &now);
    assert_eq!(
        (refused.heading.as_str(), refused.version.as_str()),
        ("Installation", "1.0.0")
    );
    assert_eq!(
        refused.point.unwrap(),
        Point {
            busy: false,
            label: "Your choice wasn\u{2019}t saved.".into(),
            aside: Some("The review changed.".into()),
            act: Some(Act::ReviewAgain),
        }
    );
    // Review again in the second window: one request, for that install,
    // naming none of the first window's reviews. The service settled the
    // approval as changed with no successor to show, so the first window's
    // Review again names nothing either: it asks afresh for the same change.
    let again = second.again(&attempts).unwrap();
    assert_eq!(again.route, ROUTE);
    assert_eq!(
        body(&again.request),
        request("states.json", "phone-prepare")
    );
    let own = first.again(&attempts).unwrap();
    assert_eq!(body(&own.request), request("states.json", "phone-prepare"));
    // The fresh review is the second window's, under a key of its own.
    let answered = Answered {
        route: ROUTE.into(),
        opening: OPENING + 1,
    };
    let reply = review_reply(
        Op::CatalogReviewPrepare,
        result("states.json", "phone-prepare"),
    );
    assert_eq!(
        second.prepared(&answered, again.ticket, reply, &attempts, &mut keys),
        None
    );
    let view = second.view(&attempts, &now);
    assert_eq!(
        (view.heading.as_str(), view.version.as_str()),
        ("Install this skill?", "1.0.0")
    );
    assert!(view.confirm.unwrap().enabled);
    let sent = press(&mut second, &mut attempts, &now).unwrap();
    assert_eq!(sent.key, "fresh");
    assert_eq!(
        body(&sent.request),
        request("plain-skill.json", "phone-apply")
            .replace(r#""request_key":"skill-apply""#, r#""request_key":"fresh""#)
    );
}

#[test]
fn a_window_that_only_shows_an_approval_never_takes_on_its_replacement() {
    // The recorded refusal, and the key its apply went out under.
    for (case, key, own_reads) in [
        ("apply-changed", "changed", 0),
        ("apply-replaced", "replaced", 1),
    ] {
        let mut attempts = Attempts::default();
        let installed = absent();
        let now = current(&installed, 1);
        let mut keys = keys(&[]);
        let mut first = shown(
            "refusals.json",
            "prepare-flow",
            result("refusals.json", "prepare-flow"),
            &attempts,
            key,
        );
        press(&mut first, &mut attempts, &now).unwrap();
        let later = Opening {
            version: "2.0.0".into(),
            operation: Operation::Update,
            id: OPENING + 1,
            ..opened("refusals.json", "prepare-flow")
        };
        let (mut second, asked) = Opened::open(later, Noun::Flow, &attempts);
        assert_eq!(asked, None);
        assert!(attempts.apply_answered(key, apply_reply(result("refusals.json", case))));
        // The window that only showed it asks for nothing, shows no review
        // and holds no key.
        assert_eq!(second.poll(&attempts, &now, &mut keys), None, "{case}");
        assert!(second.reviewed().is_none());
        assert_eq!(second.key(), None);
        let view = second.view(&attempts, &now);
        assert_eq!(view.version, "1.0.0");
        assert_eq!(
            view.point.unwrap(),
            Point {
                busy: false,
                label: "The review changed".into(),
                aside: None,
                act: Some(Act::ReviewAgain),
            }
        );
        assert_eq!(
            body(&second.again(&attempts).unwrap().request),
            request("refusals.json", "prepare-flow")
        );
        // The window that sent it follows the replacement: one read by id
        // for a replaced review, none for a changed one, which carries it.
        let reads = first.poll(&attempts, &now, &mut keys);
        assert_eq!(usize::from(reads.is_some()), own_reads, "{case}");
    }
}

#[test]
fn an_unresolved_approval_never_turns_into_a_new_review() {
    let installed = absent();
    let now = current(&installed, 1);
    let unread = Now {
        origin: None,
        connection: Some(1),
        inventory: Inventory {
            answer: None,
            current: false,
            revision: 9,
        },
    };
    // The control: before its approval goes out, a review the installed
    // list no longer supports ends, and Review again asks for a new one.
    let attempts = Attempts::default();
    let mut keys = keys(&[]);
    let mut before = skill(&attempts, "before");
    assert_eq!(before.poll(&attempts, &unread, &mut keys), None);
    assert!(before.again(&attempts).is_some());
    // After it went out with no answer, nothing of the sort: not a change
    // notice making the list unknown, not a reconnect, not a late answer
    // to one of the review's reads, and not another window's Review again.
    let mut attempts = Attempts::default();
    let mut dialog = shown(
        "refusals.json",
        "prepare-flow",
        result("refusals.json", "prepare-flow"),
        &attempts,
        "out",
    );
    let read = dialog.open_script(&source_ref("<source-1>")).unwrap();
    dialog.close_script(&source_ref("<source-1>"));
    press(&mut dialog, &mut attempts, &now).unwrap();
    assert!(attempts.apply_answered("out", no_answer()));
    let reconnected = Now {
        origin: None,
        connection: Some(2),
        ..unread
    };
    for moment in [&unread, &reconnected, &now] {
        assert_eq!(dialog.poll(&attempts, moment, &mut keys), None);
        assert_eq!(dialog.again(&attempts), None);
        assert_eq!(dialog.key(), Some("out"));
    }
    let reply = source_reply(result("refusals.json", "source-mismatch"));
    assert_eq!(
        dialog.script_answered(&here(), read.ticket, reply, &mut keys),
        None
    );
    assert_eq!(dialog.key(), Some("out"));
    let (mut other, asked) = Opened::open(
        Opening {
            id: OPENING + 1,
            ..opened("refusals.json", "prepare-flow")
        },
        Noun::Flow,
        &attempts,
    );
    assert_eq!(asked, None);
    assert_eq!(other.again(&attempts), None);
    assert_eq!(other.poll(&attempts, &unread, &mut keys), None);
    assert_eq!(
        dialog.view(&attempts, &now).point.unwrap().act,
        Some(Act::CheckStatus)
    );
    assert_eq!(attempts.get("out").unwrap().state, AttemptState::Lost);
}

#[test]
fn an_approval_that_never_left_goes_out_again_only_at_a_press_under_its_key() {
    let mut attempts = Attempts::default();
    let mut dialog = skill(&attempts, "kept");
    let installed = absent();
    let now = current(&installed, 1);
    let drawn = dialog.drawn(&attempts, &now);
    let first = dialog
        .dispatch(&drawn, &now, &mut attempts, |_| true)
        .unwrap();
    assert!(attempts.apply_answered("kept", never_left()));
    assert!(
        attempts
            .unresolved(&ReviewKey::fleet(ROUTE, "@example/hello-skill"))
            .is_none()
    );
    let mut keys = keys(&["unused"]);
    assert_eq!(dialog.poll(&attempts, &now, &mut keys), None);
    let view = dialog.view(&attempts, &now);
    assert_eq!(
        view.banner,
        Some(Banner {
            label: "Nothing was installed. Check your connection.".into(),
            facts: Vec::new(),
            closing: None,
        })
    );
    assert!(view.confirm.unwrap().enabled);
    // The press drawn before the first one is not a new press, though the
    // approval is the same.
    assert_eq!(
        dialog.dispatch(&drawn, &now, &mut attempts, |_| true),
        Err(Held::Stale)
    );
    let again = press(&mut dialog, &mut attempts, &now).unwrap();
    assert_eq!(again, first);
    assert_eq!(attempts.get("kept").unwrap().state, AttemptState::Sent);
    // Only while every check of a press still holds: with the package now
    // listed, the press sends nothing and the review ends.
    let mut attempts = Attempts::default();
    let mut dialog = skill(&attempts, "held");
    press(&mut dialog, &mut attempts, &now).unwrap();
    assert!(attempts.apply_answered("held", never_left()));
    dialog.poll(&attempts, &now, &mut keys);
    let listed_now = listed(vec![row_of(
        "@example/hello-skill",
        "1.0.0",
        Some(true),
        Some("active"),
    )]);
    let drawn = dialog.drawn(&attempts, &now);
    assert_eq!(
        dialog.dispatch(&drawn, &current(&listed_now, 2), &mut attempts, |_| true),
        Err(Held::Unverified)
    );
    assert_eq!(attempts.get("held").unwrap().state, AttemptState::NotSent);
    // Nor did an approval leave that the app held back itself.
    let mut attempts = Attempts::default();
    let mut dialog = skill(&attempts, "stopped");
    press(&mut dialog, &mut attempts, &now).unwrap();
    let stopped = Reply::NoAnswer(crate::wire::withheld("the connection changed"));
    assert!(attempts.apply_answered("stopped", stopped));
    assert_eq!(
        attempts.get("stopped").unwrap().state,
        AttemptState::NotSent
    );
    // Whatever can't be proven not to have left is lost, never sent again.
    let mut attempts = Attempts::default();
    let mut dialog = skill(&attempts, "maybe");
    press(&mut dialog, &mut attempts, &now).unwrap();
    assert!(attempts.apply_answered("maybe", no_answer()));
    assert_eq!(attempts.get("maybe").unwrap().state, AttemptState::Lost);
    assert_eq!(dialog.poll(&attempts, &now, &mut keys), None);
    assert_eq!(press(&mut dialog, &mut attempts, &now), Err(Held::NotShown));
}

#[test]
fn a_key_belongs_to_one_approval_only() {
    let mut attempts = Attempts::default();
    let installed = absent();
    let now = current(&installed, 1);
    let mut dialog = skill(&attempts, "once");
    let tuple = dialog.drawn(&attempts, &now).tuple().unwrap().clone();
    press(&mut dialog, &mut attempts, &now).unwrap();
    attempts.apply_answered(
        "once",
        apply_reply(result("plain-skill.json", "phone-apply")),
    );
    // The same key for another review, or for the same one once its
    // approval ended, never goes out.
    let other = Tuple {
        review_id: ReviewId::try_from("<review-5>".to_owned()).unwrap(),
        ..tuple.clone()
    };
    let attempt = attempts.get("once").unwrap().clone();
    let mut different = attempt.clone();
    different.tuple = other;
    assert!(!attempts.bind(different));
    assert!(!attempts.bind(attempt));
    // Each review an opening shows gets its own key.
    let mut keys = keys(&["a", "b"]);
    assert_eq!((keys(), keys()), ("a".to_owned(), "b".to_owned()));
}

/// Does what Return on `focus` does, as the dialog would: only Install
/// sends an approval. How many approvals went out.
fn returned(dialog: &mut Opened, attempts: &mut Attempts, now: &Now<'_>, focus: Focus) -> usize {
    let view = dialog.view(attempts, now);
    match view.on_return(focus) {
        Some(Press::Confirm) => usize::from(press(dialog, attempts, now).is_ok()),
        Some(Press::Act(Act::CheckStatus)) => {
            dialog.check_status(attempts);
            0
        }
        Some(Press::Act(Act::TryAgain | Act::ReviewAgain)) => {
            dialog.again(attempts);
            0
        }
        Some(Press::Close | Press::Disclosure) | None => 0,
    }
}

#[test]
fn return_and_esc_act_only_on_the_control_that_has_the_keyboard() {
    let mut attempts = Attempts::default();
    let installed = absent();
    let now = current(&installed, 1);
    let mut dialog = shown(
        "refusals.json",
        "prepare-flow",
        result("refusals.json", "prepare-flow"),
        &attempts,
        "keyed",
    );
    let view = dialog.view(&attempts, &now);
    let pressed = [
        Focus::Surface,
        Focus::Confirm,
        Focus::Close,
        Focus::Act,
        Focus::Disclosure,
    ]
    .map(|focus| view.on_return(focus));
    assert_eq!(
        pressed,
        [
            Some(Press::Confirm),
            Some(Press::Confirm),
            Some(Press::Close),
            None,
            Some(Press::Disclosure),
        ]
    );
    // Return on Cancel, on a disclosure or with no action to take sends no
    // approval.
    for focus in [Focus::Close, Focus::Act, Focus::Disclosure] {
        assert_eq!(returned(&mut dialog, &mut attempts, &now, focus), 0);
    }
    assert!(attempts.get("keyed").is_none());
    // While the flow's source disclosure is read, it holds approval: Return
    // on the dialog or on Install approves nothing.
    let script = source_ref("<source-1>");
    assert!(dialog.open_script(&script).is_some());
    let view = dialog.view(&attempts, &now);
    assert!(!view.confirm.as_ref().unwrap().enabled);
    for focus in [Focus::Surface, Focus::Confirm] {
        assert_eq!(view.on_return(focus), None);
        assert_eq!(returned(&mut dialog, &mut attempts, &now, focus), 0);
    }
    dialog.close_script(&script);
    // After a request got no answer, Return on Try again does only that.
    let (mut failed, asked) = Opened::open(
        opened("states.json", "phone-prepare"),
        Noun::Skill,
        &attempts,
    );
    let mut keys = keys(&[]);
    failed.prepared(
        &here(),
        asked.unwrap().ticket,
        no_answer(),
        &attempts,
        &mut keys,
    );
    let view = failed.view(&attempts, &now);
    assert_eq!(view.on_return(Focus::Act), Some(Press::Act(Act::TryAgain)));
    assert_eq!(view.on_return(Focus::Surface), None);
    assert_eq!(view.on_return(Focus::Confirm), None);
    assert_eq!(failed.escape(), Leave::Cancel);
    // Return on the dialog with Install ready approves, once; after it Esc
    // only dismisses, and Return on Check status reads the status only.
    assert_eq!(
        returned(&mut dialog, &mut attempts, &now, Focus::Surface),
        1
    );
    assert_eq!(dialog.escape(), Leave::Dismiss);
    attempts.apply_answered("keyed", no_answer());
    for focus in [Focus::Surface, Focus::Confirm, Focus::Close, Focus::Act] {
        assert_eq!(returned(&mut dialog, &mut attempts, &now, focus), 0);
    }
    assert_eq!(attempts.get("keyed").unwrap().state, AttemptState::Checking);
    // The keyboard goes back to the control that opened the dialog, or to
    // the package's page once that control is gone.
    assert_eq!(refocus(true), Refocus::Opener);
    assert_eq!(refocus(false), Refocus::PackagePage);
}
