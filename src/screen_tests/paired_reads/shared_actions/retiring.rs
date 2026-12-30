//! Retiring an Alfonso held on a paired computer, through recording links
//! for the workshop that holds it, the shed and this computer's registry.
//! The confirmation previews the workshop's open work and needs no approval
//! key; a finished hold, or two assistive activations, send
//! `agent.dispose` once, to this computer's registry and never over the
//! pairing; and the cleanup is read back at the workshop, whoever holds the
//! Alfonso by then. Open work counts only from a successful reply with a
//! tally that agrees with itself: a refusal, a lost answer or a tally that
//! lists more than its total is never shown as zero. Asks are counted only
//! from the workshop's own list. A retirement whose answer was lost is tried
//! again with its key only for the pairing it was sent for, and an
//! activation or a hold counts only for the dialog as it was made on.
//!
//! The open-work replies are the recorded ones
//! (`fixtures/agent-open-work-v1`), including the `agent_not_found` refusal;
//! protection comes from the recorded paired archive set, asks from the
//! recorded paired list, and the dispose answer from the recorded Alfonso
//! writes. The tally that contradicts itself is made up for the tests and
//! labelled synthetic.

use std::collections::VecDeque;

use alfonso_core::panes::approval_key::System;
use alfonso_core::panes::details_dialog as rules;
use alfonso_core::wire::paired_approval::PairingFacts;
use rune::accesskit::Action as Access;
use rune::{Key, KeyEvent, Mods};
use subc_client_rs::CallError;

use super::super::remote_panes::{asks_of, lists_asks};
use super::*;
use crate::dialog::details::HOLD;
use crate::screen_tests::rect_of;

const RETIRE: &str = "details-retire";
const PREVIEW_AGAIN: &str = "details-retire-preview-again";
const CHECK_AGAIN: &str = "details-check-again";
const INSTEAD: &str = "details-archive-instead";
const ARCHIVE_START: &str = "details-archive-start";

const EMPTY: &str = include_str!("../../../../fixtures/agent-open-work-v1/empty.json");
const SEVEN: &str = include_str!("../../../../fixtures/agent-open-work-v1/all-kinds.json");
const NOT_FOUND: &str = include_str!("../../../../fixtures/agent-open-work-v1/unknown-agent.json");
const ARCHIVE: &str = include_str!("../../../../fixtures/paired-app-actions-v1/archive.json");
/// The Alfonso the recorded archive set names.
const RECORDED_AGENT: &str = "agent_0000000000000042";

/// The recorded open-work read `record` answers, as the paired link gives
/// it: its result, or its refusal.
fn work(record: &str) -> Result<Vec<u8>, PairedError> {
    let reply = &json_of(record)["reply"];
    if reply.get("result").is_some() {
        return Ok(bytes(reply));
    }
    Err(PairedError::Refused {
        code: reply["code"].as_str().unwrap().into(),
        message: reply["message"].as_str().unwrap().into(),
        detail: reply.get("detail").cloned(),
    })
}

/// Synthetic: the recorded seven items under a total of none.
fn contradictory() -> Result<Vec<u8>, PairedError> {
    let mut reply = json_of(SEVEN)["reply"].clone();
    reply["result"]["total"] = json!(0);
    Ok(bytes(&reply))
}

/// The recorded `agent.archive_targets` reply that says `protection`, as
/// it would name `agent`.
fn targets(agent: &str, protection: &str) -> Vec<u8> {
    let row = json_of(ARCHIVE)
        .as_array()
        .unwrap()
        .iter()
        .find(|row| {
            row["op"] == "agent.archive_targets"
                && row["reply"]["result"]["protection"] == protection
        })
        .cloned()
        .unwrap();
    serde_json::to_string(&row["reply"])
        .unwrap()
        .replace(RECORDED_AGENT, agent)
        .into_bytes()
}

/// A paired computer that holds `agent`, shares every details operation,
/// previews `preview` as its open work and would archive it with account
/// backup keys.
fn holder(agent: &str, preview: Result<Vec<u8>, PairedError>) -> Arc<Recorder> {
    let recorder = computer(&[agent]);
    let configuration = json_of(include_str!(
        "../../../../fixtures/agent-configuration-v1.5/samples.json"
    ))["fresh"]["reply"]
        .clone();
    recorder
        .reply("agent.configuration", bytes(&configuration))
        .answer_when("agent.open_work", json!({}), preview)
        .reply("agent.archive_targets", targets(agent, "account_keys"));
    recorder.offer(DETAILS_OFFERS);
    recorder
}

/// Replaces what `recorder` answers its next open-work reads with.
fn previews(recorder: &Recorder, answer: Result<Vec<u8>, PairedError>) {
    recorder.replace_answer("agent.open_work", json!({}), answer);
}

