//! The review dialog over a window, from the service's recorded reviews:
//! every package kind the Catalog installed or updated before reads in full
//! and can be approved, and a press drawn before something it rested on
//! changed approves nothing.

use std::sync::{Arc, Mutex};

use alfonso_core::gate::Gate;
use alfonso_core::panes::catalog::review::{Drawn, Inventory, Now, Operation};
use alfonso_core::wire::Op;
use alfonso_core::wire::cloud_catalog::browse::Package;
use alfonso_core::wire::projects::kinds::{Answer, Installed};
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::review_scenes::{self as scenes, Look};
use crate::dialog::Dialog;
use crate::screen_tests::{settle, window_of};
use crate::shown::Shown;
use crate::source::catalog_reads::review_facts;
use crate::state::App;

mod after_install;
mod alignment;
mod fonsos;
mod lasting;
mod linear_update;
mod permissions;
mod plugin_access;
mod rows;
mod signed;
mod used_by;

#[test]
fn publisher_notes_keep_the_access_decision_and_identify_affected_fonsos() {
    for (name, set) in [
        (
            "changes",
            (|s: &mut App| scenes::many::update_notes(s, false, true)) as fn(&mut App),
        ),
        ("access", scenes::access_notes),
    ] {
        let mut rt = showing(set);
        let before = read(&rt);
        let sent = recording(&mut rt);
        assert!(before.0);
        let avatars = rt
            .elements()
            .into_iter()
            .filter(|e| {
                !e.exiting
                    && e.key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("catalog-use-avatar-"))
            })
            .count();
        assert_eq!(
            avatars,
            match name {
                "access" => 6,
                "changes" => 4,
                _ => 0,
            },
            "{name}"
        );
        if name == "access" {
            assert!(crate::screen_tests::top_of(&rt, "+37").is_some());
            assert!(!before.2);
            assert!(crate::screen_tests::top_of(&rt, "Used by 43 Fonsos").is_some());
            assert!(
                crate::screen_tests::top_of(&rt, "Allow more access for GitHub activity").is_some()
            );
        }
        assert!(
            sent.lock()
                .unwrap()
                .iter()
                .all(|(op, _)| !matches!(op, Op::CatalogReviewApply))
        );
    }
}

#[test]
fn updates_open_on_changes_and_switch_by_click_and_keyboard_without_approval() {
    use crate::screen_tests::{rect_of, top_of};
    use rune::{Key, KeyEvent, Mods};
    let mut rt = showing(|s| scenes::many::update_notes(s, false, true));
    let sent = recording(&mut rt);
    let change = "If the Fonso works on another branch, it names that branch in its reply.";
    assert!(top_of(&rt, "What’s new").is_some());
    assert!(top_of(&rt, "From CortexKit").is_some());
    assert!(top_of(&rt, "Used by 4 Fonsos").is_some());
    assert!(rect_of(&rt, "catalog-review-compare").is_none());
    assert!(!rt.elements().iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|t| t.contains("No new permissions"))
    }));
    // The Catalog behind the review also lists the parent persona.
    let parent_in_review = |rt: &Runtime<App>| {
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.path.contains(crate::dialog::SURFACE)
                && e.text.as_deref() == Some("Fonso base")
        })
    };
    assert!(!parent_in_review(&rt));
    assert!(top_of(&rt, change).is_some());
    let original = read(&rt);
    assert!(original.0 && original.2, "{original:?}");
    super::tests::press(&mut rt, "catalog-update-details");
    settle(&mut rt, 3);
    assert!(parent_in_review(&rt));
    assert!(top_of(&rt, change).is_none());
    assert!(rect_of(&rt, "catalog-review-compare").is_some());
    rt.update(|_, tx| tx.focus("catalog-update-changes", false));
    settle(&mut rt, 2);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, change).is_some());
    assert!(!parent_in_review(&rt));
    assert!(rect_of(&rt, "catalog-review-compare").is_none());
    assert_eq!(read(&rt), original);
    assert!(
        !sent
            .lock()
            .unwrap()
            .iter()
            .any(|(op, _)| matches!(op, Op::CatalogReviewApply | Op::CatalogReviewCompare))
    );
}

