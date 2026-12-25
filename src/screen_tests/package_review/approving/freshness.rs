//! What keeps a review of approving here current, and what ends it: each
//! case says what the dialog shows, whether Approve can be pressed, and
//! exactly how many prepares, approvals and reads of what's installed went
//! out. A watch whose first cursor came before the opening and has stayed
//! quiet since is enough to approve; a newer public version doesn't change
//! what is reviewed; nothing opens before the watch's first cursor; a
//! cleared mark, a replaced service, a reconnect and another computer each
//! end the review unsent; an identical reread only holds it. A source read
//! cut short by a reread resumes at the same range as a new request, whose
//! answer alone is taken.

use alfonso_core::panes::catalog::review::words;
use alfonso_core::wire::Op;
use serde_json::json;

use super::*;
use crate::panes::catalog::review::{CANCEL, INSTALL};
use crate::source::catalog_reads::publish_approval_pin_for_test;

/// The receipt of the flow's approval on Studio.
const RECEIPT: &str = "Approved @example/flow-board-tidy 1.0.0 for Studio.";

/// A watch whose first cursor came before the review was opened, and which
/// has said nothing since, lets the review approve: no further notice is
/// needed, as a prepare changes nothing. One press sends one approval, and
/// its success reads what's installed once more.
#[test]
fn a_quiet_watch_since_a_cursor_before_the_opening_lets_one_press_approve() {
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window(SIZE, &here, Vec::new());
    let (_, _, reads) = here.counts();
    ready_review(&mut rt, FLOW, false);
    settle(&mut rt, 10);
    assert!(shows(&rt, &words::approval_heading("Studio", false)));
    assert_eq!(approve(&rt), Some(true));
    assert_eq!(here.counts(), (1, 0, reads));
    here.queue(Op::CatalogReviewApply, approved());
    press(&mut rt, INSTALL);
    until(&mut rt, "the receipt", |rt| shows(rt, RECEIPT));
    until(&mut rt, "the read after the approval", |_| {
        here.count(Op::CatalogInstalled) == reads + 1
    });
    settle(&mut rt, 5);
    assert_eq!(here.counts(), (1, 1, reads + 1));
}

/// With the catalog listing a newer version of the flow, its review is
/// still of the release selected here, as one recorded request asks for
/// it, and can be approved.
#[test]
fn a_newer_public_version_still_reviews_the_release_selected_here() {
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window(SIZE, &here, vec![public(FLOW, "flow", "2.0.0")]);
    let (_, _, reads) = here.counts();
    ready_review(&mut rt, FLOW, true);
    settle(&mut rt, 5);
    assert_eq!(
        here.sent(Op::CatalogReviewPrepare),
        [json!({"change": {"approve_here": {"name": FLOW, "version": "1.0.0"}}, "review": "v2"})]
    );
    assert!(shows(&rt, &words::approval_heading("Studio", false)));
    assert!(shows(&rt, "@example/flow-board-tidy \u{b7} Version 1.0.0"));
    assert_eq!(approve(&rt), Some(true));
    assert_eq!(here.counts(), (1, 0, reads));
}

/// Before the watch of what's installed has delivered its first cursor,
/// the side's "Review and approve here" can't be pressed and nothing is
/// prepared, even when clicked; once the cursor comes, the review opens
/// with one prepare.
#[test]
fn nothing_opens_before_the_watch_delivers_its_first_cursor() {
    fn pin_only(s: &mut App) {
        let held = Shown::quiet(&mut s.data.cloud_catalog);
        assert!(held.calls.is_some());
        publish_approval_pin_for_test(s, SPAWN);
    }
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window_with(SIZE, &here, vec![public(FLOW, "flow", "1.0.0")], pin_only);
    pick(&mut rt, FLOW, Pick::Package(FLOW.into()));
    settle(&mut rt, 10);
    assert!(!enabled(&rt));
    if let Some((button, ready)) = approve_button(&rt, FLOW) {
        assert!(!ready, "the side's button can be pressed");
        if let Some(at) = crate::screen_tests::rect_of(&rt, &button) {
            rt.frame(1.);
            crate::screen_tests::click(&mut rt, at);
            settle(&mut rt, 3);
        }
    }
    assert!(!reviewing(&rt));
    assert_eq!(here.counts().0, 0);
    assert_eq!(here.counts().1, 0);

    notice(&mut rt);
    ready_review(&mut rt, FLOW, true);
    assert_eq!(here.counts().0, 1);
}