/// The window with its focused Alfonso held on `workshop`, the shed paired
/// too, this computer's approvals for the workshop as `approval` says, and
/// the details open once the workshop's offers have arrived.
fn held_on(workshop: &Arc<Recorder>, shed: &Arc<Recorder>, approval: View) -> Paired {
    let computers = [
        (WORKSHOP, WORKSHOP_BOX, Some(workshop)),
        (SHED, SHED_BOX, Some(shed)),
    ];
    let mut w = window_with(|s, agent| {
        place_elsewhere(s, agent, &computers, (WORKSHOP_BOX, "Workshop"));
        in_project(s, agent);
        s.data.approval_keys.scene(WORKSHOP, approval);
        s.data.approval_keys.scene(SHED, ready());
    });
    w.rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    open_in(&mut w, None);
    w.until("the workshop's offers", |rt| {
        let data = &rt.state.data;
        data.computer_bindings.get(WORKSHOP).is_some_and(|link| {
            data.details_actions
                .offers
                .catalog(WORKSHOP, link)
                .is_some()
        })
    });
    w.idle();
    w
}

/// Moves the Alfonso to the shed.
fn to_shed(w: &mut Paired, workshop: &Arc<Recorder>, shed: &Arc<Recorder>) {
    let agent = w.agent.clone();
    let computers = [
        (WORKSHOP, WORKSHOP_BOX, Some(workshop)),
        (SHED, SHED_BOX, Some(shed)),
    ];
    w.hold_elsewhere(&agent, &computers, (SHED_BOX, "Shed"));
}

fn name(w: &Paired) -> String {
    w.rt.state.agent(&w.agent).unwrap().name.clone()
}

fn shows(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|node| !node.exiting && node.key.as_deref() == Some(key))
}

/// Focuses the control keyed `key` and presses Return on it, as the
/// keyboard does: a control that can't act takes no focus and no press.
fn press_on(w: &mut Paired, key: &str) {
    let key = key.to_owned();
    w.rt.update(move |_, tx| tx.focus(key, true));
    crate::screen_tests::settle(&mut w.rt, 2);
    w.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    crate::screen_tests::settle(&mut w.rt, 2);
}

/// How many times `recorder` was asked `method`, watches aside.
fn count(recorder: &Recorder, method: &str) -> usize {
    recorder
        .asked()
        .iter()
        .filter(|asked| asked.method == method && !asked.watch)
        .count()
}

/// Whether this computer was asked for the Alfonso's open work.
fn asked_here_for_work(w: &Paired) -> bool {
    w.here
        .asked()
        .iter()
        .any(|asked| asked.method == "agent.open_work")
}

/// Draws frames for `secs` seconds of the window's clock.
fn seconds(w: &mut Paired, secs: f64) {
    for _ in 0..(secs * 20.).round() as usize {
        w.rt.frame(0.05);
    }
}

/// Holds the Retire hold down with the pointer for `secs` seconds, then
/// lets go.
fn hold_for(w: &mut Paired, secs: f64) {
    let [x, y, width, height] = rect_of(&w.rt, HOLD).expect("the retire hold");
    let at = (x + width / 2., y + height / 2.);
    w.rt.pointer_move(at.0, at.1);
    w.rt.pointer_down(at.0, at.1);
    w.rt.frame(0.);
    seconds(w, secs);
    w.rt.pointer_up(at.0, at.1);
    w.rt.frame(0.);
}

/// Opens Retire… and waits until the confirmation shows `words`.
fn open_retire(w: &mut Paired, words: &str) {
    assert!(shows(&w.rt, RETIRE), "Retire\u{2026} is drawn");
    press_on(w, RETIRE);
    let words = words.to_owned();
    w.until("the holder's preview", move |rt| drawn(rt, &words));
}

/// Whether the confirmation shows a read preview with no open work: no
/// work line, and the hold drawn.
fn previewed_clear(rt: &Runtime<App>) -> bool {
    !drawn(rt, rules::CHECKING) && !drawn(rt, rules::WORK_FAILED) && rect_of(rt, HOLD).is_some()
}

/// This computer's registry, answering each change it is asked with the
/// next of `answers`, then with the recorded dispose success: what it was
/// asked, and the switch that holds a change before its last checks while
/// false.
fn registry(
    w: &mut Paired,
    answers: Vec<Result<Vec<u8>, CallError>>,
) -> (Asked, tokio::sync::watch::Sender<bool>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let recorded = asked.clone();
    let answers = Mutex::new(VecDeque::from(answers));
    let (open, gate) = tokio::sync::watch::channel(true);
    w.rt.update(move |s, _| {
        s.data.agent_dialogs.here_writes = Some(HereWrites {
            record: Arc::new(move |op, params| {
                recorded.lock().unwrap().push((op, params.clone()));
                answers.lock().unwrap().pop_front().unwrap_or_else(disposed)
            }),
            open: gate,
        });
    });
    (asked, open)
}

/// The request keys of the retirements `asked` of this computer's
/// registry, each checked as a dispose of `agent`.
fn retirements(asked: &Asked, agent: &str) -> Vec<String> {
    asked
        .lock()
        .unwrap()
        .iter()
        .map(|(op, params)| {
            assert_eq!(*op, AgentDispose);
            assert_eq!(params["agent_id"], agent);
            params["request_key"].as_str().unwrap().to_owned()
        })
        .collect()
}

