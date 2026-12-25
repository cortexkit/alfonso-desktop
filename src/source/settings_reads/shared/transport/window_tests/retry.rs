use super::{service::Reply, *};

pub(super) const STATUS: &str = "config.fleet_status";
pub(super) const PUBLISH: &str = "fleet.setting_publish";

pub(super) fn calls(w: &Window, op: &str) -> Vec<usize> {
    w.service
        .calls()
        .iter()
        .enumerate()
        .filter_map(|(i, request)| (request.operation() == op).then_some(i))
        .collect()
}

pub(super) fn wait_call(w: &mut Window, op: &str, count: usize) -> usize {
    until(&mut w.rt, op, |_| {
        w.service
            .calls()
            .iter()
            .filter(|r| r.operation() == op)
            .count()
            >= count
    });
    let found = calls(w, op);
    assert_eq!(found.len(), count, "unexpected {op} count");
    found[count - 1]
}

pub(super) fn lose_first(mut w: Window) -> (Window, usize) {
    let apply = w.open_review();
    Input::Assistive.press(&mut w.rt, &apply);
    let dispatched = wait_call(&mut w, PUBLISH, 1);
    let transcript = w.service.calls();
    w.samples
        .check_publish(&transcript[dispatched], &w.public, &w.fingerprint);
    w.service.reply(dispatched, Reply::Lost);
    // The page's status, both preparation reads, then the proof-only read.
    let observe = wait_call(&mut w, STATUS, 4);
    until(&mut w.rt, "the unanswered publication", |rt| {
        frame(&rt.state, Frame::Unknown)
    });
    w.check_prompt();
    (w, observe)
}

/// A screen reader's Try again: the computer asks the person, and the press
/// after their answer goes.
fn assistive_retry(w: &mut Window, key: &str) {
    crate::source::screen_reader::played::person_agrees(&mut w.rt);
    let before = w.service.calls().len();
    Input::Assistive.press(&mut w.rt, key);
    w.rt.frame(0.);
    w.rt.frame(0.);
    assert_eq!(
        w.service.calls().len(),
        before,
        "sent before it was confirmed"
    );
    let again = retry_button(w);
    Input::Assistive.press(&mut w.rt, &again);
}

pub(super) fn retry_button(w: &mut Window) -> String {
    let retry = control(&mut w.rt, "budget-shared-action-");
    assert_eq!(retry.label.as_deref(), Some("Try again"));
    retry.key.unwrap()
}

pub(super) fn no_retry(rt: &Runtime<App>) {
    assert!(element(rt, |e| e.label.as_deref() == Some("Try again")).is_none());
    let review = view(&rt.state, owner(&rt.state).unwrap()).unwrap();
    assert!(review.enabled.is_none(), "a retry is still actionable");
}

fn progress(w: &mut Window, expected: Frame, words: &str) {
    until(&mut w.rt, words, |rt| {
        frame(&rt.state, expected) && element(rt, |e| e.label.as_deref() == Some(words)).is_some()
    });
    let close = control(&mut w.rt, "budget-shared-back");
    assert_eq!(close.label.as_deref(), Some("Close"));
    assert!(
        element(&w.rt, |e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("budget-shared-action-"))
        })
        .is_none(),
        "Close was not the only footer action"
    );
    no_retry(&w.rt);
}

pub(super) fn wait_published(w: &mut Window, sends: usize) {
    until(&mut w.rt, "the exact published record", |rt| {
        frame(&rt.state, Frame::Published)
    });
    assert_eq!(
        published(&w.rt.state, owner(&w.rt.state).unwrap())
            .unwrap()
            .key,
        w.samples.key
    );
    assert_eq!(calls(w, PUBLISH).len(), sends);
    w.check_prompt();
}

pub(super) fn assert_identical_resend(w: &Window) {
    let transcript = w.service.calls();
    let sends = calls(w, PUBLISH);
    assert_eq!(sends.len(), 2);
    assert!(
        transcript[sends[0]].bytes == transcript[sends[1]].bytes,
        "the retry changed the routed request bytes"
    );
    w.check_prompt();
}

// Harvest the real transport callbacks without running the owner's poll, so
// both can be queued in a known order before the next drain.
pub(super) fn collect_answers(rt: &mut Runtime<App>, count: usize) {
    rt.update(|s, _| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while s.data.settings_reads.shared_answers.len() < count {
            s.live
                .as_ref()
                .unwrap()
                .take(&mut s.data, &mut s.chat_files);
            assert!(
                Instant::now() < deadline,
                "the transport did not deliver answer {count}"
            );
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(s.data.settings_reads.shared_answers.len(), count);
    });
}

