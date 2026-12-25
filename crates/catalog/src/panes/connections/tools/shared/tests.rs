use super::*;
use crate::panes::connections::tools::target::{Source, VaultIdentity};
use crate::panes::connections::tools::tests::{LATER, tool};
use crate::wire::connections::tools::{HeldReason, Label, LabelSource, Status};

fn target(account: &str) -> Target {
    Target {
        package: "@demo/demo-service".into(),
        source: Source::Catalog("2.3.0".into()),
        connection_id: "conn-1".into(),
        url: None,
        credential: Some("vault-row-1".into()),
        account: Some(account.into()),
        identity: VaultIdentity {
            name: Some("Demo".into()),
            account: Some(account.into()),
        },
    }
}

fn held(name: &str) -> Tool {
    tool(name, Status::Held, Some(HeldReason::NewTool))
}

fn active(name: &str) -> Tool {
    tool(name, Status::Active, None)
}

fn listed(tools: Vec<Tool>) -> List {
    List {
        tools,
        skipped: 0,
        listing: crate::wire::connections::tools::Listing::Listed,
    }
}

/// The demo server's two tools: `remove`, held for approval, and `search`,
/// on.
fn sample() -> List {
    listed(vec![held("remove"), active("search")])
}

/// Reads a fresh overview naming `digest`, then answers the one list read
/// it brings for `target` with `list`.
fn revalidate(shared: &mut Shared, digest: &str, target: &Target, list: List) {
    let sent = shared.overview_sent();
    shared.overview_answered(sent, Some(digest));
    answer_reads(shared, target, list);
}

/// Answers the one list read wanted now, of `target`, with `list`.
fn answer_reads(shared: &mut Shared, target: &Target, list: List) {
    let reads = shared.reads();
    assert_eq!(reads.len(), 1, "one list read");
    assert_eq!(reads[0].0, *target);
    assert!(shared.list_answered(target, reads[0].1, Ok(list)));
}

/// `target` shown in one window, with its first list answered.
fn ready(target: &Target, list: List) -> Shared {
    let mut shared = Shared::default();
    shared.demand(std::slice::from_ref(target));
    revalidate(&mut shared, "d1", target, list);
    shared
}

/// A window showing `target`.
fn window(target: &Target) -> Local {
    let mut local = Local::default();
    local.show(Some(target));
    local
}

fn live(shared: &Shared, target: &Target, tool: &str) -> bool {
    shared.view(target).is_some_and(|view| view.live(tool))
}

fn press(shared: &Shared, local: &Local, target: &Target, row: &Tool, action: Action) -> Press {
    shared.view(target).unwrap().press(row, action, local)
}

/// The change `action` on `row` as pressed now, if the press counts.
fn pressed(
    shared: &Shared,
    local: &Local,
    target: &Target,
    row: &Tool,
    action: Action,
) -> Option<Write> {
    shared.check(&press(shared, local, target, row, action), local)
}

// ---- Reads and freshness

#[test]
fn control_identity_tracks_each_uninterrupted_row_not_the_last_list_or_its_order() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let local = window(&t);
    let key = |shared: &Shared, name: &str| shared.view(&t).unwrap().controls_key(&local, name);
    let first = key(&shared, "search");
    let second = key(&shared, "remove");
    assert_ne!(first, second);
    let mut swapped = sample();
    swapped.tools.reverse();
    revalidate(&mut shared, "d2", &t, swapped);
    assert_eq!(key(&shared, "search"), first);
    assert_eq!(key(&shared, "remove"), second);
    revalidate(&mut shared, "d3", &t, listed(vec![held("remove")]));
    revalidate(&mut shared, "d4", &t, sample());
    assert_ne!(key(&shared, "search"), first);
    assert_eq!(key(&shared, "remove"), second);
}

#[test]
fn a_late_overview_failure_from_before_reconnect_cannot_disable_the_new_list() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let old = shared.overview_sent();
    shared.watch_ended();
    shared.watch_opened();
    revalidate(&mut shared, "d2", &t, sample());
    assert!(live(&shared, &t, "search"));
    assert!(
        !shared.overview_answered(old, None),
        "a retired read changed the current tool list"
    );
    assert!(live(&shared, &t, "search"));
    assert!(shared.reads().is_empty());
}

#[test]
fn an_overview_failure_retires_an_open_review_before_the_same_digest_returns() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let mut local = window(&t);
    assert!(local.review(&shared, &t, &held("remove")));
    let sent = shared.overview_sent();
    shared.overview_answered(sent, None);
    assert!(!live(&shared, &t, "remove"));
    local.keep(&shared);
    assert!(
        local.draft().is_none(),
        "a failed refresh kept the old review open"
    );
    revalidate(&mut shared, "d1", &t, sample());
    assert!(pressed(&shared, &local, &t, &held("remove"), Action::Approve).is_none());
    assert!(local.review(&shared, &t, &held("remove")));
    assert!(pressed(&shared, &local, &t, &held("remove"), Action::Approve).is_some());
}

#[test]
fn two_windows_opening_the_same_review_once_cannot_exchange_their_presses() {
    let t = target("example");
    let shared = ready(&t, sample());
    let mut first = window(&t);
    let mut second = window(&t);
    let row = held("remove");
    assert!(first.review(&shared, &t, &row));
    assert!(second.review(&shared, &t, &row));
    let drawn = press(&shared, &first, &t, &row, Action::Approve);
    assert!(shared.check(&drawn, &first).is_some());
    assert!(
        shared.check(&drawn, &second).is_none(),
        "same counters in two windows do not identify a press"
    );
}