#[test]
fn retire_and_archive_commands_follow_the_paired_holders_offers() {
    let agent = focus_agent();
    let workshop = holder(&agent, work(EMPTY));
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))],
            (WORKSHOP_BOX, "Workshop"),
        );
        s.data.approval_keys.scene(WORKSHOP, ready());
        s.data.quick_sessions.need_nothing();
    });
    let name = name(&w);
    let press = |w: &mut Paired, key| {
        w.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        crate::screen_tests::settle(&mut w.rt, 3);
    };

    for (step, (query, label, words)) in [
        (
            "delete",
            format!("Retire {name}…"),
            rules::confirm_here(&name, "Workshop"),
        ),
        (
            "put away",
            format!("Archive {name}…"),
            alfonso_core::panes::archive::remote_account_keys("Workshop"),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        workshop.offer(&[]);
        press(&mut w, Key::Command('k'));
        press(&mut w, Key::Text(query.into()));
        w.until("the holder's catalog while searching", |rt| {
            offered(rt, 2 + 2 * step as u64)
        });
        assert!(!drawn(&w.rt, &label));

        workshop.offer(DETAILS_OFFERS);
        w.until("the command enabled by the holder", |rt| drawn(rt, &label));
        crate::gate::take_authorized();
        press(&mut w, Key::Enter);
        w.until("the paired computer's review", |rt| drawn(rt, &words));
        assert!(crate::gate::take_authorized().is_empty());
        assert_eq!(writes(&workshop, AgentDispose), 0);
        assert_eq!(writes(&workshop, Op::AgentArchive), 0);
        w.rt.update(|s, _| s.close_dialog(FIRST));
        w.idle();
    }
}

#[test]
fn a_finished_hold_retires_once_here_without_a_key_and_reads_the_cleanup_at_the_holder() {
    let agent = focus_agent();
    let workshop = holder(&agent, work(SEVEN));
    let shed = holder(&agent, work(EMPTY));
    // No approval key is set up for the workshop: retiring needs none.
    let mut w = held_on(&workshop, &shed, not_set_up());
    let (asked, _open) = registry(&mut w, Vec::new());
    let name = name(&w);
    open_retire(&mut w, "7 pieces of delegated work are open");
    // The confirmation names what stops and what stays on the workshop.
    assert!(drawn(&w.rt, &rules::confirm_here(&name, "Workshop")));
    assert!(drawn(&w.rt, &rules::goes_on("Workshop")));
    assert!(!drawn(&w.rt, rules::WHAT_GOES));
    // Archiving there needs approvals and no open work: it isn't offered.
    assert!(!shows(&w.rt, INSTEAD));
    // The preview was the workshop's alone.
    assert_eq!(count(&workshop, "agent.open_work"), 1);
    assert!(!asked_here_for_work(&w));

    crate::gate::take_authorized();
    hold_for(&mut w, 1.75);
    w.until("the retirement", |rt| drawn(rt, &rules::retired(&name)));
    // Exactly one dispose, through this computer's registry, and none over
    // the pairing; the hold authorized it once, named for the workshop.
    let keys = retirements(&asked, &agent);
    assert_eq!(keys.len(), 1);
    assert_eq!(writes(&workshop, AgentDispose), 0);
    assert_eq!(writes(&shed, AgentDispose), 0);
    assert_eq!(writes(&w.here, AgentDispose), 0);
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert!(authorized[0].target.contains(WORKSHOP));

    // The Alfonso is held on the shed by the time the cleanup is read: it
    // is read where it was retired from all the same.
    to_shed(&mut w, &workshop, &shed);
    w.idle();
    seconds(&mut w, 3.1);
    w.until("the workshop's cleanup", |rt| {
        drawn(rt, &rules::cancelling(7))
    });
    assert_eq!(count(&workshop, "agent.open_work"), 2);
    assert!(shows(&w.rt, CHECK_AGAIN));

    // The recorded agent_not_found says nothing about the cleanup.
    previews(&workshop, work(NOT_FOUND));
    press_on(&mut w, CHECK_AGAIN);
    w.until("the refusal", |rt| drawn(rt, rules::WORK_FAILED));
    assert_eq!(count(&workshop, "agent.open_work"), 3);
    assert!(shows(&w.rt, CHECK_AGAIN));
    // Synthetic: nor does a tally that lists work it doesn't count.
    previews(&workshop, contradictory());
    press_on(&mut w, CHECK_AGAIN);
    w.until("the contradictory read", |_| {
        count(&workshop, "agent.open_work") == 4
    });
    w.idle();
    assert!(drawn(&w.rt, rules::WORK_FAILED));
    // Nor does a lost answer.
    previews(&workshop, Err(PairedError::Failed(PairedFailure::TimedOut)));
    press_on(&mut w, CHECK_AGAIN);
    w.until("the lost read", |_| {
        count(&workshop, "agent.open_work") == 5
    });
    w.idle();
    assert!(drawn(&w.rt, rules::WORK_FAILED));
    // Only a total of 0 with an empty list clears it.
    previews(&workshop, work(EMPTY));
    press_on(&mut w, CHECK_AGAIN);
    w.until("the cleared work", |rt| {
        !drawn(rt, rules::WORK_FAILED) && !drawn(rt, rules::CHECKING)
    });
    assert!(!shows(&w.rt, CHECK_AGAIN));
    assert_eq!(count(&workshop, "agent.open_work"), 6);

    // Nothing was read of the shed or of this computer, and nothing more
    // was retired.
    assert_eq!(count(&shed, "agent.open_work"), 0);
    assert!(!asked_here_for_work(&w));
    assert_eq!(retirements(&asked, &agent), keys);
}

