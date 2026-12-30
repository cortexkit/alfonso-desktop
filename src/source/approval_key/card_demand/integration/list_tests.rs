use super::*;
use crate::source::approval_key::grant::Status;
use crate::source::computer_reads::Demand;

fn body(ids: &[&str]) -> Vec<u8> {
    let rows: Vec<_> = ids.iter().map(|id| card(id)).collect();
    serde_json::to_vec(&json!({"result": {"records": rows}})).unwrap()
}

fn display_reviews(w: &mut Window, ids: &[&str]) {
    w.rt.update(|s, _| {
        display(s, Some(A), ids.iter().map(|id| decode(&card(id))).collect());
        for id in ids {
            assert!(s.data.approvals.grant_eligible(Some(A), id, NOW));
        }
    });
}

fn observed(s: &App, computer: &str, id: &str) -> bool {
    let data = &s.data;
    let device = keys(s).current_device();
    let routes = s.live.as_ref().unwrap().routes(
        &data.sign_ins_transport_epoch,
        Shown::peek(&data.computers),
        Shown::peek(&data.computer_bindings),
        device.as_ref(),
    );
    data.approvals
        .observed_grant(
            &routes.paired(computer).unwrap(),
            id,
            &routes,
            &keys(s).registration,
        )
        .is_some()
}

fn wait_without_poll(what: &str, ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut ready = ready;
    while !ready() {
        assert!(Instant::now() < deadline, "never saw {what}");
        thread::sleep(Duration::from_millis(2));
    }
}

fn arrivals(w: &Window) -> usize {
    w.arrivals.load(Ordering::SeqCst)
}

fn request_held(w: &mut Window, link: &Recorder) {
    w.until("the first pending list in flight", |s| {
        list_calls(link) == 1 && keys(s).grant_lists.len() == 1
    });
}

fn changed(row: &Value, cursor: i64) -> Vec<u8> {
    serde_json::to_vec(&json!({"type": "changed", "card": row, "cursor": cursor})).unwrap()
}

#[test]
fn a_watch_retirement_and_a_list_completion_in_the_same_drain_cannot_start_status() {
    for (end, retirement_first) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut w = Window::new();
        let link = paired(&w.approval);
        let mut stream = Some(link.live_events(CONSENT_WATCH));
        let (mut at_end, release_end) = link.hold_watch_end(CONSENT_WATCH);
        w.rt.update(|s, _| links(s, &link, None));
        w.until("ordinary status and the real approval watch", |s| {
            settled(s, A) && link.watching_method(CONSENT_WATCH)
        });
        display_reviews(&mut w, &[ID]);
        let before = w.state().data.approvals.grant_visit_marker(Some(A), ID);
        let displayed = Shown::version(&w.state().data.approvals);
        link.reply(LIST, body(&[ID]));
        let list = link.pause_reply(LIST);
        w.open(ID);
        request_held(&mut w, &link);

        let mut retire = || {
            let posted = arrivals(&w);
            if end {
                drop(stream.take());
                wait_without_poll("the watcher held at ended()", || at_end.try_recv().is_ok());
            } else {
                let skipped = json!({"elicitationId": ID, "state": "answered"});
                stream
                    .as_ref()
                    .unwrap()
                    .send(changed(&skipped, 13))
                    .unwrap();
            }
            wait_without_poll("the watch retirement in the mailbox", || {
                arrivals(&w) > posted
            });
        };
        if retirement_first {
            retire();
        }
        let posted = arrivals(&w);
        list.send(()).unwrap();
        wait_without_poll("the list completion in the mailbox", || {
            arrivals(&w) > posted
        });
        if !retirement_first {
            retire();
        }
        assert_eq!(
            keys(w.state()).grant_lists.len(),
            1,
            "the window has not drained either event"
        );
        w.rt.frame(0.);
        assert!(keys(w.state()).grant_lists.is_empty());
        assert!(before != w.state().data.approvals.grant_visit_marker(Some(A), ID));
        assert_eq!(Shown::version(&w.state().data.approvals), displayed);
        assert!(!observed(w.state(), A, ID));
        w.no_card_read(&link, 1);
        if end {
            release_end.send(()).unwrap();
        }
        assert_read_only_transcript(&link, 1);
    }
}