/// What happens to a review that can be approved.
#[derive(Clone, Copy, Debug)]
enum Change {
    /// The flow's mark clears.
    ClearMark,
    /// Another copy of Fonsos and Projects takes the pin on the same connection.
    ReplaceService,
    /// The connection drops and comes back to the same service, which
    /// advertises the same spawn.
    Reconnect,
    /// The connection comes back to another computer.
    OtherComputer,
    /// The installed list is read again and says the same.
    Resync,
}

/// Applies `change` to the window `rt`, whose stand-in is `here`.
fn change(rt: &mut Runtime<App>, here: &Here, change: Change) {
    match change {
        Change::ClearMark => {
            here.set(transition(NEITHER));
            notice(rt);
        }
        Change::ReplaceService => rt.update(|s, _| publish_approval_pin_for_test(s, SPAWN + 1)),
        Change::Reconnect => {
            disconnect(rt);
            reconnect(rt, 2);
        }
        Change::OtherComputer => {
            disconnect(rt);
            here.name(Computer {
                machine: OTHER,
                name: Some("Workbench"),
            });
            reconnect(rt, 2);
        }
        Change::Resync => notice(rt),
    }
}

/// Each change to an open review that can be approved: whether it ends
/// the review out of date (heading as before a press, with Close alone)
/// or leaves it to approve again, how many more reads of what's installed
/// it made, and that the press drawn before it approves nothing. A review
/// that stays can be approved with a new press; one that ended can't,
/// until a fresh opening prepares it again.
#[test]
fn each_change_to_a_review_says_what_it_shows_what_it_allows_and_what_it_sent() {
    let cases: [(Change, bool, usize); 5] = [
        (Change::ClearMark, true, 1),
        (Change::ReplaceService, true, 0),
        (Change::Reconnect, true, 2),
        (Change::OtherComputer, true, 2),
        (Change::Resync, false, 1),
    ];
    let mut problems = Vec::new();
    for (case, ends, more_reads) in cases {
        let here = Here::new(transition(FLOW_ONLY));
        let mut rt = window(SIZE, &here, Vec::new());
        ready_review(&mut rt, FLOW, false);
        rt.frame(1.);
        let before = drawn(&rt);
        let (_, _, reads) = here.counts();
        change(&mut rt, &here, case);
        if ends {
            until(&mut rt, &format!("{case:?}: out of date"), |rt| {
                shows(rt, words::APPROVAL_CHANGED)
            });
        } else {
            until(&mut rt, &format!("{case:?}: read again"), |_| {
                here.count(Op::CatalogInstalled) > reads
            });
            until(&mut rt, &format!("{case:?}: Approve back"), |rt| {
                approve(rt) == Some(true)
            });
        }
        settle(&mut rt, 10);
        let mut check = |holds: bool, why: String| {
            if !holds {
                problems.push(format!("{case:?}: {why}"));
            }
        };
        let shown_approve = approve(&rt);
        check(
            shown_approve == if ends { None } else { Some(true) },
            format!("Approve {shown_approve:?}"),
        );
        if ends {
            check(
                super::super::words_of(&rt, CANCEL).as_deref() == Some(words::CLOSE),
                "no Close".into(),
            );
        }
        if !matches!(case, Change::OtherComputer) {
            check(
                shows(&rt, &words::approval_heading("Studio", false)),
                "not headed as before a press".into(),
            );
        }
        let counts = here.counts();
        check(
            counts == (1, 0, reads + more_reads),
            format!("sent {counts:?}, expected {:?}", (1, 0, reads + more_reads)),
        );
        if ends {
            press_every_way(&mut rt, &before);
        } else {
            // The review stands ready again, so only the press drawn before
            // is tried: a click or Return now would be a new press.
            let (id, old) = before.clone();
            rt.update(move |s, tx| review::install_pressed(s, id, &old, tx));
            settle(&mut rt, 5);
        }
        check(
            here.count(Op::CatalogReviewApply) == 0,
            "the press drawn before approved".into(),
        );
        if ends {
            press(&mut rt, CANCEL);
            until(&mut rt, "the review closed", |rt| !reviewing(rt));
            if matches!(case, Change::ClearMark) {
                continue;
            }
            ready_review(&mut rt, FLOW, false);
            let computer = if matches!(case, Change::OtherComputer) {
                "Workbench"
            } else {
                "Studio"
            };
            check(
                shows(&rt, &words::approval_heading(computer, false)),
                format!("the fresh review isn't on {computer}"),
            );
            check(
                here.count(Op::CatalogReviewPrepare) == 2,
                "no fresh prepare".into(),
            );
        }
        here.queue(Op::CatalogReviewApply, approved());
        press(&mut rt, INSTALL);
        until(&mut rt, &format!("{case:?}: one approval"), |_| {
            here.count(Op::CatalogReviewApply) == 1
        });
        settle(&mut rt, 5);
        check(
            here.count(Op::CatalogReviewApply) == 1,
            "more than one approval".into(),
        );
    }
    assert!(
        problems.is_empty(),
        "{} changes went otherwise:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// The flow's 20,033-byte source is read in two ranges. A reread of what's
/// installed cuts the second range short; once the same list is read
/// again, the same range is asked for again as a new request (a new
/// ticket: the number the review matches each answer to), and the answer
/// to the request cut short is dropped. Approve stays held until the last
/// 3,649 bytes are read and the whole source matches its digest.
#[test]
fn a_source_read_cut_short_resumes_at_the_same_range_and_drops_the_old_answer() {
    let here = Here::new(transition(FLOW_ONLY));
    let mut rt = window(SIZE, &here, Vec::new());
    ready_review(&mut rt, FLOW, false);
    let (_, _, reads) = here.counts();
    let cut_short = here.hold_range(16_384);
    let resumed = here.hold_range(16_384);
    press(&mut rt, "catalog-review-source");
    until(&mut rt, "the second range asked for", |_| {
        here.count(Op::CatalogReviewSource) == 2
    });
    assert_eq!(
        approve(&rt),
        Some(false),
        "Approve while the source is read"
    );

    notice(&mut rt);
    until(&mut rt, "the same list read again", |rt| {
        here.count(Op::CatalogInstalled) == reads + 1 && list_current(rt)
    });
    until(&mut rt, "the second range asked for again", |_| {
        here.count(Op::CatalogReviewSource) == 3
    });
    cut_short.send(()).unwrap();
    settle(&mut rt, 10);
    assert_eq!(
        approve(&rt),
        Some(false),
        "the answer to the range cut short was taken"
    );
    resumed.send(()).unwrap();
    until(&mut rt, "Approve once the source is whole", |rt| {
        approve(rt) == Some(true)
    });
    let asked = here.sent(Op::CatalogReviewSource);
    let offsets: Vec<u64> = asked
        .iter()
        .map(|params| params["offset"].as_u64().unwrap())
        .collect();
    assert_eq!(offsets, [0, 16_384, 16_384]);
    assert_eq!(asked[1], asked[2], "the range resumed is the same range");
    assert_eq!(here.counts(), (1, 0, reads + 1));
    let last: Value =
        serde_json::from_slice(&super::super::recorded(scenes::CTO, "source-last-chunk").unwrap())
            .unwrap();
    assert_eq!(last["result"]["offset"], 16_384);
}