#[test]
fn a_first_install_has_no_update_tabs() {
    let rt = showing(|s| scenes::recorded(s, Look::Persona));
    assert!(crate::screen_tests::rect_of(&rt, "catalog-update-changes").is_none());
    assert!(crate::screen_tests::rect_of(&rt, "catalog-update-details").is_none());
    assert!(read(&rt).2);
}

/// A window of 1280 by 800 points, one of the sizes the review was drawn
/// at, showing the picture `scene`.
fn showing(scene: fn(&mut App)) -> Runtime<App> {
    let mut rt = window_of((1280., 800.));
    rt.update(move |s, _| scene(s));
    settle(&mut rt, 3);
    rt
}

/// What the review over the window says: whether it shows a review, why
/// it can't be approved, and whether Install stands ready.
fn read(rt: &Runtime<App>) -> (bool, Vec<String>, bool, String) {
    let s = &rt.state;
    let Some(Dialog::CatalogReview(opened)) = &*s.windows.first().dialog else {
        panic!("no review is open");
    };
    let catalog = &s.data.cloud_catalog;
    let (connection, current, revision) = review_facts(catalog);
    let now = Now {
        origin: None,
        connection,
        inventory: Inventory {
            answer: catalog.installed.as_ref(),
            current,
            revision,
        },
    };
    let view = opened.dialog.view(&catalog.reviews.attempts, &now);
    let blockers = opened
        .dialog
        .reviewed()
        .map(|shown| {
            shown
                .assessment()
                .blockers
                .iter()
                .map(|blocker| format!("{blocker:?}"))
                .collect()
        })
        .unwrap_or_default();
    let ready = view.confirm.as_ref().is_some_and(|confirm| confirm.enabled);
    let point = format!("{:?}", view.point);
    (view.review, blockers, ready, point)
}

/// Each kind the Catalog could install or update before reviews, and each
/// recorded choice, connection and change of address, reads as a whole
/// review that can be approved: a skill, a persona with its flows, a flow
/// update, a plugin with counted tools, one whose server lists its tools,
/// a plugin moving to a new address, an ability and a project memory pack.
#[test]
fn every_kind_the_catalog_installed_before_reads_as_an_approvable_review() {
    type Scene = (&'static str, fn(&mut App));
    let looks: [Scene; 9] = [
        ("skill", |s| scenes::recorded(s, Look::Skill)),
        ("persona", |s| scenes::recorded(s, Look::Persona)),
        ("flow update", |s| scenes::recorded(s, Look::Update)),
        ("plugin", |s| scenes::recorded(s, Look::PluginReviewedZero)),
        ("plugin from its server", |s| {
            scenes::recorded(s, Look::PluginFromServer)
        }),
        ("plugin address change", |s| {
            scenes::recorded(s, Look::PluginUpdateUrl)
        }),
        ("ability", |s| scenes::recorded(s, Look::Ability)),
        ("memory pack", |s| scenes::recorded(s, Look::MemoryPack)),
        ("two addresses", scenes::addresses),
    ];
    for (kind, scene) in looks {
        let rt = showing(scene);
        let (review, blockers, ready, point) = read(&rt);
        assert!(review, "{kind}: no review shown: {point}");
        assert!(blockers.is_empty(), "{kind}: {blockers:?}");
        assert!(ready, "{kind}: Install isn't ready");
    }
}

/// The ops a stand-in for this computer's Fonsos and Projects was asked
/// for, each approval answered as recorded. Nothing is written anywhere.
fn stand_in(rt: &mut Runtime<App>) -> std::sync::Arc<std::sync::Mutex<Vec<Op>>> {
    let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let kept = std::sync::Arc::clone(&sent);
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        Shown::quiet(&mut s.data.cloud_catalog).calls = Some(std::sync::Arc::new(move |request| {
            kept.lock().unwrap().push(request.op());
            match request.op() {
                Op::CatalogReviewApply => Ok(APPLIED.as_bytes().to_vec()),
                _ => Err(CallError::NotSent("not in this test".into())),
            }
        }));
    });
    settle(rt, 2);
    sent
}

