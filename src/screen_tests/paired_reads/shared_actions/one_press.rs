//! A press on a paired change that waits for the presence request it
//! causes, beside a card's press that does the same. A request opens the
//! system's check at once only for the one unanswered press on its
//! pairing, inside ten seconds; every other request is approved in the
//! "Confirm it's you" dialog. Nothing this computer plans for its approvals
//! runs here: each signature and answer waits to be read.

use alfonso_core::panes::approval_key::System;
use alfonso_core::presence_approval::Watch;
use alfonso_core::wire::consent::{AnswerDelivery, AnswerRequest, Update};
use alfonso_core::wire::paired_approval::PairingFacts;
use alfonso_core::wire::paired_approval::registration::StatusReply;

use super::*;
use crate::dialog::Dialog;
use crate::source::approval_key::presence_ui::{self, Phase};

/// A summary and its digest, as Connected Devices' sample request carries
/// them (`desktop-approver-v2.6`, `presence_watch.opened`).
const SUMMARY: &str = "Confirm this action \u{2713}";
const SUMMARY_SHA256: &str =
    "sha256:91b87a27a43ca72a9fe473883bbc5360c15918fde268a1eb8b4e7cde3bfb2ddf";

/// This desktop's pairing with the workshop.
fn workshop_pairing() -> PairingFacts {
    PairingFacts {
        computer: "01".repeat(32),
        device_fingerprint: "e802086ad6a1e16b78352ad7296d2aab".into(),
        pairing_id: "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0".into(),
    }
}

/// This desktop's pairing with the shed, another paired computer.
fn shed_pairing() -> PairingFacts {
    PairingFacts {
        computer: "02".repeat(32),
        pairing_id: "1f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0".into(),
        ..workshop_pairing()
    }
}

/// The workshop's link generation now.
fn link_of(w: &Paired) -> u64 {
    w.rt.state
        .data
        .computer_bindings
        .get(WORKSHOP)
        .expect("the workshop's link")
        .number
}

/// The workshop holding the Alfonso, with its details open and every
/// action offered, and this desktop set up to answer the workshop's
/// presence requests over its current link. Returns the workshop's
/// presence watch, which its requests arrive on.
fn set_up() -> (Paired, Arc<Recorder>, Watch) {
    let (mut w, workshop) = on_workshop(Some(DETAILS_OFFERS), None);
    let link = link_of(&w);
    let mut watch = None;
    w.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        watch = Some(keys.test_ready_over(WORKSHOP, &workshop_pairing(), link));
        // A Mac's keys ask for no check from the daemon.
        keys.system = System::Mac;
        // What the rules plan waits to be read; nothing is sent.
        keys.look_only = true;
    });
    w.rt.frame(0.);
    assert_eq!(
        w.rt.state
            .data
            .approval_keys
            .details_readiness(WORKSHOP, Some(link)),
        Approval::Ready
    );
    (w, workshop, watch.unwrap())
}

/// Presence request `id` under the pairing `pairing`, as its computer's
/// watch delivers it at `at`, open for two minutes.
fn notice(id: &str, pairing: &PairingFacts, at: i64) -> Value {
    json!({
        "request_id": id,
        "asked_by": "Fonsos and Projects",
        "summary": SUMMARY,
        "summary_sha256": SUMMARY_SHA256,
        "expires_at_ms": at + 120_000,
        "computer": pairing.computer,
        "device_fingerprint": pairing.device_fingerprint,
        "pairing_id": pairing.pairing_id,
    })
}

/// The computer whose pairing `pairing` is sends presence request `id` on
/// `watch`.
fn ask(w: &mut Paired, watch: &Watch, pairing: &PairingFacts, id: &str) {
    w.rt.update(|s, _| {
        let at = s.app_clock_ms();
        s.data
            .approval_keys
            .test_notice(watch, &notice(id, pairing, at), at);
    });
    w.rt.frame(0.);
    w.rt.frame(0.);
}

/// Request `id` from `computer`, as the window holds it.
fn request(w: &Paired, computer: &str, id: &str) -> presence_ui::Request {
    w.rt.state
        .data
        .approval_keys
        .requests
        .get(&(computer.to_owned(), id.to_owned()))
        .cloned()
        .unwrap_or_else(|| panic!("request {id} from {computer}"))
}