#[test]
fn a_new_or_restored_card_waits_for_a_joinable_flight() {
    for restored in [false, true] {
        let mut w = Window::new();
        let link = paired(&w.approval);
        let stream = link.live_events(CONSENT_WATCH);
        w.rt.update(|s, _| links(s, &link, None));
        w.until("ordinary status and the approval watch", |s| {
            settled(s, A) && link.watching_method(CONSENT_WATCH)
        });
        display_reviews(&mut w, if restored { &[ID, SECOND] } else { &[ID] });
        link.reply(LIST, body(&[ID, SECOND]));
        let first = link.pause_reply(LIST);
        w.open(ID);
        request_held(&mut w, &link);

        let before = w.state().data.approvals.observation;
        if restored {
            let mut other = card(SECOND);
            other["round"] = json!(decode(&other).round + 1);
            stream.send(changed(&other, 20)).unwrap();
        }
        stream.send(changed(&card(SECOND), 21)).unwrap();
        w.until("the added or restored row", |s| {
            s.data.approvals.observation == before + if restored { 2 } else { 1 }
        });
        w.rt.update(|s, _| sync_asks(s));
        w.open_other(SECOND);
        w.no_card_read(&link, 1);
        assert!(!observed(w.state(), A, SECOND));
        assert_read_only_transcript(&link, 1);

        let second = link.pause_reply(LIST);
        first.send(()).unwrap();
        w.until("the new card's own list", |s| {
            observed(s, A, ID) && list_calls(&link) == 2
        });
        assert!(!observed(w.state(), A, SECOND));
        second.send(()).unwrap();
        w.until("the new card corroborated by the second list", |s| {
            observed(s, A, SECOND)
        });
        w.await_proof(Some(A));
        assert_eq!(reads(&link), 2);
        assert_read_only_transcript(&link, 2);
    }
}

#[test]
fn a_spent_visit_cannot_take_a_newer_identical_typed_proof() {
    let (mut w, link, _) = Window::paired(false);
    display_reviews(&mut w, &[ID, SECOND]);
    link.reply(LIST, body(&[ID, SECOND]));
    let release = link.pause_reply(LIST);
    w.open(ID);
    request_held(&mut w, &link);

    // Applying a newer display-capable list supersedes the pending list
    // without replacing the identical card at the open review.
    let marker = w.state().data.approvals.grant_visit_marker(Some(A), ID);
    w.list(Some(A), &[ID]);
    assert!(marker == w.state().data.approvals.grant_visit_marker(Some(A), ID));
    w.no_card_read(&link, 1);
    let s = w.state();
    let new_visit = Visit::new(s, ID, &s.data.ask_at(ID).place).unwrap();
    assert!(
        new_visit.opening.is_some(),
        "a newly constructed visit can take the proof"
    );
    w.cover();

    release.send(()).unwrap();
    w.until("the superseded flight no longer holding its slot", |s| {
        keys(s).grant_lists.is_empty()
    });
    assert!(observed(w.state(), A, ID));
    w.close(); // uncover the spent visit
    w.rt.frame(0.);
    let s = w.state();
    let Some(Dialog::Ask(opened)) = Shown::peek(&s.windows.first().dialog) else {
        panic!("the spent visit should still be open");
    };
    assert!(
        opened.permission_visit(s, NOW).is_none(),
        "a nonpositive flight ends its visit"
    );
    w.no_card_read(&link, 1);
    // The app keeps one holder for each ask, so close the old review before
    // opening the fresh visit that can send a status read for this same id.
    w.close();
    w.open(ID);
    w.await_proof(Some(A));
    assert_eq!(reads(&link), 2);
    assert_read_only_transcript(&link, 1);
}

fn typed_get(
    s: &mut App,
    start: Option<consent::observation::ReadStart>,
    row: &Value,
) -> Option<consent::observation::ReadStart> {
    let data = &mut s.data;
    let keys = &data.approval_keys;
    let device = keys.current_device();
    let routes = s.live.as_ref().unwrap().routes(
        &data.sign_ins_transport_epoch,
        Shown::peek(&data.computers),
        Shown::peek(&data.computer_bindings),
        device.as_ref(),
    );
    let route = routes.paired(A).unwrap();
    let conn = route.conn().unwrap();
    let Some(start) = start else {
        return data.approvals.begin_read(
            &route,
            conn,
            ReadKind::Get(SECOND.into()),
            &routes,
            &keys.registration,
        );
    };
    let bytes = serde_json::to_vec(&json!({"result": row})).unwrap();
    let parsed = start.parse_get(Some(&bytes)).unwrap();
    assert!(
        data.approvals
            .apply_observed(&route, conn, start, parsed, &routes, &keys.registration,)
            .is_some()
    );
    None
}

