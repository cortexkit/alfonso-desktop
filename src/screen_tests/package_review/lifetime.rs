//! Each step of a review's life in a real window, counted from what the
//! stand-in for this computer's Entorhinal was sent: browsing and opening,
//! closing while it is checked, a review that changed under a press, the
//! input gate, the installed list a press is checked against, a lost
//! answer and its status, an approval that hasn't ended seen from another
//! window, and a reconnect.

use std::sync::Arc;

use alfonso_core::panes::catalog::review::{
    self as rules, Answered, Attempts, CHANGED, EXPIRED, Noun, Opening, Operation, words,
};
use alfonso_core::wire::Op;
use alfonso_core::wire::cloud_catalog::{Failure, Get, Reply as Fetched};
use alfonso_core::wire::projects::kinds::Answer as Listed;
use alfonso_core::wire::projects::review as wire;
use rune::Key;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::panes::catalog::review::{ACT, CANCEL, INSTALL, install_pressed};
use crate::panes::catalog::review_scenes::{self as scenes, Look};
use crate::source::catalog_reads::reviews::{Arrival, HERE};
use crate::views::Component;

const STATES: &str = include_str!("../../../fixtures/catalog-review-v2/states.json");
const BROWSE: &str = include_str!("../../../fixtures/catalog-browse-v1/browse.json");
const DIRECTORY: &str = include_str!("../../../fixtures/connectors-directory-v1/replies.json");

/// The recorded skill the scenes review.
const SKILL: &str = "@example/hello-skill";

/// Every operation of a review.
const REVIEW_OPS: [Op; 6] = [
    Op::CatalogReviewPrepare,
    Op::CatalogReviewGet,
    Op::CatalogReviewSource,
    Op::CatalogReviewCompare,
    Op::CatalogReviewApply,
    Op::CatalogReviewStatus,
];

/// The catalog's host as its recording answers it.
fn host(s: &mut App) {
    fn recorded(file: &str, name: &str) -> Fetched {
        let all: Value = serde_json::from_str(file).unwrap();
        let record = &all[name];
        let body = match record.get("body_hex") {
            Some(hex) => hex::decode(hex.as_str().unwrap()).unwrap(),
            None => record["body"].as_str().unwrap().as_bytes().to_vec(),
        };
        Fetched {
            status: record["status"].as_u64().unwrap() as u16,
            etag: record["headers"]["etag"].as_str().map(str::to_owned),
            body,
        }
    }
    Shown::quiet(&mut s.data.cloud_catalog).fetch = Some(Arc::new(|get: Get| {
        Ok::<Fetched, Failure>(match get.path() {
            "/v1/browse" => recorded(BROWSE, "complete"),
            "/v1/connectors/snapshot" => recorded(DIRECTORY, "snapshot"),
            path if path.starts_with("/v1/connectors/icons/") => recorded(DIRECTORY, "icon"),
            other => panic!("no recorded reply for {other}"),
        })
    }));
}

/// The pane of the first window's page that shows `component`.
fn pane_of(rt: &Runtime<App>, component: Component) -> u64 {
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, kind)| *kind == component)
        .unwrap_or_else(|| panic!("the page shows {component:?}"))
        .0
}

/// A late answer to the review the opening `id` of `package` at `version`
/// asked for, arriving after that opening closed.
fn late_answer(id: u64, package: String, version: String) -> Arrival {
    let opening = Opening {
        route: HERE.into(),
        operation: Operation::Add,
        package,
        version,
        id,
    };
    // Only a review's own read has a ticket; this one was never sent.
    let (_, asked) = rules::Opened::open(opening, Noun::Persona, &Attempts::default());
    let asked = asked.expect("an opening asks for its review");
    Arrival::Review(
        Answered {
            route: HERE.into(),
            opening: id,
        },
        asked.ticket,
        Box::new(wire::review_reply(
            Op::CatalogReviewPrepare,
            recorded(scenes::CTO, "prepare-cto"),
        )),
    )
}