/// Whether request `id` from `computer` opened the system's check straight
/// from a press, with no dialog in any window.
fn checked_at_once(w: &Paired, computer: &str, id: &str) -> bool {
    request(w, computer, id).phase == Phase::Checking { direct: true }
        && presence_dialog(w).is_none()
}

/// Whether request `id` from `computer` waits in the dialog for a press.
fn in_the_dialog(w: &Paired, computer: &str, id: &str) -> bool {
    request(w, computer, id).phase == Phase::Open && presence_dialog(w).as_deref() == Some(id)
}

/// The request the "Confirm it's you" dialog shows, in whichever window.
fn presence_dialog(w: &Paired) -> Option<String> {
    let windows = &w.rt.state.windows;
    windows
        .ids()
        .into_iter()
        .find_map(|window| match &*windows.get(window).dialog {
            Some(Dialog::Presence(opened)) => Some(opened.key.1.clone()),
            _ => None,
        })
}

fn planned(w: &Paired, kind: &str) -> usize {
    w.rt.state
        .data
        .approval_keys
        .test_planned()
        .into_iter()
        .filter(|planned| *planned == kind)
        .count()
}

/// Remove on `root`, pressed in `which` with `kind` and sent as attempt
/// `root`: the number its press waits under, and its conflict key.
fn remove(w: &mut Paired, which: WindowId, root: &str, kind: Press) -> (u64, ConflictKey) {
    let pressed = press(w, which, Action::Remove, &removable(root), kind)
        .unwrap_or_else(|| panic!("the press on Remove of {root}"));
    let number = pressed
        .presence
        .expect("Remove waits for a presence request");
    let change = removal(pressed, root, root);
    let key = change.key.clone();
    send(w, change);
    (number, key)
}

/// Approve on card `card` of `computer`, pressed in the first window.
fn press_card(w: &mut Paired, computer: &str, card: &str) {
    w.rt.update(|s, _| {
        let operation = Operation {
            kind: "ask.answer",
            target: card.into(),
            choice: "Approve".into(),
        };
        let which = s.windows.first_id();
        assert_eq!(
            presence_ui::allows_expecting(
                s,
                which,
                "card",
                &operation,
                Press::Direct,
                computer,
                card
            ),
            Some(true)
        );
    });
}

/// The Basal install card as a paired computer lists it, needing the
/// person there, under `id`.
fn presence_card(id: &str) -> alfonso_core::wire::consent::Card {
    card_in_round(id, 0)
}

/// The same card in its review round `round`.
fn card_in_round(id: &str, round: u64) -> alfonso_core::wire::consent::Card {
    let list = json_of(include_str!(
        "../../../../fixtures/basal-flow-install-cards-served-v1.2/phone-list-pending.json"
    ));
    let mut record = list["result"]["records"][0].clone();
    record["elicitationId"] = json!(id);
    record["requirePresence"] = json!(true);
    record["round"] = json!(round);
    alfonso_core::wire::consent::card(&record).unwrap()
}

/// What the workshop's own list of cards says now, over its current link.
fn workshop_lists(w: &mut Paired, update: Update) {
    w.rt.update(|s, _| s.data.test_approvals_there(WORKSHOP, update));
    w.rt.frame(0.);
}

/// The press on a change the holder confirms with the person here opens
/// that request's check at once, on no card; a later change's request
/// more than ten seconds after its press gets the dialog.
#[test]
fn a_changes_press_opens_its_requests_check_at_once_and_a_late_one_gets_the_dialog() {
    let (mut w, workshop, watch) = set_up();
    let which = window(&w, None);
    // The removals reach the workshop and wait there for the person.
    workshop.hold();
    remove(&mut w, which, ROOT, Press::Direct);
    ask(&mut w, &watch, &workshop_pairing(), "r1");
    assert!(checked_at_once(&w, WORKSHOP, "r1"));
    assert_eq!(request(&w, WORKSHOP, "r1").card, None, "a card took it");
    assert_eq!(planned(&w, "sign"), 1);

    remove(&mut w, which, NOTES, Press::Direct);
    // Eleven seconds of the window's clock, which the gate reads.
    w.rt.frame(11.);
    ask(&mut w, &watch, &workshop_pairing(), "r2");
    assert!(in_the_dialog(&w, WORKSHOP, "r2"));
    assert_eq!(planned(&w, "sign"), 1, "the late request was signed");
}

