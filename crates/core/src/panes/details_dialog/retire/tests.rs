//! Retire on an Alfonso a paired computer holds: the preview and the
//! cleanup read at that computer count work only from a successful reply
//! that agrees with itself, and the retirement's outcome leaves the
//! confirmation as each outcome means.

use std::time::{Duration, Instant};

use serde_json::Value;
use subc_client_rs::CallError;

use super::*;
use crate::panes::details_dialog::remote_actions::{Done, Outcome, Pair, Refusal, Unsent};
use crate::panes::details_dialog::shown_source::ComputerLink;

const AGENT: &str = "agent_aaaaaaaa";

fn recorded(file: &str) -> Value {
    serde_json::from_str(file).unwrap()
}

/// The reply a recorded `agent.open_work` read gives, as the decoder reads
/// it: its result, or its refusal.
fn open_work(record: &Value) -> Result<OpenWork, Failure> {
    let reply = &record["reply"];
    wire::open_work_reply(if reply.get("result").is_some() {
        Ok(serde_json::to_vec(reply).unwrap())
    } else {
        Err(CallError::Module(
            serde_json::from_value(reply.clone()).unwrap(),
        ))
    })
}

fn empty() -> Result<OpenWork, Failure> {
    open_work(&recorded(include_str!(
        "../../../../../../fixtures/agent-open-work-v1/empty.json"
    )))
}

fn seven() -> Result<OpenWork, Failure> {
    open_work(&recorded(include_str!(
        "../../../../../../fixtures/agent-open-work-v1/all-kinds.json"
    )))
}

/// The recorded refusal of a read about an Alfonso the computer has no row
/// for.
fn not_found() -> Result<OpenWork, Failure> {
    open_work(&recorded(include_str!(
        "../../../../../../fixtures/agent-open-work-v1/unknown-agent.json"
    )))
}

/// Synthetic: the recorded seven items, with a total that leaves some out.
fn contradictory(total: usize) -> Result<OpenWork, Failure> {
    seven().map(|work| OpenWork { total, ..work })
}

/// The recorded success of `agent.dispose`.
fn disposed() -> Outcome<Done> {
    let cases = recorded(include_str!(
        "../../../../../../fixtures/projects-place-v1/alfonso-writes.json"
    ));
    let dispose = &cases[13];
    Outcome::Done(serde_json::to_vec(&dispose["reply"]).unwrap())
        .read(crate::wire::Op::AgentDispose, &dispose["request"]["params"])
}

/// The studio's pairing with this computer.
fn studio() -> Pair {
    Pair {
        member: "studio-member".into(),
        fingerprint: "studio-fingerprint".into(),
        pairing_id: Some("pairing-1".into()),
    }
}

fn origin(generation: u64) -> Origin {
    Origin {
        link: ComputerLink {
            pair: studio(),
            generation,
        },
        name: Some("Studio".into()),
    }
}

/// A confirmation whose preview was asked of the holder and answered
/// `result`.
fn previewed(result: Result<OpenWork, Failure>) -> Retirement {
    let mut retire = Retirement::default();
    assert!(retire.start_preview(true));
    assert!(retire.there());
    retire.finish_preview(result);
    retire
}

fn key(n: u32) -> impl FnOnce() -> String {
    move || format!("key-{n}")
}

/// A retirement sent for the holder at `origin(1)`, and the request sent.
fn sent() -> (Retirement, Request) {
    let mut retire = previewed(empty());
    let (_, request) = retire.paired_request(AGENT, &studio(), key(1)).unwrap();
    assert!(retire.start_there(request.clone(), origin(1)));
    (retire, request)
}

/// A retirement that finished, with its cleanup read asked at the origin.
fn checking() -> (Retirement, Instant) {
    let (mut retire, request) = sent();
    let now = Instant::now();
    assert!(retire.finish_there(&request, disposed(), now));
    assert!(!retire.check_due(now));
    let later = now + CHECK_AFTER;
    assert!(retire.start_check(later));
    (retire, later)
}

