use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::value::RawValue;

use super::*;

#[derive(Deserialize)]
struct Fixture<'a> {
    #[serde(borrow)]
    cases: Vec<Case<'a>>,
}

#[derive(Deserialize)]
struct Case<'a> {
    #[serde(borrow)]
    paired_desktop_list: Recording<'a>,
}

#[derive(Deserialize)]
struct Recording<'a> {
    #[serde(borrow)]
    reply: &'a RawValue,
}

pub(super) fn migration() -> (&'static [u8], consent::Card) {
    let fixture: Fixture<'_> = serde_json::from_str(include_str!(
        "../../../../../fixtures/bot-grants-served-v1/cases.json"
    ))
    .unwrap();
    let bytes = fixture.cases[1].paired_desktop_list.reply.get().as_bytes();
    let (mut cards, more, skipped) = consent::page(bytes).unwrap();
    assert_eq!(cards.len(), 1);
    assert!(more.is_none() && skipped.is_empty());
    (bytes, cards.pop().unwrap())
}

#[test]
fn only_the_registered_key_and_the_reviewed_bot_prompt_can_sign_the_migration() {
    use alfonso_approval_key::CheckOutcome;
    use alfonso_core::{
        gate::Press,
        grant_approval::{Current, Decision, Refusal, Rules, SignError, Started},
        wire::app_confirm,
    };
    use subc_client_rs::{AppConfirmAction, AppConfirmTargets};

    let (mut w, link, _) = Window::paired(false);
    let (bytes, card) = migration();
    show(&mut w, Some(A), vec![card.clone()], &card.id);
    link.reply_when(LIST, list_params(None), bytes);
    w.open(&card.id);
    w.await_proof(Some(A));
    let s = w.state();
    confirmed(s, Some(A), &card);
    let keys = keys(s);
    let device = keys.current_device();
    let routes = s.live.as_ref().unwrap().routes(
        &s.data.sign_ins_transport_epoch,
        Shown::peek(&s.data.computers),
        Shown::peek(&s.data.computer_bindings),
        device.as_ref(),
    );
    let current = Current {
        approvals: &s.data.approvals,
        registration: &keys.registration,
        routes: &routes,
        zone: &chrono::Utc,
        now_ms: NOW,
    };
    let mut rules = Rules::default();
    let opening = rules.open(&current, 0, &card.id).unwrap();
    let now = Instant::now();
    let mut gate = Gate::settled(now);
    let attempts = Arc::new(AtomicUsize::new(0));
    let expected = AppConfirmAction::ApproveGrant {
        targets: AppConfirmTargets::Names(vec![
            "Unknown computer ‹10000000›".into(),
            "Unknown computer ‹20000000›".into(),
        ]),
        summary: "Keep what your bots can do today? (37 permissions)".into(),
    };
    let mut sign = |opener, action: AppConfirmAction, outcome| {
        let intent = rules.prepare(&current, &opening, Decision::Allow).unwrap();
        assert!(app_confirm::approve_bot_permissions(intent.confirmation().unwrap()) == expected);
        gate.authorize(intent.operation().clone(), Press::Direct, now)
            .unwrap();
        let Started::Sign(job) = rules.start(&current, &mut gate, now, intent).unwrap() else {
            panic!("Allow needs a signature")
        };
        let mut store = store::Store::default();
        let count = attempts.clone();
        let expected = expected.clone();
        store.check_in_memory = Some(Arc::new(move |actual| {
            assert!(actual == expected);
            count.fetch_add(1, Ordering::SeqCst);
            outcome
        }));
        let signer = store::Signer::new(store, opener, System::Linux, None, action, None).unwrap();
        rules.signing_finished(&current, job.run(&signer)).map(drop)
    };
    let approve = CheckOutcome::Approved;
    for targets in [
        AppConfirmTargets::EveryComputer,
        AppConfirmTargets::Names(vec!["Changed".into()]),
    ] {
        let wrong = AppConfirmAction::ApproveGrant {
            targets,
            summary: "Keep what your bots can do today? (37 permissions)".into(),
        };
        assert_eq!(
            sign(keys.opener.clone(), wrong, approve),
            Err(Refusal::Signing(SignError::Failed))
        );
    }
    let other = MemoryStore::default();
    other
        .open(KeyForm::P256, GuardKind::PasswordOnly)
        .make_approval_if_absent(&store::slot())
        .unwrap();
    let changed = store::Opener::Memory(other, KeyForm::P256, GuardKind::PasswordOnly);
    assert_eq!(
        sign(changed, expected.clone(), approve),
        Err(Refusal::Signing(SignError::Failed))
    );
    assert_eq!(attempts.load(Ordering::SeqCst), 0);
    assert_eq!(
        sign(
            keys.opener.clone(),
            expected.clone(),
            CheckOutcome::CancelledOrDeclined
        ),
        Err(Refusal::Signing(SignError::Cancelled))
    );
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(sign(keys.opener.clone(), expected.clone(), approve), Ok(()));
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_read_only_transcript(&link, 1);
}