/// The recorded answer to the skill's approval.
const APPLIED: &str = r#"{"result":{"generation":7,"pin_digest":"793049e9a6e75b9f6fe92c5aaaec594dbc400a87b2cabd26cfd19ca2170325c0","state":"applied"}}"#;

/// The review over the window: its opening and what its last frame drew.
fn drawn(rt: &Runtime<App>) -> (u64, Drawn) {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::CatalogReview(opened)) => (
            opened.opening_id(),
            opened.drawn.clone().expect("a drawn frame"),
        ),
        _ => panic!("no review is open"),
    }
}

fn applies(sent: &std::sync::Mutex<Vec<Op>>) -> usize {
    sent.lock()
        .unwrap()
        .iter()
        .filter(|op| **op == Op::CatalogReviewApply)
        .count()
}

#[test]
fn catalog_review_setup_offer_keeps_the_review_without_reapplying() {
    use crate::dialog::setup::operator_prompt_scenes as setup;
    use crate::screen_tests::rect_of;
    const OFFER: &str = "catalog-review-setup-operator-prompt";
    for reason in ["setup_required", "timeout"] {
        let mut rt = showing(|s| scenes::recorded(s, Look::UpdateWithPicks));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let log = sent.clone();
        rt.update(move |s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            setup::service_setup_required(s);
            Shown::quiet(&mut s.data.cloud_catalog).calls = Some(Arc::new(move |request| {
                log.lock().unwrap().push(request.op());
                if request.op() != Op::CatalogReviewApply {
                    return Err(CallError::NotSent("not in this test".into()));
                }
                Err(CallError::Module(serde_json::from_value(json!({
                    "code": "operator_presence_unavailable", "message": "Verification unavailable",
                    "detail": {"reason": reason}
                })).unwrap()))
            }));
        });
        let picked = |rt: &Runtime<App>| {
            super::review::opened(&rt.state, rt.state.windows.first_id())
                .unwrap()
                .dialog
                .reviewed()
                .unwrap()
                .picked()
                .clone()
        };
        let defaults = picked(&rt);
        let id = drawn(&rt).0;
        rt.update(move |s, tx| super::review::pick(s, id, "calendar", "cal-shared", tx));
        rt.update(move |s, tx| super::review::pick(s, id, "digest", "room-updates", tx));
        settle(&mut rt, 3);
        let before = picked(&rt);
        assert_ne!(before, defaults, "the choice differs from a fresh review");
        assert!(read(&rt).2, "the review is ready to update");
        let (id, drawn) = drawn(&rt);
        rt.update(move |s, tx| super::review::install_pressed(s, id, &drawn, tx));
        setup::wait_for(&mut rt, |rt| {
            super::review::opened(&rt.state, rt.state.windows.first_id())
                .is_some_and(|opened| opened.dialog.ending().is_some())
        });
        if reason == "timeout" {
            assert!(rect_of(&rt, OFFER).is_none());
        } else {
            setup::wait_for(&mut rt, |rt| rect_of(rt, OFFER).is_some());
            setup::visit_sheet(&mut rt, OFFER);
            rt.update(|s, _| setup::service_ready(s));
            setup::wait_for(&mut rt, |rt| read(rt).2);
            assert_eq!(picked(&rt), before);
            assert!(rect_of(&rt, OFFER).is_none());
        }
        assert_eq!(applies(&sent), 1);
    }
}