#[test]
fn the_retirement_says_who_reports_to_the_one_that_goes() {
    let says = |reports: &[&str]| left_without("Cleo", reports);
    assert_eq!(says(&[]), None);
    assert_eq!(
        says(&["Eve"]).as_deref(),
        Some("Eve reports to Cleo. Its questions come to you once Cleo is retired.")
    );
    assert_eq!(
        says(&["Eve", "Fay", "Gus", "Ivo"]).as_deref(),
        Some(
            "Eve, Fay and 2 more report to Cleo. Their questions come to you once Cleo is retired."
        )
    );
    assert_eq!(
        heads_first("Max", &["Ned"]).as_deref(),
        Some(
            "Ned reports to Max. Before you retire Max, change that at Place in Ned\u{2019}s details."
        )
    );
    assert_eq!(
        heads_first("Max", &["Ned", "Pia"]).as_deref(),
        Some(
            "Ned and Pia report to Max. Before you retire Max, change that at Place in their details."
        )
    );
}

#[test]
fn only_a_preview_that_agrees_with_itself_lets_a_hold_start() {
    let unread = Retirement::default();
    assert!(unread.preview().is_none());
    assert!(unread.paired_request(AGENT, &studio(), key(1)).is_none());

    // A refusal, a lost answer and a tally that lists more than it counts
    // each leave the preview failed, never zero.
    let lost = Err(Failure::Unanswered);
    for (what, result) in [
        ("agent_not_found", not_found()),
        ("no answer", lost),
        ("listed but none counted", contradictory(0)),
        ("more listed than counted", contradictory(3)),
    ] {
        let retire = previewed(result);
        assert_eq!(retire.work, Reading::Failed, "{what}");
        assert!(retire.preview().is_none(), "{what}");
        assert!(!retire.can_send_paired(&studio()), "{what}");
        assert!(
            retire.paired_request(AGENT, &studio(), key(1)).is_none(),
            "{what}"
        );
    }
    assert_eq!(not_found(), Err(Failure::Refused("agent_not_found".into())));

    // The recorded empty reply and the recorded seven items both count.
    let clear = previewed(empty());
    assert_eq!(clear.preview().map(|work| work.total), Some(0));
    let busy = previewed(seven());
    assert_eq!(busy.preview().map(|work| work.total), Some(7));
    let (operation, request) = busy.paired_request(AGENT, &studio(), key(1)).unwrap();
    assert_eq!(request, wire::dispose(AGENT, "key-1"));
    assert_eq!(operation, request.operation());

    // Check again reads a failed preview again, and nothing else.
    let mut failed = previewed(not_found());
    assert!(failed.preview_again());
    assert_eq!(failed.work, Reading::Queued);
    let mut read = previewed(empty());
    assert!(!read.preview_again());
}

#[test]
fn a_retirement_never_sent_goes_back_to_the_confirmation_as_it_was() {
    let (mut retire, request) = sent();
    assert!(retire.sent());
    assert_eq!(retire.origin(), Some(&origin(1)));
    assert!(retire.finish_there(&request, Outcome::Unsent(Unsent::NotShared), Instant::now()));
    assert_eq!(retire.result(), &RetireResult::Ready);
    assert!(!retire.sent());
    assert!(retire.note().is_none(), "not a refusal");
    assert!(retire.origin().is_none());
    // The next hold waits for a fresh preview, then makes a new request.
    assert_eq!(retire.work, Reading::Queued);
    assert!(retire.paired_request(AGENT, &studio(), key(2)).is_none());
    assert!(retire.start_preview(true));
    retire.finish_preview(empty());
    let (_, fresh) = retire.paired_request(AGENT, &studio(), key(2)).unwrap();
    assert_eq!(fresh, wire::dispose(AGENT, "key-2"));

    // A retry of one whose answer was lost goes back to that loss, with the
    // same request key.
    let (mut retire, request) = sent();
    let now = Instant::now();
    assert!(retire.finish_there(&request, Outcome::Uncertain, now));
    assert_eq!(retire.result(), &RetireResult::Failed(Failure::Unanswered));
    assert_eq!(retire.unanswered_key(), Some("key-1"));
    let (_, again) = retire.paired_request(AGENT, &studio(), key(3)).unwrap();
    assert_eq!(again, request, "a retry keeps the original request key");
    assert!(retire.start_there(again.clone(), origin(1)));
    assert!(retire.finish_there(&again, Outcome::Unsent(Unsent::Reads), now));
    assert_eq!(retire.result(), &RetireResult::Failed(Failure::Unanswered));
    assert!(retire.sent());
    assert!(retire.paired_request(AGENT, &studio(), key(4)).is_none());
    assert!(retire.start_preview(true));
    retire.finish_preview(empty());
    assert_eq!(
        retire.paired_request(AGENT, &studio(), key(4)).unwrap().1,
        request
    );

    // An outcome for another request changes nothing.
    let (mut retire, _) = sent();
    let other = wire::dispose(AGENT, "key-9");
    assert!(!retire.finish_there(&other, Outcome::Unsent(Unsent::NotShared), now));
    assert!(!retire.finish_there(&other, disposed(), now));
    assert_eq!(retire.result(), &RetireResult::Sending);
}

