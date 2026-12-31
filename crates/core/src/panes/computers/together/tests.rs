use super::super::one_step::Standing;
use super::*;
use crate::wire::paired_approval::registration::ApprovalPublicKey;

const SERVER: &str = "9d4177b0e2c51a0844f6b3d9c07e5a12";
const WINDOW: u64 = 7;

fn key(byte: u8) -> ApprovalKey {
    let mut public = [byte; 65];
    public[0] = 4;
    ApprovalKey::from_public(ApprovalPublicKey::P256(&public)).unwrap()
}

fn along(approval: Option<KeyAlong>) -> Along {
    Along {
        device_key: "ab".repeat(32),
        approval,
        computers: None,
    }
}

fn held() -> Along {
    along(Some(KeyAlong::Held(key(9))))
}

fn with_app(key: Option<ApprovalKey>) -> Action {
    Action::Confirm(Allows {
        app: Some(WithApp {
            device_key: "ab".repeat(32),
            approval_key: key.map(|key| key.base64()),
        }),
        introductions: false,
        take_place_of: None,
    })
}

fn after(start: Instant, seconds: u64) -> Instant {
    start + Duration::from_secs(seconds)
}

fn pressed(along: Along) -> Together {
    Together::pressed(SERVER.into(), WINDOW, along).0
}

/// The computers are paired and the app's own request went out.
fn opening(along: Along, now: Instant) -> Together {
    let mut this = pressed(along);
    let paired = Event::Paired { typed: false };
    assert_eq!(this.apply(paired, now), Some(Action::OpenBatch));
    this
}

/// The app is added and its approval key's confirmation went out.
fn confirming(now: Instant) -> Together {
    let mut this = opening(held(), now);
    assert_eq!(this.apply(reported(Report::Opened), now), None);
    let added = this.apply(reported(Report::Added), now);
    assert_eq!(added, Some(Action::ConfirmKey));
    this
}

fn reported(report: Report) -> Event {
    Event::BatchReported(report)
}

fn refused(refusal: Refusal) -> Event {
    reported(Report::Refused(Failure::Refused(refusal)))
}

fn unreachable() -> Event {
    refused(Refusal::PeerUnreachable { retryable: true })
}

fn answered(code: Option<&str>) -> Event {
    Event::Answered(Err(Unconfirmed {
        code: code.map(Into::into),
        words: "why".into(),
    }))
}

fn every_event() -> Vec<Event> {
    vec![
        Event::KeyMade(Some(key(9))),
        Event::Answered(Ok(())),
        answered(Some("fed_not_authorized")),
        answered(None),
        Event::Paired { typed: false },
        Event::NotPaired,
        reported(Report::Opened),
        reported(Report::Added),
        reported(Report::Unknown),
        unreachable(),
        Event::ListRead,
        Event::KeyAnswered(KeyAnswer::NotYet),
        Event::KeyAnswered(KeyAnswer::Registered),
        Event::EpochChanged,
        Event::Tick,
        Event::Stopped,
    ]
}

/// Whatever happens next, nothing goes out any more.
fn is_over(mut this: Together, now: Instant) {
    assert!(this.end().is_some());
    assert_eq!(this.due(), None);
    for event in every_event() {
        let said = format!("{event:?}");
        assert_eq!(this.apply(event, after(now, 60)), None, "{said}");
    }
}

fn goes(facts: Facts<'_>) -> Option<Option<KeyAlong>> {
    Along::of(facts).map(|along| along.approval)
}

#[test]
fn the_app_goes_along_only_when_it_can_and_its_key_only_when_nobody_is_asked() {
    let found = Slot::Found(key(9));
    let with = |system, approval| Facts {
        system,
        device_key: Some("ab".repeat(32)),
        paired: false,
        busy: false,
        approval,
        computers: None,
    };
    let held = Some(Some(KeyAlong::Held(key(9))));
    assert_eq!(goes(with(System::Mac, Some(&found))), held);
    assert_eq!(goes(with(System::Windows, Some(&found))), held);
    let missing = Slot::Missing;
    let to_make = Some(Some(KeyAlong::ToMake));
    assert_eq!(goes(with(System::Mac, Some(&missing))), to_make);
    // Windows Hello would ask while it makes one.
    assert_eq!(goes(with(System::Windows, Some(&missing))), Some(None));
    // Not looked at yet, half made or locked: Set up comes at the end.
    assert_eq!(goes(with(System::Mac, None)), Some(None));
    let half = Slot::HalfMade(None);
    assert_eq!(goes(with(System::Mac, Some(&half))), Some(None));

    assert_eq!(goes(with(System::Linux, Some(&found))), None);
    let mut facts = with(System::Mac, Some(&found));
    facts.device_key = None;
    assert_eq!(goes(facts), None, "not in the account");
    let mut facts = with(System::Mac, Some(&found));
    facts.paired = true;
    assert_eq!(goes(facts), None, "paired already");
    let mut facts = with(System::Mac, Some(&found));
    facts.busy = true;
    assert_eq!(goes(facts), None, "another pairing runs");
}