#[test]
fn a_failed_or_missing_preview_sends_no_dispose_and_is_read_again_on_press() {
    let agent = focus_agent();
    let workshop = holder(&agent, work(NOT_FOUND));
    let shed = holder(&agent, work(EMPTY));
    let mut w = held_on(&workshop, &shed, ready());
    let (asked, _open) = registry(&mut w, Vec::new());
    let name = name(&w);
    open_retire(&mut w, rules::WORK_FAILED);
    assert!(!drawn(&w.rt, &rules::nothing_open(&name)));
    assert!(rect_of(&w.rt, HOLD).is_none(), "no hold without a preview");
    assert!(shows(&w.rt, PREVIEW_AGAIN));

    // Synthetic: a tally that lists work it doesn't count is no preview.
    previews(&workshop, contradictory());
    press_on(&mut w, PREVIEW_AGAIN);
    w.until("the second preview", |_| {
        count(&workshop, "agent.open_work") == 2
    });
    w.idle();
    assert!(drawn(&w.rt, rules::WORK_FAILED));
    assert!(rect_of(&w.rt, HOLD).is_none());
    // Nor is a lost answer.
    previews(&workshop, Err(PairedError::Failed(PairedFailure::TimedOut)));
    press_on(&mut w, PREVIEW_AGAIN);
    w.until("the third preview", |_| {
        count(&workshop, "agent.open_work") == 3
    });
    w.idle();
    assert!(drawn(&w.rt, rules::WORK_FAILED));
    assert!(rect_of(&w.rt, HOLD).is_none());
    assert!(asked.lock().unwrap().is_empty());

    // The recorded empty reply is a preview: the hold appears.
    previews(&workshop, work(EMPTY));
    press_on(&mut w, PREVIEW_AGAIN);
    w.until("the empty preview", previewed_clear);
    assert!(!shows(&w.rt, PREVIEW_AGAIN));
    assert!(asked.lock().unwrap().is_empty());
    assert_eq!(writes(&workshop, AgentDispose), 0);

    // A workshop that stops sharing the preview leaves Retire to it, and
    // reads nothing for it.
    let mut fewer = DETAILS_OFFERS.to_vec();
    fewer.retain(|op| *op != CoreAgentOpenWork);
    let agent = focus_agent();
    let workshop = holder(&agent, work(EMPTY));
    workshop.offer(&fewer);
    let shed = holder(&agent, work(EMPTY));
    let mut w = held_on(&workshop, &shed, ready());
    w.until("the row's words", |rt| drawn(rt, "Retire it on Workshop"));
    assert!(!shows(&w.rt, RETIRE));
    w.idle();
    assert_eq!(count(&workshop, "agent.open_work"), 0);
}

#[test]
fn a_changed_holder_ends_a_hold_without_retiring_and_the_next_holder_is_previewed() {
    let agent = focus_agent();
    let workshop = holder(&agent, work(EMPTY));
    let shed = holder(&agent, work(SEVEN));
    let mut w = held_on(&workshop, &shed, ready());
    let (asked, _open) = registry(&mut w, Vec::new());
    let name = name(&w);
    open_retire(&mut w, &rules::confirm_here(&name, "Workshop"));
    w.until("the workshop's preview", previewed_clear);

    let [x, y, width, height] = rect_of(&w.rt, HOLD).unwrap();
    let at = (x + width / 2., y + height / 2.);
    w.rt.pointer_move(at.0, at.1);
    w.rt.pointer_down(at.0, at.1);
    seconds(&mut w, 1.);
    to_shed(&mut w, &workshop, &shed);
    seconds(&mut w, 2.5);
    w.rt.pointer_up(at.0, at.1);
    w.idle();
    assert!(asked.lock().unwrap().is_empty(), "no retirement");
    assert!(!drawn(&w.rt, &rules::retired(&name)));

    // The shed's own preview is read before a hold can start again.
    w.until("the shed's preview", |rt| {
        drawn(rt, &rules::confirm_here(&name, "Shed"))
            && drawn(rt, "7 pieces of delegated work are open")
    });
    assert_eq!(count(&shed, "agent.open_work"), 1);
    assert_eq!(writes(&workshop, AgentDispose), 0);
    assert_eq!(writes(&shed, AgentDispose), 0);
}