#[test]
fn only_unchanged_typed_evidence_from_before_opening_allows_a_join() {
    for changed in [false, true] {
        let (mut w, link, _) = Window::paired(false);
        display_reviews(&mut w, &[ID, SECOND]);
        let original = card(SECOND);
        let mut start = None;
        w.rt.update(|s, _| start = typed_get(s, None, &original));
        let start = start.unwrap();
        let mut visit =
            Visit::new(w.state(), SECOND, &w.state().data.ask_at(SECOND).place).unwrap();
        link.reply(LIST, body(&[ID, SECOND]));
        let release = link.pause_reply(LIST);
        w.open(ID);
        request_held(&mut w, &link);

        w.rt.update(|s, _| {
            if changed {
                let mut other = original.clone();
                other["round"] = json!(decode(&other).round + 1);
                typed_get(s, Some(start), &other);
                let restore = typed_get(s, None, &original).unwrap();
                typed_get(s, Some(restore), &original);
            } else {
                typed_get(s, Some(start), &original);
            }
            assert!(!observed(s, A, SECOND), "a get alone is not a full list");
            s.live.as_ref().unwrap().read_for_visit(
                &mut s.data,
                SECOND,
                &mut visit,
                NOW,
                StatusDemand::Wait,
            );
            assert_eq!(visit.done(), changed);
            assert_eq!(visit.listed.is_some(), !changed);
        });
        assert_read_only_transcript(&link, 1);
        release.send(()).unwrap();
        w.until("the first list settled", |s| keys(s).grant_lists.is_empty());
    }
}

#[test]
fn a_completed_list_corroborates_the_route_even_after_its_departed_visit_closes() {
    for shared in [false, true] {
        let (mut w, link, _) = Window::paired(false);
        display_reviews(&mut w, &[ID, SECOND]);
        link.reply(LIST, body(&[ID, SECOND]));
        let release = link.pause_reply(LIST);
        w.open(ID);
        request_held(&mut w, &link);
        if shared {
            w.open_other(SECOND);
            w.no_card_read(&link, 1);
        }
        w.close();
        release.send(()).unwrap();
        w.until(
            "both cards corroborated after the original visit closed",
            |s| observed(s, A, ID) && observed(s, A, SECOND),
        );
        if !shared {
            w.no_card_read(&link, 1);
            w.open(SECOND);
        }
        w.await_proof(Some(A));
        w.no_card_read(&link, 2);
        assert_read_only_transcript(&link, 1);
    }
}

#[test]
fn a_reopened_visit_joins_the_running_list_but_rebind_aborts_it() {
    let (mut w, old, _) = Window::paired(false);
    display_reviews(&mut w, &[ID]);
    old.reply(LIST, body(&[ID]));
    let old_release = old.pause_reply(LIST);
    w.open(ID);
    request_held(&mut w, &old);
    w.close();
    w.open(ID);
    w.no_card_read(&old, 1);
    assert_read_only_transcript(&old, 1);

    let new = paired(&w.approval);
    let at = number(w.state(), A);
    w.rt.update(|s, _| {
        links(s, &new, None);
        *s.data.computer_bindings = ComputerBindings::default();
    });
    w.until(
        "the replaced flight aborted and the new link settled",
        |s| keys(s).grant_lists.is_empty() && old_release.is_closed() && settled(s, A),
    );
    assert_eq!(number(w.state(), A), at);
    w.no_card_read(&new, 1);
    assert_read_only_transcript(&new, 0);

    w.close();
    new.reply(LIST, body(&[ID]));
    w.open(ID);
    w.await_proof(Some(A));
    assert!(observed(w.state(), A, ID));
    assert_read_only_transcript(&new, 1);
}