fn observation<'a>(s: &'a App, origin: Option<&str>, id: &str) -> Option<(&'a consent::Card, u64)> {
    let data = &s.data;
    let device = keys(s).current_device();
    let routes = s.live.as_ref()?.routes(
        &data.sign_ins_transport_epoch,
        Shown::peek(&data.computers),
        Shown::peek(&data.computer_bindings),
        device.as_ref(),
    );
    let route = match origin {
        None => routes.here(),
        Some(computer) => routes.paired(computer),
    }?;
    data.approvals
        .observed_grant(&route, id, &routes, &keys(s).registration)
}

#[derive(Debug, PartialEq)]
struct Display {
    cards: BTreeMap<String, consent::Card>,
    read: bool,
    failed: Option<String>,
    there: Option<consent::Listed>,
    observation: u64,
    observed: BTreeMap<String, u64>,
    cards_left: Vec<(String, String)>,
    version: u64,
}

fn snapshot(s: &App, origin: Option<&str>) -> Display {
    let approvals = &s.data.approvals;
    Display {
        cards: approvals.cards.clone(),
        read: approvals.read,
        failed: approvals.failed.clone(),
        there: origin
            .and_then(|computer| approvals.listed_on(computer))
            .cloned(),
        observation: approvals.observation,
        observed: approvals.observed.clone(),
        cards_left: keys(s).cards_left.clone(),
        version: Shown::version(approvals),
    }
}

fn show(w: &mut Window, origin: Option<&str>, records: Vec<consent::Card>, id: &str) {
    w.rt.update(|s, _| {
        assert!(!keys(s).manual_replies);
        display(s, origin, records);
        assert!(s.data.approvals.grant_eligible(origin, id, NOW));
        assert!(
            observation(s, origin, id).is_none(),
            "display alone is not proof"
        );
    });
}

#[track_caller]
fn quiet_frames(w: &mut Window) {
    for _ in 0..3 {
        w.rt.frame(0.);
        assert!(keys(w.state()).grant_lists.is_empty());
    }
}

fn confirmed(s: &App, origin: Option<&str>, original: &consent::Card) -> u64 {
    let (observed, opening) = observation(s, origin, &original.id).expect("corroborated row");
    // Card equality includes the raw fingerprint. Corroboration accepted the
    // received row only because its fingerprint also matched the displayed one.
    assert_eq!(observed, original);
    opening
}

fn local_transcript(daemon: &StatusService, status: usize, lists: &[Value]) {
    assert_eq!(daemon.asked(LOCAL), status);
    assert_eq!(daemon.params(LOCAL), vec![json!({}); status]);
    assert_eq!(daemon.params(LIST), lists);
    let operations = daemon.operations();
    assert!(
        operations.iter().all(|op| matches!(
            op.as_str(),
            LOCAL | LIST | "route.open" | "server.describe" | DEVICES | COMPUTERS
        )),
        "unexpected local operations: {operations:?}"
    );
}