#[test]
fn shared_budget_retry_proof_and_predecessor_in_one_drain_never_resend() {
    for proof_first in [false, true] {
        let (mut w, observe) = lose_first(Window::new(CheckOutcome::Approved));
        let retry = retry_button(&mut w);
        Input::Keyboard.press(&mut w.rt, &retry);
        let predecessor = wait_call(&mut w, STATUS, 5);
        progress(&mut w, Frame::RetryChecking, "Checking the shared budget…");
        let mut replies = [
            (predecessor, w.samples.status.clone(), ReplyTurn::Handoff),
            (observe, w.samples.proof(), ReplyTurn::Proof),
        ];
        if proof_first {
            replies.reverse();
        }
        let order = replies.each_ref().map(|(_, _, turn)| *turn);
        for (i, (at, body, _)) in replies.into_iter().enumerate() {
            w.service.reply(at, Reply::Body(body));
            collect_answers(&mut w.rt, i + 1);
        }
        assert!(
            w.rt.state
                .data
                .settings_reads
                .shared_answers
                .iter()
                .map(|answer| answer.turn)
                .eq(order)
        );
        w.rt.frame(0.);
        wait_published(&mut w, 1);
    }
}

#[test]
fn shared_budget_retry_predecessor_in_an_earlier_drain_sends_identical_bytes_once() {
    let (mut w, observe) = lose_first(Window::new(CheckOutcome::Approved));
    let retry = retry_button(&mut w);
    Input::Pointer.press(&mut w.rt, &retry);
    let predecessor = wait_call(&mut w, STATUS, 5);
    progress(&mut w, Frame::RetryChecking, "Checking the shared budget…");
    assert_eq!(calls(&w, PUBLISH).len(), 1);

    w.service
        .reply(predecessor, Reply::Body(w.samples.status.clone()));
    wait_call(&mut w, PUBLISH, 2);
    progress(&mut w, Frame::Saving, "Saving the shared budget…");
    assert_identical_resend(&w);

    w.service.reply(observe, Reply::Body(w.samples.proof()));
    wait_published(&mut w, 2);
}

#[test]
fn shared_budget_retry_repeated_activation_is_retired_when_cancelled_read_finishes() {
    use super::super::super::{Action, Activation};

    let (mut w, observe) = lose_first(Window::new(CheckOutcome::Approved));
    let retry = retry_button(&mut w);
    let own = owner(&w.rt.state).unwrap();
    let retired = view(&w.rt.state, own).unwrap().enabled.unwrap().1;
    assistive_retry(&mut w, &retry);
    let checking = wait_call(&mut w, STATUS, 5);
    progress(&mut w, Frame::RetryChecking, "Checking the shared budget…");
    w.rt.update(|s, _| super::super::super::window_unsettled(s, own.window));
    until(
        &mut w.rt,
        "the cancelled retry with its read still outstanding",
        |rt| frame(&rt.state, Frame::Unknown),
    );
    no_retry(&w.rt);

    w.service
        .reply(checking, Reply::Body(w.samples.status.clone()));
    collect_answers(&mut w.rt, 1);
    assert!(
        !w.rt
            .accessibility_action(&retry, accesskit::Action::Click, None)
    );
    // The control is gone. Also exercise a repeat already queued with that
    // control's identity when the read answer and the input meet in one poll.
    w.rt.update(|s, _| {
        let now = crate::gate::now(s);
        let active = s
            .data
            .approval_keys
            .shared_reviews
            .active
            .get_mut(&own.opening)
            .unwrap();
        assert!(active.activation.is_none());
        active.activation = Some(Activation {
            instance: retired,
            action: Action::Retry,
            press: alfonso_core::gate::Press::Assistive,
            now,
        });
    });
    w.rt.frame(0.);
    let fresh = retry_button(&mut w);
    assert_ne!(fresh, retry);
    assert_eq!(
        calls(&w, STATUS).len(),
        5,
        "an old activation started another read"
    );
    assert_eq!(calls(&w, PUBLISH).len(), 1);

    assistive_retry(&mut w, &fresh);
    let explicit = wait_call(&mut w, STATUS, 6);
    w.service
        .reply(explicit, Reply::Body(w.samples.status.clone()));
    wait_call(&mut w, PUBLISH, 2);
    assert_identical_resend(&w);
    w.service.reply(observe, Reply::Body(w.samples.proof()));
    wait_published(&mut w, 2);
}