/// Browsing the Catalog asks for no review. "Install" opens
/// the dialog on its first frame, naming the package and version chosen,
/// and asks this computer for that review and for nothing else: no
/// approval, and nothing past the input gate.
#[test]
fn browsing_asks_for_no_review_and_opening_asks_only_for_its_own() {
    for size in WIDTHS {
        let service = Service::default();
        let mut rt = window_of(size);
        rt.update(|s, _| host(s));
        service.install(&mut rt);
        rt.update(|s, _| s.show_view_keyed(alfonso_core::panes::catalog::TITLE));
        until(&mut rt, "the list is drawn", |rt| {
            shows(rt, "@cortexkit/memory-swe")
        });
        let list = pane_of(&rt, Component::Catalog);
        for name in [
            "@cortexkit/memory-swe",
            "@vendor/skill-tool",
            "@cortexkit/plugin-sample",
            "@cortexkit/skill-sample",
        ] {
            press(&mut rt, &format!("catalog-{list}-package-{name}"));
        }
        settle(&mut rt, 10);
        let asked: Vec<Op> = service
            .ops()
            .into_iter()
            .filter(|op| REVIEW_OPS.contains(op))
            .collect();
        assert!(asked.is_empty(), "{size:?}: browsing asked for {asked:?}");
        let side = pane_of(&rt, Component::Package);
        let action = format!("catalog-{side}-action");
        until(&mut rt, "Install can be pressed", |rt| {
            control(rt, &action).is_some_and(|button| !button.disabled)
        });
        rt.frame(1.);
        let at = rect_of(&rt, &action).unwrap();
        crate::gate::take_authorized();
        // One press and the one frame after it.
        click(&mut rt, at);
        assert!(reviewing(&rt), "{size:?}: no dialog on the first frame");
        assert!(in_dialog(&rt, "@cortexkit/skill-sample"), "{size:?}");
        assert!(in_dialog(&rt, "Version 1.0.0"), "{size:?}");
        settle(&mut rt, 5);
        assert_eq!(
            service.sent(Op::CatalogReviewPrepare),
            [json!({
                "change": {"add": {"name": "@cortexkit/skill-sample", "version": "1.0.0"}},
                "review": "v2",
            })],
            "{size:?}"
        );
        assert_eq!(service.applies(), 0, "{size:?}");
        assert!(
            crate::gate::take_authorized().is_empty(),
            "{size:?}: opening a review is no write"
        );
    }
}

/// How a test closes the dialog.
#[derive(Clone, Copy, Debug)]
enum Closing {
    Cancel,
    CloseButton,
    Escape,
}

fn close(rt: &mut Runtime<App>, how: Closing) {
    match how {
        Closing::Cancel => press(rt, CANCEL),
        Closing::CloseButton => press(rt, crate::dialog::CLOSE_BUTTON),
        Closing::Escape => {
            focus_surface(rt);
            key(rt, Key::Escape);
        }
    }
    until(rt, "the dialog closed", |rt| !reviewing(rt));
}