#[test]
fn a_stale_label_save_does_not_replace_a_new_server_label_at_the_same_revision() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let mut local = window(&t);
    assert!(local.edit_label(&shared, &t, &active("search")));
    assert!(local.choose(Choice::Read));
    let mut revised = active("search");
    revised.label = Label::Destructive;
    revalidate(&mut shared, "d2", &t, listed(vec![revised.clone()]));
    local.keep(&shared);
    assert!(
        local.draft().is_none(),
        "the editor kept the old choice after the underlying label changed"
    );
    assert!(pressed(&shared, &local, &t, &revised, Action::Label(Choice::Read)).is_none());
    assert!(local.edit_label(&shared, &t, &revised));
    assert_eq!(
        local.draft().unwrap().kind,
        DraftKind::Label(Some(Choice::Destructive))
    );
}

#[test]
fn another_window_changing_one_tool_retires_only_that_review_even_before_redraw() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let row = held("remove");
    let mut first = window(&t);
    let mut second = window(&t);
    let mut other = window(&t);
    assert!(first.review(&shared, &t, &row));
    assert!(second.review(&shared, &t, &row));
    assert!(other.edit_label(&shared, &t, &active("search")));
    let write = pressed(&shared, &first, &t, &row, Action::Approve).unwrap();
    let sent = shared.send(&write).unwrap();
    assert!(shared.settled(sent, Ok(())));
    answer_reads(&mut shared, &t, sample());
    assert!(live(&shared, &t, "remove"));
    assert!(
        second.keep(&shared),
        "the other window's earlier review survived a write"
    );
    assert!(!other.keep(&shared), "an unrelated tool lost its draft");
    assert!(other.draft().is_some());
    assert!(second.review(&shared, &t, &row));
    assert!(pressed(&shared, &second, &t, &row, Action::Approve).is_some());
}

#[test]
fn a_failed_refresh_and_recovery_between_draws_cannot_reopen_the_previous_review() {
    for overview_failed in [true, false] {
        let t = target("example");
        let mut shared = ready(&t, sample());
        let mut local = window(&t);
        let row = held("remove");
        assert!(local.review(&shared, &t, &row));
        assert!(pressed(&shared, &local, &t, &row, Action::Approve).is_some());
        let sent = shared.overview_sent();
        if overview_failed {
            assert!(shared.overview_answered(sent, None));
        } else {
            assert!(shared.overview_answered(sent, Some("d2")));
            let [(target, sent)]: [_; 1] = shared.reads().try_into().unwrap();
            assert!(shared.list_answered(&target, sent, Err(Unread)));
        }
        // The window hasn't drawn the failure. Both responses arrived
        // during one poll, before the next check of the open editor.
        revalidate(&mut shared, "d3", &t, sample());
        assert!(live(&shared, &t, "remove"));
        assert!(
            pressed(&shared, &local, &t, &row, Action::Approve).is_none(),
            "the prior review came back after a failed refresh"
        );
        assert!(local.keep(&shared));
        assert!(local.review(&shared, &t, &row));
        assert!(pressed(&shared, &local, &t, &row, Action::Approve).is_some());
    }
}

#[test]
fn a_draft_whose_tool_changed_is_not_restored_by_a_list_showing_it_as_before() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let mut local = window(&t);
    assert!(local.review(&shared, &t, &held("remove")));
    let mut resourced = held("remove");
    resourced.label_source = LabelSource::You;
    // Both lists answer before the window looks again.
    revalidate(
        &mut shared,
        "d2",
        &t,
        listed(vec![resourced, active("search")]),
    );
    revalidate(&mut shared, "d3", &t, sample());
    assert!(
        pressed(&shared, &local, &t, &held("remove"), Action::Approve).is_none(),
        "the review was opened on facts that changed since"
    );
    assert!(local.keep(&shared));
    assert!(local.review(&shared, &t, &held("remove")));
    assert!(pressed(&shared, &local, &t, &held("remove"), Action::Approve).is_some());
}

#[test]
fn a_shown_target_reads_once_a_fresh_overview_answered_and_then_enables_controls() {
    let t = target("example");
    let mut shared = Shared::default();
    assert!(
        shared.demand(&[t.clone(), t.clone()]),
        "two windows, one target"
    );
    assert!(shared.reads().is_empty(), "no list before a fresh overview");
    assert!(shared.wants_overview());
    let sent = shared.overview_sent();
    assert!(!shared.wants_overview(), "one overview asked for");
    assert!(shared.overview_answered(sent, Some("d1")));
    let reads = shared.reads();
    assert_eq!(reads.len(), 1, "one read for both windows");
    assert!(shared.reads().is_empty(), "never two at once");
    let view = shared.view(&t).unwrap();
    assert_eq!((view.list(), view.problem()), (None, None));
    assert!(!view.live("search"));
    assert!(shared.list_answered(&t, reads[0].1, Ok(sample())));
    assert_eq!(shared.view(&t).unwrap().list(), Some(&sample()));
    assert!(live(&shared, &t, "search"));
    assert!(shared.reads().is_empty());
}