/// A press on Install drawn for the skill's review approves it once,
/// through the gate; the same press drawn before the list of what's
/// installed said the skill is already there approves nothing and asks the
/// gate for nothing, though the frame showing that hasn't been drawn yet.
#[test]
fn a_press_drawn_before_what_is_installed_changed_approves_nothing() {
    for changed in [false, true] {
        let mut rt = showing(|s| scenes::recorded(s, Look::Skill));
        let sent = stand_in(&mut rt);
        let (id, drawn) = drawn(&rt);
        crate::gate::take_authorized();
        rt.update(move |s, tx| {
            if changed {
                let installed: Vec<Installed> = serde_json::from_value(json!([{
                    "kind": "skill", "name": "@example/hello-skill", "version": "1.0.0",
                    "publisher": {"scope": "@example"}, "pinned": true, "here": "active",
                    "used_by": {"agents": [], "projects": []},
                }]))
                .unwrap();
                Shown::quiet(&mut s.data.cloud_catalog).installed = Some(Answer::Read(installed));
            }
            super::review::install_pressed(s, id, &drawn, tx);
        });
        settle(&mut rt, 3);
        let (authorized, approved) = (crate::gate::take_authorized().len(), applies(&sent));
        if changed {
            assert_eq!((authorized, approved), (0, 0), "a stale press approved");
        } else {
            assert_eq!((authorized, approved), (1, 1), "the current press");
        }
    }
}

/// The same package's review asked for from another window is still one
/// review in one window: no second review is asked for, and a press the
/// first window drew before the review left it approves nothing.
#[test]
fn another_window_holds_the_one_review_and_the_first_windows_press_approves_nothing() {
    let mut rt = showing(|s| scenes::recorded(s, Look::Skill));
    let sent = stand_in(&mut rt);
    let (id, drawn) = drawn(&rt);
    let package: Package = serde_json::from_value(json!({
        "name": "@example/hello-skill", "kind": "skill", "latest_version": "1.0.0",
        "summary": "A skill.", "first_party": false, "published_at": "2026-12-06T09:00:00Z",
    }))
    .unwrap();
    rt.update(|s, _| s.open_test_window(OTHER));
    settle(&mut rt, 2);
    rt.set_window_key(Some(OTHER));
    rt.update(move |s, tx| {
        *s.windows.get_mut(Some(OTHER)).gate = Gate::settled(crate::gate::now(s));
        super::review::open(s, 0, "elsewhere".into(), &package, Operation::Add, tx);
    });
    settle(&mut rt, 3);
    let reviewing = |window| {
        matches!(
            &*rt.state.windows.get(window).dialog,
            Some(Dialog::CatalogReview(_))
        )
    };
    assert_eq!(
        [reviewing(crate::state::FIRST), reviewing(Some(OTHER))]
            .iter()
            .filter(|shown| **shown)
            .count(),
        1,
        "one window shows the review"
    );
    assert!(!sent.lock().unwrap().contains(&Op::CatalogReviewPrepare));
    if !reviewing(crate::state::FIRST) {
        rt.set_window_key(crate::state::FIRST);
        crate::gate::take_authorized();
        rt.update(move |s, tx| super::review::install_pressed(s, id, &drawn, tx));
        settle(&mut rt, 3);
        assert!(crate::gate::take_authorized().is_empty());
        assert_eq!(applies(&sent), 0);
    }
}

const OTHER: &str = "other";

/// A stand-in for this computer's Fonsos and Projects that keeps each
/// request's operation and parameters; an approval and a status read are
/// answered as recorded, everything else is refused. Nothing is written
/// anywhere.
fn recording(rt: &mut Runtime<App>) -> Arc<Mutex<Vec<(Op, Value)>>> {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&sent);
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        Shown::quiet(&mut s.data.cloud_catalog).calls = Some(Arc::new(move |request| {
            let body: Value = serde_json::from_slice(&request.body()).unwrap();
            kept.lock()
                .unwrap()
                .push((request.op(), body["params"].clone()));
            match request.op() {
                Op::CatalogReviewApply | Op::CatalogReviewStatus => Ok(APPLIED.as_bytes().to_vec()),
                _ => Err(CallError::NotSent("not in this test".into())),
            }
        }));
    });
    settle(rt, 2);
    sent
}