/// While this computer checks the package, the dialog names it and its
/// version and says it is being checked, with Install held. Cancel, the
/// close button and Escape each close it sending nothing, and the answer
/// that arrives after it closed is dropped: no dialog comes back and
/// nothing is sent.
#[test]
fn closing_while_checking_sends_nothing_and_its_late_answer_is_dropped() {
    for size in WIDTHS {
        for how in [Closing::Cancel, Closing::CloseButton, Closing::Escape] {
            let mut rt = showing(size, scenes::opening);
            let service = Service::default();
            service.install(&mut rt);
            let (id, package, version) = opening(&rt);
            assert!(in_dialog(&rt, &package), "{size:?}");
            assert!(in_dialog(&rt, &format!("Version {version}")), "{size:?}");
            assert!(in_dialog(&rt, &words::checking(Noun::Persona)), "{size:?}");
            assert!(!ready(&rt), "{size:?}: Install stands ready while checking");
            close(&mut rt, how);
            let late = late_answer(id, package, version);
            rt.update(move |s, _| {
                Shown::quiet(&mut s.data.cloud_catalog)
                    .reviews
                    .arrived
                    .push(late);
                s.wake_for_poll();
            });
            settle(&mut rt, 5);
            assert!(
                !reviewing(&rt),
                "{size:?} {how:?}: the late answer reopened"
            );
            assert!(
                rt.state.data.cloud_catalog.reviews.arrived.is_empty(),
                "{size:?} {how:?}: the late answer is kept"
            );
            assert_eq!(service.ops(), [], "{size:?} {how:?}");
            assert!(
                crate::gate::take_authorized().is_empty(),
                "{size:?} {how:?}"
            );
        }
    }
}

/// The service refuses an approval because the review changed, naming its
/// replacement: the dialog shows the replacement with the fact that changed
/// and asks for a check of the revised list. The press drawn for the first
/// review approves nothing after the redraw, and the replacement goes out
/// only at a fresh press, under a new key.
#[test]
fn a_changed_review_shows_what_changed_and_only_a_fresh_press_approves_it() {
    for size in WIDTHS {
        let mut rt = showing(size, |s| {
            scenes::reading(s, scenes::REFUSALS, "prepare-flow")
        });
        let service = Service::default();
        service.queue(
            Op::CatalogReviewApply,
            recorded(scenes::REFUSALS, "apply-changed"),
        );
        service.queue(
            Op::CatalogReviewApply,
            recorded(scenes::SKILL, "phone-apply"),
        );
        service.install(&mut rt);
        until(&mut rt, "Install is ready", ready);
        let (id, first) = drawn(&rt);
        press(&mut rt, INSTALL);
        until(&mut rt, "the review changed", |rt| in_dialog(rt, CHANGED));
        assert!(dialog_says(&rt, words::REVISED), "{size:?}");
        assert!(
            dialog_says(&rt, "New warning for @example/flow-remind-at 1.0.0"),
            "{size:?}: the changed fact isn't shown: {:?}",
            lines(&rt)
        );
        assert_eq!(service.applies(), 1, "{size:?}");
        // The press drawn for the first review, after the redraw.
        crate::gate::take_authorized();
        rt.update(move |s, tx| install_pressed(s, id, &first, tx));
        settle(&mut rt, 3);
        assert_eq!(service.applies(), 1, "{size:?}: the old press approved");
        assert!(crate::gate::take_authorized().is_empty(), "{size:?}");
        until(&mut rt, "the replacement is ready", ready);
        press(&mut rt, INSTALL);
        until(&mut rt, "the replacement went out", |_| {
            service.applies() == 2
        });
        let sent = service.sent(Op::CatalogReviewApply);
        assert_eq!(sent[0]["review_id"], "<review-1>", "{size:?}");
        assert_eq!(sent[1]["review_id"], "<review-2>", "{size:?}");
        let keys = keys_sent(&service);
        assert!(
            !keys[0].is_empty() && keys[0] != keys[1],
            "{size:?}: {keys:?}"
        );
    }
}

/// Once the approval went out, Close, the close button and Escape each only
/// dismiss the dialog: nothing is cancelled, sent again or read, and the
/// approval stays unresolved for this session.
#[test]
fn closing_after_the_approval_went_out_only_dismisses_it() {
    for size in WIDTHS {
        for how in [Closing::Cancel, Closing::CloseButton, Closing::Escape] {
            let mut rt = showing(size, |s| scenes::recorded(s, Look::Pending));
            let service = Service::default();
            service.install(&mut rt);
            assert!(in_dialog(&rt, words::SAVING), "{size:?}");
            assert_eq!(words_of(&rt, CANCEL).as_deref(), Some(words::CLOSE));
            close(&mut rt, how);
            settle(&mut rt, 5);
            assert_eq!(service.ops(), [], "{size:?} {how:?}");
            let attempts = &rt.state.data.cloud_catalog.reviews.attempts;
            assert!(
                attempts
                    .unresolved(&alfonso_core::panes::catalog::review::ReviewKey::fleet(
                        HERE, SKILL
                    ))
                    .is_some(),
                "{size:?} {how:?}: closing settled the approval"
            );
        }
    }
}