#[test]
fn expiry_at_the_window_poll_blocks_demand_settlement_and_status() {
    let (mut w, link, _) = Window::paired(false);
    display_reviews(&mut w, &[ID]);
    let expiry = w.state().data.approvals.cards[ID].expires_at.unwrap();
    assert!(
        w.state()
            .data
            .approvals
            .grant_eligible(Some(A), ID, expiry - 1)
    );
    assert!(!w.state().data.approvals.grant_eligible(Some(A), ID, expiry));
    w.open(ID);
    w.rt.update(|s, _| {
        s.test_clock.as_ref().unwrap().set(expiry);
        super::super::poll(s, expiry - 1);
    });
    assert!(keys(w.state()).grant_lists.is_empty());
    assert_read_only_transcript(&link, 0);

    w.close();
    w.rt.update(|s, _| s.test_clock.as_ref().unwrap().set(expiry - 1));
    link.reply(LIST, body(&[ID]));
    let release = link.pause_reply(LIST);
    w.open(ID);
    request_held(&mut w, &link);
    let posted = arrivals(&w);
    release.send(()).unwrap();
    wait_without_poll("the parked list completion", || arrivals(&w) > posted);
    w.rt.update(|s, _| {
        let before_drain = s.app_clock_ms();
        assert_eq!(before_drain, expiry - 1);
        let live = s.live.as_ref().unwrap();
        let (checks, model) = (&mut s.screen_reader, &*s.model);
        live.take_at(&mut s.data, &mut s.chat_files, before_drain, &mut |data| {
            checks.arrived(data, model)
        });
        s.test_clock.as_ref().unwrap().set(expiry);
        super::super::poll(s, before_drain);
    });
    assert!(keys(w.state()).grant_lists.is_empty());
    assert!(!observed(w.state(), A, ID), "the list arrived at expiry");
    w.no_card_read(&link, 1);

    // Exercise status directly so the dialog's own expiry check cannot mask
    // a missing eligibility guard at the point that sends a status request.
    w.close();
    w.list(Some(A), &[ID]);
    w.rt.update(|s, _| {
        assert!(observed(s, A, ID));
        let mut visit = Visit::new(s, ID, &s.data.ask_at(ID).place).unwrap();
        s.live.as_ref().unwrap().read_for_visit(
            &mut s.data,
            ID,
            &mut visit,
            expiry,
            StatusDemand::Wait,
        );
        assert!(!keys(s).card_read_out(A));
    });
    w.no_card_read(&link, 1);
    assert_read_only_transcript(&link, 1);
}

#[test]
fn a_status_read_and_a_list_do_not_block_or_cancel_each_other() {
    for (status_first, other_computer) in
        [(true, false), (false, false), (true, true), (false, true)]
    {
        let (mut w, a, b) = Window::paired(other_computer);
        let checked = if other_computer { B } else { A };
        let status_link = b.as_ref().unwrap_or(&a);
        w.list(Some(checked), &[SECOND]);
        if other_computer {
            display_reviews(&mut w, &[ID]);
        } else {
            w.rt.update(|s, _| {
                s.data
                    .approvals
                    .apply_there(A, Update::Changed(Box::new(decode(&card(ID)))));
                sync_asks(s);
                assert!(s.data.approvals.grant_eligible(Some(A), ID, NOW));
            });
        }
        a.reply(
            LIST,
            body(if other_computer { &[ID] } else { &[ID, SECOND] }),
        );
        let release_list = a.pause_reply(LIST);
        let release_status = status_link.pause_reply(PAIRED);
        if status_first {
            w.open(SECOND);
            w.until("the observed card's original status read", |s| {
                keys(s).card_read_out(checked) && reads(status_link) == 2
            });
            w.open_other(ID);
        } else {
            w.open(ID);
            request_held(&mut w, &a);
            w.open_other(SECOND);
        }
        w.until("both status and list on their own requests", |s| {
            keys(s).card_read_out(checked)
                && reads(status_link) == 2
                && keys(s).grant_lists.len() == 1
                && list_calls(&a) == 1
        });
        release_status.send(()).unwrap();
        w.await_proof(Some(checked));
        assert_eq!(keys(w.state()).grant_lists.len(), 1);
        assert!(!observed(w.state(), A, ID));
        release_list.send(()).unwrap();
        w.until("the held list still corroborates its card", |s| {
            observed(s, A, ID)
        });
        w.await_proof(Some(A));
        assert_eq!(reads(&a), 2);
        assert_read_only_transcript(&a, 1);
        if let Some(b) = b {
            assert_read_only_transcript(&b, 0);
            assert_eq!(reads(&b), 2);
        }
    }
}