#[test]
fn a_frame_repeating_the_digest_asks_for_no_tool_list_and_keeps_controls() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let before = shared.clone();
    assert!(!shared.frame("d1"));
    // The overview read again for its counts names the same digest.
    let sent = shared.overview_sent();
    assert!(!shared.overview_answered(sent, Some("d1")));
    assert!(shared.reads().is_empty());
    assert!(!shared.wants_overview());
    assert!(live(&shared, &t, "search"));
    assert_eq!(
        shared.view(&t).unwrap().list(),
        before.view(&t).unwrap().list()
    );
}

#[test]
fn a_changed_digest_waits_for_an_overview_sent_after_it_and_then_a_list() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    // An overview read for the counts is on its way when the frame comes.
    let in_flight = shared.overview_sent();
    assert!(shared.frame("d2"));
    assert!(!live(&shared, &t, "search"), "disabled at once");
    assert!(
        shared.reads().is_empty(),
        "no read on what may be the old target"
    );
    // Its answer names the new digest, but was read before the frame.
    assert!(!shared.overview_answered(in_flight, Some("d2")));
    assert!(shared.reads().is_empty());
    assert!(!live(&shared, &t, "search"));
    assert!(shared.wants_overview());
    let fresh = shared.overview_sent();
    assert!(!shared.wants_overview());
    assert!(shared.overview_answered(fresh, Some("d2")));
    assert!(!live(&shared, &t, "search"), "not before the list answers");
    answer_reads(&mut shared, &t, sample());
    assert!(live(&shared, &t, "search"));
}

#[test]
fn a_list_sent_before_a_barrier_shows_but_enables_nothing() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    // A fresh overview naming another digest, with no frame, needs a list.
    let sent = shared.overview_sent();
    assert!(shared.overview_answered(sent, Some("d2")));
    assert!(!live(&shared, &t, "search"));
    let reads = shared.reads();
    assert!(shared.frame("d3"));
    let newer = listed(vec![active("search")]);
    assert!(shared.list_answered(&t, reads[0].1, Ok(newer.clone())));
    assert_eq!(shared.view(&t).unwrap().list(), Some(&newer));
    assert!(!live(&shared, &t, "search"));
    revalidate(&mut shared, "d3", &t, newer);
    assert!(live(&shared, &t, "search"));
}

#[test]
fn a_failed_or_delayed_resolving_read_leaves_controls_disabled() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    assert!(shared.frame("d2"));
    let sent = shared.overview_sent();
    // Delayed: nothing goes and nothing enables meanwhile.
    assert!(shared.reads().is_empty());
    assert!(!live(&shared, &t, "search"));
    // Failed: still nothing, and no read is asked for again here, so a
    // failing overview can't loop.
    shared.overview_answered(sent, None);
    assert!(shared.reads().is_empty());
    assert!(!shared.wants_overview());
    assert!(!live(&shared, &t, "search"));
    // The overview's own retry answers; then the list fails.
    let retry = shared.overview_sent();
    assert!(shared.overview_answered(retry, Some("d2")));
    let reads = shared.reads();
    assert!(shared.list_answered(&t, reads[0].1, Err(Unread)));
    assert!(!live(&shared, &t, "search"));
}

#[test]
fn a_failed_overview_disables_controls_until_one_answers_and_a_list_after_it() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let sent = shared.overview_sent();
    assert!(shared.overview_answered(sent, None));
    assert!(!live(&shared, &t, "search"));
    assert!(!shared.wants_overview());
    assert!(shared.reads().is_empty());
    revalidate(&mut shared, "d1", &t, sample());
    assert!(live(&shared, &t, "search"));
}

#[test]
fn the_watch_ending_disables_controls_at_once_and_nothing_read_meanwhile_counts() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    assert!(shared.watch_ended());
    assert!(!live(&shared, &t, "search"));
    assert!(!shared.wants_overview(), "nothing to read until it opens");
    let sent = shared.overview_sent();
    assert!(!shared.overview_answered(sent, Some("d1")));
    assert!(shared.reads().is_empty());
    assert!(!live(&shared, &t, "search"));
}

#[test]
fn the_watch_opening_again_makes_one_round_of_reads_however_often_reported() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    shared.watch_ended();
    assert!(shared.watch_opened());
    assert!(!shared.watch_opened(), "reported again: nothing more");
    // Ended and opened again before the round went: still one round.
    shared.watch_ended();
    assert!(shared.watch_opened());
    assert!(shared.wants_overview());
    let sent = shared.overview_sent();
    assert!(!shared.wants_overview());
    // The digest is unchanged and no frame came: the list is read anyway.
    assert!(shared.overview_answered(sent, Some("d1")));
    assert!(!live(&shared, &t, "search"));
    answer_reads(&mut shared, &t, sample());
    assert!(live(&shared, &t, "search"));
    assert!(shared.reads().is_empty());
    assert!(!shared.wants_overview());
}

#[test]
fn a_watch_reported_open_without_ending_reads_nothing() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    assert!(!shared.watch_opened());
    assert!(!shared.wants_overview());
    assert!(shared.reads().is_empty());
    assert!(live(&shared, &t, "search"));
}