#[test]
fn confirmed_assistive_activations_retire_once_and_a_lost_answer_is_tried_again_with_its_key() {
    let agent = focus_agent();
    let workshop = holder(&agent, work(EMPTY));
    let shed = holder(&agent, work(EMPTY));
    let mut w = held_on(&workshop, &shed, ready());
    let lost = || {
        Err(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
            "the registry's answer was lost",
        ))))
    };
    let (asked, _open) = registry(&mut w, vec![lost()]);
    let name = name(&w);
    open_retire(&mut w, &rules::confirm_here(&name, "Workshop"));
    w.until("the workshop's preview", previewed_clear);

    // The first activation only arms the hold.
    assert!(w.rt.accessibility_action(HOLD, Access::Click, None));
    w.rt.frame(0.);
    assert!(drawn(&w.rt, rules::ASSISTIVE_READY));
    w.idle();
    assert!(asked.lock().unwrap().is_empty());
    // At the second the computer asks the person, and the one after that
    // retires.
    crate::source::screen_reader::played::person_agrees(&mut w.rt);
    assert!(w.rt.accessibility_action(HOLD, Access::Click, None));
    w.rt.frame(0.);
    w.idle();
    assert!(asked.lock().unwrap().is_empty());
    assert!(w.rt.accessibility_action(HOLD, Access::Click, None));
    w.rt.frame(0.);
    // Its answer is lost: nothing says it was retired, or refused.
    w.until("the lost answer", |rt| drawn(rt, rules::TRY_AGAIN));
    assert!(!drawn(&w.rt, &rules::retired(&name)));
    let first = retirements(&asked, &agent);
    assert_eq!(first.len(), 1);

    // Try again takes the whole hold again, and sends the same request.
    hold_for(&mut w, 0.5);
    w.idle();
    assert_eq!(
        retirements(&asked, &agent),
        first,
        "a short hold sends nothing"
    );
    // Long enough apart that the next press isn't a double click.
    seconds(&mut w, 1.);
    hold_for(&mut w, 1.75);
    w.until("the retirement", |rt| drawn(rt, &rules::retired(&name)));
    let keys = retirements(&asked, &agent);
    assert_eq!(keys, [first[0].clone(), first[0].clone()]);
    assert_eq!(writes(&workshop, AgentDispose), 0);
    assert_eq!(writes(&w.here, AgentDispose), 0);
}

#[test]
fn a_retirement_never_sent_returns_to_the_confirmation_without_a_verdict() {
    let agent = focus_agent();
    let workshop = holder(&agent, work(EMPTY));
    let shed = holder(&agent, work(EMPTY));
    let mut w = held_on(&workshop, &shed, ready());
    let (asked, open) = registry(&mut w, Vec::new());
    let name = name(&w);
    open_retire(&mut w, &rules::confirm_here(&name, "Workshop"));
    w.until("the workshop's preview", previewed_clear);

    // The finished hold's change waits before its last checks, and the
    // workshop stops sharing the preview meanwhile.
    open.send_replace(false);
    hold_for(&mut w, 1.75);
    w.idle();
    let mut fewer = DETAILS_OFFERS.to_vec();
    fewer.retain(|op| *op != CoreAgentOpenWork);
    workshop.offer(&fewer);
    w.until("the withdrawn preview", |rt| offered(rt, 2));
    open.send_replace(true);
    w.until("the confirmation again", |rt| {
        drawn(rt, &rules::hold_words(&name)) || rect_of(rt, HOLD).is_none()
    });
    w.idle();
    assert!(asked.lock().unwrap().is_empty(), "zero local dispose");
    assert!(!drawn(&w.rt, &rules::retired(&name)));
    assert!(!drawn(&w.rt, rules::TRY_AGAIN));
    assert!(!drawn(&w.rt, rules::UNANSWERED));
    assert!(
        shows(&w.rt, "details-cancel-retire"),
        "back at the confirmation"
    );
    assert!(rect_of(&w.rt, HOLD).is_none(), "no hold while unshared");

    // Shared again, the preview is read afresh before a hold can start.
    workshop.offer(DETAILS_OFFERS);
    w.until("the fresh preview", |_| {
        count(&workshop, "agent.open_work") == 2
    });
    w.until("the hold back", previewed_clear);
    assert_eq!(writes(&workshop, AgentDispose), 0);
}

#[test]
fn archive_instead_shows_only_when_the_holder_could_archive_it_and_never_blocks_retire() {
    let agent = focus_agent();
    // Every prerequisite holds: approvals, account keys, no open work.
    let workshop = holder(&agent, work(EMPTY));
    let shed = holder(&agent, work(EMPTY));
    let mut w = held_on(&workshop, &shed, ready());
    let name = name(&w);
    open_retire(&mut w, &rules::confirm_here(&name, "Workshop"));
    w.until("Archive instead", |rt| shows(rt, INSTEAD));
    assert!(rect_of(&w.rt, HOLD).is_some());
    drop(w);

    // Open work there.
    let workshop = holder(&agent, work(SEVEN));
    let mut w = held_on(&workshop, &shed, ready());
    open_retire(&mut w, "7 pieces of delegated work are open");
    w.until("the protection read", |_| {
        count(&workshop, "agent.archive_targets") >= 1
    });
    w.idle();
    assert!(!shows(&w.rt, INSTEAD));
    assert!(rect_of(&w.rt, HOLD).is_some());
    drop(w);

    // A holder that would need a password; one whose protection read is
    // refused, an archive-only failure; and approvals not set up. Retire
    // stays ready in each.
    let password = holder(&agent, work(EMPTY));
    password.replace_reply_when(
        "agent.archive_targets",
        json!({}),
        &targets(&agent, "password_required"),
    );
    let refused = holder(&agent, work(EMPTY));
    refused.replace_with_refusal(
        "agent.archive_targets",
        json!({}),
        br#"{"code":"unavailable","message":"Backup and Restore can't be reached."}"#,
    );
    for (workshop, approval) in [
        (&password, ready()),
        (&refused, ready()),
        (&holder(&agent, work(EMPTY)), not_set_up()),
    ] {
        let mut w = held_on(workshop, &shed, approval);
        let (asked, _open) = registry(&mut w, Vec::new());
        open_retire(&mut w, &rules::confirm_here(&name, "Workshop"));
        w.until("the workshop's preview", previewed_clear);
        w.idle();
        assert!(!shows(&w.rt, INSTEAD));
        hold_for(&mut w, 1.75);
        w.until("the retirement", |rt| drawn(rt, &rules::retired(&name)));
        assert_eq!(retirements(&asked, &agent).len(), 1);
        assert_eq!(writes(workshop, AgentDispose), 0);
    }
}