#[test]
fn a_pending_status_check_does_not_block_the_visits_list() {
    let (mut w, link, _) = Window::paired(false);
    display_reviews(&mut w, &[ID]);
    link.reply(LIST, body(&[ID]));
    let status = link.pause_reply(PAIRED);
    w.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let check = keys.registration_changed(|rules| rules.read_status(A));
        assert!(check.is_some());
        keys.plan(check);
    });
    w.until("a standalone status check held on this link", |s| {
        keys(s).registration.busy(A) == Some(Busy::Checking) && reads(&link) == 2
    });
    w.open(ID);
    w.rt.update(|s, _| {
        let Some(Dialog::Ask(opened)) = Shown::peek(&s.windows.first().dialog) else {
            panic!("the review should be visible");
        };
        opened.permission_visit(s, NOW).unwrap().deferred_at = Some(keys(s).seen());
    });
    w.until(
        "the list settled while the status check is still out",
        |s| observed(s, A, ID),
    );
    assert_eq!(keys(w.state()).registration.busy(A), Some(Busy::Checking));
    assert_eq!(reads(&link), 2);
    status.send(()).unwrap();
    assert_read_only_transcript(&link, 1);
}

#[test]
fn a_visit_waits_for_an_ordinary_all_after_the_watch_was_lost() {
    use alfonso_core::wire::conn::PairedError;

    let mut w = Window::new();
    let link = paired(&w.approval);
    let events = link.live_events(CONSENT_WATCH);
    link.end_watch(
        CONSENT_WATCH,
        Err(PairedError::Refused {
            code: "elicitation_operator_required".into(),
            message: "not shared".into(),
            detail: None,
        }),
    );
    w.rt.update(|s, _| links(s, &link, None));
    w.until("ordinary status and the first approval watch", |s| {
        settled(s, A) && link.watching_method(CONSENT_WATCH)
    });
    display_reviews(&mut w, &[ID]);
    let before = w.state().data.approvals.observation;
    events.send(changed(&card(ID), 42)).unwrap();
    w.until("the cursor on an ordinary item", |s| {
        s.data.approvals.observation > before
    });
    let reopened = link.live_events(CONSENT_WATCH);
    drop(events);
    w.until("the watch failed and a new one reads the whole list", |s| {
        s.data.approvals.listed_on(A).unwrap().failed.is_some() && watched_anew(&link)
    });

    link.reply(LIST, body(&[ID]));
    w.open(ID);
    w.no_card_read(&link, 1);
    assert!(keys(w.state()).grant_lists.is_empty());
    assert_read_only_transcript(&link, 0);
    reopened.send(br#"{"type":"reread"}"#.to_vec()).unwrap();
    w.await_proof(Some(A));
    assert!(
        w.state()
            .data
            .approvals
            .listed_on(A)
            .unwrap()
            .failed
            .is_none()
    );
    assert!(observed(w.state(), A, ID));
    assert_eq!(reads(&link), 2);
    assert_read_only_transcript(&link, 2); // one ordinary reread and one list for the visit
}

/// The Allow and Decline rows the review in the first window offers now.
fn offered(s: &App) -> (Option<u64>, Option<u64>) {
    s.data
        .approval_keys
        .grant_drawn(s.windows.number(s.windows.first_id()), opened_serial(s))
        .map_or((None, None), |drawn| (drawn.allow, drawn.decline))
}

fn both_offered(s: &App) -> bool {
    matches!(offered(s), (Some(_), Some(_)))
}

/// Whether this computer's own list has corroborated the card at `id`.
fn observed_here(s: &App, id: &str) -> bool {
    let data = &s.data;
    let device = keys(s).current_device();
    let routes = s.live.as_ref().unwrap().routes(
        &data.sign_ins_transport_epoch,
        Shown::peek(&data.computers),
        Shown::peek(&data.computer_bindings),
        device.as_ref(),
    );
    routes.here().is_some_and(|route| {
        data.approvals
            .observed_grant(&route, id, &routes, &keys(s).registration)
            .is_some()
    })
}

#[test]
fn a_local_review_opened_before_this_computer_is_named_forms_its_visit_on_the_same_connection() {
    let runtime = daemon_runtime();
    for replaced in [false, true] {
        let mut w = Window::new();
        let params = list_params(None);
        let status =
            json!({"registered": true, "fingerprint": w.approval, "registered_at_ms": 100});
        let lists = || vec![(params.clone(), body(&[ID]))];
        let daemon = StatusService::with_lists(&runtime, status.clone(), lists());
        let epoch = daemon.consumer.current_epoch();
        w.rt.update(|s, _| {
            install_local(s, &daemon);
            report(s, epoch);
            s.data.approval_keys.settings.test_account(true);
            s.panes.computers.account.key_for_test = Some(AccountKey::Gone);
            s.data.computers.inventory.as_mut().unwrap().fingerprint = None;
            display(s, None, vec![decode(&card(ID))]);
            assert!(s.data.approvals.grant_eligible(None, ID, NOW));
        });
        w.open(ID);
        let serial = opened_serial(w.state());
        for _ in 0..3 {
            w.rt.frame(0.);
        }
        local_transcript_of(&daemon, 0, 0);
        assert_eq!(offered(w.state()), (None, None));
        // The card itself has this computer's inventory read, whatever page
        // is open, and the review says that it is still checking.
        w.rt.update(|s, _| {
            let source = std::mem::replace(&mut s.model.source, alfonso_core::model::Source::Live);
            assert!(Demand::in_sight(s) == Demand::Names);
            s.model.source = source;
            let grant = Shown::peek(&s.data.approval_keys.cells.grant);
            assert_eq!(grant.len(), 1);
            assert!(
                grant
                    .values()
                    .all(|drawn| drawn.status == Some(Status::Proving))
            );
        });

        // Another consumer at the same epoch is another connection.
        let replacement = replaced.then(|| {
            let replacement = StatusService::with_lists(&runtime, status.clone(), lists());
            assert_eq!(replacement.consumer.current_epoch(), epoch);
            w.rt.update(|s, _| {
                install_local(s, &replacement);
                s.data.computers.inventory.as_mut().unwrap().fingerprint = None;
            });
            w.rt.frame(0.);
            replacement
        });
        let serving = replacement.as_ref().unwrap_or(&daemon);
        w.rt.update(|s, _| {
            s.data.computers.inventory.as_mut().unwrap().fingerprint = Some(HERE.into());
        });
        w.await_proof(None);
        if replaced {
            for _ in 0..5 {
                w.rt.frame(0.);
            }
            assert_eq!(offered(w.state()), (None, None));
            assert!(!observed_here(w.state(), ID));
            local_transcript_of(serving, 1, 0);
            local_transcript_of(&daemon, 0, 0);
            // Positive control: a review opened on the replacement proves
            // the card over it.
            w.close();
            w.open(ID);
        }
        w.until("both answers on the review", both_offered);
        assert_eq!(opened_serial(w.state()) == serial, !replaced);
        assert!(observed_here(w.state(), ID));
        for _ in 0..5 {
            w.rt.frame(0.);
        }
        local_transcript_of(serving, 1, 1);
        if replaced {
            local_transcript_of(&daemon, 0, 0);
        }
    }
}

/// How many registration reads and pending lists this computer's own
/// connection was asked for, and that it was asked for nothing else.
#[track_caller]
fn local_transcript_of(daemon: &StatusService, status: usize, lists: usize) {
    assert_eq!(daemon.asked(LOCAL), status, "registration reads");
    assert_eq!(daemon.params(LIST), vec![list_params(None); lists]);
    let operations = daemon.operations();
    assert!(
        operations.iter().all(|op| matches!(
            op.as_str(),
            LOCAL | LIST | "route.open" | "server.describe" | DEVICES | COMPUTERS
        )),
        "unexpected local operations: {operations:?}"
    );
}

type Events = tokio::sync::mpsc::UnboundedSender<Vec<u8>>;

/// A review of computer A's card, open with both answers offered, whose
/// approval watch fails once the first sender is dropped. The watch then
/// reopens at its cursor on the second sender.
fn review_before_a_watch_failure() -> (Window, Arc<Recorder>, Events, Events) {
    use alfonso_core::wire::conn::PairedError;

    let mut w = Window::new();
    let link = paired(&w.approval);
    let events = link.live_events(CONSENT_WATCH);
    link.end_watch(
        CONSENT_WATCH,
        Err(PairedError::Refused {
            code: "elicitation_operator_required".into(),
            message: "not shared".into(),
            detail: None,
        }),
    );
    w.rt.update(|s, _| links(s, &link, None));
    w.until("ordinary status and the first approval watch", |s| {
        settled(s, A) && link.watching_method(CONSENT_WATCH)
    });
    display_reviews(&mut w, &[ID]);
    let before = w.state().data.approvals.observation;
    events.send(changed(&card(ID), 42)).unwrap();
    w.until("the cursor on the review", |s| {
        s.data.approvals.observation > before
    });
    link.reply(LIST, body(&[ID]));
    w.open(ID);
    w.until("both answers offered", both_offered);
    assert_eq!((list_calls(&link), reads(&link)), (1, 2));
    let reopened = link.live_events(CONSENT_WATCH);
    (w, link, events, reopened)
}

fn list_failed(s: &App) -> bool {
    s.data.approvals.listed_on(A).unwrap().failed.is_some()
}

fn fail_watch(w: &mut Window, link: &Recorder, events: Events) {
    drop(events);
    w.until("the watch failed and a new one reads the whole list", |s| {
        list_failed(s) && watched_anew(link)
    });
}

/// Whether the lost watch was followed by one that starts with the whole list.
/// What a watch that goes on from a cursor sends can't prove the cards again.
fn watched_anew(link: &Recorder) -> bool {
    let asked = link.asked();
    let mut watches = asked.iter().filter(|call| call.method == CONSENT_WATCH);
    watches.next().is_some()
        && watches
            .next()
            .is_some_and(|call| call.params.get("cursor").is_none())
}

/// Has the new watch ask for an ordinary reread and waits, without a
/// frame, until the list it reads is answered. `then` runs before the window
/// takes that answer, so it can change what the next list is told.
fn reread<T>(w: &mut Window, link: &Recorder, reopened: &Events, then: impl FnOnce() -> T) -> T {
    let answered = link.answered(LIST);
    reopened.send(br#"{"type":"reread"}"#.to_vec()).unwrap();
    wait_without_poll("the ordinary reread answered", || {
        link.answered(LIST) > answered
    });
    let value = then();
    w.until("the ordinary reread clears the failure", |s| {
        !list_failed(s)
    });
    value
}

/// Frames in which nothing new is read: `lists` pending lists and `status`
/// registration reads in all.
#[track_caller]
fn quiet(w: &mut Window, link: &Recorder, lists: usize, status: usize) {
    for _ in 0..5 {
        w.rt.frame(0.);
        assert_eq!((list_calls(link), reads(link)), (lists, status));
    }
}

const ANSWER: &str = "consent.answer";

fn answer_calls(link: &Recorder) -> usize {
    link.asked()
        .iter()
        .filter(|call| call.method == ANSWER)
        .count()
}

/// Gives the first window a gate that has been active and unmoved for the
/// dwell, as a person's would be.
fn settle_gate(w: &mut Window) {
    w.rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::default();
        crate::gate::focus(s, true, tx);
    });
    w.rt.frame(alfonso_core::gate::DWELL.as_secs_f64() + 0.1);
    w.rt.frame(0.);
}