#[test]
fn a_target_no_window_shows_is_never_read_again() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    assert!(shared.demand(&[]));
    shared.watch_ended();
    shared.watch_opened();
    assert!(!shared.wants_overview());
    let sent = shared.overview_sent();
    shared.overview_answered(sent, Some("d2"));
    assert!(shared.reads().is_empty());
    assert!(shared.view(&t).is_none());
}

#[test]
fn coming_back_after_the_watch_stopped_needs_a_new_overview_and_list() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    // The page goes out of sight, which ends the watch.
    shared.demand(&[]);
    shared.watch_ended();
    // It comes back with the overview held from before.
    shared.demand(std::slice::from_ref(&t));
    let view = shared.view(&t).unwrap();
    assert_eq!(view.list(), None, "its rows were dropped");
    assert!(!view.live("search"));
    assert!(shared.reads().is_empty());
    shared.watch_opened();
    assert!(shared.wants_overview());
    revalidate(&mut shared, "d1", &t, sample());
    assert!(live(&shared, &t, "search"));
}

#[test]
fn a_new_target_drops_the_old_rows_and_every_late_answer_for_them() {
    let old = target("example");
    let new = target("someone-else");
    let mut shared = ready(&old, sample());
    let sent = shared.overview_sent();
    shared.overview_answered(sent, Some("d2"));
    let reads = shared.reads();
    // The account changed under the same connection id.
    assert!(shared.demand(std::slice::from_ref(&new)));
    assert!(!shared.list_answered(&old, reads[0].1, Ok(sample())));
    assert!(shared.view(&old).is_none());
    let view = shared.view(&new).unwrap();
    assert_eq!(view.list(), None, "no other account's rows show");
    answer_reads(&mut shared, &new, listed(vec![active("search")]));
    assert!(live(&shared, &new, "search"));
}

#[test]
fn an_answer_to_a_read_sent_before_the_target_left_and_came_back_is_dropped() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let sent = shared.overview_sent();
    shared.overview_answered(sent, Some("d2"));
    let before = shared.reads();
    shared.demand(&[]);
    shared.demand(std::slice::from_ref(&t));
    let after = shared.reads();
    assert_eq!(after.len(), 1);
    assert!(!shared.list_answered(&t, before[0].1, Ok(listed(Vec::new()))));
    assert_eq!(shared.view(&t).unwrap().list(), None);
    assert!(shared.list_answered(&t, after[0].1, Ok(sample())));
    assert!(live(&shared, &t, "search"));
}

#[test]
fn a_first_list_that_fails_says_so_and_try_again_reads_it_once_more() {
    let t = target("example");
    let mut shared = Shared::default();
    shared.demand(std::slice::from_ref(&t));
    let sent = shared.overview_sent();
    shared.overview_answered(sent, Some("d1"));
    let reads = shared.reads();
    assert!(shared.list_answered(&t, reads[0].1, Err(Unread)));
    let view = shared.view(&t).unwrap();
    assert_eq!(view.problem(), Some(LIST_UNREAD));
    assert_eq!(view.list(), None);
    assert!(shared.reads().is_empty(), "not read again by itself");
    assert!(shared.retry(&t));
    assert!(!shared.retry(&t), "pressed twice: one read");
    answer_reads(&mut shared, &t, sample());
    assert_eq!(shared.view(&t).unwrap().problem(), None);
    assert!(live(&shared, &t, "search"));
    assert!(!shared.retry(&t), "nothing to try again");
}

/// Retry beside a program that didn't start asks once more though the last
/// list was read well, at once even while the watch is down, and one read at
/// a time.
#[test]
fn asking_again_reads_a_list_that_was_read_well_and_enables_nothing_early() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    assert!(!shared.retry(&t), "the list was read well");
    assert!(shared.ask_again(&t));
    assert!(!shared.ask_again(&t), "pressed twice: one read");
    let reads = shared.reads();
    assert_eq!(reads.len(), 1);
    assert!(!shared.ask_again(&t), "none while one is out");
    assert!(live(&shared, &t, "search"), "the list on show stays");
    assert!(shared.list_answered(&t, reads[0].1, Ok(sample())));
    assert!(shared.reads().is_empty(), "never by itself");

    shared.watch_ended();
    assert!(shared.reads().is_empty(), "a barrier waits for the watch");
    assert!(shared.ask_again(&t));
    answer_reads(&mut shared, &t, sample());
    assert!(!live(&shared, &t, "search"), "nothing may be pressed yet");
    assert!(!shared.ask_again(&target("another")), "no window shows it");
}

#[test]
fn a_connection_that_no_longer_lists_tools_retires_the_list_and_its_review() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let mut local = window(&t);
    assert!(local.review(&shared, &t, &held("remove")));
    let old = press(&shared, &local, &t, &held("remove"), Action::Approve);
    let sent = shared.overview_sent();
    shared.overview_answered(sent, Some("d2"));
    let reads = shared.reads();
    assert_eq!(reads.len(), 1);
    assert!(shared.list_answered(&t, reads[0].1, Err(ListError::NotFromServer)));
    let view = shared.view(&t).unwrap();
    assert!(view.problem().is_none() && view.list().is_none());
    assert!(local.keep(&shared));
    assert!(local.draft().is_none());
    assert!(shared.reads().is_empty());
    revalidate(&mut shared, "d3", &t, sample());
    assert!(live(&shared, &t, "remove"));
    assert!(shared.check(&old, &local).is_none());
}