/// An approval whose answer was lost keeps Check status while the list of
/// what's installed changes under it, as it will once the choice lands:
/// pressing it reads the status of exactly that attempt, under its own key,
/// and approves nothing again.
#[test]
fn check_status_stays_reachable_when_the_installed_list_changes_after_a_lost_answer() {
    let mut rt = showing(|s| scenes::recorded(s, Look::Lost));
    let sent = recording(&mut rt);
    let offered = |rt: &Runtime<App>| read(rt).3.contains("CheckStatus");
    assert!(offered(&rt), "{}", read(&rt).3);
    rt.update(|s, _| {
        let installed: Vec<Installed> = serde_json::from_value(json!([{
            "kind": "skill", "name": "@example/hello-skill", "version": "1.0.0",
            "publisher": {"scope": "@example"}, "pinned": true, "here": "waiting",
            "used_by": {"agents": [], "projects": []},
        }]))
        .unwrap();
        Shown::apply(&mut s.data.cloud_catalog, |held| {
            held.installed = Some(Answer::Read(installed));
            true
        });
    });
    settle(&mut rt, 3);
    assert!(offered(&rt), "{}", read(&rt).3);
    rt.frame(1.);
    super::tests::press(&mut rt, super::review::ACT);
    settle(&mut rt, 3);
    let sent = sent.lock().unwrap().clone();
    let status: Vec<&Value> = sent
        .iter()
        .filter(|(op, _)| *op == Op::CatalogReviewStatus)
        .map(|(_, params)| params)
        .collect();
    assert_eq!(status, [&json!({"request_key": "scene-key"})]);
    assert!(!sent.iter().any(|(op, _)| *op == Op::CatalogReviewApply));
}

#[test]
fn waiting_controls_catalog_review_comparison() {
    use super::install_tests::Entorhinal;

    const FILE: &str = include_str!("../../../fixtures/catalog-review-v2/in-use.json");
    const COMPARE: &str = "catalog-review-compare";
    let mut rt = showing(|s| scenes::recorded(s, Look::UpdateClipped));
    let service = Entorhinal::default();
    service.answer(FILE, "app-compare-clipped-users");
    rt.update(|s, _| service.install(s));
    settle(&mut rt, 3);
    super::tests::press(&mut rt, "catalog-update-details");
    settle(&mut rt, 3);
    rt.update(|s, tx| {
        crate::source::catalog_reads::hold_test_reply(s, Op::CatalogReviewCompare);
        crate::ui::focus(tx, COMPARE);
    });
    settle(&mut rt, 3);
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        COMPARE,
        |_| !service.sent(Op::CatalogReviewCompare).is_empty(),
        |rt| rt.update(|s, _| crate::source::catalog_reads::release_test_reply(s)),
        |rt| {
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.text.as_deref() == Some("257 things use this package."))
        },
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    assert_eq!(service.sent(Op::CatalogReviewCompare).len(), 1);
    assert!(service.sent(Op::CatalogReviewApply).is_empty());
}

#[test]
fn clipping_users_does_not_hide_the_total_or_claim_that_files_are_missing() {
    use super::install_tests::Entorhinal;
    const FILE: &str = include_str!("../../../fixtures/catalog-review-v2/in-use.json");
    let mut rt = showing(|s| scenes::recorded(s, Look::UpdateClipped));
    let service = Entorhinal::default();
    service.answer(FILE, "app-compare-clipped-users");
    rt.update(|s, _| service.install(s));
    settle(&mut rt, 3);
    let lines = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
    };
    assert!(lines(&rt).iter().any(|text| text == "1 more"));
    assert!(service.sent(Op::CatalogReviewCompare).is_empty());
    super::tests::press(&mut rt, "catalog-update-details");
    settle(&mut rt, 3);
    super::tests::press(&mut rt, "catalog-review-compare");
    settle(&mut rt, 6);
    assert_eq!(service.sent(Op::CatalogReviewCompare).len(), 1);
    let words = lines(&rt);
    assert!(
        words
            .iter()
            .any(|text| text == "257 things use this package.")
    );
    assert!(
        !words
            .iter()
            .any(|text| text.contains("differences aren’t shown"))
    );
    assert!(service.sent(Op::CatalogReviewApply).is_empty());
}