/// Where a test gives this computer's registry its answers, one per change.
type Answers = std::sync::mpsc::Sender<Result<Vec<u8>, CallError>>;

/// This computer's registry, which keeps each change it is asked until the
/// test gives its answer on the returned sender, or twenty seconds pass:
/// what it was asked, that sender, and the switch that would hold a change
/// before its last checks, kept open.
fn awaited_registry(w: &mut Paired) -> (Asked, Answers, tokio::sync::watch::Sender<bool>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let recorded = asked.clone();
    let (answer, answers) = std::sync::mpsc::channel();
    let answers = Mutex::new(answers);
    let (open, gate) = tokio::sync::watch::channel(true);
    w.rt.update(move |s, _| {
        s.data.agent_dialogs.here_writes = Some(HereWrites {
            record: Arc::new(move |op, params| {
                recorded.lock().unwrap().push((op, params.clone()));
                answers
                    .lock()
                    .unwrap()
                    .recv_timeout(std::time::Duration::from_secs(20))
                    .unwrap_or_else(|_| disposed())
            }),
            open: gate,
        });
    });
    (asked, answer, open)
}

/// A registry answer that was lost on its way back.
fn lost() -> Result<Vec<u8>, CallError> {
    Err(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
        "the registry's answer was lost",
    ))))
}

/// What the confirmation says of a retirement whose answer was lost.
fn lost_note() -> &'static str {
    rules::refusal(
        &alfonso_core::wire::agent_details::Failure::Unanswered,
        false,
    )
}

#[test]
fn a_lost_retirement_is_tried_again_only_for_the_pairing_it_was_sent_for() {
    let agent = focus_agent();
    let workshop = holder(&agent, work(EMPTY));
    let shed = holder(&agent, work(EMPTY));
    let mut w = held_on(&workshop, &shed, ready());
    let (asked, answer, _open) = awaited_registry(&mut w);
    let name = name(&w);
    open_retire(&mut w, &rules::confirm_here(&name, "Workshop"));
    w.until("the workshop's preview", previewed_clear);
    hold_for(&mut w, 1.75);
    let sent = asked.clone();
    w.until("the retirement sent", move |_| {
        sent.lock().unwrap().len() == 1
    });
    let key = retirements(&asked, &agent).remove(0);

    // While its answer is awaited, the Alfonso comes to be shown from the
    // shed; then the answer is lost.
    to_shed(&mut w, &workshop, &shed);
    w.idle();
    answer.send(lost()).unwrap();
    w.until("the lost answer", |rt| drawn(rt, lost_note()));
    w.until("the shed's preview", |_| {
        count(&shed, "agent.open_work") >= 1
    });
    w.idle();
    // Nothing tries it again for the shed: no hold, no Try again, and an
    // assistive press finds nothing.
    assert!(
        rect_of(&w.rt, HOLD).is_none(),
        "no retry for another holder"
    );
    assert!(!drawn(&w.rt, rules::TRY_AGAIN));
    assert!(!w.rt.accessibility_action(HOLD, Access::Click, None));
    // Nor through this computer's own page once it holds the Alfonso.
    w.hold_here(&agent);
    w.idle();
    assert!(
        rect_of(&w.rt, HOLD).is_none(),
        "no retry through this computer's own page"
    );
    assert!(drawn(&w.rt, lost_note()));
    assert_eq!(retirements(&asked, &agent), std::slice::from_ref(&key));

    // Back on the workshop, over a replacement link of the same pairing, a
    // fresh preview there and a whole hold try the same key again.
    let replacement = holder(&agent, work(EMPTY));
    let computers = [
        (WORKSHOP, WORKSHOP_BOX, Some(&replacement)),
        (SHED, SHED_BOX, Some(&shed)),
    ];
    w.hold_elsewhere(&agent, &computers, (WORKSHOP_BOX, "Workshop"));
    w.until("the replacement's preview", |rt| {
        count(&replacement, "agent.open_work") == 1 && drawn(rt, rules::TRY_AGAIN)
    });
    answer.send(disposed()).unwrap();
    hold_for(&mut w, 1.75);
    w.until("the retirement", |rt| drawn(rt, &rules::retired(&name)));
    assert_eq!(retirements(&asked, &agent), [key.clone(), key]);
    // Its cleanup is read at the workshop, over that link.
    seconds(&mut w, 3.1);
    w.until("the cleanup read", |_| {
        count(&replacement, "agent.open_work") == 2
    });
    assert_eq!(count(&workshop, "agent.open_work"), 1);
    for computer in [&workshop, &shed, &replacement, &w.here] {
        assert_eq!(writes(computer, AgentDispose), 0);
    }
}

/// This desktop's pairing with the workshop, the `n`th time it was paired.
fn pairing(n: u8) -> PairingFacts {
    PairingFacts {
        computer: "01".repeat(32),
        device_fingerprint: "e802086ad6a1e16b78352ad7296d2aab".into(),
        pairing_id: format!("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f{n}:0"),
    }
}