#[test]
fn a_refresh_that_fails_keeps_the_rows_out_of_date_with_every_control_disabled() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let sent = shared.overview_sent();
    shared.overview_answered(sent, Some("d2"));
    let reads = shared.reads();
    assert!(shared.list_answered(&t, reads[0].1, Err(Unread)));
    let view = shared.view(&t).unwrap();
    assert_eq!(view.problem(), Some(OUT_OF_DATE));
    assert_eq!(view.list(), Some(&sample()));
    assert!(!view.live("search") && !view.live("remove"));
    assert_eq!(
        (LIST_UNREAD, OUT_OF_DATE, TRY_AGAIN),
        (
            "The tool list couldn\u{2019}t be read.",
            "This tool list may be out of date.",
            "Try again",
        )
    );
}

// ---- Presses

#[test]
fn a_press_matching_what_was_shown_gives_exactly_its_change() {
    let t = target("example");
    let mut off = tool("dormant", Status::Off, None);
    off.label = Label::Read;
    let shared = ready(
        &t,
        listed(vec![held("remove"), active("search"), off.clone()]),
    );
    let mut local = window(&t);
    let turn_off = pressed(&shared, &local, &t, &active("search"), Action::TurnOff).unwrap();
    assert_eq!(
        turn_off,
        Write {
            target: t.clone(),
            tool: "search".into(),
            revision: crate::panes::connections::tools::tests::REVISION.into(),
            action: Action::TurnOff,
        }
    );
    assert!(pressed(&shared, &local, &t, &off, Action::TurnOn).is_some());

    assert!(local.review(&shared, &t, &held("remove")));
    let approve = pressed(&shared, &local, &t, &held("remove"), Action::Approve).unwrap();
    assert_eq!(approve.action, Action::Approve);

    assert!(local.edit_label(&shared, &t, &held("remove")));
    assert!(
        pressed(
            &shared,
            &local,
            &t,
            &held("remove"),
            Action::Label(Choice::Read)
        )
        .is_none(),
        "the editor starts on the tool's own label"
    );
    local.choose(Choice::Read);
    let label = pressed(
        &shared,
        &local,
        &t,
        &held("remove"),
        Action::Label(Choice::Read),
    );
    assert_eq!(
        label.map(|write| write.action),
        Some(Action::Label(Choice::Read))
    );
    assert!(
        pressed(
            &shared,
            &local,
            &t,
            &held("remove"),
            Action::Label(Choice::Write)
        )
        .is_none(),
        "not the choice drawn"
    );
    // Nothing a check does changes what is shared.
    let before = shared.clone();
    let _ = pressed(&shared, &local, &t, &held("remove"), Action::Approve);
    assert_eq!(shared, before);
}

#[test]
fn a_press_the_row_doesnt_offer_gives_nothing() {
    let t = target("example");
    let blocked = tool("creds", Status::Held, Some(HeldReason::ReturnsCredentials));
    let mut underneath = tool("parked", Status::Off, Some(HeldReason::NewTool));
    underneath.label = Label::Read;
    let inconsistent = tool("odd", Status::Held, None);
    let mut twin = active("twin");
    twin.view_only = true;
    let shared = ready(
        &t,
        listed(vec![
            blocked.clone(),
            underneath.clone(),
            inconsistent.clone(),
            twin.clone(),
            active("search"),
        ]),
    );
    let mut local = window(&t);
    for action in [Action::TurnOn, Action::Approve, Action::Label(Choice::Read)] {
        assert!(
            pressed(&shared, &local, &t, &blocked, action).is_none(),
            "{action:?}"
        );
    }
    assert!(pressed(&shared, &local, &t, &blocked, Action::TurnOff).is_some());
    assert!(
        !local.review(&shared, &t, &underneath),
        "no review while off"
    );
    assert!(!local.edit_label(&shared, &t, &blocked));
    for row in [&inconsistent, &twin] {
        for action in [
            Action::TurnOff,
            Action::TurnOn,
            Action::Label(Choice::Destructive),
        ] {
            assert!(
                pressed(&shared, &local, &t, row, action).is_none(),
                "{action:?}"
            );
        }
        assert!(!local.review(&shared, &t, row));
        assert!(!local.edit_label(&shared, &t, row));
    }
    assert!(
        !local.review(&shared, &t, &active("search")),
        "nothing to approve"
    );
    // A label equal to the tool's own can't be saved.
    assert!(local.edit_label(&shared, &t, &active("search")));
    local.choose(Choice::Write);
    assert!(
        pressed(
            &shared,
            &local,
            &t,
            &active("search"),
            Action::Label(Choice::Write)
        )
        .is_none()
    );
}

#[test]
fn a_press_drawn_for_another_target_gives_nothing() {
    let t = target("example");
    let changes: [&dyn Fn(&mut Target); 5] = [
        &|t| t.source = Source::Catalog("2.4.0".into()),
        &|t| t.url = Some("https://Mcp.example.com/team-b/".into()),
        &|t| t.credential = Some("vault-row-2".into()),
        &|t| t.account = Some("example-work".into()),
        &|t| t.identity.account = Some("example-work".into()),
    ];
    for change in changes {
        let mut shared = ready(&t, sample());
        let mut local = window(&t);
        let stale = press(&shared, &local, &t, &active("search"), Action::TurnOff);
        let mut next = t.clone();
        change(&mut next);
        shared.demand(std::slice::from_ref(&next));
        local.show(Some(&next));
        answer_reads(&mut shared, &next, sample());
        assert!(shared.check(&stale, &local).is_none(), "{next:?}");
        assert!(pressed(&shared, &local, &next, &active("search"), Action::TurnOff).is_some());
    }
}

