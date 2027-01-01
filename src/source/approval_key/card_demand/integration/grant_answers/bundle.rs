//! The recorded card with five signed records (fixtures/grant-card-batch-v1.1)
//! kept through the window's own grant driver: one press, one check of the
//! person by the key store, and one answer with one signature for all five,
//! or none at all.
//!
//! With `ALFONSO_GRANT_STATE_PICTURES` naming a folder, as in `scenes.rs`
//! beside this file, each state is also written there as a picture.

use alfonso_approval_key::CheckOutcome;
use alfonso_core::grant_approval::SlotPhase;
use alfonso_core::panes::ask_dialog::approval::permission::{
    CHANGED, NOTHING_APPROVED, VERIFYING, needs_update_on,
};
use alfonso_core::wire::conn::{PairedError, PairedFailure};
use alfonso_core::wire::consent::ON_YOUR_PHONE;
use subc_client_rs::{AppConfirmAction, AppConfirmTargets};

use super::lost::GET;
use super::scenes::{shoot, window};
use super::served::{answered_here, closes, idle, list_of, list_reply, review_of, settle_gate};
use super::signing::{Prompt, prompt};
use super::*;
use crate::source::approval_key::grant;

/// A second after the card was filed.
const AT: i64 = NOW + 1_000;
const FEATURES: [&str; 4] = [
    "grant-card",
    "grant-card-groups",
    "grant-card-secrets",
    "grant-card-batch",
];

pub(super) fn recorded() -> Value {
    let mut suite: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/grant-card-batch-v1.1/cases.json"
    ))
    .unwrap();
    let mut record = suite["approved"]["get"]["reply"]["result"].take();
    // This recording is older than the member by which a computer says that
    // it takes one signature for the whole card.
    record["signatureList"] = json!(true);
    record
}

fn card_read(record: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": record})).unwrap()
}

/// The card read each review makes gives `record`.
fn reads(a: &Recorder, record: &Value) {
    a.reply(GET, card_read(record));
}

/// From now on that read gives `record` instead.
fn now_reads(a: &Recorder, record: &Value) {
    a.replace_reply_when(GET, json!({}), &card_read(record));
}

fn both(s: &App) -> bool {
    drawn(s).is_some_and(|d| d.allow.is_some() && d.decline.is_some())
}

/// The recorded card open with both answers, and every check held open.
fn keeping(record: &Value) -> (Window, Arc<Recorder>, Prompt) {
    let (mut w, a, _) = review_of(AT, &list_of(record));
    reads(&a, record);
    w.until("both answers", both);
    read(&mut w);
    w.rt.frame(0.);
    let prompt = prompt(&mut w);
    let _ = crate::gate::take_authorized();
    a.reply_when(ANSWER, json!({}), answered_here(record, "approve", AT));
    (w, a, prompt)
}

fn phase(s: &App) -> Option<SlotPhase> {
    s.data.approval_keys.grant_phase(A, "el_1")
}

/// Waits until the person is asked for the `at`-th time and the footer says
/// so, without a number, with nothing to press.
#[track_caller]
fn asked(w: &mut Window, prompt: &Prompt, at: usize) {
    w.until(&format!("check {at}"), |s| {
        prompt.asked() == at
            && drawn(s).is_some_and(|drawn| drawn.status == Some(Status::Verifying))
    });
    w.rt.frame(0.);
    assert_eq!(VERIFYING, "Verify it\u{2019}s you");
    assert_eq!(
        status(w).as_deref(),
        Some(alfonso_core::panes::computer_check::waiting_with(VERIFYING))
    );
    assert!(rect_of(&w.rt, "permission-answer-1").is_none());
    assert!(rect_of(&w.rt, "permission-answer-2").is_none());
}

/// The state every ended attempt leaves: no check after the `asked`-th,
/// nothing sent, and the card's slot free.
#[track_caller]
fn nothing_sent(w: &mut Window, a: &Recorder, prompt: &Prompt, asked: usize) {
    idle(w);
    assert_eq!(prompt.asked(), asked, "no further check");
    assert!(answers(a).is_empty(), "nothing is sent");
    assert!(
        matches!(phase(w.state()), None | Some(SlotPhase::Free)),
        "{:?}",
        phase(w.state())
    );
}