/// The whole way: one confirmation, one request for the app, one for its key,
/// each once and only after the one before had its answer.
#[test]
fn one_press_sends_each_step_once_and_in_order() {
    let now = Instant::now();
    let (mut this, first) = Together::pressed(SERVER.into(), WINDOW, along(Some(KeyAlong::ToMake)));
    assert_eq!(first, Action::MakeKey);
    let made = this.apply(Event::KeyMade(Some(key(9))), now);
    assert_eq!(made, Some(with_app(Some(key(9)))));
    assert!(!this.under_way());
    assert_eq!(this.apply(Event::Answered(Ok(())), now), None);
    let paired = Event::Paired { typed: false };
    assert_eq!(this.apply(paired.clone(), now), Some(Action::OpenBatch));
    assert_eq!(this.apply(paired, now), None);
    assert!(this.under_way());
    assert_eq!(this.apply(reported(Report::Opened), now), None);
    let added = this.apply(reported(Report::Added), now);
    assert_eq!(added, Some(Action::ConfirmKey));
    assert_eq!(this.apply(reported(Report::Added), now), None);
    let set_up = Event::KeyAnswered(KeyAnswer::Registered);
    assert_eq!(this.apply(set_up, now), None);
    assert_eq!(this.end(), Some(&End::Added));
    is_over(this, now);
}

/// The watch can say "paired" before the confirmation's own answer comes.
#[test]
fn paired_before_the_answer_goes_on_and_the_answer_changes_nothing() {
    let now = Instant::now();
    let mut this = opening(held(), now);
    assert_eq!(this.apply(Event::Answered(Ok(())), now), None);
    assert_eq!(this.apply(answered(Some("fed_bad_request")), now), None);
    assert!(this.under_way());
}

#[test]
fn a_key_that_cant_be_made_is_left_out() {
    let now = Instant::now();
    let mut this = pressed(along(Some(KeyAlong::ToMake)));
    let asked = this.apply(Event::KeyMade(None), now);
    assert_eq!(asked, Some(with_app(None)));
    this.apply(Event::Paired { typed: false }, now);
    this.apply(reported(Report::Opened), now);
    assert_eq!(this.apply(reported(Report::Added), now), None);
    assert_eq!(this.end(), Some(&End::Added));
}

/// Connected Devices turned the app down before it asked anybody: the two
/// computers alone are asked for, once.
#[test]
fn a_refusal_of_the_app_asks_once_more_without_it() {
    let now = Instant::now();
    for code in [
        "fed_not_authorized",
        "fed_bad_request",
        "fed_not_account_device",
        "fed_class_not_allowed",
        "fed_not_enrolled",
        "fed_target_unavailable",
    ] {
        let mut this = pressed(held());
        let alone = this.apply(answered(Some(code)), now);
        assert_eq!(alone, Some(Action::Confirm(Allows::default())), "{code}");
        assert_eq!(this.end(), Some(&End::Early));
        is_over(this, now);
    }
}

/// What the person ticked goes in the one answer, and stays allowed where
/// only the app was turned down.
#[test]
fn the_tick_goes_with_the_app_and_without_it() {
    for (computers, introductions) in [(None, false), (Some(false), false), (Some(true), true)] {
        let along = Along {
            computers,
            ..held()
        };
        let (mut this, first) = Together::pressed(SERVER.into(), WINDOW, along);
        let Action::Confirm(allows) = first else {
            panic!("the answer goes first");
        };
        assert!(allows.app.is_some());
        assert_eq!(allows.introductions, introductions);
        let alone = this.apply(answered(Some("fed_not_authorized")), Instant::now());
        let expected = Allows {
            app: None,
            introductions,
            take_place_of: None,
        };
        assert_eq!(alone, Some(Action::Confirm(expected)));
    }
}

