//! Return and Escape on each control of the review that Tab reaches, before
//! and after the approval went out. Return does only what the focused
//! control does; it approves only on Install, or on the dialog itself with
//! no control focused. Escape closes the dialog before the approval went
//! out, and after it only dismisses it.

use alfonso_core::panes::catalog::review::words;
use alfonso_core::wire::Op;
use rune::Key;
use serde_json::json;

use super::*;
use crate::dialog::{CLOSE_BUTTON, SURFACE};
use crate::panes::catalog::review::{ACT, CANCEL, INSTALL};
use crate::panes::catalog::review_scenes::{self as scenes, Look};
use crate::source::catalog_reads::reviews::HERE;

/// The controls Tab reaches in the dialog, starting from the dialog
/// itself, in order: each by its key and its path.
fn stops(rt: &mut Runtime<App>) -> Vec<(Option<String>, String)> {
    focus_surface(rt);
    let mut found = Vec::new();
    for _ in 0..40 {
        key(rt, Key::Tab);
        let Some(at) = focused(rt) else {
            break;
        };
        if at.0.as_deref() == Some(SURFACE) || found.contains(&at) {
            break;
        }
        found.push(at);
    }
    found
}

/// The review `look` over a window `size` points big, with the stand-in
/// answering one approval as recorded, and the keyboard `tabs` stops on
/// from the dialog itself (on the dialog itself for none).
fn at_stop(size: (f32, f32), look: Look, tabs: usize) -> (Runtime<App>, Service) {
    let mut rt = showing(size, move |s| scenes::recorded(s, look));
    let service = Service::default();
    service.queue(
        Op::CatalogReviewApply,
        recorded(scenes::SKILL, "phone-apply"),
    );
    service.install(&mut rt);
    focus_surface(&mut rt);
    for _ in 0..tabs {
        key(&mut rt, Key::Tab);
    }
    (rt, service)
}

/// Whether the approval of the scene's package is still unresolved.
fn unresolved(rt: &Runtime<App>, package: &str) -> bool {
    rt.state
        .data
        .cloud_catalog
        .reviews
        .attempts
        .unresolved(&alfonso_core::panes::catalog::review::ReviewKey::fleet(
            HERE, package,
        ))
        .is_some()
}

/// A flow's Details.
const DETAILS: &str = "catalog-review-details";
/// A flow's Source code.
const SOURCE: &str = "catalog-review-source";
/// Try again in a disclosure whose read got no answer.
const RETRY: &str = "catalog-review-retry";

/// Each review state with its package, whether its approval went out, and
/// every control the dialog draws that the keyboard reaches, in Tab order:
/// the close button, each flow's disclosures, then the foot's buttons.
const LOOKS: [(Look, &str, bool, &[&str]); 4] = [
    (
        Look::Persona,
        "@example/persona-cto",
        false,
        &[
            CLOSE_BUTTON,
            DETAILS,
            SOURCE,
            DETAILS,
            SOURCE,
            CANCEL,
            INSTALL,
        ],
    ),
    // Install is held while a script's read is unanswered.
    (
        Look::FetchFailed,
        "@example/persona-cto",
        false,
        &[
            CLOSE_BUTTON,
            DETAILS,
            SOURCE,
            RETRY,
            DETAILS,
            SOURCE,
            CANCEL,
        ],
    ),
    (
        Look::Lost,
        "@example/hello-skill",
        true,
        &[CLOSE_BUTTON, ACT, CANCEL],
    ),
    (
        Look::Pending,
        "@example/hello-skill",
        true,
        &[CLOSE_BUTTON, CANCEL],
    ),
];

/// Every control in the dialog over the window that can take the keyboard,
/// by key, in the order it is drawn.
fn controls(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.focusable
                && !e.disabled
                && e.path.contains(SURFACE)
                && e.key.as_deref() != Some(SURFACE)
        })
        .map(|e| e.key.unwrap_or(e.path))
        .collect()
}

