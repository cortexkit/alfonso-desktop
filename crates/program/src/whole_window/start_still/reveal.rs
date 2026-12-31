use std::collections::BTreeSet;

use super::{Findings, Order, picture, replay};
use alfonso_desktop::test_support::startup::{Place, places};

#[derive(Debug, Default, PartialEq, Eq)]
struct Body {
    words: picture::Picture,
    empty: BTreeSet<String>,
    reading: BTreeSet<String>,
    held: BTreeSet<String>,
}

/// A held first picture may already be whole at zero. Otherwise the only
/// change before the last answer is the allowed deadline reveal, which
/// leaves a reading line in the pane that is still waiting for that answer.
fn check(place: &Place, warm: bool, order: Order) {
    let replies = order.schedule(
        place
            .replies
            .iter()
            .filter(|reply| !warm || !reply.prefetch)
            .collect(),
    );
    let last = replies.last().map_or(0, |(ms, _)| *ms);
    let waiting_until = if matches!(order, Order::Missing) {
        400
    } else {
        last.min(400)
    };
    let mut frames = Vec::new();
    replay(place, warm, order, true, &mut Findings::new(), |rt, ms| {
        let body = Body {
            words: picture::body(rt, place.view == "Settings"),
            empty: picture::slots(rt, "opening-body"),
            reading: picture::reading_slots(rt),
            held: picture::slots(rt, "opening-held"),
        };
        if frames.last().is_none_or(|(_, before)| *before != body) {
            frames.push((ms, body));
        }
    });

    let name = place.name;
    if waiting_until != 0 {
        for (ms, body) in frames.iter().filter(|(ms, _)| *ms < waiting_until) {
            assert!(
                body.words.is_empty() && !body.empty.is_empty(),
                "{name} showed some of its body at {ms} ms ({warm}, {order:?}): {body:?}"
            );
        }
    }
    let visible: Vec<_> = frames
        .iter()
        .filter(|(ms, _)| *ms >= waiting_until)
        .collect();
    let (shown_at, shown) = visible.first().expect("an opening body was drawn");
    assert_eq!(
        *shown_at, waiting_until,
        "{name}: reveal ({warm}, {order:?})"
    );
    assert!(
        shown.empty.is_empty(),
        "{name} stayed blank at its reveal: {shown:?}"
    );
    if waiting_until == 400 && matches!(place.view, "Backup & Restore" | "Computers") {
        assert_eq!(shown.reading.len(), 1, "{name} needs only one reading line");
        if place.view == "Computers" {
            assert_eq!(shown.held.len(), 1, "the approvals sheet stays in place");
        }
    }
    if matches!(order, Order::Missing) {
        assert!(
            !shown.reading.is_empty(),
            "{name} didn't say it was still reading: {shown:?}"
        );
        if matches!(place.view, "Backup & Restore" | "Computers") {
            assert_eq!(visible.len(), 1, "{name} changed with an answer missing");
        }
        return;
    }
    if last > 400 {
        assert_eq!(
            visible.len(),
            2,
            "{name} changed outside the deadline and the late reply: {visible:?}"
        );
        assert_eq!(
            visible[1].0, last,
            "{name} didn't draw its late reply when it arrived"
        );
        assert!(
            !shown.reading.is_empty(),
            "{name} did not reserve a place for its late reply"
        );
        let stable = |body: &Body| -> picture::Picture {
            body.words
                .iter()
                .filter(|item| {
                    !shown.reading.contains(&item.pane) && !shown.held.contains(&item.pane)
                })
                .cloned()
                .collect()
        };
        assert_eq!(
            stable(shown),
            stable(&visible[1].1),
            "{name} moved content outside its reading pane"
        );
    } else {
        assert_eq!(
            visible.len(),
            1,
            "{name} did not reveal its body together: {visible:?}"
        );
    }
    let (_, whole) = visible.last().unwrap();
    assert!(
        whole.reading.is_empty()
            && whole.empty.is_empty()
            && whole.held.is_empty()
            && !whole.words.is_empty(),
        "{name} did not show an answered body: {whole:?}"
    );
}

fn place(place: &Place) {
    super::super::set_areas();
    for warm in [false, true] {
        check(place, warm, Order::Prompt);
        if place.replies.iter().any(|reply| !warm || !reply.prefetch) {
            check(place, warm, Order::AsAsked);
        }
    }
    check(place, false, Order::Missing);
}

macro_rules! probes {
    ($($test:ident: $place:ident),+ $(,)?) => {$ (
        #[test]
        fn $test() {
            place(&places::$place);
        }
    )+};
}

probes! {
    rooms: ROOMS,
    artifacts: ARTIFACTS,
    automations: AUTOMATIONS,
    permissions: PERMISSIONS,
    projects: PROJECTS,
    usage: USAGE,
    fleet: FLEET,
    boards: BOARD,
    chat_pane: CHAT,
    catalog: CATALOG,
    analytics: ANALYTICS,
    analytics_explore: EXPLORE,
    analytics_runs: RUNS,
    analytics_plans: PLANS,
    analytics_scores: SCORES,
    analytics_budgets: BUDGETS,
    settings_safety: SAFETY,
    settings_setup: SETUP,
    settings_licenses: LICENSES,
    settings_file_tools: AFT,
    settings_magic_context: MAGIC,
}