#[test]
fn the_reported_local_consumer_corroborates_the_raw_record_when_registration_is_ready() {
    let runtime = daemon_runtime();
    let mut w = Window::new();
    let (bytes, original) = migration();
    let params = list_params(None);
    let daemon = StatusService::with_lists(
        &runtime,
        json!({"registered": true, "fingerprint": w.approval, "registered_at_ms": 100}),
        vec![
            (params.clone(), bytes.to_vec()),
            (params.clone(), bytes.to_vec()),
        ],
    );
    let epoch = daemon.consumer.current_epoch();
    w.rt.update(|s, _| {
        install_local(s, &daemon);
        report(s, epoch + 1);
        s.panes.computers.account.key_for_test = Some(AccountKey::Gone);
    });
    show(&mut w, None, vec![original.clone()], &original.id);
    w.open(&original.id);
    quiet_frames(&mut w);
    local_transcript(&daemon, 0, &[]);
    assert!(observation(w.state(), None, &original.id).is_none());
    w.close();
    w.rt.update(|s, _| report(s, epoch));
    let ready = w.await_proof(None);
    let before = snapshot(w.state(), None);
    quiet_frames(&mut w);
    local_transcript(&daemon, 1, &[]);

    w.open(&original.id);
    w.until("the recorded grant over the reported local consumer", |s| {
        observation(s, None, &original.id).is_some()
    });
    let opening = confirmed(w.state(), None, &original);
    quiet_frames(&mut w);
    assert_eq!(snapshot(w.state(), None), before);
    assert_eq!(proof(w.state(), None), Some(ready));
    local_transcript(&daemon, 1, std::slice::from_ref(&params));

    w.close();
    w.open(&original.id);
    quiet_frames(&mut w);
    assert_eq!(confirmed(w.state(), None, &original), opening);
    local_transcript(&daemon, 1, std::slice::from_ref(&params));

    // A report can drop and return in the same drain even though the
    // consumer still has the same allocation and epoch.
    let mut old = Visit::new(w.state(), &original.id, &WritePlace::Here).unwrap();
    assert_eq!(old.opening, Some(opening));
    w.rt.update(|s, _| {
        let live = s.live.as_ref().unwrap();
        live.queue_for_test(|data| connection_changed(data, ConnectionState::Dropped));
        live.queue_for_test(move |data| {
            connection_changed(data, ConnectionState::Restored { epoch })
        });
    });
    w.rt.frame(0.);
    assert!(!old.current(&w.state().data, &original.id));
    assert!(observation(w.state(), None, &original.id).is_none());
    w.await_proof(None);
    quiet_frames(&mut w);
    local_transcript(&daemon, 2, std::slice::from_ref(&params));

    w.close();
    w.open(&original.id);
    w.until("a new opening corroborated after the disconnect", |s| {
        observation(s, None, &original.id).is_some()
    });
    assert_ne!(confirmed(w.state(), None, &original), opening);
    assert_eq!(snapshot(w.state(), None), before);
    local_transcript(&daemon, 2, &[params.clone(), params]);
}

#[test]
fn the_filing_link_requires_the_original_record_bytes_and_reads_status_once() {
    let (mut w, a, b) = Window::paired(true);
    let b = b.unwrap();
    let (bytes, original) = migration();
    show(&mut w, Some(A), vec![original.clone()], &original.id);
    let before = snapshot(w.state(), Some(A));
    quiet_frames(&mut w);
    assert_read_only_transcript(&a, 0);

    let params = list_params(None);
    a.reply_when(
        LIST,
        params.clone(),
        br#"{"result":{"unchanged":true,"continuation":"never requested"}}"#.to_vec(),
    );
    w.open(&original.id);
    w.until("the invalid page to finish without proof", |s| {
        list_calls(&a) == 1 && keys(s).grant_lists.is_empty()
    });
    assert!(observation(w.state(), Some(A), &original.id).is_none());
    assert_eq!(snapshot(w.state(), Some(A)), before);
    w.no_card_read(&a, 1);
    assert_read_only_transcript(&a, 1);
    w.close();

    // The meaning of the JSON did not change, but serializing it again
    // changes the raw record. It must not be used to confirm the displayed row.
    let compact = serde_json::to_vec(&serde_json::from_slice::<Value>(bytes).unwrap()).unwrap();
    let (cards, _, _) = consent::page(&compact).unwrap();
    assert_eq!(cards[0].grant_review(), original.grant_review());
    assert_ne!(cards[0], original);
    a.replace_reply_when(LIST, params.clone(), &compact);
    w.open(&original.id);
    w.until("the mismatched list to finish without proof", |s| {
        list_calls(&a) == 2 && keys(s).grant_lists.is_empty()
    });
    assert!(observation(w.state(), Some(A), &original.id).is_none());
    assert_eq!(snapshot(w.state(), Some(A)), before);
    w.no_card_read(&a, 1);

    a.replace_reply_when(LIST, params, bytes);
    quiet_frames(&mut w);
    assert_read_only_transcript(&a, 2);
    w.close();
    w.open(&original.id);
    w.await_proof(Some(A));
    let opening = confirmed(w.state(), Some(A), &original);
    w.no_card_read(&a, 2);

    w.close();
    w.open(&original.id);
    quiet_frames(&mut w);
    assert_eq!(confirmed(w.state(), Some(A), &original), opening);
    assert_no_answer_controls(&mut w);
    assert_eq!(snapshot(w.state(), Some(A)), before);
    assert_eq!(reads(&a), 2);
    assert_eq!(reads(&b), 1);
    assert_read_only_transcript(&a, 3);
    assert_read_only_transcript(&b, 0);
}