/// A check cancelled in the system's prompt comes back as the dialog. A
/// card on the same pairing pressed with a change, in either order, leaves
/// the request to the dialog, and the card keeps its own press untouched.
#[test]
fn a_cancelled_check_or_a_card_pressed_on_the_same_pairing_gets_the_dialog() {
    let (mut w, workshop, watch) = set_up();
    let which = window(&w, None);
    workshop.hold();
    remove(&mut w, which, ROOT, Press::Direct);
    ask(&mut w, &watch, &workshop_pairing(), "r1");
    assert!(checked_at_once(&w, WORKSHOP, "r1"));
    w.rt.update(|s, _| {
        let at = s.app_clock_ms();
        s.data.approval_keys.test_sign(true, at);
    });
    w.rt.frame(0.);
    w.rt.frame(0.);
    assert!(in_the_dialog(&w, WORKSHOP, "r1"));

    for card_first in [true, false] {
        let (mut w, workshop, watch) = set_up();
        let which = window(&w, None);
        workshop.hold();
        if card_first {
            press_card(&mut w, WORKSHOP, "ws-card");
        }
        remove(&mut w, which, ROOT, Press::Direct);
        if !card_first {
            press_card(&mut w, WORKSHOP, "ws-card");
        }
        ask(&mut w, &watch, &workshop_pairing(), "r1");
        assert!(
            in_the_dialog(&w, WORKSHOP, "r1"),
            "card first: {card_first}"
        );
        assert_eq!(request(&w, WORKSHOP, "r1").card, None);
        assert_eq!(
            w.rt.state.data.approval_keys.pressed,
            Some((WORKSHOP.to_owned(), "ws-card".to_owned())),
            "the card's press was settled"
        );
        assert_eq!(planned(&w, "sign"), 0);
    }
}

/// A change's press on the workshop leaves a card's press on the shed
/// waiting: the shed's request opens its check at once on that card, and
/// the workshop's on no card.
#[test]
fn a_change_on_one_pairing_leaves_a_cards_wait_on_another_working() {
    let (mut w, workshop, watch) = set_up();
    let which = window(&w, None);
    let mut shed_watch = None;
    w.rt.update(|s, _| {
        shed_watch = Some(
            s.data
                .approval_keys
                .test_ready_over(SHED, &shed_pairing(), 1),
        );
    });
    let shed_watch = shed_watch.unwrap();
    press_card(&mut w, SHED, "shed-card");
    workshop.hold();
    remove(&mut w, which, ROOT, Press::Direct);
    ask(&mut w, &shed_watch, &shed_pairing(), "s1");
    assert!(checked_at_once(&w, SHED, "s1"));
    assert_eq!(request(&w, SHED, "s1").card.as_deref(), Some("shed-card"));
    ask(&mut w, &watch, &workshop_pairing(), "r1");
    assert!(checked_at_once(&w, WORKSHOP, "r1"));
    assert_eq!(request(&w, WORKSHOP, "r1").card, None);
    assert_eq!(planned(&w, "sign"), 2);
}

/// A second window on the same details, settled for presses, where the
/// tests press while the dialog opens in the first.
fn second_window(w: &mut Paired) -> WindowId {
    w.rt.update(|s, _| {
        s.open_test_window("b");
        let b = s.windows.id_of(Some("b"));
        *s.windows.get_mut(b).gate = Gate::settled(crate::gate::now(s));
    });
    open_in(w, Some("b"));
    let b = window(w, Some("b"));
    // The person is in the first window, so a request's dialog opens there
    // and leaves the details in the second as they were.
    w.rt.update(|s, _| {
        let first = s.windows.first_id();
        *s.windows.get_mut(first).window_active = true;
        *s.windows.get_mut(b).window_active = false;
    });
    b
}