/// A press the input gate refuses, in a window that only looks or one not
/// yet settled, approves nothing; a double click and a press after the
/// approval went out approve once in all.
#[test]
fn a_press_the_gate_refuses_or_repeats_approves_once_at_most() {
    for size in WIDTHS {
        for refuse in [true, false] {
            let mut rt = showing(size, |s| scenes::recorded(s, Look::Skill));
            let service = Service::default();
            service.install(&mut rt);
            until(&mut rt, "Install is ready", ready);
            rt.update(move |s, _| {
                let gate = &mut *s.windows.first_mut().gate;
                if refuse {
                    gate.look_only();
                } else {
                    gate.unsettle();
                }
            });
            let at = rect_of(&rt, INSTALL).unwrap();
            click(&mut rt, at);
            settle(&mut rt, 3);
            assert_eq!(service.applies(), 0, "{size:?} look only: {refuse}");
            assert!(crate::gate::take_authorized().is_empty(), "{size:?}");
        }
        let mut rt = showing(size, |s| scenes::recorded(s, Look::Skill));
        let service = Service::default();
        service.queue(
            Op::CatalogReviewApply,
            recorded(scenes::SKILL, "phone-apply"),
        );
        service.install(&mut rt);
        until(&mut rt, "Install is ready", ready);
        rt.frame(1.);
        let at = rect_of(&rt, INSTALL).unwrap();
        click(&mut rt, at);
        click(&mut rt, at);
        settle(&mut rt, 3);
        assert_eq!(service.applies(), 1, "{size:?}: a double click");
        rt.frame(1.);
        click(&mut rt, at);
        settle(&mut rt, 3);
        assert_eq!(service.applies(), 1, "{size:?}: a press after it went out");
        assert_eq!(crate::gate::take_authorized().len(), 1, "{size:?}");
    }
}