#[test]
fn a_pairing_replacement_aborts_the_list_even_on_the_same_link_and_number() {
    use alfonso_core::approval_registration::Pairing;

    let (mut w, link, _) = Window::paired(false);
    let (bytes, original) = migration();
    show(&mut w, Some(A), vec![original.clone()], &original.id);
    link.reply_when(LIST, list_params(None), bytes);
    let release = link.pause_reply(LIST);
    w.open(&original.id);
    w.until("the list waiting on the original pairing", |s| {
        list_calls(&link) == 1 && keys(s).grant_lists.len() == 1
    });
    let at = number(w.state(), A);
    let stamp = keys(w.state())
        .registration
        .pairing_identity(A)
        .unwrap()
        .stamp()
        .clone();
    w.rt.update(|s, _| {
        s.data.approval_keys.registration_changed(|rules| {
            rules.unpair(A);
            rules.pair(Pairing {
                computer: A.into(),
                remote_static_key: "01".repeat(32),
                pairing_id: PAIRING.into(),
                device_key: TEST_DEVICE_KEY,
            });
        });
    });
    w.until("the flight aborted without a new link", |s| {
        keys(s).grant_lists.is_empty() && release.is_closed()
    });
    assert_eq!(number(w.state(), A), at);
    assert!(
        keys(w.state())
            .registration
            .pairing_identity(A)
            .unwrap()
            .stamp()
            != &stamp
    );
    assert!(observation(w.state(), Some(A), &original.id).is_none());
    w.no_card_read(&link, 1);
    assert_read_only_transcript(&link, 1);

    w.close();
    w.open(&original.id);
    w.await_proof(Some(A));
    confirmed(w.state(), Some(A), &original);
    assert_eq!(reads(&link), 2);
    assert_read_only_transcript(&link, 2);
}

#[test]
fn a_list_for_the_old_filing_cannot_confirm_a_card_that_moved_and_returned() {
    let (mut w, a, b) = Window::paired(true);
    let b = b.unwrap();
    let (bytes, original) = migration();
    show(&mut w, Some(A), vec![original.clone()], &original.id);
    a.reply_when(LIST, list_params(None), bytes);
    let late = a.pause_reply(LIST);
    w.open(&original.id);
    w.until("the list waiting on the filing computer", |s| {
        list_calls(&a) == 1 && keys(s).grant_lists.len() == 1
    });
    w.cover();
    w.rt.update(|s, _| {
        display(s, Some(A), vec![]);
        display(s, Some(B), vec![original.clone()]);
        assert_eq!(s.data.approvals.computer_of(&original.id), Some(B));
        display(s, Some(B), vec![]);
        display(s, Some(A), vec![original.clone()]);
    });
    late.send(()).unwrap();
    w.until("the old list settled under the restored filing", |s| {
        keys(s).grant_lists.is_empty()
    });
    assert!(observation(w.state(), Some(A), &original.id).is_none());
    w.close(); // uncover the visit formed before either move
    w.no_card_read(&a, 1);
    assert_read_only_transcript(&a, 1);
    assert_read_only_transcript(&b, 0);

    w.close();
    w.open(&original.id);
    w.await_proof(Some(A));
    confirmed(w.state(), Some(A), &original);
    assert_eq!(reads(&a), 2);
    assert_eq!(reads(&b), 1);
    assert_read_only_transcript(&a, 2);
    assert_read_only_transcript(&b, 0);
}