/// Remove pressed on one root, its change sent and unanswered past its
/// press's ten seconds, then Remove on another root of the same pairing:
/// whichever request comes first, each one needs the dialog, the second
/// even once the first change has come back. Decline still goes, with no
/// check.
#[test]
fn two_presses_on_one_pairing_with_the_first_change_unanswered_both_need_the_dialog() {
    for first_request_first in [true, false] {
        let (mut w, workshop, watch) = set_up();
        let b = second_window(&mut w);
        // The first removal reaches the workshop and waits there.
        workshop.hold();
        let first = remove(&mut w, b, ROOT, Press::Direct).0;
        w.until("the first removal sent", |_| {
            writes(&workshop, ProjectRemoveRoot) == 1
        });
        w.rt.frame(11.);
        // The second waits before its last checks.
        workshop.hold_changes();
        let second = remove(&mut w, b, NOTES, Press::Direct).0;
        w.until("the second removal held", |_| {
            workshop.changes_waiting() == 1
        });
        let (early, late) = if first_request_first {
            ("r1", "r2")
        } else {
            ("r2", "r1")
        };
        ask(&mut w, &watch, &workshop_pairing(), early);
        assert!(in_the_dialog(&w, WORKSHOP, early), "{early} first");
        // The first change comes back; the second is still unanswered.
        workshop.answer();
        w.until("the first change back", |rt| {
            !rt.state.data.details_actions.awaits(first)
        });
        assert!(w.rt.state.data.details_actions.awaits(second));
        w.rt.update(|s, _| s.close_dialog(FIRST));
        w.rt.frame(0.);
        ask(&mut w, &watch, &workshop_pairing(), late);
        assert!(in_the_dialog(&w, WORKSHOP, late), "{late} second");
        assert_eq!(planned(&w, "sign"), 0);
        w.rt.update(|s, _| {
            let which = s.windows.first_id();
            let key = (WORKSHOP.to_owned(), late.to_owned());
            presence_ui::decline(s, which, &key, "presence-decline", Press::Direct);
        });
        w.rt.frame(0.);
        assert_eq!(planned(&w, "answer"), 1);
        assert_eq!(planned(&w, "sign"), 0, "a decline asked for a check");
    }
}

/// A card pressed on the workshop whose wait ran out still counts until
/// the workshop's own list says it left, by removing it or saying it is no
/// longer waiting: a change pressed after it in the same window leaves the
/// request to the dialog until then. A list never read, a failed one, a
/// full read that lacks the card (a card the read couldn't decode is left
/// out of it) and this computer's own card under the same id prove
/// nothing.
#[test]
fn a_late_card_keeps_its_pairing_ambiguous_until_its_list_says_it_left() {
    let mut answered = presence_card("ws-card");
    answered.state = "answered".into();
    let cases: [(&str, bool, Option<Update>, bool); 6] = [
        ("never listed", false, None, false),
        (
            "list failed",
            true,
            Some(Update::Failed("unreachable".into())),
            false,
        ),
        (
            "read without it",
            true,
            Some(Update::All(Vec::new())),
            false,
        ),
        ("taken by this computer's own list", true, None, false),
        (
            "removed there",
            true,
            Some(Update::Removed("ws-card".into())),
            true,
        ),
        (
            "answered there",
            true,
            Some(Update::Changed(Box::new(answered))),
            true,
        ),
    ];
    for (case, listed, after, left) in cases {
        let (mut w, workshop, watch) = set_up();
        let which = window(&w, None);
        if listed {
            workshop_lists(&mut w, Update::All(vec![presence_card("ws-card")]));
        }
        press_card(&mut w, WORKSHOP, "ws-card");
        w.rt.frame(11.);
        if let Some(update) = after {
            workshop_lists(&mut w, update);
        }
        if case == "taken by this computer's own list" {
            w.rt.update(|s, _| {
                s.data
                    .approvals
                    .apply(Update::All(vec![presence_card("ws-card")]));
            });
            w.rt.frame(0.);
            assert_eq!(w.rt.state.data.approvals.computer_of("ws-card"), None);
        }
        workshop.hold();
        remove(&mut w, which, ROOT, Press::Direct);
        ask(&mut w, &watch, &workshop_pairing(), "r1");
        if left {
            assert!(checked_at_once(&w, WORKSHOP, "r1"), "{case}");
        } else {
            assert!(in_the_dialog(&w, WORKSHOP, "r1"), "{case}");
        }
    }
}