#[test]
fn one_press_asks_once_and_sends_one_answer_with_one_signature() {
    let record = recorded();
    let (mut w, a, prompt) = keeping(&record);
    press(&mut w, "permission-answer-1");
    asked(&mut w, &prompt, 1);
    assert!(answers(&a).is_empty(), "nothing is sent before the check");
    prompt.answer(CheckOutcome::Approved);
    closes(&mut w, "the accepted answer closes the review");
    idle(&mut w);

    let expected = AppConfirmAction::ApproveGrant {
        targets: AppConfirmTargets::Names(vec![
            "Unknown computer ‹10000000›".into(),
            "Unknown computer ‹20000000›".into(),
        ]),
        summary: "Keep these permissions? (5 permissions)".into(),
    };
    assert_eq!(prompt.actions(), [expected], "one check for all five");
    let sent = answers(&a);
    let [answer] = &sent[..] else {
        panic!("one answer: {sent:?}")
    };
    assert_eq!(answer["choiceId"], "approve");
    assert_eq!(answer["clientFeatures"], json!(FEATURES));
    assert!(answer.get("grantSignature").is_none());
    assert!(answer.get("grantSignatures").is_none());
    let signed = &answer["grantListSignature"];
    assert_eq!(signed["signer"], w.approval.as_str());
    let digests = signed["digests"].as_array().unwrap();
    assert_eq!(digests.len(), 5);
    assert!(digests.is_sorted_by_key(|one| one.as_str().unwrap()));
    assert!(signed["signature_b64url"].is_string());
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
}

/// Each press asks afresh: the answer to an earlier check counts for nothing.
#[test]
fn a_cancelled_check_says_nothing_was_approved_and_the_next_press_asks_again() {
    let (mut w, a, prompt) = keeping(&recorded());
    for at in 1..=2 {
        press(&mut w, "permission-answer-1");
        asked(&mut w, &prompt, at);
        prompt.answer(CheckOutcome::CancelledOrDeclined);
        w.until("fresh rows", both);
        nothing_sent(&mut w, &a, &prompt, at);
        assert_eq!(status(&w).as_deref(), Some(NOTHING_APPROVED));
        assert_eq!(
            NOTHING_APPROVED,
            "Nothing was approved. Verifying it\u{2019}s you didn\u{2019}t complete."
        );
        settle_gate(&mut w);
    }
    press(&mut w, "permission-answer-1");
    asked(&mut w, &prompt, 3);
    prompt.answer(CheckOutcome::Approved);
    closes(&mut w, "the accepted answer closes the review");
    assert_eq!(answers(&a).len(), 1);
}

/// Whether the footer says that computer A needs an update, with Decline as
/// the only answer.
fn needs_update(s: &App) -> bool {
    drawn(s).is_some_and(|drawn| {
        drawn.status == Some(Status::NeedsUpdate)
            && drawn.allow.is_none()
            && drawn.decline.is_some()
            && drawn.setup.is_none()
    })
}

#[track_caller]
fn says_to_update(w: &mut Window) {
    w.until("only Decline", needs_update);
    idle(w);
    let name = w.state().data.approval_computer_name(A);
    assert_eq!(status(w).as_deref(), Some(needs_update_on(&name).as_str()));
    assert_eq!(
        needs_update_on("Studio"),
        "Update CortexKit on Studio to approve this here."
    );
    assert!(rect_of(&w.rt, "permission-answer-1").is_none());
    assert!(rect_of(&w.rt, "permission-answer-2").is_some());
}

/// A computer that doesn't say it takes one signature for the whole card:
/// no Allow, what to do instead, and a Decline that works.
#[test]
fn a_computer_that_takes_no_list_is_named_and_the_card_can_be_declined() {
    let mut record = recorded();
    record.as_object_mut().unwrap().remove("signatureList");
    let (mut w, a, _) = review_of(AT, &list_of(&record));
    reads(&a, &record);
    let prompt = prompt(&mut w);
    says_to_update(&mut w);
    let mut pictures = None;
    shoot(&mut w, &mut pictures, (1280, 800), "bundle-needs-update");
    a.reply_when(ANSWER, json!({}), answered_here(&record, "decline", AT));
    settle_gate(&mut w);
    press(&mut w, "permission-answer-2");
    closes(&mut w, "the declined card closes");
    assert_eq!(prompt.asked(), 0);
    let sent = answers(&a);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["choiceId"], "decline");
}