#[test]
fn local_settings_pages_do_not_wait_for_navigation_names() {
    super::super::set_areas();
    for place in [&places::SETTINGS, &places::APPEARANCE] {
        for warm in [false, true] {
            let mut first = None;
            replay(
                place,
                warm,
                Order::AsAsked,
                true,
                &mut Findings::new(),
                |rt, ms| {
                    let body = picture::body(rt, true);
                    assert!(picture::slots(rt, "opening-body").is_empty());
                    assert!(!body.is_empty(), "{} has no body at {ms} ms", place.name);
                    assert_eq!(
                        &*first.get_or_insert_with(|| body.clone()),
                        &body,
                        "{} changed its own body when the navigation read arrived",
                        place.name
                    );
                },
            );
        }
    }
}

#[test]
fn chat_groups_keep_their_own_openings() {
    super::super::set_areas();
    for warm in [false, true] {
        replay(
            &places::CHATS,
            warm,
            Order::AsAsked,
            true,
            &mut Findings::new(),
            |rt, ms| {
                let body = picture::body(rt, false);
                if ms < 400 {
                    assert!(
                        body.is_empty(),
                        "the cache or chat appeared while its residence was unread: {body:?}"
                    );
                }
                if ms >= 940 {
                    assert!(
                        picture::slots(rt, "opening-body").is_empty(),
                        "a chat still waits after its own answer"
                    );
                }
            },
        );
    }
}

#[test]
fn sidebar_shows_held_vault_answers_in_its_first_frame() {
    place(&places::SIGN_INS);
}

#[test]
fn computers_and_backup_reveal_their_body_together() {
    for destination in [&places::COMPUTERS, &places::BACKUP] {
        place(destination);
        check(destination, false, Order::Quick);
        check(destination, false, Order::Late);
    }
}

#[test]
fn backup_and_computers_open_after_a_refusal() {
    use alfonso_desktop::{source::backup, test_support::startup};

    super::super::set_areas();
    let why = "Backup could not be read.";
    let mut rt = startup::window();
    rt.update(|app, _| app.show_view_keyed(places::BACKUP.view));
    rt.frame(0.);
    assert!(!picture::slots(&rt, "opening-body").is_empty());
    startup::arrive(&mut rt, |app| {
        backup::deliver_for_test(app, backup::Event::OverviewFailed(why.into()));
    });
    rt.frame(0.035);
    assert!(picture::slots(&rt, "opening-body").is_empty());
    assert!(picture::reading_slots(&rt).is_empty());
    assert!(
        picture::body(&rt, false)
            .iter()
            .any(|item| item.words == why)
    );

    let place = &places::COMPUTERS;
    let mut donor = startup::recorded(place.scene);
    let mut rt = startup::window();
    rt.update(|app, _| {
        startup::prepare(app, place, &donor, false);
        app.show_view_keyed(place.view);
    });
    rt.frame(0.);
    startup::arrive(&mut rt, |app| {
        (place.replies[0].apply)(app, &mut donor);
        (place.replies[2].apply)(app, &mut donor);
        (place.replies[3].apply)(app, &mut donor);
    });
    rt.frame(0.035);
    assert!(!picture::slots(&rt, "opening-body").is_empty());
    startup::arrive(&mut rt, |app| {
        startup::computer_inventory_failure(app, "Refused")
    });
    rt.frame(0.035);
    assert!(picture::slots(&rt, "opening-body").is_empty());
    assert!(picture::reading_slots(&rt).is_empty());
    assert!(
        picture::body(&rt, false)
            .iter()
            .any(|item| item.words == "Office Mac")
    );
}

#[test]
fn computers_and_backup_do_not_blank_on_a_return_visit() {
    use alfonso_desktop::test_support::startup;

    super::super::set_areas();
    for place in [&places::COMPUTERS, &places::BACKUP] {
        let mut donor = startup::recorded(place.scene);
        let mut rt = startup::window();
        rt.update(|app, _| {
            startup::prepare(app, place, &donor, false);
            for reply in place.replies {
                (reply.apply)(app, &mut donor);
            }
            app.show_view_keyed(place.view);
        });
        rt.frame(0.);
        assert!(picture::slots(&rt, "opening-body").is_empty());
        assert!(!picture::body(&rt, false).is_empty());
        rt.update(|app, _| app.show_view_keyed("Focus"));
        rt.frame(0.2);
        startup::arrive(&mut rt, |app| {
            // Withdraw a previously supplied answer while the page is away.
            (place.replies[1].apply)(app, &mut donor);
            app.show_view_keyed(place.view);
        });
        rt.frame(0.);
        assert!(picture::slots(&rt, "opening-body").is_empty());
        assert!(picture::reading_slots(&rt).is_empty());
    }
}

#[test]
fn a_failed_opening_read_replaces_the_blank_body_without_waiting() {
    use alfonso_desktop::test_support::startup;

    super::super::set_areas();
    let mut rt = startup::window();
    rt.update(|app, _| app.show_view_keyed("Usage"));
    rt.frame(0.);
    assert!(!picture::slots(&rt, "opening-body").is_empty());
    let why = "The quota report did not answer.";
    startup::arrive(&mut rt, |app| startup::quota_failure(app, why));
    rt.frame(0.035);
    assert!(picture::slots(&rt, "opening-body").is_empty());
    assert!(
        picture::body(&rt, false)
            .iter()
            .any(|item| item.words.contains(why))
    );
}