/// A removal's answer from the workshop that no decoder can read.
const UNREADABLE: &[u8] = br#"{"result":{"surprise":true}}"#;

/// Whether the change sent as `attempt` under `key` came back unreadable
/// and holds its key until a read settles it.
fn lost(rt: &Runtime<App>, key: &ConflictKey, attempt: &str) -> bool {
    rt.state
        .data
        .details_actions
        .in_flight
        .conflict(key, Some(attempt))
        == Conflict::SameUnansweredRequest
}

/// A read settles the change sent as `attempt` under `key`.
fn reconcile(w: &mut Paired, key: &ConflictKey, attempt: &str) {
    w.rt.update(|s, _| {
        crate::shown::Shown::apply(&mut s.data.details_actions, |held| {
            let sending = held.in_flight.sending(key, attempt).expect("the key held");
            held.in_flight.reconciled(key, attempt, sending);
            true
        });
    });
    w.rt.frame(0.);
}

/// A change whose answer couldn't be read may have landed, and the holder
/// may still ask about it: its press lets no request through, and it
/// counts until a read settles its key. A press on the same pairing
/// meanwhile gets no shortcut, whichever request comes first; another
/// pairing's press still does. Once reads settle both changes, a new press
/// waits again.
#[test]
fn a_change_whose_answer_was_lost_keeps_its_pairing_ambiguous_until_a_read_settles_it() {
    for lost_first in [true, false] {
        let (mut w, workshop, watch) = set_up();
        let b = second_window(&mut w);
        workshop.reply(ProjectRemoveRoot.name(), UNREADABLE.to_vec());
        let (first, first_key) = remove(&mut w, b, ROOT, Press::Direct);
        w.until("the first change uncertain", |rt| {
            lost(rt, &first_key, ROOT)
        });
        assert!(w.rt.state.data.details_actions.awaits(first));
        // Inside the first press's ten seconds, a second removal.
        workshop.hold();
        let (_, second_key) = remove(&mut w, b, NOTES, Press::Direct);
        let (early, late) = if lost_first {
            ("lost", "second")
        } else {
            ("second", "lost")
        };
        ask(&mut w, &watch, &workshop_pairing(), early);
        assert!(in_the_dialog(&w, WORKSHOP, early), "{early} first");
        w.rt.update(|s, _| s.close_dialog(FIRST));
        w.rt.frame(0.);
        ask(&mut w, &watch, &workshop_pairing(), late);
        assert!(in_the_dialog(&w, WORKSHOP, late), "{late} second");
        assert_eq!(planned(&w, "sign"), 0);
        w.rt.update(|s, _| s.close_dialog(FIRST));
        w.rt.frame(0.);

        // The shed's pairing is another one: its card's press still waits.
        let mut shed_watch = None;
        w.rt.update(|s, _| {
            shed_watch = Some(
                s.data
                    .approval_keys
                    .test_ready_over(SHED, &shed_pairing(), 1),
            );
        });
        press_card(&mut w, SHED, "shed-card");
        ask(&mut w, &shed_watch.unwrap(), &shed_pairing(), "shed");
        assert!(checked_at_once(&w, SHED, "shed"));

        // Reads settle both: a new removal's press waits again.
        reconcile(&mut w, &first_key, ROOT);
        workshop.answer();
        w.until("the second change uncertain", |rt| {
            lost(rt, &second_key, NOTES)
        });
        reconcile(&mut w, &second_key, NOTES);
        assert!(!w.rt.state.data.details_actions.awaits(first));
        workshop.hold();
        remove(&mut w, b, THIRD, Press::Direct);
        ask(&mut w, &watch, &workshop_pairing(), "third");
        assert!(checked_at_once(&w, WORKSHOP, "third"));
    }
}

/// A third root of the project, for a press after the first two.
const THIRD: &str = "/home/ada/Atlas-third";