#[test]
fn cto_has_two_flow_cards_and_fetches_the_full_script_only_on_open() {
    use super::install_tests::Entorhinal;
    const FILE: &str = include_str!("../../../fixtures/catalog-review-v2/cto-pair.json");
    let mut rt = showing(|s| scenes::recorded(s, Look::Persona));
    let service = Entorhinal::default();
    service.answer(FILE, "source-first-chunk");
    service.answer(FILE, "source-last-chunk");
    rt.update(|s, _| service.install(s));
    settle(&mut rt, 3);
    let buttons: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref() == Some("catalog-review-source"))
        .collect();
    assert_eq!(buttons.len(), 2);
    assert!(service.sent(Op::CatalogReviewSource).is_empty());
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("catalog-review-flow-@example/flow-")))
            .count(),
        2
    );
    let first = buttons
        .iter()
        .min_by(|a, b| a.rect[1].total_cmp(&b.rect[1]))
        .unwrap();
    crate::screen_tests::click(&mut rt, first.rect);
    settle(&mut rt, 8);
    let expected: Vec<serde_json::Value> = serde_json::from_str::<Vec<serde_json::Value>>(FILE)
        .unwrap()
        .iter()
        .filter(|e| {
            matches!(
                e["case"].as_str(),
                Some("source-first-chunk" | "source-last-chunk")
            )
        })
        .map(|e| {
            serde_json::from_str::<serde_json::Value>(e["request_bytes"].as_str().unwrap()).unwrap()
                ["params"]
                .clone()
        })
        .collect();
    assert_eq!(expected.len(), 2);
    assert_eq!(service.sent(Op::CatalogReviewSource), expected);
    let code = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("approval-source-text"))
        .unwrap();
    assert_eq!(code.text.unwrap().len(), 20033);
    assert!(service.sent(Op::CatalogReviewApply).is_empty());
}

/// A pointer pressed on Install, or on Update, and held while a list's
/// choice changes through a screen reader is not a press on what the frame
/// shows after it: releasing it requests no authorization and sends nothing.
/// A fresh press approves the new choice, exactly once.
fn held_pointer(change: &str, scene: fn(&mut App)) {
    use rune::accesskit::Action;
    {
        let mut rt = showing(scene);
        let sent = recording(&mut rt);
        let pick = |rt: &mut Runtime<App>, key: &str| {
            assert!(rt.accessibility_action(key, Action::Click, None), "{key}");
            settle(rt, 3);
        };
        assert!(!read(&rt).2, "{change}: ready before any choice");
        pick(&mut rt, "approval-pick-calendar-cal-personal");
        pick(&mut rt, "approval-pick-digest-room-planning");
        assert!(read(&rt).2, "{change}: not ready after the choices");
        rt.frame(1.);
        let before = drawn(&rt);
        let button = super::review::INSTALL;
        let [x, y, w, h] = crate::screen_tests::rect_of(&rt, button).unwrap();
        let (x, y) = (x + w / 2., y + h / 2.);
        crate::gate::take_authorized();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        pick(&mut rt, "approval-pick-digest-room-updates");
        assert!(read(&rt).2, "{change}");
        assert_ne!(before, drawn(&rt), "{change}");
        rt.pointer_up(x, y);
        settle(&mut rt, 3);
        let applies = |sent: &Mutex<Vec<(Op, Value)>>| -> Vec<Value> {
            sent.lock()
                .unwrap()
                .iter()
                .filter(|(op, _)| *op == Op::CatalogReviewApply)
                .map(|(_, params)| params.clone())
                .collect()
        };
        assert_eq!(
            applies(&sent).len(),
            0,
            "{change}: the held press approved a choice made after it went down"
        );
        assert!(crate::gate::take_authorized().is_empty(), "{change}");
        rt.frame(1.);
        super::tests::press(&mut rt, button);
        settle(&mut rt, 3);
        let applied = applies(&sent);
        assert_eq!(applied.len(), 1, "{change}");
        assert_eq!(
            applied[0]["selections"],
            json!({"calendar": ["cal-personal"], "digest": ["room-updates"]}),
            "{change}"
        );
        assert_eq!(crate::gate::take_authorized().len(), 1, "{change}");
    }
}

