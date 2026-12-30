use super::*;
use crate::clock::Zone;
use serde_json::Value;

const CASES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/desktop-device-removal-v1/desktop-device-removal-v1.json"
));
const ID: &str = "00000000000000000000000000000001";
const TARGET: &str = "8a83665f3798727f14f92ad0e6c99fda";
const NOW_MS: i64 = 1_798_123_800_000;
const LINK: u64 = 5;

fn saved() -> Saved {
    Saved {
        id: ID.into(),
        target_fingerprint: TARGET.into(),
        kind: Kind::Computer,
        name: "Anna’s laptop".into(),
        check_id: Some("inventory".into()),
        ended: false,
    }
}

fn fixture(name: &str) -> Value {
    let suite: Value = serde_json::from_str(CASES).unwrap();
    suite["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap()
        .clone()
}

fn recorded(name: &str) -> Result<Reply, Failure> {
    let case = fixture(name);
    if let Some(reply) = case.get("reply") {
        wire::decode(&serde_json::to_vec(reply).unwrap())
    } else {
        wire::decode(&serde_json::to_vec(&serde_json::json!({"error":case["error"]})).unwrap())
    }
}

fn restored() -> Flow {
    let mut flow = Flow::restore(saved()).unwrap();
    flow.connection(Some(LINK));
    flow
}

fn read(flow: &mut Flow, now: Instant, name: &str) -> Applied {
    let token = flow.read(true, true, now).unwrap().ticket;
    flow.apply(token, recorded(name), now, NOW_MS)
}

#[test]
fn a_changed_review_or_connection_does_not_send_the_drawn_yes() {
    let time = Instant::now();
    let mut flow = restored();
    read(&mut flow, time, "review_single_entry");
    let drawn = flow.confirm_drawn(true, NOW_MS).unwrap();
    read(&mut flow, time + DIALOG_READ, "review_paired_with_links");
    assert!(flow.confirm(&drawn, true, NOW_MS).is_none());
    assert!(flow.review_changed);
    let after = flow.confirm_drawn(true, NOW_MS).unwrap();
    let first = flow.confirm(&after, true, NOW_MS).unwrap();
    assert_eq!(
        first.call,
        Call::Confirm {
            id: ID.into(),
            review: after.review.value.clone()
        }
    );
    assert!(flow.confirm(&after, true, NOW_MS).is_none());
    flow.connection(Some(LINK + 1));
    assert!(flow.confirm(&after, true, NOW_MS).is_none());
    assert!(
        !flow
            .apply(first.ticket, recorded("confirming"), time, NOW_MS)
            .reread_devices
    );
    assert!(flow.confirm_drawn(true, NOW_MS).is_none());
    read(&mut flow, time, "review_paired_with_links");
    let current = flow.confirm_drawn(true, NOW_MS).unwrap();
    assert_eq!(current.epoch, LINK + 1);
    assert_ne!(after, current);
}

#[test]
fn losing_start_keeps_the_exact_retry_while_losing_confirm_or_cancel_only_reads() {
    let time = Instant::now();
    let mut flow = Flow::starting(saved(), Method::GitHub).unwrap();
    flow.connection(Some(LINK));
    let first = flow.start(LINK, true).unwrap();
    flow.apply(first.ticket, Err(Failure::Unanswered), time, NOW_MS);
    assert_eq!(flow.step, Step::StartUnanswered);
    assert!(flow.read(true, true, time + ROW_READ).is_none());
    let retry = flow.start(LINK, true).unwrap();
    assert_eq!(first.call, retry.call);
    let opened = flow.apply(
        retry.ticket,
        recorded("browser_waiting_with_url"),
        time,
        NOW_MS,
    );
    assert!(opened.browser.is_some());
    let now = time + DIALOG_READ;
    assert!(
        read(&mut flow, now, "browser_waiting_with_url")
            .browser
            .is_none()
    );
    let now = now + DIALOG_READ;
    read(&mut flow, now, "review_single_entry");
    let drawn = flow.confirm_drawn(true, NOW_MS).unwrap();
    let confirm = flow.confirm(&drawn, true, NOW_MS).unwrap();
    flow.apply(confirm.ticket, Err(Failure::Unanswered), now, NOW_MS);
    assert!(flow.confirm(&drawn, true, NOW_MS).is_none());
    assert!(flow.cancel_drawn().is_none());
    let status = flow.read(true, true, now).unwrap();
    assert_eq!(status.call, Call::State { id: ID.into() });
    flow.apply(status.ticket, recorded("confirming"), now, NOW_MS);
    assert!(flow.cancel_drawn().is_none());

    let mut flow = restored();
    read(&mut flow, now, "browser_waiting_without_url");
    let drawn = flow.cancel_drawn().unwrap();
    let cancel = flow.cancel(&drawn).unwrap();
    flow.apply(cancel.ticket, Err(Failure::Unanswered), now, NOW_MS);
    assert!(flow.cancel(&drawn).is_none());
    let status = flow.read(true, true, now).unwrap();
    assert_eq!(status.call, Call::State { id: ID.into() });
    flow.apply(status.ticket, recorded("cancelled"), now, NOW_MS);
    assert!(!flow.keep());
    assert!(words::page(&flow, Zone::Utc).is_none());
}

#[test]
fn restarting_reads_every_unfinished_state_without_opening_a_browser_or_sending_a_write() {
    let now = Instant::now();
    for name in [
        "starting",
        "browser_waiting_with_url",
        "browser_code_saved",
        "review_without_challenge",
        "review_single_entry",
        "confirming",
        "removing",
        "removing_update_required",
    ] {
        let mut flow = restored();
        assert!(flow.confirm_drawn(true, NOW_MS).is_none());
        assert!(flow.cancel_drawn().is_none());
        assert!(flow.start(LINK, true).is_none());
        assert!(flow.read(false, true, now).is_none());
        let parsed = flow.read(true, true, now).unwrap();
        assert_eq!(parsed.call, Call::State { id: ID.into() });
        let applied = flow.apply(parsed.ticket, recorded(name), now, NOW_MS);
        assert!(applied.browser.is_none(), "{name}");
        assert!(flow.unfinished(), "{name}");
        assert_eq!(
            flow.next_read(true, false, now),
            Some(now + ROW_READ),
            "{name}"
        );
        assert_eq!(
            flow.next_read(true, true, now),
            Some(now + DIALOG_READ),
            "{name}"
        );
        let saved = serde_json::to_value(&flow.saved).unwrap();
        assert_eq!(saved.as_object().unwrap().len(), 6);
        assert!(!saved.to_string().contains("blue tree"));
        assert!(Flow::restore(serde_json::from_value(saved).unwrap()).is_some());
    }
    let mut flow = restored();
    read(&mut flow, now, "unknown_state");
    assert!(!flow.keep());
    assert!(
        words::page(&flow, Zone::Utc)
            .unwrap()
            .title
            .starts_with("It isn’t known")
    );
}

#[test]
fn activity_remains_readable_and_cancellable_after_the_capability_disappears() {
    let now = Instant::now();
    let mut flow = restored();
    read(&mut flow, now, "review_single_entry");
    assert!(flow.confirm_drawn(true, NOW_MS).is_some());
    assert!(flow.confirm_drawn(false, NOW_MS).is_none());
    read(&mut flow, now + DIALOG_READ, "review_single_entry");
    let drawn = flow.cancel_drawn().unwrap();
    assert_eq!(
        flow.cancel(&drawn).unwrap().call,
        Call::Cancel { id: ID.into() }
    );
}

#[test]
fn removal_in_progress_follows_the_existing_id_instead_of_starting_again() {
    let now = Instant::now();
    let mut saved = saved();
    saved.id = "20000000000000000000000000000002".into();
    let mut flow = Flow::starting(saved, Method::Email).unwrap();
    flow.connection(Some(LINK));
    let sent = flow.start(LINK, true).unwrap();
    let applied = flow.apply(sent.ticket, recorded("removal_in_progress"), now, NOW_MS);
    assert!(applied.browser.is_none());
    assert_eq!(flow.saved.id, ID);
    assert_eq!(
        flow.read(true, true, now).unwrap().call,
        Call::State { id: ID.into() }
    );
    assert!(flow.start(LINK, true).is_none());
}

#[test]
fn entry_end_never_says_the_computer_left_the_account() {
    let now = Instant::now();
    let mut flow = restored();
    let mut entry = fixture("review_single_entry")["reply"].clone();
    entry["state"] = "removed".into();
    entry["removal_id"] = "01ARZ3NDEKTSV4RRFFQ69G5FAV".into();
    let ticket = flow.read(true, true, now).unwrap().ticket;
    let got = flow.apply(
        ticket,
        wire::decode(&serde_json::to_vec(&entry).unwrap()),
        now,
        NOW_MS,
    );
    assert!(got.reread_devices);
    assert!(flow.saved.ended);
    assert!(flow.next_read(true, true, now + ROW_READ).is_none());
    let page = words::page(&flow, Zone::Utc).unwrap();
    assert_eq!(page.title, "Anna’s laptop’s connection was removed");
    assert_eq!(
        page.lines[0],
        words::Line::Text(
            "Its other entry may still be in your account. Check with `ck account` on a computer."
                .into()
        )
    );
}

#[test]
fn expired_after_a_review_or_restart_never_says_no_one_signed_in() {
    let now = Instant::now();
    for (preceding, sentence) in [
        (
            Some("browser_waiting_with_url"),
            "Nobody signed in in time.",
        ),
        (Some("review_single_entry"), "Nobody confirmed it in time."),
        (None, "Nobody confirmed it in time."),
    ] {
        let mut flow = restored();
        if let Some(preceding) = preceding {
            read(&mut flow, now, preceding);
        }
        read(&mut flow, now + DIALOG_READ, "expired");
        assert_eq!(
            words::page(&flow, Zone::Utc).unwrap().lines,
            [words::Line::Text(sentence.into())]
        );
    }
}

#[test]
fn refused_ends_dont_treat_target_absence_or_a_retry_time_as_removal() {
    let now = Instant::now();
    for (reason, sentence, can_retry) in [
        (
            "refused_restart_required",
            "Your account wants a new sign-in for this.",
            true,
        ),
        (
            "refused_target_changed",
            "Something changed about it on your account meanwhile.",
            true,
        ),
        (
            "refused_account_changed",
            "This computer is in another account now.",
            false,
        ),
        (
            "refused_service_refused",
            "Your account refused this.",
            false,
        ),
    ] {
        let mut flow = restored();
        read(&mut flow, now, reason);
        let page = words::page(&flow, Zone::Utc).unwrap();
        assert_eq!(page.title, "Anna’s laptop wasn’t removed");
        assert_eq!(page.lines, [words::Line::Text(sentence.into())]);
        assert_eq!(page.actions.contains(&words::Action::StartAgain), can_retry);
    }
    let mut flow = restored();
    read(&mut flow, now, "refused_rate_limited_wait_over");
    assert_eq!(flow.retry_at_ms, Some(NOW_MS));
    assert!(
        matches!(words::page(&flow, Zone::Utc).unwrap().lines.as_slice(), [words::Line::Text(text)] if text.starts_with("There were too many tries. You can try again at "))
    );

    let mut flow = restored();
    read(&mut flow, now, "unconfirmed_target_absent");
    let page = words::page(&flow, Zone::Utc).unwrap();
    assert_eq!(
        page.title,
        "It isn’t known whether Anna’s laptop was removed"
    );
    assert!(!page.lines.contains(&words::Line::Keys));
}