/// The window a change was pressed in closes while the change is out: its
/// press can never let a request through, but it still counts, so a press
/// on the same pairing in another window gets no shortcut, whichever
/// request comes first.
#[test]
fn a_closed_windows_unanswered_press_keeps_its_pairing_ambiguous() {
    for closed_first in [true, false] {
        let (mut w, workshop, watch) = set_up();
        let b = second_window(&mut w);
        workshop.hold();
        let (first, _) = remove(&mut w, b, ROOT, Press::Direct);
        w.until("the first removal sent", |_| {
            writes(&workshop, ProjectRemoveRoot) == 1
        });
        w.rt.update(|s, _| crate::placement::forget_window(s, Some("b")));
        w.rt.frame(0.);
        assert!(!w.rt.state.windows.has(Some("b")), "the window stayed");
        assert!(w.rt.state.data.details_actions.awaits(first));
        let which = window(&w, None);
        remove(&mut w, which, NOTES, Press::Direct);
        let (early, late) = if closed_first {
            ("closed", "open")
        } else {
            ("open", "closed")
        };
        ask(&mut w, &watch, &workshop_pairing(), early);
        assert!(in_the_dialog(&w, WORKSHOP, early), "{early} first");
        w.rt.update(|s, _| s.close_dialog(FIRST));
        w.rt.frame(0.);
        ask(&mut w, &watch, &workshop_pairing(), late);
        assert!(in_the_dialog(&w, WORKSHOP, late), "{late} second");
        assert_eq!(planned(&w, "sign"), 0);
    }
}

/// A late final answer to an older round of a card ends only that round's
/// press: the press on the card's newer round still makes a change on the
/// same pairing ambiguous, until that round's own answer.
#[test]
fn a_late_answer_to_an_older_round_leaves_the_newer_rounds_press() {
    let (mut w, workshop, watch) = set_up();
    let b = second_window(&mut w);
    workshop_lists(&mut w, Update::All(vec![card_in_round("ws-card", 1)]));
    press_card(&mut w, WORKSHOP, "ws-card");
    workshop_lists(
        &mut w,
        Update::Changed(Box::new(card_in_round("ws-card", 2))),
    );
    press_card(&mut w, WORKSHOP, "ws-card");
    w.rt.update(|s, _| presence_ui::card_answered(s, WORKSHOP, "ws-card", 1));
    w.rt.frame(0.);
    workshop.hold();
    let (first, _) = remove(&mut w, b, ROOT, Press::Direct);
    ask(&mut w, &watch, &workshop_pairing(), "r1");
    assert!(in_the_dialog(&w, WORKSHOP, "r1"));

    // The newer round's own answer, and the change's, come back: a new
    // change's press waits again.
    w.rt.update(|s, _| presence_ui::card_answered(s, WORKSHOP, "ws-card", 2));
    workshop.answer();
    w.until("the change back", |rt| {
        !rt.state.data.details_actions.awaits(first)
    });
    workshop.hold();
    w.rt.update(|s, _| s.close_dialog(FIRST));
    w.rt.frame(0.);
    remove(&mut w, b, NOTES, Press::Direct);
    ask(&mut w, &watch, &workshop_pairing(), "r2");
    assert!(checked_at_once(&w, WORKSHOP, "r2"));
}

/// Two requests from one pairing arriving together can't be told apart by
/// when they came: with one press waiting, neither opens its check at
/// once, in either order.
#[test]
fn two_requests_from_one_pairing_arriving_together_both_get_the_dialog() {
    for (first, second) in [("r1", "r2"), ("r2", "r1")] {
        let (mut w, workshop, watch) = set_up();
        let which = window(&w, None);
        workshop.hold();
        remove(&mut w, which, ROOT, Press::Direct);
        let pairing = workshop_pairing();
        w.rt.update(|s, _| {
            let at = s.app_clock_ms();
            for id in [first, second] {
                let sent = notice(id, &pairing, at);
                s.data.approval_keys.test_notice(&watch, &sent, at);
            }
        });
        w.rt.frame(0.);
        w.rt.frame(0.);
        for id in [first, second] {
            let held = request(&w, WORKSHOP, id);
            assert_eq!(held.phase, Phase::Open, "{id} after {first}");
            assert!(held.offered, "{id} not offered");
        }
        assert_eq!(planned(&w, "sign"), 0);
    }
}