#[test]
fn a_press_drawn_on_other_row_values_gives_nothing() {
    let t = target("example");
    let renamed = || {
        let mut row = active("search");
        row.title = "Search everything".into();
        row
    };
    let undescribed = || {
        let mut row = active("search");
        row.description = None;
        row
    };
    let revised = || {
        let mut row = active("search");
        row.revision = LATER.into();
        row
    };
    for next in [renamed(), undescribed(), revised()] {
        let mut shared = ready(&t, sample());
        let local = window(&t);
        let stale = press(&shared, &local, &t, &active("search"), Action::TurnOff);
        // The same revision may come back with other words.
        revalidate(
            &mut shared,
            "d2",
            &t,
            listed(vec![held("remove"), next.clone()]),
        );
        assert!(shared.check(&stale, &local).is_none(), "{next:?}");
        assert!(pressed(&shared, &local, &t, &next, Action::TurnOff).is_some());
    }
}

#[test]
fn a_press_drawn_before_an_identical_new_list_or_another_sight_gives_nothing() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let mut local = window(&t);
    let stale = press(&shared, &local, &t, &active("search"), Action::TurnOff);
    revalidate(&mut shared, "d2", &t, sample());
    assert!(
        shared.check(&stale, &local).is_none(),
        "drawn from the older list"
    );
    assert!(pressed(&shared, &local, &t, &active("search"), Action::TurnOff).is_some());

    // Leaving and coming back to the same target.
    let stale = press(&shared, &local, &t, &active("search"), Action::TurnOff);
    local.show(None);
    local.show(Some(&t));
    assert!(shared.check(&stale, &local).is_none());
    assert!(pressed(&shared, &local, &t, &active("search"), Action::TurnOff).is_some());

    // A window that shows nothing, or another package, can't press.
    local.show(None);
    assert!(pressed(&shared, &local, &t, &active("search"), Action::TurnOff).is_none());
}

#[test]
fn a_press_drawn_on_a_draft_closed_and_opened_again_gives_nothing() {
    let t = target("example");
    let shared = ready(&t, sample());
    let mut local = window(&t);
    assert!(local.review(&shared, &t, &held("remove")));
    let stale = press(&shared, &local, &t, &held("remove"), Action::Approve);
    assert!(local.cancel());
    assert!(local.review(&shared, &t, &held("remove")));
    assert_eq!(
        local
            .draft()
            .map(|draft| (&draft.target, &draft.tool, &draft.revision, draft.kind)),
        stale
            .draft
            .as_ref()
            .map(|draft| (&draft.target, &draft.tool, &draft.revision, draft.kind)),
        "identical but for which opening it is"
    );
    assert!(shared.check(&stale, &local).is_none());
    assert!(pressed(&shared, &local, &t, &held("remove"), Action::Approve).is_some());

    // Choosing another label and then the same one again leaves the draft
    // as drawn, so the press counts again; another window's draft doesn't.
    assert!(local.edit_label(&shared, &t, &held("remove")));
    local.choose(Choice::Read);
    let drawn = press(
        &shared,
        &local,
        &t,
        &held("remove"),
        Action::Label(Choice::Read),
    );
    local.choose(Choice::Destructive);
    assert!(shared.check(&drawn, &local).is_none(), "another choice now");
    local.choose(Choice::Read);
    assert!(shared.check(&drawn, &local).is_some());
    assert!(shared.check(&drawn, &window(&t)).is_none());
}

#[test]
fn no_press_counts_while_the_list_is_not_fresh() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let local = window(&t);
    let drawn = press(&shared, &local, &t, &active("search"), Action::TurnOff);
    shared.frame("d2");
    assert!(shared.check(&drawn, &local).is_none());
    shared.watch_ended();
    assert!(shared.check(&drawn, &local).is_none());
}

// ---- One change per tool

#[test]
fn one_change_per_tool_at_a_time_across_windows() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let first = window(&t);
    let second = window(&t);
    let from_second = press(&shared, &second, &t, &active("search"), Action::TurnOff);
    let write = pressed(&shared, &first, &t, &active("search"), Action::TurnOff).unwrap();
    assert!(shared.send(&write).is_some());
    assert!(shared.send(&write).is_none(), "never sent twice");
    assert!(shared.check(&from_second, &second).is_none());
    assert!(
        pressed(
            &shared,
            &second,
            &t,
            &active("search"),
            Action::Label(Choice::Read)
        )
        .is_none()
    );
    assert!(!live(&shared, &t, "search"));
    // Another tool of the same connection stays free.
    assert!(live(&shared, &t, "remove"));
    assert!(pressed(&shared, &second, &t, &held("remove"), Action::TurnOff).is_some());
}