#[test]
fn a_refusal_or_a_success_ends_the_retirement_as_it_does_here() {
    let (mut retire, request) = sent();
    let refused = Outcome::Refused(Refusal {
        code: "gone".into(),
        detail: None,
    });
    assert!(retire.finish_there(&request, refused, Instant::now()));
    assert_eq!(
        retire.result(),
        &RetireResult::Failed(Failure::Refused("gone".into()))
    );
    assert!(retire.unanswered_key().is_none());

    let (mut retire, request) = sent();
    let now = Instant::now();
    assert!(retire.finish_there(&request, disposed(), now));
    assert_eq!(retire.deadline(), Some(now + CHECK_AFTER));
}

#[test]
fn the_cleanup_counts_only_a_successful_reply_that_agrees_with_itself() {
    let link = origin(1).link;
    // agent_not_found proves nothing about cleanup, nor does a lost answer
    // or a contradictory tally: each leaves it unknown, with Check again.
    for (what, result) in [
        ("agent_not_found", not_found()),
        ("no answer", Err(Failure::Unanswered)),
        ("listed but none counted", contradictory(0)),
    ] {
        let (mut retire, _) = checking();
        assert!(retire.finish_check_there(&link, result), "{what}");
        assert_eq!(
            retire.result(),
            &RetireResult::Retired(Cleanup::Check(Reading::Failed)),
            "{what}"
        );
        assert!(retire.check_again(), "{what}");
    }
    let (mut retire, _) = checking();
    assert!(retire.finish_check_there(&link, seven()));
    assert_eq!(
        retire.result(),
        &RetireResult::Retired(Cleanup::Check(Reading::Read(7)))
    );
    let (mut retire, _) = checking();
    assert!(retire.finish_check_there(&link, empty()));
    assert_eq!(
        retire.result(),
        &RetireResult::Retired(Cleanup::Check(Reading::Read(0)))
    );
    assert!(!retire.check_again(), "clear work is not read again");
}

#[test]
fn the_cleanup_is_read_only_over_the_link_of_the_computer_it_was_retired_from() {
    let (mut retire, _) = checking();
    // A reply over an older link of that computer doesn't count.
    assert!(retire.relink(2));
    assert_eq!(
        retire.result(),
        &RetireResult::Retired(Cleanup::Check(Reading::Queued))
    );
    assert!(!retire.finish_check_there(&origin(1).link, empty()));
    assert!(retire.start_check(Instant::now()));
    assert!(retire.finish_check_there(&origin(2).link, empty()));
    assert!(!retire.relink(2), "the same link changes nothing");

    // A new binding of the Alfonso, which follows it to its next holder,
    // doesn't touch a read made at the computer it was retired from.
    let (mut retire, _) = checking();
    retire.requeue();
    assert_eq!(
        retire.result(),
        &RetireResult::Retired(Cleanup::Check(Reading::InFlight))
    );
    // A retirement on this computer still requeues its own read.
    let mut here = Retirement::default();
    let (_, request) = here.request(AGENT, true, key(1)).unwrap();
    here.start(request.clone());
    let now = Instant::now();
    assert!(here.finish(&request, Ok(dispose_reply()), now));
    assert!(here.start_check(now + CHECK_AFTER + Duration::from_millis(1)));
    here.requeue();
    assert_eq!(
        here.result(),
        &RetireResult::Retired(Cleanup::Check(Reading::Queued))
    );
}