/// Return on each control Tab reaches does that control's own action and
/// nothing else: Install approves once, Cancel and the close button close,
/// a disclosure opens and reads only its own script, Try again reads the
/// script again, Check status reads the status under the approval's own
/// key. None of the others approves anything. Return on the dialog itself
/// approves only a review that stands ready. Tab reaches every control the
/// dialog draws, the close button included, and nothing else.
#[test]
fn return_on_each_focused_control_does_only_that_controls_action() {
    let mut problems = Vec::new();
    for size in WIDTHS {
        for (look, package, sent, expected) in LOOKS {
            let mut probe = showing(size, move |s| scenes::recorded(s, look));
            let stops = stops(&mut probe);
            let keys: Vec<String> = stops
                .iter()
                .map(|(key, path)| key.clone().unwrap_or_else(|| path.clone()))
                .collect();
            assert_eq!(keys, expected, "{size:?} {look:?}: the Tab stops");
            assert_eq!(
                keys,
                controls(&probe),
                "{size:?} {look:?}: Tab misses a control the dialog draws"
            );
            let ready_before = ready(&probe);
            println!(
                "tab-stops\t{look:?}\t{}x{}\t{:?}",
                size.0,
                size.1,
                stops
                    .iter()
                    .map(|(key, _)| key.clone().unwrap_or_default())
                    .collect::<Vec<_>>()
            );
            // The dialog itself, then each stop.
            for tabs in 0..=stops.len() {
                let (mut rt, service) = at_stop(size, look, tabs);
                let at = focused(&rt);
                let expected = if tabs == 0 {
                    Some(SURFACE.to_owned())
                } else {
                    stops[tabs - 1].0.clone()
                };
                assert_eq!(
                    at.as_ref().map(|(key, _)| key.clone()),
                    Some(expected.clone()),
                    "{size:?} {look:?}: stop {tabs}"
                );
                let key_at = expected.unwrap_or_default();
                let before = lines(&rt);
                crate::gate::take_authorized();
                rt.frame(1.);
                key(&mut rt, Key::Enter);
                settle(&mut rt, 3);
                let what = format!("{size:?} {look:?}: Return on {key_at}");
                let mut check = |holds: bool, why: String| {
                    if !holds {
                        problems.push(format!("{what}: {why}"));
                    }
                };
                let approves = key_at == INSTALL || (key_at == SURFACE && ready_before);
                let ops = service.ops();
                check(
                    service.applies() == usize::from(approves),
                    format!(
                        "{} approvals, {} expected",
                        service.applies(),
                        usize::from(approves)
                    ),
                );
                check(
                    crate::gate::take_authorized().len() == usize::from(approves),
                    "the input gate let a different number of writes through".into(),
                );
                match key_at.as_str() {
                    CANCEL | CLOSE_BUTTON => {
                        check(!reviewing(&rt), "the dialog stayed open".into());
                        if sent {
                            check(
                                unresolved(&rt, package),
                                "closing ended the approval".into(),
                            );
                        }
                        check(ops.is_empty(), format!("sent {ops:?}"));
                    }
                    DETAILS => {
                        check(reviewing(&rt), "the dialog closed".into());
                        check(lines(&rt) != before, "nothing opened".into());
                        check(ops.is_empty(), format!("sent {ops:?}"));
                    }
                    SOURCE | RETRY => {
                        check(reviewing(&rt), "the dialog closed".into());
                        // A disclosure already open closes; one closed, or
                        // one whose read failed, reads its own script.
                        check(
                            ops.iter().all(|op| *op == Op::CatalogReviewSource) && ops.len() <= 1,
                            format!("sent {ops:?}"),
                        );
                        if key_at == RETRY || lines(&rt) == before {
                            check(
                                ops == [Op::CatalogReviewSource],
                                format!("read nothing: sent {ops:?}"),
                            );
                        }
                    }
                    ACT => {
                        check(reviewing(&rt), "the dialog closed".into());
                        check(
                            service.sent(Op::CatalogReviewStatus)
                                == [json!({"request_key": "scene-key"})],
                            format!("sent {ops:?}"),
                        );
                        check(
                            service.count(Op::CatalogReviewPrepare) == 0,
                            "prepared a review".into(),
                        );
                    }
                    INSTALL => {}
                    SURFACE if approves => {}
                    _ => {
                        check(reviewing(&rt), "the dialog closed".into());
                        check(
                            !ops.contains(&Op::CatalogReviewApply),
                            format!("sent {ops:?}"),
                        );
                    }
                }
            }
        }
    }
    assert!(
        problems.is_empty(),
        "{} keys did something other than their control's own action:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// Escape on each control Tab reaches, and on the dialog itself, closes the
/// dialog sending nothing. After the approval went out it only dismisses
/// the dialog: the approval stays unresolved, and nothing is read or sent
/// again.
#[test]
fn escape_on_each_focused_control_closes_before_the_approval_and_only_dismisses_after() {
    let mut problems = Vec::new();
    for size in WIDTHS {
        for (look, package, sent, _) in LOOKS {
            let mut probe = showing(size, move |s| scenes::recorded(s, look));
            let count = stops(&mut probe).len();
            for tabs in 0..=count {
                let (mut rt, service) = at_stop(size, look, tabs);
                let at = focused(&rt).and_then(|(key, _)| key).unwrap_or_default();
                crate::gate::take_authorized();
                key(&mut rt, Key::Escape);
                settle(&mut rt, 3);
                let what = format!("{size:?} {look:?}: Escape on {at}");
                let ops = service.ops();
                for (holds, why) in [
                    (!reviewing(&rt), "the dialog stayed open".to_owned()),
                    (ops.is_empty(), format!("sent {ops:?}")),
                    (
                        crate::gate::take_authorized().is_empty(),
                        "the input gate let a write through".into(),
                    ),
                    (
                        unresolved(&rt, package) == sent,
                        "the approval's state changed".into(),
                    ),
                ] {
                    if !holds {
                        problems.push(format!("{what}: {why}"));
                    }
                }
            }
        }
    }
    assert!(
        problems.is_empty(),
        "{} presses of Escape did something else than close:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// While the approval is out, the dialog offers only Close: Return there
/// closes it and sends nothing, and the saving words stay true to what is
/// known.
#[test]
fn while_saving_the_dialog_offers_only_close() {
    for size in WIDTHS {
        let mut rt = showing(size, |s| scenes::recorded(s, Look::Pending));
        assert!(in_dialog(&rt, words::SAVING), "{size:?}");
        assert!(rect_of(&rt, INSTALL).is_none(), "{size:?}");
        assert!(rect_of(&rt, ACT).is_none(), "{size:?}");
        let stops: Vec<Option<String>> = stops(&mut rt).into_iter().map(|(key, _)| key).collect();
        assert!(
            stops
                .iter()
                .all(|key| matches!(key.as_deref(), Some(CANCEL | CLOSE_BUTTON))),
            "{size:?}: {stops:?}"
        );
    }
}