/// The workshop paired with this desktop as `facts`, read over its current
/// link. Nothing this computer plans for its approvals runs.
fn paired_as(w: &mut Paired, facts: PairingFacts) {
    w.rt.update(move |s, _| {
        let link = s.data.computer_bindings.get(WORKSHOP).unwrap().number;
        let keys = &mut s.data.approval_keys;
        keys.test_ready_over(WORKSHOP, &facts, link);
        keys.system = System::Mac;
        keys.look_only = true;
    });
    w.rt.frame(0.);
}

/// The workshop's pairing as the dialog shows its holder now.
fn shown_pairing(w: &Paired) -> Option<String> {
    match w.rt.state.data.shown_source(&w.agent) {
        ShownSource::Paired(holder) => holder.pairing_id,
        other => panic!("not held on a paired computer: {other:?}"),
    }
}

#[test]
fn a_new_pairing_with_the_same_computer_takes_no_retry_and_no_stale_activation() {
    let agent = focus_agent();
    let workshop = holder(&agent, work(EMPTY));
    let shed = holder(&agent, work(EMPTY));
    let mut w = held_on(&workshop, &shed, ready());
    paired_as(&mut w, pairing(1));
    assert_eq!(shown_pairing(&w), Some(pairing(1).pairing_id));
    let (asked, _open) = registry(&mut w, vec![lost()]);
    let name = name(&w);
    open_retire(&mut w, &rules::confirm_here(&name, "Workshop"));
    w.until("the workshop's preview", previewed_clear);

    // The first assistive activation was made under the first pairing; the
    // second one, under the next, sends nothing and arms afresh.
    assert!(w.rt.accessibility_action(HOLD, Access::Click, None));
    w.rt.frame(0.);
    assert!(drawn(&w.rt, rules::ASSISTIVE_READY));
    paired_as(&mut w, pairing(2));
    assert_eq!(shown_pairing(&w), Some(pairing(2).pairing_id));
    assert!(w.rt.accessibility_action(HOLD, Access::Click, None));
    w.rt.frame(0.);
    w.idle();
    assert!(
        asked.lock().unwrap().is_empty(),
        "a stale second activation"
    );
    assert!(!drawn(&w.rt, rules::ASSISTIVE_READY));
    // A new activation under this pairing readies it, at the next the
    // computer asks the person, and the one after their answer sends it
    // once. Its answer is lost.
    crate::source::screen_reader::played::person_agrees(&mut w.rt);
    for _ in 0..3 {
        assert!(retirements(&asked, &agent).is_empty());
        assert!(w.rt.accessibility_action(HOLD, Access::Click, None));
        w.rt.frame(0.);
    }
    w.until("the lost answer", |rt| drawn(rt, rules::TRY_AGAIN));
    let first = retirements(&asked, &agent);
    assert_eq!(first.len(), 1);

    // Paired again, the same computer is another pairing: nothing tries the
    // lost retirement again there.
    paired_as(&mut w, pairing(3));
    w.idle();
    assert!(
        rect_of(&w.rt, HOLD).is_none(),
        "no retry over a new pairing"
    );
    assert!(drawn(&w.rt, lost_note()));
    assert!(!w.rt.accessibility_action(HOLD, Access::Click, None));
    assert_eq!(retirements(&asked, &agent), first);
    assert_eq!(writes(&workshop, AgentDispose), 0);
}

#[test]
fn an_activation_armed_before_the_alfonso_moved_arms_afresh_after_it() {
    let agent = focus_agent();
    let workshop = holder(&agent, work(EMPTY));
    let shed = holder(&agent, work(EMPTY));
    let mut w = held_on(&workshop, &shed, ready());
    let (asked, _open) = registry(&mut w, Vec::new());
    let name = name(&w);
    open_retire(&mut w, &rules::confirm_here(&name, "Workshop"));
    w.until("the workshop's preview", previewed_clear);
    assert!(w.rt.accessibility_action(HOLD, Access::Click, None));
    w.rt.frame(0.);
    assert!(drawn(&w.rt, rules::ASSISTIVE_READY));

    to_shed(&mut w, &workshop, &shed);
    w.until("the shed's preview", |rt| {
        drawn(rt, &rules::confirm_here(&name, "Shed")) && previewed_clear(rt)
    });
    assert!(
        !drawn(&w.rt, rules::ASSISTIVE_READY),
        "the activation doesn't carry over"
    );
    assert!(w.rt.accessibility_action(HOLD, Access::Click, None));
    w.rt.frame(0.);
    w.idle();
    assert!(asked.lock().unwrap().is_empty(), "one activation sent it");
    assert!(drawn(&w.rt, rules::ASSISTIVE_READY));
    crate::source::screen_reader::played::person_agrees(&mut w.rt);
    for _ in 0..2 {
        assert!(retirements(&asked, &agent).is_empty());
        assert!(w.rt.accessibility_action(HOLD, Access::Click, None));
        w.rt.frame(0.);
    }
    w.until("the retirement", |rt| drawn(rt, &rules::retired(&name)));
    assert_eq!(retirements(&asked, &agent).len(), 1);
}

