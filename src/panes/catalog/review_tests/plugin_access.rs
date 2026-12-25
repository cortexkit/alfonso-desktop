//! Service Connections' re-recorded check replies for plugin access
//! (`fixtures/plugin-access-v1.7/check.json`), each replayed through
//! the review's list of Fonsos: the list Service Connections serves in
//! `card_picks` is set into the Linear plugin's review, as the Catalog's
//! review carries it for that exact release, and the window draws it with
//! its served question and options, in order, none picked. A reply with no
//! list draws no list. When every Fonso already has access to a plugin that
//! keeps access across its update, Service Connections serves no list, and
//! the window then draws no list and sends no choice of Fonsos.

use serde_json::Value;

use super::*;
use crate::screen_tests::rect_of;

const CHECK: &str = include_str!("../../../../fixtures/plugin-access-v1.7/check.json");
const LIST: &str = "catalog-fonso-list";
const PREFIX: &str = "approval-pick-alfonsos-";
const SIZES: [(f32, f32); 2] = [(1280., 800.), (980., 640.)];

/// The reply `case` of the check sample.
fn reply(case: &str) -> Value {
    let all: Value = serde_json::from_str(CHECK).expect("the pinned check replies");
    all[case]["result"].clone()
}

/// The lists the reply `case` serves, as its `card_picks` sections.
fn served(case: &str) -> Option<Vec<Value>> {
    reply(case)["card_picks"]["sections"].as_array().cloned()
}

/// The Linear review answered by `served`, in a window of `size`: an update
/// for a reply about an update, an install otherwise.
fn shown(size: (f32, f32), update: bool, served: Option<Vec<Value>>) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(move |s, _| scenes::linear_update::checked(s, update, served));
    settle(&mut rt, 3);
    rt
}

/// The keys of the Fonso rows drawn, in order.
fn rows(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .filter(|key| key.starts_with(PREFIX))
        .collect()
}

#[test]
fn every_recorded_check_reply_draws_exactly_the_list_it_serves() {
    let all: Value = serde_json::from_str(CHECK).unwrap();
    let cases: Vec<&str> = all
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        cases,
        [
            "empty_fleet",
            "fleet_unavailable",
            "install",
            "two_candidates",
            "unchanged",
            "unchanged_and_new",
            "upgrade_preserving",
            "upgrade_revoking",
        ],
        "a case was added or removed: replay it here"
    );
    for case in cases {
        let answer = reply(case);
        if answer["ok"] == false {
            // A refused check gives the review nothing to offer: no list.
            assert_eq!(case, "fleet_unavailable");
            assert!(answer.get("card_picks").is_none());
            continue;
        }
        let sections = served(case);
        // A list always comes with its digest, and no digest without one.
        assert_eq!(
            sections.is_some(),
            answer.get("picks_digest").is_some(),
            "{case}"
        );
        let rt = shown(
            (1280., 800.),
            case.starts_with("upgrade_"),
            sections.clone(),
        );
        let (review, blockers, ready, point) = read(&rt);
        assert!(
            review && blockers.is_empty(),
            "{case}: {blockers:?} {point}"
        );
        assert!(ready, "{case}: the review can't be approved: {point}");
        let Some(sections) = sections else {
            assert!(
                rect_of(&rt, LIST).is_none(),
                "{case}: a list with nothing served"
            );
            assert!(rows(&rt).is_empty(), "{case}");
            continue;
        };
        let [section] = &sections[..] else {
            panic!("{case}: more than one list");
        };
        let label = section["label"].as_str().unwrap();
        let list = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(LIST))
            .unwrap_or_else(|| panic!("{case}: no list drawn"));
        assert_eq!(list.label.as_deref(), Some(label), "{case}");
        assert!(
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.text.as_deref() == Some(label)),
            "{case}: the served question isn't its heading"
        );
        let options = section["options"].as_array().unwrap();
        let expected: Vec<String> = options
            .iter()
            .map(|option| format!("{PREFIX}{}", option["id"].as_str().unwrap()))
            .collect();
        assert_eq!(rows(&rt), expected, "{case}");
        for option in options {
            let key = format!("{PREFIX}{}", option["id"].as_str().unwrap());
            assert!(
                rt.elements().iter().any(|e| !e.exiting
                    && e.key.as_deref() == Some(key.as_str())
                    && e.label.as_deref() == option["label"].as_str()),
                "{case}: {key} isn't drawn under its served name"
            );
        }
        let count = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("catalog-fonso-count"))
            .unwrap();
        assert_eq!(
            count.label,
            Some(format!("0 of {} selected", options.len())),
            "{case}"
        );
    }
    // The update that keeps access asks in its new words.
    assert_eq!(
        served("upgrade_preserving").unwrap()[0]["label"],
        "Give more Fonsos access to Linear issues? Fonsos that already use it keep their access."
    );
}

/// Every Fonso already has access: Service Connections serves the update
/// that keeps access with no list and no digest. The window draws no list,
/// sends nothing while it stands, and its approval carries no choice of
/// Fonsos.
#[test]
fn an_update_everyone_already_has_access_to_draws_no_list_and_sends_no_choice() {
    let mut everyone = reply("upgrade_preserving");
    let members = everyone.as_object_mut().unwrap();
    members.remove("card_picks");
    members.remove("picks_digest");
    let lists = everyone["card_picks"]["sections"].as_array().cloned();
    assert!(lists.is_none());
    for size in SIZES {
        let mut rt = shown(size, true, lists.clone());
        let sent = recording(&mut rt);
        settle(&mut rt, 3);
        let (review, blockers, ready, point) = read(&rt);
        assert!(
            review && blockers.is_empty() && ready,
            "{size:?}: {blockers:?} {point}"
        );
        assert!(
            rect_of(&rt, LIST).is_none(),
            "{size:?}: a list of Fonsos is drawn"
        );
        assert!(rows(&rt).is_empty(), "{size:?}");
        assert!(
            !rt.elements().iter().any(|e| !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("catalog-review-picks-"))),
            "{size:?}: a section for lists to pick from is drawn"
        );
        assert!(
            sent.lock().unwrap().is_empty(),
            "{size:?}: the window sent {:?}",
            sent.lock().unwrap()
        );
        super::super::tests::press(&mut rt, super::super::review::INSTALL);
        settle(&mut rt, 3);
        let sent = sent.lock().unwrap();
        let applies: Vec<_> = sent
            .iter()
            .filter(|(op, _)| *op == Op::CatalogReviewApply)
            .collect();
        assert_eq!(applies.len(), 1, "{size:?}: {sent:?}");
        assert!(
            applies[0].1.get("selections").is_none(),
            "{size:?}: a choice of Fonsos went out: {}",
            applies[0].1
        );
    }
}