/// The page for a copy Subconscious doesn't recognise hides the review while
/// Try again waits for its read of the hub, and leaves before that read
/// answers. The review no longer says it is checking, and the answer publishes
/// nothing. It brings Try again back, and that press's own read publishes once.
#[test]
fn shared_budget_retry_the_page_dropped_never_publishes_and_a_fresh_one_does_once() {
    use alfonso_core::wire::{Link, recognition::Recovery};
    let (mut w, observe) = lose_first(Window::new(CheckOutcome::Approved));
    let retry = retry_button(&mut w);
    Input::Keyboard.press(&mut w.rt, &retry);
    let dropped = wait_call(&mut w, STATUS, 5);
    progress(&mut w, Frame::RetryChecking, "Checking the shared budget…");
    let link = w.rt.state.data.link.clone();
    w.rt.update(|s, _| *s.data.link = Link::Recovery(Recovery::Installed));
    w.rt.frame(0.);
    assert!(rect_of(&w.rt, crate::module_health::recovery::RECOVERY).is_some());
    w.rt.update(move |s, _| *s.data.link = link);
    until(&mut w.rt, "the review without its retry", |rt| {
        frame(&rt.state, Frame::Unknown)
    });

    w.service
        .reply(dropped, Reply::Body(w.samples.status.clone()));
    collect_answers(&mut w.rt, 1);
    // A publication reaches the service on the connection's own thread.
    let given = Instant::now() + Duration::from_millis(300);
    while Instant::now() < given && calls(&w, PUBLISH).len() == 1 {
        w.rt.frame(0.);
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(calls(&w, PUBLISH).len(), 1, "the dropped press published");
    let fresh = retry_button(&mut w);
    Input::Keyboard.press(&mut w.rt, &fresh);
    let own = wait_call(&mut w, STATUS, 6);
    assert_eq!(calls(&w, PUBLISH).len(), 1);
    w.service.reply(own, Reply::Body(w.samples.status.clone()));
    wait_call(&mut w, PUBLISH, 2);
    assert_identical_resend(&w);
    w.service.reply(observe, Reply::Body(w.samples.proof()));
    wait_published(&mut w, 2);
}

#[test]
fn shared_budget_retry_has_no_action_during_registration_read_and_needs_a_fresh_press() {
    let (mut w, observe) = lose_first(Window::new(CheckOutcome::Approved));
    let old = retry_button(&mut w);
    let mut registration = None;
    w.rt.update(|s, _| registration = Some(begin_registration_read(&mut s.data)));
    w.rt.frame(0.);
    no_retry(&w.rt);
    assert!(
        !w.rt
            .accessibility_action(&old, accesskit::Action::Click, None)
    );
    let fingerprint = w.fingerprint.clone();
    w.rt.update(|s, _| finish_registration_read(&mut s.data, &registration.unwrap(), fingerprint));
    let fresh = retry_button(&mut w);
    assert_ne!(fresh, old);
    assert_eq!(
        calls(&w, STATUS).len(),
        4,
        "the retired action started a retry read"
    );
    assert_eq!(calls(&w, PUBLISH).len(), 1);

    assistive_retry(&mut w, &fresh);
    let retry = wait_call(&mut w, STATUS, 5);
    w.service
        .reply(retry, Reply::Body(w.samples.status.clone()));
    wait_call(&mut w, PUBLISH, 2);
    assert_identical_resend(&w);
    w.service.reply(observe, Reply::Body(w.samples.proof()));
    wait_published(&mut w, 2);
}

#[test]
fn shared_budget_retry_registration_replaced_and_restored_in_one_drain_revokes_resend() {
    let (mut w, observe) = lose_first(Window::new(CheckOutcome::Approved));
    let retry = retry_button(&mut w);
    assistive_retry(&mut w, &retry);
    let predecessor = wait_call(&mut w, STATUS, 5);
    progress(&mut w, Frame::RetryChecking, "Checking the shared budget…");

    let fingerprint = w.fingerprint.clone();
    w.rt.state
        .live
        .as_ref()
        .unwrap()
        .queue_for_test(move |data| {
            let newer = begin_registration_read(data);
            finish_registration_read(data, &newer, "11".repeat(32));
            let restored = begin_registration_read(data);
            finish_registration_read(data, &restored, fingerprint);
        });
    w.service
        .reply(predecessor, Reply::Body(w.samples.status.clone()));
    collect_answers(&mut w.rt, 1);
    w.rt.frame(0.);
    until(
        &mut w.rt,
        "the unconfirmed result without retry permission",
        |rt| frame(&rt.state, Frame::Unknown),
    );
    no_retry(&w.rt);
    assert_eq!(calls(&w, PUBLISH).len(), 1);

    // Losing the ability to resend does not invalidate evidence of the original send.
    w.service.reply(observe, Reply::Body(w.samples.proof()));
    wait_published(&mut w, 1);
}

#[test]
fn shared_budget_retry_does_not_replace_a_newer_hub_record() {
    let (mut w, observe) = lose_first(Window::new(CheckOutcome::Approved));
    let retry = retry_button(&mut w);
    assistive_retry(&mut w, &retry);
    let checking = wait_call(&mut w, STATUS, 5);
    progress(&mut w, Frame::RetryChecking, "Checking the shared budget…");

    let mut newer = w.samples.proof();
    newer["subjects"][0]["record_id"] = json!("cccccccccccccccccccccccccccccccc");
    newer["subjects"][0]["record_digest"] = json!("c".repeat(64));
    newer["subjects"][0]["generation"] = json!(3);
    w.service.reply(observe, Reply::Body(newer.clone()));
    collect_answers(&mut w.rt, 1);
    w.service.reply(checking, Reply::Body(newer));
    collect_answers(&mut w.rt, 2);
    w.rt.frame(0.);
    until(
        &mut w.rt,
        "the unconfirmed result after a newer publication",
        |rt| frame(&rt.state, Frame::Unknown),
    );
    no_retry(&w.rt);
    assert_eq!(calls(&w, PUBLISH).len(), 1);
    w.check_prompt();
}