/// The person's no, and every other refusal, is the end of the attempt.
#[test]
fn a_no_asks_nothing_again() {
    let now = Instant::now();
    for code in [
        "fed_operator_confirmation_refused",
        "fed_operator_app_only",
        "fed_pairing_not_pending",
        "fed_operator_confirmation_stale",
        "anything_new",
    ] {
        let mut this = pressed(held());
        assert_eq!(this.apply(answered(Some(code)), now), None, "{code}");
        is_over(this, now);
    }
}

/// An answer that never came is never followed by the same request: the
/// pairing's own watch says how it ended.
#[test]
fn a_lost_confirmation_waits_for_the_pairing_itself() {
    let now = Instant::now();
    let mut this = pressed(held());
    assert_eq!(this.apply(answered(None), now), None);
    assert_eq!(this.end(), None);
    let paired = this.clone().apply(Event::Paired { typed: false }, now);
    assert_eq!(paired, Some(Action::OpenBatch));
    assert_eq!(this.apply(Event::NotPaired, now), None);
    is_over(this, now);
}

/// Where the system asks no question, its yes covers the computers alone.
#[test]
fn a_pairing_without_the_systems_question_adds_nothing() {
    let now = Instant::now();
    let mut this = pressed(held());
    assert_eq!(this.apply(Event::Paired { typed: true }, now), None);
    assert_eq!(this.end(), Some(&End::NotAdded(None)));
    is_over(this, now);
}

/// A computer that isn't connected yet is asked again after one second, two,
/// then three each time, and not once the yes is about to run out.
#[test]
fn a_computer_not_connected_yet_is_asked_again_for_110_seconds() {
    let now = Instant::now();
    let mut this = opening(held(), now);
    let mut at = Vec::new();
    let mut clock = now;
    loop {
        assert_eq!(this.apply(unreachable(), clock), None);
        let Some(due) = this.due() else {
            break;
        };
        let early = due - Duration::from_millis(1);
        assert_eq!(this.apply(Event::Tick, early), None);
        assert_eq!(this.apply(Event::Tick, due), Some(Action::OpenBatch));
        assert_eq!(this.apply(Event::Tick, due), None, "sent twice");
        at.push((due - now).as_secs());
        clock = due;
    }
    assert_eq!(at[..5], [1, 3, 6, 9, 12]);
    assert_eq!(at.last(), Some(&108));
    assert_eq!(this.end(), Some(&End::NotAdded(Some(not_connected()))));
    is_over(this, now);
}

/// A computer asleep past the time sends nothing when it wakes.
#[test]
fn a_try_that_comes_due_too_late_isnt_sent() {
    let now = Instant::now();
    let mut this = opening(held(), now);
    this.apply(unreachable(), now);
    let mut last = this.clone();
    assert_eq!(
        last.apply(Event::Tick, after(now, 110)),
        Some(Action::OpenBatch)
    );
    assert_eq!(this.apply(Event::Tick, after(now, 111)), None);
    is_over(this, now);
}

/// A yes that no longer counts leads back to the button without a word of
/// blame; any other refusal says why.
#[test]
fn a_refused_request_for_the_app_leads_back_to_its_button() {
    let now = Instant::now();
    let mut stale = opening(held(), now);
    assert_eq!(stale.apply(refused(Refusal::ConfirmationStale), now), None);
    assert_eq!(stale.end(), Some(&End::NotAdded(None)));
    is_over(stale, now);
    for failure in [
        Failure::Refused(Refusal::Busy),
        Failure::Refused(Refusal::PeerUnreachable { retryable: false }),
        Failure::Unavailable,
    ] {
        let mut this = opening(held(), now);
        let event = reported(Report::Refused(failure.clone()));
        assert_eq!(this.apply(event, now), None);
        assert_eq!(this.end(), Some(&End::NotAdded(Some(failure))));
        is_over(this, now);
    }
}

/// An answer about the app that was lost is followed by a read, never by a
/// second request. If the account then says that the app is paired, the rest
/// takes a press.
#[test]
fn a_lost_answer_about_the_app_is_read() {
    let now = Instant::now();
    let lost = reported(Report::Refused(Failure::OutcomeUnknown));
    for (opened, event) in [(false, lost), (true, reported(Report::Unknown))] {
        let mut this = opening(held(), now);
        if opened {
            this.apply(reported(Report::Opened), now);
        }
        assert_eq!(this.apply(event, now), Some(Action::ReadList));
        assert!(this.reads_list());
        let mut paired = this.clone();
        assert_eq!(paired.apply(Event::ListRead, now), None);
        assert_eq!(paired.end(), Some(&End::Added));
        is_over(paired, now);
        assert_eq!(this.apply(Event::Tick, after(now, 5)), None);
        assert_eq!(this.end(), Some(&End::NotAdded(None)));
        is_over(this, now);
    }
}