/// The computer's services can change while the card is open. The card is
/// read once more right before the check, and then the person is asked
/// nothing.
#[test]
fn a_computer_that_stops_taking_lists_before_the_check_asks_nothing() {
    let (mut w, a, prompt) = keeping(&recorded());
    idle(&mut w);
    let before = a.asked().iter().filter(|call| call.method == GET).count();
    assert_eq!(before, 1, "read when its page opened");
    let mut now = recorded();
    now["signatureList"] = json!(false);
    now_reads(&a, &now);
    press(&mut w, "permission-answer-1");
    says_to_update(&mut w);
    nothing_sent(&mut w, &a, &prompt, 0);
    let after = a.asked().iter().filter(|call| call.method == GET).count();
    assert_eq!(after, 2, "and once more before the check");

    // Updated again, which the window finds out when the person returns.
    now_reads(&a, &recorded());
    w.rt.update(|s, _| {
        let number = s.windows.number(s.windows.first_id());
        grant::window_activated(s, number);
    });
    w.until("both answers", both);
}

/// A card that can't be read right before the check is not asked about.
#[test]
fn a_card_that_cannot_be_read_again_asks_nothing_and_stays() {
    let (mut w, a, prompt) = keeping(&recorded());
    idle(&mut w);
    a.replace_answer(
        GET,
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    press(&mut w, "permission-answer-1");
    w.until("fresh rows", both);
    nothing_sent(&mut w, &a, &prompt, 0);
    assert_eq!(status(&w).as_deref(), Some(Status::NotSent.words()));
}

/// Presses Keep, lets `change` happen while the check is open, then confirms
/// it. Gives the window for what it shows afterwards.
fn changed_during_the_check(change: impl FnOnce(&mut Window)) -> Window {
    let (mut w, a, prompt) = keeping(&recorded());
    press(&mut w, "permission-answer-1");
    asked(&mut w, &prompt, 1);
    change(&mut w);
    w.rt.frame(0.);
    prompt.answer(CheckOutcome::Approved);
    nothing_sent(&mut w, &a, &prompt, 1);
    w
}

#[test]
fn a_closed_window_a_changed_card_or_key_and_a_passed_deadline_end_the_check() {
    changed_during_the_check(Window::close);

    // Another record in the same request: its dialog closes with it.
    let w = changed_during_the_check(|w| {
        let mut record = recorded();
        alfonso_core::grant_review::edit_listed_fixture(&mut record, 2, |_, _, signed| {
            signed["deliver_until_ms"] = json!(NOW + 200_000);
        });
        w.rt.update(|s, _| {
            list_reply(s, Some(A), &list_of(&record));
        });
    });
    assert_eq!(opened_serial(w.state()), 0);

    // Withdrawn and filed again unchanged, which nothing on the page shows.
    let mut w = changed_during_the_check(|w| {
        w.list(Some(A), &[]);
        w.rt.update(|s, _| {
            list_reply(s, Some(A), &list_of(&recorded()));
        });
    });
    w.until("fresh rows", both);
    w.rt.frame(0.);
    assert_eq!(status(&w).as_deref(), Some(CHANGED));
    assert_eq!(
        CHANGED,
        "The request changed before it was approved. Check it and approve again."
    );

    let w = changed_during_the_check(|w| {
        let deadline = recorded()["expiresAtMs"].as_i64().unwrap();
        w.rt.update(|s, _| {
            s.test_clock.as_ref().unwrap().set(deadline);
            s.wake_for_poll();
        });
    });
    assert!(!both(w.state()));

    let w = changed_during_the_check(|w| {
        w.rt.update(|s, _| {
            s.data.approval_keys.registration.observe_keys(
                alfonso_core::approval_registration::Keys {
                    approval: Slot::Missing,
                    deposit: Slot::Missing,
                },
            );
            s.data.approval_keys.grant.read_started();
            s.wake_for_poll();
        });
    });
    assert_eq!(status(&w).as_deref(), Some(Status::NotSent.words()));
}

/// The recorded card with a name of its own for every Fonso and computer, as
/// long as names get.
fn with_long_names() -> Value {
    let mut record = recorded();
    for entry in record["grant"]["records"].as_array_mut().unwrap() {
        let card = &mut entry["card"];
        let studio = card["computers"][0]["machine_id"]
            .as_str()
            .unwrap()
            .starts_with('1');
        let computer = if studio {
            "The studio computer beside the window on the second floor"
        } else {
            "Spare laptop for the weekly recordings and the backup room"
        };
        card["computers"][0]["name"] = json!(computer);
        card["computers"][0]["name_source"] = json!("paired");
        let holder = &mut card["rows"][0]["holder"];
        if let Some(flow) = holder.get_mut("flow") {
            flow["computer"] = json!({"name": computer, "name_source": "paired"});
        } else {
            holder["name"] = json!("Penelope the keeper of every release note and changelog");
            holder["name_source"] = json!("directory");
        }
    }
    record
}

/// The card with several records before Keep, while the check is asked for,
/// and after that check was cancelled, in a wide and a narrow
/// window, and with long names in the narrow one.
#[test]
fn each_state_of_a_card_with_several_records_is_drawn() {
    for (name, record, size) in [
        ("wide", recorded(), (1280, 800)),
        ("narrow", recorded(), (640, 720)),
        ("long", with_long_names(), (640, 720)),
    ] {
        let mut pictures = None;
        let (mut w, a) = window(size);
        reads(&a, &record);
        w.rt.update(|s, _| {
            list_reply(s, Some(A), &list_of(&record));
        });
        w.open("el_1");
        settle_gate(&mut w);
        w.until("both answers", both);
        idle(&mut w);
        assert_eq!(status(&w), None);
        let place = rect_of(&w.rt, "permission-place").expect("the first row's place");
        let row = rect_of(&w.rt, "permission-row-0").unwrap();
        assert!(place[0] + place[2] <= row[0] + row[2], "{name}: in the row");
        assert!(
            place[0] > row[0] + row[2] / 2. && place[3] < 24.,
            "{name}: whole at the row's end: {place:?} in {row:?}"
        );
        shoot(&mut w, &mut pictures, size, &format!("bundle-{name}-keep"));
        if name == "wide" {
            w.rt.update(|_, tx| tx.scroll_to_bottom_instant("approval-card-scroll"));
            idle(&mut w);
            for computer in ["permission-computer-0", "permission-computer-1"] {
                assert!(rect_of(&w.rt, computer).is_some(), "{computer} listed");
            }
            shoot(&mut w, &mut pictures, size, "bundle-wide-end");
        }

        let prompt = prompt(&mut w);
        read(&mut w);
        press(&mut w, "permission-answer-1");
        asked(&mut w, &prompt, 1);
        idle(&mut w);
        shoot(&mut w, &mut pictures, size, &format!("bundle-{name}-check"));

        prompt.answer(CheckOutcome::CancelledOrDeclined);
        w.until("fresh rows", both);
        idle(&mut w);
        assert_eq!(status(&w).as_deref(), Some(NOTHING_APPROVED));
        shoot(
            &mut w,
            &mut pictures,
            size,
            &format!("bundle-{name}-cancelled"),
        );
    }
}

/// One record alone: kept with one check, or, when it would give the secret
/// anew, only shown, with where to answer it.
#[test]
fn one_record_is_kept_with_one_check_and_a_new_one_is_left_to_the_phone() {
    let size = (1280, 800);
    let mut record = recorded();
    record["grant"] = record["grant"]["records"][0].take();
    let (mut w, a, prompt) = keeping(&record);
    press(&mut w, "permission-answer-1");
    w.until("the one check", |_| prompt.asked() == 1);
    signing::status_is(&mut w, Status::Waiting);
    prompt.answer(CheckOutcome::Approved);
    closes(&mut w, "the accepted answer closes the review");
    idle(&mut w);
    assert_eq!(prompt.asked(), 1);
    let sent = answers(&a);
    assert_eq!(sent.len(), 1);
    assert!(sent[0].get("grantSignature").is_some());
    assert!(sent[0].get("grantSignatures").is_none());

    let suite: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/grant-card-secrets-v1.2/cases.json"
    ))
    .unwrap();
    let new = &suite["cases"][0]["get"]["reply"]["result"];
    for (name, record) in [("kept", &record), ("new", new)] {
        let mut pictures = None;
        let (mut w, _a) = window(size);
        let mut id = String::new();
        w.rt.update(|s, _| id = list_reply(s, Some(A), &list_of(record)));
        w.open(&id);
        settle_gate(&mut w);
        if name == "kept" {
            w.until("both answers", both);
        }
        idle(&mut w);
        assert!(rect_of(&w.rt, "permission-row-0").is_some(), "{name}");
        let expected = (name == "new").then_some(ON_YOUR_PHONE);
        assert_eq!(status(&w).as_deref(), expected, "{name}");
        for answer in ["permission-answer-1", "permission-answer-2"] {
            let offered = rect_of(&w.rt, answer).is_some();
            assert_eq!(offered, name == "kept", "{name}: {answer}");
        }
        shoot(&mut w, &mut pictures, size, &format!("single-{name}"));
    }
}