#[test]
fn a_watch_failure_lets_the_open_review_prove_its_identical_card_once_more() {
    use crate::screen_tests::{click, rect_of};

    let (mut w, link, events, reopened) = review_before_a_watch_failure();
    settle_gate(&mut w);
    let serial = opened_serial(w.state());
    let before = offered(w.state());
    // A press on Decline begins before the failure and is held through it.
    let rect = rect_of(&w.rt, "permission-answer-2").unwrap();
    let [x, y, width, height] = rect;
    let point = (x + width / 2., y + height / 2.);
    let _ = crate::gate::take_authorized();
    w.rt.pointer_down(point.0, point.1);
    w.rt.frame(0.);

    fail_watch(&mut w, &link, events);
    assert_eq!(
        offered(w.state()),
        (None, None),
        "the failure ends the rows"
    );
    quiet(&mut w, &link, 1, 2);

    // The ordinary reread lists the identical card. Only then does the
    // review's new visit list it, once, here held.
    let held = reread(&mut w, &link, &reopened, || link.pause_reply(LIST));
    w.until("the new visit's own list", |_| list_calls(&link) == 3);
    for _ in 0..5 {
        w.rt.frame(0.);
        assert_eq!(offered(w.state()), (None, None), "no rows while held");
    }
    quiet(&mut w, &link, 3, 2);
    held.send(()).unwrap();
    w.until("fresh rows on the same review", both_offered);
    let fresh = offered(w.state());
    assert!(
        fresh.0 != before.0 && fresh.1 != before.1,
        "{fresh:?} {before:?}"
    );
    assert_eq!(opened_serial(w.state()), serial);
    assert!(observed(w.state(), A, ID));
    // The registration read before the failure still vouches for the key.
    quiet(&mut w, &link, 3, 2);
    assert_read_only_transcript(&link, 3);
    // An ordinary delivery of the identical card with no failure before it
    // forms no further visit.
    let delivered = w.state().data.approvals.observation;
    reopened.send(changed(&card(ID), 43)).unwrap();
    w.until("the identical card delivered again", |s| {
        s.data.approvals.observation > delivered
    });
    quiet(&mut w, &link, 3, 2);
    assert!(both_offered(w.state()));

    // The press held from before the failure does nothing; a fresh one
    // answers once.
    assert_eq!(rect_of(&w.rt, "permission-answer-2"), Some(rect));
    w.rt.pointer_up(point.0, point.1);
    w.rt.frame(0.);
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(answer_calls(&link), 0);
    let mut declined = card(ID);
    declined["state"] = json!("answered");
    declined["answeredChoiceId"] = json!("decline");
    declined["answeredAtMs"] = json!(NOW);
    declined["answeredDevice"] = json!(TEST_DEVICE_FINGERPRINT);
    link.reply_when(
        ANSWER,
        json!({}),
        serde_json::to_vec(&json!({
            "result": {"ok": true, "alreadyAnswered": false, "elicitation": declined}
        }))
        .unwrap(),
    );
    click(&mut w.rt, rect);
    w.until("the fresh press's answer closes the review", |s| {
        opened_serial(s) == 0
    });
    assert_eq!(answer_calls(&link), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn a_new_visit_whose_list_does_not_confirm_the_card_ends_without_another() {
    let (mut w, link, events, reopened) = review_before_a_watch_failure();
    let serial = opened_serial(w.state());
    fail_watch(&mut w, &link, events);
    reread(&mut w, &link, &reopened, || {
        link.replace_reply_when(LIST, json!({}), br#"{"result":{"records":[]}}"#)
    });
    w.until("the new visit's list settled", |s| {
        list_calls(&link) == 3 && keys(s).grant_lists.is_empty()
    });
    quiet(&mut w, &link, 3, 2);
    assert_eq!(offered(w.state()), (None, None));
    assert_eq!(opened_serial(w.state()), serial);
    assert!(!observed(w.state(), A, ID));
    assert!(w.state().data.approvals.grant_eligible(Some(A), ID, NOW));

    // Positive control: reopening the review proves the card with a list
    // that confirms it.
    link.replace_reply_when(LIST, json!({}), &body(&[ID]));
    w.close();
    w.open(ID);
    w.until("both answers on the reopened review", both_offered);
    quiet(&mut w, &link, 4, 2);
    assert_read_only_transcript(&link, 4);
}

#[test]
fn a_failure_and_its_reread_taken_in_one_poll_let_the_open_review_prove_its_card() {
    let (mut w, link, events, reopened) = review_before_a_watch_failure();
    let serial = opened_serial(w.state());
    let before = offered(w.state());
    // The watch reports its failure, and a new one reads the whole list on its
    // own; the window takes none of it until its next frame.
    drop(events);
    wait_without_poll("the new watch", || watched_anew(&link));
    let posted = arrivals(&w);
    let answered = link.answered(LIST);
    reopened.send(br#"{"type":"reread"}"#.to_vec()).unwrap();
    wait_without_poll("the reread answered and in the mailbox", || {
        link.answered(LIST) > answered && arrivals(&w) > posted
    });
    assert!(!list_failed(w.state()) && observed(w.state(), A, ID));
    assert_eq!(offered(w.state()), before, "nothing taken yet");

    // One frame takes the failure and the reread together: no poll ever
    // finds the list failing.
    w.rt.frame(0.);
    assert!(!list_failed(w.state()));
    assert!(
        !observed(w.state(), A, ID),
        "the failure retired the evidence"
    );
    w.until("the new visit's own list", |_| list_calls(&link) == 3);
    w.until("fresh rows on the same review", |s| {
        both_offered(s) && offered(s).1 != before.1
    });
    assert_eq!(opened_serial(w.state()), serial);
    quiet(&mut w, &link, 3, 2);
    assert_read_only_transcript(&link, 3);
}

#[test]
fn a_review_covered_through_a_failure_and_its_reread_proves_its_card_once_it_is_back() {
    for reopen in [false, true] {
        let (mut w, link, events, reopened) = review_before_a_watch_failure();
        w.cover();
        w.until("the cover takes the rows", |s| offered(s) == (None, None));
        fail_watch(&mut w, &link, events);
        reread(&mut w, &link, &reopened, || ());
        // A covered review reads nothing: one list for its first visit and
        // the ordinary reread.
        quiet(&mut w, &link, 2, 2);
        w.close(); // uncover the review
        if reopen {
            w.close();
            w.open(ID);
        }
        w.until("both answers on the review", both_offered);
        quiet(&mut w, &link, 3, 2);
        assert_read_only_transcript(&link, 3);
    }
}