fn dispose_reply() -> Disposed {
    match disposed() {
        Outcome::Done(Done::Disposed(disposed)) => disposed,
        other => panic!("the recorded dispose reads as disposed: {other:?}"),
    }
}

#[test]
fn reads_made_for_another_place_are_made_again_until_the_retirement_is_sent() {
    let mut retire = previewed(seven());
    assert!(retire.protection.start());
    retire.reread();
    assert_eq!(retire.work, Reading::Queued);
    assert_eq!(retire.protection, Reading::Queued);
    assert!(retire.start_preview(false));
    assert!(!retire.there());

    let (mut retire, _) = sent();
    retire.reread();
    assert!(
        retire.preview().is_some(),
        "a sent retirement keeps its reads"
    );

    // A retirement that comes back without retiring the Alfonso has the
    // reads made again, if they lapsed while it was on its way.
    let (mut retire, request) = sent();
    retire.reread();
    assert!(retire.finish_there(&request, Outcome::Uncertain, Instant::now()));
    assert_eq!(retire.work, Reading::Queued);
    assert!(retire.paired_request(AGENT, &studio(), key(2)).is_none());
    let (mut retire, request) = sent();
    assert!(retire.finish_there(&request, Outcome::Uncertain, Instant::now()));
    assert!(retire.preview().is_some(), "nothing lapsed");
}

#[test]
fn the_protection_is_the_holders_word_about_this_alfonso_alone() {
    use crate::wire::archive::Targets;
    let targets = |agent: &str| Targets {
        agent_id: agent.into(),
        open_archive: None,
        targets: Vec::new(),
        protection: TargetProtection::AccountKeys,
    };
    let mut retire = Retirement::default();
    assert!(retire.protection.start());
    retire.finish_protection::<()>(AGENT, Ok(targets("agent_other")));
    assert_eq!(retire.protection, Reading::Failed);
    assert_eq!(retire.read_protection(), None);
    retire.protection = Reading::Queued;
    assert!(retire.protection.start());
    retire.finish_protection::<()>(AGENT, Ok(targets(AGENT)));
    assert_eq!(
        retire.read_protection(),
        Some(TargetProtection::AccountKeys)
    );
}

#[test]
fn the_words_name_the_holder() {
    assert_eq!(
        confirm_here("Alba", "Studio"),
        "This computer asks you to verify it\u{2019}s you. Alba’s chat and work will stop on Studio."
    );
    assert_eq!(
        goes_on("Studio"),
        "Its messages, summaries and notes are deleted on Studio. The project memories and smart notes it wrote stay with the project."
    );
}

#[test]
fn a_preview_on_its_way_says_so_and_a_failed_one_never_counts_zero() {
    let line = |work: &Reading<OpenWork>| {
        open_lines_there(work, Some(0), false)
            .into_iter()
            .map(|line| (line.words, line.outcome))
            .collect::<Vec<_>>()
    };
    for waiting in [Reading::Queued, Reading::InFlight] {
        assert_eq!(line(&waiting), [(CHECKING.to_owned(), None)]);
    }
    assert_eq!(line(&Reading::Failed), [(WORK_FAILED.to_owned(), None)]);
    let clear = previewed(empty());
    assert!(line(&clear.work).is_empty());
    let busy = previewed(seven());
    assert_eq!(
        line(&busy.work),
        [(
            "7 pieces of delegated work are open".to_owned(),
            Some("cancelled")
        )]
    );
    // The asks keep their own line after the work's.
    let lines = open_lines_there(&Reading::InFlight, None, true);
    let words: Vec<_> = lines.iter().map(|line| line.words.as_str()).collect();
    assert_eq!(words, [CHECKING, ASKS_FAILED, "1 chat is open"]);
}

/// Another paired computer, and the studio paired again, which is another
/// pairing though it is the same computer.
fn shed() -> Pair {
    Pair {
        member: "shed-member".into(),
        fingerprint: "shed-fingerprint".into(),
        pairing_id: Some("pairing-9".into()),
    }
}