#[test]
fn archive_instead_opens_the_form_only_while_its_prerequisites_hold_at_the_press() {
    let agent = focus_agent();
    let workshop = holder(&agent, work(EMPTY));
    let shed = holder(&agent, work(EMPTY));
    let mut w = held_on(&workshop, &shed, ready());
    let name = name(&w);
    open_retire(&mut w, &rules::confirm_here(&name, "Workshop"));
    w.until("Archive instead", |rt| shows(rt, INSTEAD));
    // The holder's protection read fails after the button was drawn.
    let which = window(&w, None);
    w.rt.update(move |s, _| crate::dialog::details::protection_failed(s, which));
    assert!(w.rt.accessibility_action(INSTEAD, Access::Click, None));
    w.rt.frame(0.);
    w.idle();
    assert!(!shows(&w.rt, ARCHIVE_START), "the archive form opened");
    assert!(drawn(&w.rt, &rules::confirm_here(&name, "Workshop")));
    drop(w);

    // While they all hold, it opens the archive form.
    let mut w = held_on(&workshop, &shed, ready());
    open_retire(&mut w, &rules::confirm_here(&name, "Workshop"));
    w.until("Archive instead", |rt| shows(rt, INSTEAD));
    assert!(w.rt.accessibility_action(INSTEAD, Access::Click, None));
    w.until("the archive form", |rt| shows(rt, ARCHIVE_START));
}

/// Pending asks of `agent` as Prefrontal's recorded list holds them, with
/// the ids each of `prefixes` gives, in one list.
fn asks_listed(agent: &str, prefixes: &[&str]) -> Value {
    let mut result = Vec::new();
    for prefix in prefixes {
        result.extend(
            asks_of(agent, prefix)["result"]
                .as_array()
                .unwrap()
                .iter()
                .cloned(),
        );
    }
    json!({ "result": result })
}

/// The words for `n` asks waiting on the person.
fn asks_words(n: usize) -> String {
    match n {
        1 => "1 ask waits on you".into(),
        n => format!("{n} asks wait on you"),
    }
}

/// This computer's own list of asks waiting on the person, read in full as
/// `listed`, as its watch would give it.
fn lists_here(w: &mut Paired, listed: &Value) {
    let (rows, _) = alfonso_core::wire::asks::pending(&bytes(listed)).unwrap();
    w.rt.update(move |s, _| {
        crate::shown::Shown::apply(&mut s.data.asks, |held| {
            held.apply(alfonso_core::wire::snapshot::Update::All { rows, at: None })
        });
    });
    w.until("this computer's asks", |rt| {
        rt.state.data.asks.known_on(None)
    });
}

#[test]
fn a_paired_retire_counts_only_the_asks_the_holder_lists() {
    let agent = focus_agent();
    let listed = asks_of(&agent, "")["result"].as_array().unwrap().len();
    assert!(listed > 0);
    // This computer lists asks of the Alfonso; the workshop's list can't be
    // read. The page says so, and never counts this computer's.
    let workshop = holder(&agent, work(EMPTY));
    let shed = holder(&agent, work(EMPTY));
    let mut w = held_on(&workshop, &shed, ready());
    lists_here(&mut w, &asks_listed(&agent, &["l-"]));
    let name = name(&w);
    open_retire(&mut w, &rules::confirm_here(&name, "Workshop"));
    w.until("the workshop's preview", previewed_clear);
    assert!(!w.rt.state.data.asks.known_on(Some(WORKSHOP)));
    assert!(drawn(&w.rt, rules::ASKS_FAILED));
    assert!(!drawn(&w.rt, &asks_words(listed)));
    drop(w);

    // The workshop lists its own asks, which this computer lists too, with
    // asks of its own: each of the workshop's counts once, and this
    // computer's own don't count.
    let workshop = holder(&agent, work(EMPTY));
    lists_asks(&workshop, &asks_listed(&agent, &["w-"]));
    let mut w = held_on(&workshop, &shed, ready());
    lists_here(&mut w, &asks_listed(&agent, &["w-", "l-"]));
    w.until("the workshop's asks", |rt| {
        rt.state.data.asks.known_on(Some(WORKSHOP))
    });
    open_retire(&mut w, &rules::confirm_here(&name, "Workshop"));
    w.until("the workshop's preview", previewed_clear);
    w.until("the count", |rt| drawn(rt, &asks_words(listed)));
    assert!(!drawn(&w.rt, rules::ASKS_FAILED));
    assert!(!drawn(&w.rt, &asks_words(2 * listed)));

    // The watch can fail after the confirmation has drawn a real count.
    // Keeping its rows in the Asks pane must not keep that count here.
    w.rt.update(|s, _| {
        crate::shown::Shown::apply(&mut s.data.asks, |held| {
            held.apply_there(
                WORKSHOP,
                alfonso_core::wire::snapshot::Update::Failed("watch ended".into()),
            )
        });
    });
    w.until("the holder's ask list failed", |rt| {
        drawn(rt, rules::ASKS_FAILED)
    });
    assert!(w.rt.state.data.asks.read_on(Some(WORKSHOP)));
    assert!(!w.rt.state.data.asks.known_on(Some(WORKSHOP)));
    assert!(!drawn(&w.rt, &asks_words(listed)));
    assert!(!drawn(&w.rt, &asks_words(2 * listed)));
}