/// A change's wait ends when the change comes back, the pairing's watch
/// or the pairing itself goes, the dialog turns to another page, or it
/// closes: a request inside the ten seconds then gets the dialog.
#[test]
fn a_changes_wait_ends_with_its_answer_its_pairing_its_page_or_its_dialog() {
    type End = fn(&mut Paired, &Arc<Recorder>, &Watch, u64) -> Watch;
    let ends: [(&str, End); 5] = [
        ("answered", |w, workshop, watch, number| {
            workshop.answer();
            w.until("the change back", |rt| {
                !rt.state.data.details_actions.awaits(number)
            });
            watch.clone()
        }),
        ("watch closed", |w, _, watch, _| {
            w.rt.update(|s, _| {
                let at = s.app_clock_ms();
                s.data.approval_keys.test_watch_ended(WORKSHOP, watch, at);
            });
            w.rt.frame(0.);
            let link = link_of(w);
            let mut again = None;
            w.rt.update(|s, _| {
                let keys = &mut s.data.approval_keys;
                let reopened = keys.test_open_watch(WORKSHOP);
                keys.test_watch_over(WORKSHOP, reopened.clone(), link);
                again = Some(reopened);
            });
            again.unwrap()
        }),
        ("unpaired", |w, _, _, _| {
            let link = link_of(w);
            w.rt.update(|s, _| {
                s.data.approval_keys.test_status_over(
                    WORKSHOP,
                    link,
                    StatusReply::None(workshop_pairing()),
                );
            });
            w.rt.frame(0.);
            let mut again = None;
            w.rt.update(|s, _| {
                again = Some(s.data.approval_keys.test_ready_over(
                    WORKSHOP,
                    &workshop_pairing(),
                    link,
                ));
            });
            again.unwrap()
        }),
        ("another page", |w, _, watch, _| {
            w.rt.update(|s, _| remote::turn_page(s, FIRST));
            watch.clone()
        }),
        ("dialog closed", |w, _, watch, _| {
            w.rt.update(|s, _| s.close_dialog(FIRST));
            watch.clone()
        }),
    ];
    for (case, end) in ends {
        let (mut w, workshop, watch) = set_up();
        let which = window(&w, None);
        workshop.hold();
        let number = remove(&mut w, which, ROOT, Press::Direct).0;
        let watch = end(&mut w, &workshop, &watch, number);
        w.rt.frame(0.);
        ask(&mut w, &watch, &workshop_pairing(), "r1");
        assert!(in_the_dialog(&w, WORKSHOP, "r1"), "{case}");
        assert_eq!(planned(&w, "sign"), 0, "{case}");
    }
}

/// A screen reader's press on a change waits for its request as a direct
/// one does; a retirement goes through this computer's own registry and
/// waits for none.
#[test]
fn an_assistive_press_waits_too_and_a_retirement_waits_for_nothing() {
    let (mut w, workshop, watch) = set_up();
    let which = window(&w, None);
    workshop.hold();
    crate::source::screen_reader::played::person_agrees(&mut w.rt);
    let first = press(
        &mut w,
        which,
        Action::Remove,
        &removable(ROOT),
        Press::Assistive,
    );
    assert!(first.is_none(), "sent before the person confirmed it");
    w.rt.frame(0.);
    remove(&mut w, which, ROOT, Press::Assistive);
    ask(&mut w, &watch, &workshop_pairing(), "r1");
    assert!(checked_at_once(&w, WORKSHOP, "r1"));

    let (mut w, _workshop, watch) = set_up();
    let which = window(&w, None);
    let (_asked, _open) = here_registry(&mut w, disposed);
    let work = OpenWork {
        open_work: Vec::new(),
        total: 0,
    };
    let previewed = Subject {
        reads: Reads {
            work: Some(&work),
            ..Reads::default()
        },
        ..Subject::default()
    };
    let pressed = press(&mut w, which, Action::RetireHold, &previewed, Press::Direct)
        .expect("the retirement's press");
    assert_eq!(pressed.presence, None);
    assert!(!w.rt.state.windows.get(which).gate.holds_presence());
    send(&mut w, retirement(pressed, "retire"));
    ask(&mut w, &watch, &workshop_pairing(), "r1");
    assert!(in_the_dialog(&w, WORKSHOP, "r1"));
}