fn studio_paired_again() -> Pair {
    Pair {
        pairing_id: Some("pairing-2".into()),
        ..studio()
    }
}

/// `pair` over its link `generation`, by name.
fn at(pair: Pair, generation: u64, name: &str) -> Origin {
    Origin {
        link: ComputerLink { pair, generation },
        name: Some(name.into()),
    }
}

#[test]
fn until_a_lost_answer_resolves_its_key_goes_only_to_the_pairing_it_was_sent_for() {
    let (mut retire, request) = sent();
    // While its answer is awaited, it is pinned to the studio.
    assert_eq!(retire.pinned(), Some(&origin(1)));
    let now = Instant::now();
    assert!(retire.finish_there(&request, Outcome::Uncertain, now));
    assert_eq!(retire.pinned(), Some(&origin(1)));

    // Not to another holder, nor to the studio paired again.
    for other in [shed(), studio_paired_again()] {
        assert!(!retire.can_send_paired(&other), "{other:?}");
        assert!(retire.paired_request(AGENT, &other, key(5)).is_none());
        assert!(
            !retire.start_there(request.clone(), at(other.clone(), 1, "Elsewhere")),
            "{other:?}"
        );
        assert_eq!(retire.result(), &RetireResult::Failed(Failure::Unanswered));
        assert_eq!(retire.origin(), Some(&origin(1)));
    }

    // A replacement link to the same pairing retries the same key, and the
    // cleanup is then read over that link, under the name it was sent for.
    assert!(retire.can_send_paired(&studio()));
    let (_, again) = retire.paired_request(AGENT, &studio(), key(6)).unwrap();
    assert_eq!(again, request);
    assert!(retire.start_there(again.clone(), at(studio(), 2, "Renamed")));
    assert_eq!(retire.origin(), Some(&origin(2)));
    assert!(retire.finish_there(&again, disposed(), now));
    assert!(retire.pinned().is_none(), "a verdict resolves it");
    assert_eq!(retire.origin(), Some(&origin(2)));

    // A refusal is a verdict too: a new retirement, with a new key, may go
    // to another holder, or through this computer's own page, which then
    // reads its cleanup here.
    let (mut retire, request) = sent();
    let refused = Outcome::Refused(Refusal {
        code: "gone".into(),
        detail: None,
    });
    assert!(retire.finish_there(&request, refused, now));
    assert!(retire.pinned().is_none());
    let (_, fresh) = retire.paired_request(AGENT, &shed(), key(7)).unwrap();
    assert_eq!(fresh, wire::dispose(AGENT, "key-7"));
    assert!(retire.start_there(fresh, at(shed(), 1, "Shed")));
    assert_eq!(retire.origin(), Some(&at(shed(), 1, "Shed")));
    let (mut retire, request) = sent();
    assert!(retire.finish_there(
        &request,
        Outcome::Refused(Refusal {
            code: "gone".into(),
            detail: None,
        }),
        now
    ));
    let (_, here) = retire.request(AGENT, true, key(8)).unwrap();
    retire.start(here);
    assert!(retire.origin().is_none());
}

#[test]
fn retirement_limits_individual_reminder_lines_and_says_what_is_removed() {
    let clock = NameClock {
        now: 0,
        zone: crate::clock::Zone::Utc,
    };
    let lines = automation_lines(
        Some(RetirementFlows {
            reminders: vec![3_600_000, 7_200_000, 10_800_000, 14_400_000, 18_000_000],
            automations: 2,
        }),
        clock,
    );
    let words: Vec<_> = lines.iter().map(|line| line.words.as_str()).collect();
    assert_eq!(
        words,
        [
            "A reminder for 1 Jan at 01:00",
            "A reminder for 1 Jan at 02:00",
            "A reminder for 1 Jan at 03:00",
            "2 more reminders",
            "2 automations"
        ]
    );
    assert!(lines.iter().all(|line| line.outcome == Some("removed")));
    assert!(automation_lines(Some(RetirementFlows::default()), clock).is_empty());
    assert_eq!(
        automation_lines(None, clock),
        [OpenLine {
            words: "Its reminders and automations are removed, too.".into(),
            outcome: None,
        }]
    );
}