/// Until the other computer added the app, its approval key doesn't go, and
/// not at all once the computer turned the app away or the time is over.
#[test]
fn the_key_never_goes_before_the_app_was_added() {
    let now = Instant::now();
    let mut this = opening(held(), now);
    for event in [
        reported(Report::Opened),
        Event::Tick,
        Event::ListRead,
        Event::KeyAnswered(KeyAnswer::NotYet),
    ] {
        assert_ne!(this.apply(event, now), Some(Action::ConfirmKey));
    }
    let mut late = this.clone();
    let added = late.apply(reported(Report::Added), after(now, 111));
    assert_eq!(added, None);
    assert_eq!(late.end(), Some(&End::Added));
    let failed = Failed::of_app("server", "No.".into(), false, true);
    let event = reported(Report::NotAdded(failed.clone()));
    assert_eq!(this.apply(event, now), None);
    assert_eq!(this.end(), Some(&End::Failed(failed)));
    is_over(this, now);
}

/// Once the app is added, however its key fares, the row goes on with it
/// added.
#[test]
fn the_key_is_asked_again_only_while_nothing_ran() {
    let now = Instant::now();
    let mut this = confirming(now);
    this.apply(Event::KeyAnswered(KeyAnswer::NotYet), now);
    assert_eq!(this.due(), Some(after(now, 1)));
    assert!(!this.follows_key());
    let again = this.apply(Event::Tick, after(now, 1));
    assert_eq!(again, Some(Action::ConfirmKey));
    let mut late = this.clone();
    late.apply(Event::KeyAnswered(KeyAnswer::NotYet), after(now, 109));
    assert_eq!(late.end(), Some(&End::Added));
    this.apply(Event::KeyAnswered(KeyAnswer::Ended), now);
    assert_eq!(this.end(), Some(&End::Added));
    is_over(this, now);
}

/// "Not now", and a connection that broke, stop everything that wasn't sent,
/// wherever it stands.
#[test]
fn nothing_goes_out_after_not_now_or_a_lost_connection() {
    let now = Instant::now();
    let mut adding = opening(held(), now);
    adding.apply(reported(Report::Opened), now);
    let mut open_again = opening(held(), now);
    open_again.apply(unreachable(), now);
    let mut key_again = confirming(now);
    key_again.apply(Event::KeyAnswered(KeyAnswer::NotYet), now);
    for (this, stops, end) in [
        (
            pressed(along(Some(KeyAlong::ToMake))),
            Some(Action::NotSent),
            End::Early,
        ),
        (pressed(held()), None, End::Early),
        (
            opening(held(), now),
            Some(Action::StopBatch),
            End::NotAdded(None),
        ),
        (adding, Some(Action::StopBatch), End::NotAdded(None)),
        (open_again, None, End::NotAdded(None)),
        (confirming(now), Some(Action::StopKey), End::Added),
        (key_again, None, End::Added),
    ] {
        for event in [Event::Stopped, Event::EpochChanged] {
            let mut this = this.clone();
            assert_eq!(this.apply(event, now), stops, "{this:?}");
            assert_eq!(this.end(), Some(&end));
            is_over(this, now);
        }
    }
}

/// How the app's own side ended, in the words its card has for it.
#[test]
fn each_end_of_the_apps_side_leads_on() {
    let of = |standing| Report::of("laptop", "server", "9d4177b0", &standing);
    assert_eq!(of(Standing::Waiting), None);
    assert_eq!(of(Standing::Pairing), None);
    assert_eq!(of(Standing::Paired), Some(Report::Added));
    assert_eq!(of(Standing::AlreadyPaired), Some(Report::Added));
    assert_eq!(
        of(Standing::NoAnswer { check: None }),
        Some(Report::Unknown)
    );
    for (standing, words, danger, not_allowed) in [
        (
            Standing::Expired,
            "The time to finish pairing ran out.",
            false,
            false,
        ),
        (
            Standing::Intercepted,
            "Its connection didn’t match what this app saw.",
            true,
            false,
        ),
        (
            Standing::NotAllowed,
            "server doesn’t let laptop add apps for it. On server, turn on “Add desktop apps” \
             for laptop in Computers, then try again.",
            false,
            true,
        ),
    ] {
        let failed = Failed::of_app("server", words.into(), danger, not_allowed);
        assert_eq!(of(standing), Some(Report::NotAdded(failed)));
    }
}