#[test]
fn a_list_sent_before_the_result_neither_releases_the_tool_nor_reopens_its_review() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let mut local = window(&t);
    assert!(local.review(&shared, &t, &held("remove")));
    let write = pressed(&shared, &local, &t, &held("remove"), Action::Approve).unwrap();
    let sent = shared.send(&write).unwrap();
    assert!(
        local.keep(&shared),
        "the review closes once its change is out"
    );
    // A list goes out before the result and comes back after it, with the
    // tool as it was before the change.
    let overview = shared.overview_sent();
    shared.overview_answered(overview, Some("d2"));
    let early = shared.reads();
    assert!(shared.settled(sent, Ok(())));
    assert!(shared.list_answered(&t, early[0].1, Ok(sample())));
    assert!(!live(&shared, &t, "remove"));
    assert!(!local.review(&shared, &t, &held("remove")));
    // A list sent after the result releases it.
    answer_reads(
        &mut shared,
        &t,
        listed(vec![active("remove"), active("search")]),
    );
    assert!(live(&shared, &t, "remove"));
    assert_eq!(
        shared.view(&t).unwrap().notice("remove"),
        None,
        "success shows no words"
    );
}

#[test]
fn a_failed_list_after_the_result_keeps_the_tool_locked_until_one_answers() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let local = window(&t);
    let write = pressed(&shared, &local, &t, &active("search"), Action::TurnOff).unwrap();
    let sent = shared.send(&write).unwrap();
    assert!(shared.settled(sent, Err(Refusal::Declined)));
    assert!(!shared.settled(sent, Ok(())), "settled once");
    let view = shared.view(&t).unwrap();
    assert_eq!(view.notice("search"), Some("The change was declined."));
    let reads = shared.reads();
    assert_eq!(reads.len(), 1, "read again after the result");
    shared.list_answered(&t, reads[0].1, Err(Unread));
    assert!(!live(&shared, &t, "search"));
    assert!(shared.retry(&t));
    answer_reads(&mut shared, &t, sample());
    assert!(live(&shared, &t, "search"));
    assert_eq!(
        shared.view(&t).unwrap().notice("search"),
        Some("The change was declined."),
        "the words stay until the next change"
    );
    let again = pressed(&shared, &local, &t, &active("search"), Action::TurnOff).unwrap();
    shared.send(&again);
    assert_eq!(shared.view(&t).unwrap().notice("search"), None);
}

#[test]
fn a_result_shows_its_words_only_on_its_own_target() {
    let old = target("example");
    let new = target("someone-else");
    let mut shared = ready(&old, sample());
    let local = window(&old);
    let write = pressed(&shared, &local, &old, &active("search"), Action::TurnOff).unwrap();
    let sent = shared.send(&write).unwrap();
    shared.demand(std::slice::from_ref(&new));
    answer_reads(&mut shared, &new, sample());
    assert!(
        !live(&shared, &new, "search"),
        "the same connection's tool stays locked"
    );
    shared.settled(sent, Err(Refusal::UnknownTool));
    assert_eq!(shared.view(&new).unwrap().notice("search"), None);
    answer_reads(&mut shared, &new, sample());
    assert!(live(&shared, &new, "search"));
}

#[test]
fn leaving_a_target_after_its_result_drops_its_state() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let local = window(&t);
    let write = pressed(&shared, &local, &t, &active("search"), Action::TurnOff).unwrap();
    let sent = shared.send(&write).unwrap();
    shared.settled(sent, Err(Refusal::Other));
    shared.demand(&[]);
    assert_eq!(shared.locks, Vec::new(), "nothing kept for it");
    shared.demand(std::slice::from_ref(&t));
    let view = shared.view(&t).unwrap();
    assert_eq!((view.list(), view.notice("search")), (None, None));
    answer_reads(&mut shared, &t, sample());
    assert!(live(&shared, &t, "search"));
}

#[test]
fn a_change_out_when_its_target_is_left_keeps_the_tool_locked_until_its_result() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let local = window(&t);
    let write = pressed(&shared, &local, &t, &active("search"), Action::TurnOff).unwrap();
    let sent = shared.send(&write).unwrap();
    shared.demand(&[]);
    shared.demand(std::slice::from_ref(&t));
    // A list sent before the result.
    answer_reads(&mut shared, &t, sample());
    assert!(!live(&shared, &t, "search"));
    shared.settled(sent, Ok(()));
    answer_reads(&mut shared, &t, sample());
    assert!(live(&shared, &t, "search"));

    // Left with the change out, and not shown when its result comes.
    let write = pressed(&shared, &window(&t), &t, &active("search"), Action::TurnOff).unwrap();
    let sent = shared.send(&write).unwrap();
    shared.demand(&[]);
    shared.settled(sent, Err(Refusal::Unconfirmed));
    assert_eq!(shared.locks, Vec::new());
}

// ---- One window's drafts