fn assert_no_answer_controls(w: &mut Window) {
    let prompts = Arc::new(AtomicUsize::new(0));
    let counted = prompts.clone();
    w.rt.update(|s, _| {
        s.data.approval_keys.store.check_in_memory = Some(Arc::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            alfonso_approval_key::CheckOutcome::CancelledOrDeclined
        }));
    });
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    w.rt.key(rune::KeyEvent::from(rune::Key::Enter));
    for key in ["option-1", "option-2", "permission-status"] {
        assert!(
            !w.rt
                .accessibility_action(key, rune::accesskit::Action::Click, None)
        );
    }
    quiet_frames(w);
    assert!(matches!(
        Shown::peek(&w.state().windows.first().dialog),
        Some(Dialog::Ask(_))
    ));
    assert!(crate::gate::take_attempted().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert!(keys(w.state()).test_planned().is_empty());
    assert_eq!(prompts.load(Ordering::SeqCst), 0);
}

fn ordinary() -> Value {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/basal-flow-install-cards-served-v1.2/phone-list-pending.json"
    ))
    .unwrap();
    let mut row = sample["result"]["records"][0].clone();
    row["elicitationId"] = json!("ordinary-review");
    row
}

#[test]
fn unobserved_cards_do_not_fetch_a_list_from_ineligible_windows() {
    let (mut w, link, _) = Window::paired(false);
    let (bytes, original) = migration();
    link.reply_when(LIST, list_params(None), bytes);
    let ordinary = decode(&ordinary());
    let ordinary_id = ordinary.id.clone();
    assert!(!ordinary.is_grant());
    assert_ne!(ordinary_id, original.id);
    show(
        &mut w,
        Some(A),
        vec![original.clone(), ordinary],
        &original.id,
    );
    quiet_frames(&mut w);

    w.open(&ordinary_id);
    assert!(!w.state().data.approvals.cards[&ordinary_id].is_grant());
    quiet_frames(&mut w);
    w.close();
    w.open(&original.id);
    w.rt.update(|s, _| {
        // A headless frame reports a visible viewport. Poll once with the
        // state a native hide event leaves, before drawing another frame.
        s.windows.first_mut().on_screen = false;
        super::super::poll(s, NOW);
        assert!(
            keys(s).grant_lists.is_empty(),
            "hidden window issued a list"
        );
        let window = s.windows.first_mut();
        window.on_screen = true;
        window.gate.look_only();
    });
    quiet_frames(&mut w);
    w.cover();
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    quiet_frames(&mut w);
    w.no_card_read(&link, 1);
    assert_read_only_transcript(&link, 0);

    // Reveal the same eligible visit so the earlier lack of calls cannot be
    // explained by an unusable route or a card the dialog would not review.
    w.close();
    w.await_proof(Some(A));
    confirmed(w.state(), Some(A), &original);
    assert_read_only_transcript(&link, 1);
}

#[test]
fn a_scripted_window_does_not_corroborate_its_visible_grant() {
    fn scripted() -> App {
        let run = crate::instance::Run::classify(true, false, true, true, false);
        App::with_windows(
            crate::state::Options {
                sample: true,
                ..Default::default()
            },
            None,
            run,
            run.clock(true),
            Default::default(),
        )
    }

    let size = (1200., 900.);
    let rt = crate::app_with_state(size, (720., 480.), scripted)
        .headless_runtime(size, rune::Env::new(false, 1.));
    let mut w = Window::over(rt);
    let runtime = daemon_runtime();
    let (bytes, original) = migration();
    let daemon = StatusService::with_lists(
        &runtime,
        json!({"registered": false}),
        vec![(list_params(None), bytes.to_vec())],
    );
    w.rt.update(|s, _| {
        install_local(s, &daemon);
        report(s, daemon.consumer.current_epoch());
    });
    // Startup asks about this computer’s key even in a look-only window.
    // One frame can queue that read without the service having seen it.
    w.until("the startup key status reply", |s| {
        keys(s).test_local_answers() == 1
    });
    local_transcript(&daemon, 1, &[]);
    assert!(w.state().run().looks_only() && !w.state().run().has_real_window());
    show(&mut w, None, vec![original.clone()], &original.id);
    w.open(&original.id);
    w.rt.update(|s, _| {
        let window = s.windows.first();
        assert!(window.on_screen && !window.gate.looks_only());
        let Some(Dialog::Ask(opened)) = Shown::peek(&window.dialog) else {
            panic!("the scripted review should be visible");
        };
        assert!(opened.permission_visit(s, NOW).is_some());
        super::super::poll(s, NOW);
        assert!(keys(s).grant_lists.is_empty());
    });
    assert_no_answer_controls(&mut w);
    assert!(observation(w.state(), None, &original.id).is_none());
    local_transcript(&daemon, 1, &[]);
}