#[test]
fn a_held_pointer_on_install_never_approves_a_choice_made_after_it_went_down() {
    held_pointer("install", |s| scenes::recorded(s, Look::InstallWithPicks));
}

#[test]
fn a_held_pointer_on_update_never_approves_a_choice_made_after_it_went_down() {
    held_pointer("update", |s| scenes::recorded(s, Look::UpdateWithPicks));
}

#[test]
fn waiting_controls_catalog_update_of_one_package() {
    use crate::test_support::waiting;

    let mut rt = showing(|s| scenes::many::update_notes(s, false, true));
    let sent = recording(&mut rt);
    let update = super::review::INSTALL;
    rt.update(|s, tx| {
        crate::source::catalog_reads::hold_test_reply(s, Op::CatalogReviewApply);
        crate::ui::focus(tx, update);
        crate::test_support::gate_later(s, 1.);
    });
    settle(&mut rt, 3);
    let count = || {
        sent.lock()
            .unwrap()
            .iter()
            .filter(|(op, _)| *op == Op::CatalogReviewApply)
            .count()
    };
    let seen = waiting::observe(
        &mut rt,
        update,
        |_| count() == 1,
        |rt| rt.update(|s, _| crate::source::catalog_reads::release_test_reply(s)),
        |rt| crate::screen_tests::rect_of(rt, update).is_none(),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    assert_eq!(count(), 1);
}

#[test]
fn the_plugin_install_only_sends_the_selected_alfonso_on_a_fresh_press() {
    let mut rt = showing(|s| {
        scenes::reading(
            s,
            include_str!("../../../fixtures/catalog-review-v2/plugin-picks.json"),
            "published-linear-with-picks-prepare",
        );
    });
    let sent = recording(&mut rt);
    let (review, blocks, enabled, point) = read(&rt);
    assert!(review && blocks.is_empty() && enabled, "{blocks:?} {point}");
    for (ending, label) in [(1, "Ada (Engineering)"), (2, "Ada (Planning)")] {
        let key = format!("approval-pick-alfonsos-agent_{ending:016}");
        assert!(rt.elements().iter().any(|e| !e.exiting
            && e.key.as_deref() == Some(&key)
            && e.label.as_deref() == Some(label)));
    }
    let button = super::review::INSTALL;
    let [x, y, w, h] = crate::screen_tests::rect_of(&rt, button).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    crate::gate::take_authorized();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    assert!(rt.accessibility_action(
        "approval-pick-alfonsos-agent_0000000000000002",
        rune::accesskit::Action::Click,
        None
    ));
    settle(&mut rt, 3);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(
        sent.lock()
            .unwrap()
            .iter()
            .all(|(op, _)| *op != Op::CatalogReviewApply)
    );
    assert!(crate::gate::take_authorized().is_empty());
    rt.frame(1.);
    super::tests::press(&mut rt, button);
    settle(&mut rt, 3);
    let sent = sent.lock().unwrap();
    let applies: Vec<_> = sent
        .iter()
        .filter(|(op, _)| *op == Op::CatalogReviewApply)
        .collect();
    assert_eq!(applies.len(), 1);
    assert_eq!(
        applies[0].1["selections"],
        json!({"alfonsos":["agent_0000000000000002"]})
    );
    assert_eq!(crate::gate::take_authorized().len(), 1);
}