#[test]
fn the_label_editor_starts_on_the_tools_own_label_and_saves_only_another() {
    let t = target("example");
    let mut unclassified = active("plain");
    unclassified.label = Label::Unclassified;
    let shared = ready(&t, listed(vec![active("search"), unclassified.clone()]));
    let mut local = window(&t);
    assert!(local.edit_label(&shared, &t, &active("search")));
    assert_eq!(
        local.draft().map(|draft| draft.kind),
        Some(DraftKind::Label(Some(Choice::Write)))
    );
    assert!(!local.can_save(&active("search")));
    assert!(!local.choose(Choice::Write), "already chosen");
    assert!(local.choose(Choice::Destructive));
    assert!(local.can_save(&active("search")));
    assert!(!local.can_save(&unclassified), "open on another row");
    assert!(local.choose(Choice::Write));
    assert!(!local.can_save(&active("search")));

    assert!(local.edit_label(&shared, &t, &unclassified));
    assert_eq!(
        local.draft().map(|draft| draft.kind),
        Some(DraftKind::Label(None))
    );
    assert!(!local.can_save(&unclassified));
    local.choose(Choice::Read);
    assert!(local.can_save(&unclassified));
}

#[test]
fn a_draft_opens_only_on_the_current_row_of_a_fresh_list() {
    let t = target("example");
    let mut shared = ready(&t, sample());
    let mut local = window(&t);
    let mut renamed = held("remove");
    renamed.title = "Remove one item".into();
    assert!(!local.review(&shared, &t, &renamed), "not the row listed");
    assert!(!window(&target("other")).review(&shared, &t, &held("remove")));
    shared.frame("d2");
    assert!(!local.review(&shared, &t, &held("remove")), "not fresh");
    revalidate(&mut shared, "d2", &t, sample());
    assert!(local.review(&shared, &t, &held("remove")));
}

#[test]
fn a_draft_closes_once_it_no_longer_stands_but_not_at_a_barrier() {
    let t = target("example");
    let open = |shared: &Shared| {
        let mut local = window(&t);
        assert!(local.review(shared, &t, &held("remove")));
        local
    };

    let mut shared = ready(&t, sample());
    let mut local = open(&shared);
    assert!(!local.keep(&shared));
    shared.frame("d2");
    assert!(!local.keep(&shared), "a barrier leaves it open");
    let sent = shared.overview_sent();
    shared.overview_answered(sent, Some("d2"));
    let reads = shared.reads();
    shared.list_answered(&t, reads[0].1, Err(Unread));
    assert!(local.keep(&shared), "a failed refresh closes it");

    let mut revised = held("remove");
    revised.revision = LATER.into();
    let now_on = active("remove");
    for next in [revised, now_on] {
        let mut shared = ready(&t, sample());
        let mut local = open(&shared);
        revalidate(&mut shared, "d2", &t, listed(vec![next.clone()]));
        assert!(local.keep(&shared), "{next:?}");
    }

    let mut shared = ready(&t, sample());
    let mut local = open(&shared);
    shared.demand(&[]);
    assert!(local.keep(&shared), "its target no longer shows");

    let shared = ready(&t, sample());
    let mut local = open(&shared);
    assert!(local.show(Some(&target("other"))));
    assert_eq!(local.draft(), None, "the window shows another target");
    assert!(!local.show(Some(&target("other"))));
}

#[test]
fn cancel_closes_the_draft_and_changes_nothing_shared() {
    let t = target("example");
    let shared = ready(&t, sample());
    let before = shared.clone();
    let mut local = window(&t);
    assert!(local.review(&shared, &t, &held("remove")));
    assert!(local.cancel());
    assert!(!local.cancel());
    assert_eq!(local.draft(), None);
    assert_eq!(shared, before);
}

/// The overview under `digest`, naming `target`'s connection in `state`.
fn overview_of(target: &Target, digest: &str, state: &str) -> Overview {
    let connection = serde_json::from_value(serde_json::json!({
        "connection_id": target.connection_id,
        "credential": target.credential,
        "plugin": target.package,
        "url": target.url,
        "state": state,
    }))
    .expect("a connection row");
    Overview {
        digest: digest.into(),
        connections_complete: true,
        connections: vec![connection],
        not_added: Vec::new(),
        bots: Vec::new(),
        search: Vec::new(),
    }
}

/// Reads the overview under `digest`, naming `target`'s connection in
/// `state`. True when what windows show changed.
fn answer_overview(shared: &mut Shared, target: &Target, digest: &str, state: &str) -> bool {
    let sent = shared.overview_sent();
    shared.connections_answered(sent, &overview_of(target, digest, state));
    shared.overview_answered(sent, Some(digest))
}

#[test]
fn a_connection_whose_health_changed_reads_its_list_again_even_while_the_watch_is_down() {
    let target = target("a");
    let mut shared = Shared::default();
    answer_overview(&mut shared, &target, "d1", "auth_required");
    shared.demand(std::slice::from_ref(&target));
    answer_reads(&mut shared, &target, listed(Vec::new()));
    // The same facts again read no list.
    answer_overview(&mut shared, &target, "d1", "auth_required");
    assert!(shared.reads().is_empty());

    // The watch is down when the overview names the connection working.
    shared.watch_ended();
    assert!(!answer_overview(&mut shared, &target, "d2", "active"));
    answer_reads(&mut shared, &target, sample());
    let view = shared.view(&target).expect("the target shows");
    assert_eq!(view.list().map(|list| list.tools.len()), Some(2));
    assert!(
        !view.live("search"),
        "nothing enables while the watch is down"
    );
    assert_eq!(view.count(), None);

    // An answer to a read sent before another names other facts in vain.
    let old = shared.overview_sent();
    shared.overview_sent();
    shared.connections_answered(old, &overview_of(&target, "d3", "degraded"));
    assert!(shared.reads().is_empty());
}