/// What this computer's list of what's installed holds, for a press.
#[derive(Clone, Copy, Debug)]
enum List {
    /// As the recording has it: the skill absent, the flow at the version
    /// the update moves from.
    AsRecorded,
    Unread,
    Failed,
    /// Holds the package at `version`.
    At(&'static str),
    /// The connection the list was read over went down.
    Disconnected,
}

/// Install approves only while the list of what's installed is known and
/// says the skill is absent; Update only while it says the flow is at
/// exactly the version the update moves from. An unread, failed or lost
/// list, or any other version, approves nothing, even at a press drawn
/// before the list changed and delivered before the frame showing the
/// change, and an unknown list asks for a check of the installed version.
#[test]
fn install_and_update_wait_for_an_exactly_known_installed_list() {
    let cases: [(Look, &str, &str, List, usize); 9] = [
        (Look::Skill, "skill", SKILL, List::AsRecorded, 1),
        (Look::Skill, "skill", SKILL, List::Unread, 0),
        (Look::Skill, "skill", SKILL, List::Failed, 0),
        (Look::Skill, "skill", SKILL, List::At("1.0.0"), 0),
        (Look::Skill, "skill", SKILL, List::Disconnected, 0),
        (
            Look::Update,
            "flow",
            "@example/flow-board-tidy",
            List::AsRecorded,
            1,
        ),
        (
            Look::Update,
            "flow",
            "@example/flow-board-tidy",
            List::At("1.5.0"),
            0,
        ),
        (
            Look::Update,
            "flow",
            "@example/flow-board-tidy",
            List::At("2.0.0"),
            0,
        ),
        (
            Look::Update,
            "flow",
            "@example/flow-board-tidy",
            List::Unread,
            0,
        ),
    ];
    for size in WIDTHS {
        for (look, kind, package, list, approves) in cases {
            let mut rt = showing(size, move |s| scenes::recorded(s, look));
            let service = Service::default();
            service.queue(
                Op::CatalogReviewApply,
                recorded(scenes::SKILL, "phone-apply"),
            );
            service.install(&mut rt);
            until(&mut rt, "Install is ready", ready);
            let (id, before) = drawn(&rt);
            let what = format!("{size:?} {look:?} {list:?}");
            let listed = match list {
                List::AsRecorded | List::Disconnected => None,
                List::Unread => Some(None),
                List::Failed => Some(Some(Listed::Failed)),
                List::At(version) => Some(Some(Listed::Read(vec![row(kind, package, version)]))),
            };
            if let List::Disconnected = list {
                // The app learns of a lost connection at its next poll.
                rt.update(|s, _| s.data.sign_ins_transport_epoch = Some(0));
                settle(&mut rt, 5);
            }
            // The press drawn while the list read as recorded, delivered in
            // the same turn as the list's change, before any frame shows it.
            rt.update(move |s, tx| {
                if let Some(listed) = listed {
                    Shown::apply(&mut s.data.cloud_catalog, |held| {
                        held.installed = listed;
                        true
                    });
                }
                install_pressed(s, id, &before, tx);
            });
            settle(&mut rt, 3);
            // And a fresh press on whatever the window draws now.
            if let Some(at) = rect_of(&rt, INSTALL) {
                rt.frame(1.);
                click(&mut rt, at);
                settle(&mut rt, 3);
            }
            assert_eq!(service.applies(), approves, "{what}");
            if matches!(list, List::Unread | List::Failed) {
                assert!(
                    in_dialog(&rt, words::UNVERIFIED),
                    "{what}: {:?}",
                    lines(&rt)
                );
            }
        }
    }
}

/// How a status read of a lost approval ended, and what the dialog does
/// after it.
#[derive(Clone, Copy, Debug)]
enum After {
    /// The choice was saved: the approval ended, with no further write.
    Saved,
    /// The approval was refused: it ended, and only a new review recovers.
    Refused,
    /// Still unknown: Check status stays.
    Unknown,
}

/// A status case: its name, the status read's answer, and what follows.
type Case = (&'static str, fn() -> Answer, After);

/// An approval whose answer was lost is settled only by its own status,
/// read under the key it went out under: applied ends it with nothing more
/// sent, a refusal retires it for a new review, and an unknown, malformed
/// or lost status keeps Check status. Nothing is approved again.
#[test]
fn a_lost_answer_is_settled_only_by_its_own_status() {
    let cases: [Case; 5] = [
        (
            "applied",
            || recorded(STATES, "status-after-lost-reply"),
            After::Saved,
        ),
        (
            "refused",
            || recorded(scenes::REFUSALS, "status-changed"),
            After::Refused,
        ),
        (
            "unknown",
            || recorded(scenes::SKILL, "phone-status-unknown"),
            After::Unknown,
        ),
        (
            "malformed",
            || Ok(br#"{"result":{"state":"maybe"}}"#.to_vec()),
            After::Unknown,
        ),
        (
            "lost again",
            || Err(CallError::OutcomeUnknown("lost again".into())),
            After::Unknown,
        ),
    ];
    for size in WIDTHS {
        for (case, answer, after) in cases {
            let mut rt = showing(size, |s| scenes::recorded(s, Look::Lost));
            let service = Service::default();
            service.queue(Op::CatalogReviewStatus, answer());
            service.install(&mut rt);
            assert!(in_dialog(&rt, words::LOST), "{size:?} {case}");
            assert_eq!(words_of(&rt, ACT).as_deref(), Some(words::CHECK_STATUS));
            press(&mut rt, ACT);
            until(&mut rt, "the status was read", |_| {
                service.count(Op::CatalogReviewStatus) == 1
            });
            settle(&mut rt, 3);
            assert_eq!(
                service.sent(Op::CatalogReviewStatus),
                [json!({"request_key": "scene-key"})],
                "{size:?} {case}"
            );
            let unresolved = rt
                .state
                .data
                .cloud_catalog
                .reviews
                .attempts
                .unresolved(&alfonso_core::panes::catalog::review::ReviewKey::fleet(
                    HERE, SKILL,
                ))
                .is_some();
            match after {
                After::Saved => {
                    assert!(!unresolved, "{size:?} {case}");
                    assert!(!in_dialog(&rt, words::LOST), "{size:?} {case}");
                    assert!(rect_of(&rt, ACT).is_none(), "{size:?} {case}");
                }
                After::Refused => {
                    assert!(!unresolved, "{size:?} {case}");
                    assert!(in_dialog(&rt, words::NOT_SAVED), "{size:?} {case}");
                    assert_eq!(
                        words_of(&rt, ACT).as_deref(),
                        Some(words::REVIEW_AGAIN),
                        "{size:?} {case}"
                    );
                }
                After::Unknown => {
                    assert!(unresolved, "{size:?} {case}");
                    assert!(in_dialog(&rt, words::LOST), "{size:?} {case}");
                    assert_eq!(
                        words_of(&rt, ACT).as_deref(),
                        Some(words::CHECK_STATUS),
                        "{size:?} {case}"
                    );
                }
            }
            assert_eq!(service.applies(), 0, "{size:?} {case}");
            assert_eq!(
                service.count(Op::CatalogReviewPrepare),
                0,
                "{size:?} {case}"
            );
        }
    }
}

/// An approval whose answer was lost is the one review of its package this
/// session: closed, then asked for from a second window, and with the
/// installed list changing under it, it shows its own status view. Nothing
/// is prepared, and its Check status reads the status under the key it
/// went out under.
#[test]
fn an_unresolved_approval_keeps_its_key_across_close_another_window_and_a_new_list() {
    for size in WIDTHS {
        let (mut rt, other) = two_windows_of(size);
        rt.update(|s, _| scenes::recorded(s, Look::Lost));
        settle(&mut rt, 3);
        let service = Service::default();
        service.queue(
            Op::CatalogReviewStatus,
            recorded(scenes::SKILL, "phone-status-unknown"),
        );
        service.install(&mut rt);
        assert!(in_dialog(&rt, words::LOST), "{size:?}");
        close(&mut rt, Closing::Escape);
        crate::screen_tests::window_draws::in_window(&mut rt, &other, |s, tx| {
            *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
            let package = skill_package();
            crate::panes::catalog::review::open(
                s,
                0,
                "elsewhere".into(),
                &package,
                Operation::Add,
                tx,
            );
        });
        let shown = |rt: &mut Runtime<App>| {
            rt.with_window(&other, |window| {
                settle(window, 3);
                (
                    lines(window).iter().any(|line| line == words::LOST),
                    words_of(window, ACT),
                )
            })
            .expect("the second window is open")
        };
        assert_eq!(
            shown(&mut rt),
            (true, Some(words::CHECK_STATUS.to_owned())),
            "{size:?}: the second window shows the approval's own status"
        );
        // The list now holds the skill, waiting to be ready.
        let waiting = row_here("skill", SKILL, "1.0.0", "waiting");
        installed(&mut rt, Some(Listed::Read(vec![waiting])));
        assert_eq!(
            shown(&mut rt),
            (true, Some(words::CHECK_STATUS.to_owned())),
            "{size:?}: a new list moved the approval on"
        );
        assert_eq!(service.ops(), [], "{size:?}: reopening sent something");
        rt.with_window(&other, |window| press(window, ACT))
            .expect("the second window is open");
        settle(&mut rt, 3);
        assert_eq!(
            service.sent(Op::CatalogReviewStatus),
            [json!({"request_key": "scene-key"})],
            "{size:?}"
        );
        assert_eq!(service.count(Op::CatalogReviewPrepare), 0, "{size:?}");
        assert_eq!(service.applies(), 0, "{size:?}");
    }
}

/// The recorded review of the skill, as the service prepares it again
/// under the review id `id`.
fn renewed(id: &str) -> Answer {
    recorded(scenes::SKILL, "phone-prepare-skill").map(|bytes| {
        String::from_utf8(bytes)
            .unwrap()
            .replace("<review-1>", id)
            .into_bytes()
    })
}

/// A press drawn before the connection dropped and came back approves
/// nothing, and the review can't be approved again until it is reviewed
/// again: Review again prepares a new review naming the one it replaces.
/// An approval refused because that review expired leaves Review again
/// once more, and each approval goes out under a key of its own.
#[test]
fn a_reconnect_refuses_the_press_drawn_before_and_each_approval_has_its_own_key() {
    for size in WIDTHS {
        let mut rt = showing(size, |s| scenes::recorded(s, Look::Skill));
        let service = Service::default();
        service.queue(Op::CatalogReviewPrepare, renewed("<review-3>"));
        service.queue(
            Op::CatalogReviewApply,
            recorded(scenes::REFUSALS, "apply-expired"),
        );
        service.queue(Op::CatalogReviewPrepare, renewed("<review-4>"));
        service.queue(
            Op::CatalogReviewApply,
            recorded(scenes::SKILL, "phone-apply"),
        );
        service.install(&mut rt);
        until(&mut rt, "Install is ready", ready);
        let (id, before) = drawn(&rt);
        rt.update(|s, _| s.data.sign_ins_transport_epoch = Some(0));
        settle(&mut rt, 5);
        assert!(!ready(&rt), "{size:?}: ready with no connection");
        rt.update(|s, _| s.data.sign_ins_transport_epoch = None);
        settle(&mut rt, 5);
        rt.update(move |s, tx| install_pressed(s, id, &before, tx));
        settle(&mut rt, 3);
        assert_eq!(service.applies(), 0, "{size:?}: the press drawn before");
        assert!(!ready(&rt), "{size:?}: approvable with no fresh review");
        assert!(
            in_dialog(&rt, words::UNVERIFIED),
            "{size:?}: {:?}",
            lines(&rt)
        );
        assert_eq!(words_of(&rt, ACT).as_deref(), Some(words::REVIEW_AGAIN));
        press(&mut rt, ACT);
        until(&mut rt, "the new review is ready", ready);
        press(&mut rt, INSTALL);
        until(&mut rt, "the review expired", |rt| in_dialog(rt, EXPIRED));
        assert_eq!(words_of(&rt, ACT).as_deref(), Some(words::REVIEW_AGAIN));
        press(&mut rt, ACT);
        until(&mut rt, "the next review is ready", ready);
        press(&mut rt, INSTALL);
        until(&mut rt, "the next approval went out", |_| {
            service.applies() == 2
        });
        let prepared = service.sent(Op::CatalogReviewPrepare);
        assert_eq!(prepared.len(), 2, "{size:?}");
        assert_eq!(prepared[0]["replaces"], "<review-1>", "{size:?}");
        assert_eq!(prepared[1]["replaces"], "<review-3>", "{size:?}");
        let sent = service.sent(Op::CatalogReviewApply);
        assert_eq!(sent[0]["review_id"], "<review-3>", "{size:?}");
        assert_eq!(sent[1]["review_id"], "<review-4>", "{size:?}");
        let keys = keys_sent(&service);
        assert!(
            !keys[0].is_empty() && !keys[1].is_empty() && keys[0] != keys[1],
            "{size:?}: {keys:?}"
        );
    }
}