/// Approvals not yet read over the workshop's current link are unknown,
/// and ones read over it as not set up are missing; neither enables Remove,
/// so no press waits for a request.
#[test]
fn unknown_and_missing_approvals_are_told_apart_and_neither_lets_a_press_wait() {
    let (mut w, _workshop, _watch) = set_up();
    let which = window(&w, None);
    let link = link_of(&w);
    w.rt.update(|s, _| {
        s.data.approval_keys.test_status_over(
            WORKSHOP,
            link,
            StatusReply::None(workshop_pairing()),
        );
    });
    let readiness = |w: &Paired, link| {
        w.rt.state
            .data
            .approval_keys
            .details_readiness(WORKSHOP, Some(link))
    };
    assert_eq!(readiness(&w, link), Approval::Missing);
    // A newer link, which nothing has been read over yet.
    assert_eq!(readiness(&w, link + 1), Approval::Unknown);
    assert!(
        press(
            &mut w,
            which,
            Action::Remove,
            &removable(ROOT),
            Press::Direct
        )
        .is_none()
    );
    assert!(!w.rt.state.windows.get(which).gate.holds_presence());
}

/// The answer to the workshop's card `card`, granting it, came back from
/// the workshop with `result`.
fn card_answer_lands(
    w: &mut Paired,
    card: &alfonso_core::wire::consent::Card,
    result: AnswerDelivery,
) {
    let grant = card
        .options
        .iter()
        .find(|option| option.effect == "grant")
        .expect("a grant on the card")
        .id
        .clone();
    let request =
        Arc::new(AnswerRequest::new(card, &grant, Vec::new()).expect("the card's answer"));
    w.rt.update(|s, _| {
        s.data
            .approval_replies
            .push(crate::source::ApprovalReply { request, result })
    });
    w.rt.frame(0.);
    w.rt.frame(0.);
}

/// A card's answer whose result couldn't be read isn't final: the workshop
/// may have taken it and may still ask. The card's press lets no request
/// through from then on, inside its ten seconds too, and still counts, so a
/// change pressed on the same pairing gets no shortcut either, whichever
/// request comes first.
#[test]
fn a_cards_lost_answer_keeps_its_pairing_ambiguous() {
    let lost = || AnswerDelivery::Uncertain("the answer's result never came".into());
    let (mut w, _workshop, watch) = set_up();
    let card = presence_card("ws-card");
    workshop_lists(&mut w, Update::All(vec![card.clone()]));
    press_card(&mut w, WORKSHOP, "ws-card");
    card_answer_lands(&mut w, &card, lost());
    ask(&mut w, &watch, &workshop_pairing(), "card");
    assert!(in_the_dialog(&w, WORKSHOP, "card"));
    assert_eq!(request(&w, WORKSHOP, "card").card, None);

    for card_request_first in [true, false] {
        let (mut w, workshop, watch) = set_up();
        let b = second_window(&mut w);
        workshop_lists(&mut w, Update::All(vec![card.clone()]));
        press_card(&mut w, WORKSHOP, "ws-card");
        card_answer_lands(&mut w, &card, lost());
        workshop.hold();
        remove(&mut w, b, ROOT, Press::Direct);
        let (early, late) = if card_request_first {
            ("card", "change")
        } else {
            ("change", "card")
        };
        ask(&mut w, &watch, &workshop_pairing(), early);
        assert!(in_the_dialog(&w, WORKSHOP, early), "{early} first");
        w.rt.update(|s, _| s.close_dialog(FIRST));
        w.rt.frame(0.);
        ask(&mut w, &watch, &workshop_pairing(), late);
        assert!(in_the_dialog(&w, WORKSHOP, late), "{late} second");
        assert_eq!(planned(&w, "sign"), 0);
    }
}