#[test]
fn two_windows_share_one_two_page_flight_without_replacing_ordinary_cards() {
    let (mut w, link, _) = Window::paired(false);
    let unrelated = ordinary();
    let pending = decode(&unrelated);
    assert!(!pending.is_grant());
    let mut changed = unrelated.clone();
    changed["title"] = json!("A different title from the auxiliary list");
    assert_ne!(decode(&changed), pending);
    let mut missing = unrelated;
    missing["elicitationId"] = json!("ordinary-but-absent-from-auxiliary-list");
    show(
        &mut w,
        Some(A),
        vec![
            decode(&card(ID)),
            decode(&card(SECOND)),
            pending,
            decode(&missing),
        ],
        ID,
    );
    assert!(
        w.state()
            .data
            .approvals
            .grant_eligible(Some(A), SECOND, NOW)
    );
    let before = snapshot(w.state(), Some(A));

    let continuation = json!("synthetic second page");
    let first = json!({"result": {"records": [card(ID), changed], "continuation": continuation}});
    let second = json!({"result": {"records": [card(ID), card(SECOND)]}});
    let first_params = list_params(None);
    let second_params = list_params(Some(continuation));
    // The Recorder tests a subset of the fields, so the more specific
    // continuation reply comes first. The transcript checks full equality.
    link.reply_when(
        LIST,
        second_params.clone(),
        serde_json::to_vec(&second).unwrap(),
    );
    link.reply_when(
        LIST,
        first_params.clone(),
        serde_json::to_vec(&first).unwrap(),
    );
    let first = link.pause_reply(LIST);
    w.open(ID);
    w.until("the first page held on the filing link", |s| {
        list_calls(&link) == 1 && keys(s).grant_lists.len() == 1
    });
    w.open_other(SECOND);
    w.no_card_read(&link, 1);
    let s = w.state();
    let joined = s
        .windows
        .iter()
        .filter(|window| {
            let Some(Dialog::Ask(opened)) = Shown::peek(&window.dialog) else {
                return false;
            };
            opened
                .permission_visit(s, NOW)
                .is_some_and(|visit| visit.listed.is_some())
        })
        .count();
    assert_eq!(
        joined, 2,
        "both visits joined before the first page returned"
    );
    assert_paired_transcript(&link, std::slice::from_ref(&first_params));

    let second = link.pause_reply(LIST);
    first.send(()).unwrap();
    w.until("the second page requested with its continuation", |_| {
        list_calls(&link) == 2
    });
    assert!(observation(w.state(), Some(A), ID).is_none());
    assert!(observation(w.state(), Some(A), SECOND).is_none());
    w.no_card_read(&link, 1);
    assert_eq!(snapshot(w.state(), Some(A)), before);

    let status = link.pause_reply(PAIRED);
    second.send(()).unwrap();
    w.until(
        "both cards corroborated and one shared status read out",
        |s| {
            observation(s, Some(A), ID).is_some()
                && observation(s, Some(A), SECOND).is_some()
                && keys(s).card_read_out(A)
                && reads(&link) == 2
        },
    );
    assert_eq!(snapshot(w.state(), Some(A)), before);
    status.send(()).unwrap();
    w.await_proof(Some(A));
    w.no_card_read(&link, 2);
    assert_paired_transcript(&link, &[first_params, second_params]);
}
