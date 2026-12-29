//! The Catalog side's "Review update…", bound to the update this computer's
//! Fonsos and Projects offers, in real windows. Each offer stands in for
//! the service's check: the installed list the window reads, with the
//! offers and coverage a check reports, read through the live decoder and
//! projection under a read stamp each test names. The side never compares
//! versions itself. It says and reviews the release the service offers, it
//! opens a review only from a press drawn for the offer that is still
//! current, and opening one sends a prepare and never an approval.

use alfonso_core::panes::catalog::review::Operation;
use alfonso_core::panes::catalog::update::service::{
    Choice, Coverage, DiscoveryStamp, Freshness, Projection,
};
use alfonso_core::wire::Op;
use alfonso_core::wire::projects::update_check;
use serde_json::json;

use super::*;
use crate::panes::catalog::review::CANCEL;
use crate::screen_tests::window_draws::in_window;
use crate::source::catalog_reads::stand_in_offers;
use crate::state::WindowId;

/// A row of what's installed, pinned at 1.0.0 with the parents given, which
/// the service offers to update `to`, if anything.
fn offered(name: &str, kind: &str, parents: Option<&[&str]>, to: Option<&str>) -> Value {
    let mut row = installed(name, kind, false, parents);
    if let Some(to) = to {
        row["update"] = json!({"version": to});
    }
    row
}

/// The installed list `rows` with a check's report: every registry checked
/// (`complete`), or not.
fn reported(rows: Vec<Value>, complete: bool) -> Value {
    let mut reply = list(rows);
    reply["result"]["updates"] = json!({"checked_at_ms": 700, "complete": complete});
    reply
}

/// The installed list in which the persona depends on the flow, and the
/// service offers the flow `to`.
fn dependency(to: &str) -> Value {
    reported(
        vec![
            offered(PERSONA, "persona", None, None),
            offered(FLOW, "flow", Some(&[PERSONA]), Some(to)),
        ],
        true,
    )
}

/// The service's offers as its accepted read number `read` of `reply`
/// projects them.
fn project(reply: &Value, read: u64, freshness: Freshness) -> Projection {
    let bytes = serde_json::to_vec(reply).unwrap();
    let snapshot = update_check::installed_reply(&bytes).expect("a check's report");
    let stamp = DiscoveryStamp {
        generation: 1,
        target: "local:1".into(),
        accepted_read: read,
    };
    Projection::from_read(snapshot, stamp, freshness)
}

/// The offer `offers` holds for `name`.
fn choice_of(offers: &Projection, name: &str) -> Choice {
    offers
        .rows()
        .iter()
        .filter_map(|row| row.choice())
        .find(|choice| choice.package == name)
        .unwrap_or_else(|| panic!("no offer for {name}"))
        .clone()
}

/// The window shows `offers` as the service's from now on.
fn serve(rt: &mut Runtime<App>, offers: Option<Projection>) {
    rt.update(move |s, _| stand_in_offers(s, |held| *held = offers));
}

/// The key of the side's "Review update…" in pane `pane`.
fn update_key_in(pane: u64) -> String {
    format!("catalog-{pane}-review-update")
}

/// The key of the first window's "Review update…".
fn update_key(rt: &Runtime<App>) -> String {
    update_key_in(pane_of(rt, Component::Package))
}

/// Whether the first window's side offers an update.
fn offers_update(rt: &Runtime<App>) -> bool {
    super::super::control(rt, &update_key(rt)).is_some()
}

/// Whether the window draws a line of an update offered.
fn says_an_update(rt: &Runtime<App>) -> bool {
    super::super::lines(rt)
        .iter()
        .any(|line| line.ends_with(" is out.") || line.contains(" is out, published "))
}

/// The prepare a press on an update of the flow to `version` sends.
fn prepare_of(version: &str) -> Value {
    json!({"change": {"update": {"name": FLOW, "version": version}}, "review": "v2"})
}

/// Catalog with the flow picked, whose Fonsos and Projects holds `reply`,
/// the list the offers are projected from, and whose catalog lists the flow
/// at 2.0.0. Returns once the side shows the flow installed.
fn flow_window(reply: &Value) -> (Runtime<App>, Here) {
    let here = Here::new(reply.clone());
    let mut rt = window(SIZE, &here, vec![public(FLOW, "flow", "2.0.0")]);
    pick(&mut rt, FLOW, Pick::Package(FLOW.into()));
    // Both installations show the installed version, but only a package
    // that no persona requires can offer Remove.
    until(&mut rt, "the installed version", |rt| {
        shows(rt, "1.0.0 installed")
    });
    let remove = format!("catalog-{}-remove", pane_of(&rt, Component::Package));
    let required = row_of(&mut reply.clone(), FLOW)["required_by"]
        .as_array()
        .is_some_and(|parents| !parents.is_empty());
    assert_eq!(super::super::control(&rt, &remove).is_some(), !required);
    if required {
        assert!(shows(&rt, PERSONA));
    }
    (rt, here)
}

/// A click in the middle of `at` that reaches the button as the window
/// drew it last: the window draws once (so the click isn't the second of
/// a double click), `change` happens, and the click lands before the
/// window draws again.
fn click_as_drawn(rt: &mut Runtime<App>, at: [f32; 4], change: impl FnOnce(&mut App)) {
    rt.frame(1.);
    change(&mut rt.state);
    let (x, y) = (at[0] + at[2] / 2., at[1] + at[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt, 3);
}

/// Where the first window draws its "Review update…", once it does.
fn update_at(rt: &mut Runtime<App>) -> [f32; 4] {
    until(rt, "Review update\u{2026}", offers_update);
    let key = update_key(rt);
    super::super::rect_of(rt, &key).expect("the side's Review update\u{2026}")
}

/// A persona's range holds the flow it depends on to a patch of its own
/// line while the public list's latest is 2.0.0. The side used to say and
/// review 2.0.0, a release the persona can't take; it says and reviews
/// exactly the 1.0.1 the service offers, gives no publication day the
/// public list has only for 2.0.0, and sends no approval.
#[test]
fn the_side_says_and_reviews_the_offered_release_not_the_public_list_s_latest() {
    let reply = dependency("1.0.1");
    let (mut rt, here) = flow_window(&reply);
    serve(&mut rt, Some(project(&reply, 1, Freshness::Current)));
    until(&mut rt, "the offered update", offers_update);
    assert!(
        shows(&rt, "1.0.1 is out."),
        "the side says {:?}",
        super::super::lines(&rt)
    );
    assert!(
        !super::super::lines(&rt)
            .iter()
            .any(|line| line.contains("2.0.0 is out")),
        "the side offers the public list's latest"
    );
    assert_eq!(here.count(Op::CatalogReviewPrepare), 0);
    let key = update_key(&rt);
    super::super::press(&mut rt, &key);
    until(&mut rt, "the update's review", super::super::reviewing);
    assert_eq!(here.sent(Op::CatalogReviewPrepare), [prepare_of("1.0.1")]);
    let opening = opened(&rt).expect("the update's review").dialog.opening();
    assert_eq!(
        (opening.operation, opening.package.as_str()),
        (Operation::Update, FLOW)
    );
    assert_eq!(opening.version, "1.0.1");
    settle(&mut rt, 5);
    assert_eq!(here.count(Op::CatalogReviewApply), 0);
    assert_eq!(here.count(Op::CatalogReviewPrepare), 1);
}

/// A flow can be installed directly or as a persona's dependency. Either
/// way, a partial check can miss other offers but cannot revoke this one.
#[test]
fn a_root_or_a_dependency_opens_its_offer_whether_or_not_every_registry_answered() {
    let mut root = offered(FLOW, "flow", None, Some("1.0.1"));
    root["selected"] = json!(true);
    let persona = || offered(PERSONA, "persona", None, None);
    let dependent = || offered(FLOW, "flow", Some(&[PERSONA]), Some("1.0.1"));
    let mut failed = reported(vec![persona(), dependent()], true);
    failed["result"]["updates"]["failed"] =
        json!([{"registry": "https://registry.example", "reason": "unreachable"}]);
    let cases = [
        (
            "a chosen root, every registry checked",
            reported(vec![root.clone()], true),
            true,
        ),
        (
            "a dependency, every registry checked",
            dependency("1.0.1"),
            true,
        ),
        (
            "a chosen root, the check not complete",
            reported(vec![root], false),
            false,
        ),
        ("a dependency, one registry unanswered", failed, false),
    ];
    for (case, reply, complete) in cases {
        let offers = project(&reply, 1, Freshness::Current);
        assert_eq!(
            matches!(offers.coverage(), Coverage::Complete { .. }),
            complete,
            "{case}: {:?}",
            offers.coverage()
        );
        let (mut rt, here) = flow_window(&reply);
        serve(&mut rt, Some(offers));
        until(&mut rt, case, offers_update);
        assert!(shows(&rt, "1.0.1 is out."), "{case}");
        let key = update_key(&rt);
        super::super::press(&mut rt, &key);
        until(&mut rt, case, super::super::reviewing);
        settle(&mut rt, 5);
        assert_eq!(
            here.sent(Op::CatalogReviewPrepare),
            [prepare_of("1.0.1")],
            "{case}"
        );
        assert_eq!(here.count(Op::CatalogReviewApply), 0, "{case}");
    }
}

/// While the service can't vouch for an offer that fits what the side
/// shows, the side offers no update, and the shared opener given an offer
/// that was current earlier opens nothing and sends nothing. Once the
/// offer is current again the same opener opens its review, and a removal
/// of the flow going out takes the offer away again.
#[test]
fn an_offer_the_side_cannot_act_on_draws_no_button_and_opens_nothing() {
    let reply = dependency("1.0.1");
    let current = project(&reply, 1, Freshness::Current);
    let earlier = choice_of(&current, FLOW);
    let (mut rt, here) = flow_window(&reply);
    let mut interrupted = current.clone();
    interrupted.invalidate();
    let elsewhere = project(
        &reported(
            vec![
                offered(PERSONA, "persona", None, Some("1.1.0")),
                offered(FLOW, "flow", Some(&[PERSONA]), None),
            ],
            true,
        ),
        2,
        Freshness::Current,
    );
    let mut other_kind = dependency("1.0.1");
    row_of(&mut other_kind, FLOW)["kind"] = json!("skill");
    let other_kind = project(&other_kind, 3, Freshness::Current);
    let mut other_pin = dependency("1.0.1");
    row_of(&mut other_pin, FLOW)["version"] = json!("0.9.0");
    let other_pin = project(&other_pin, 4, Freshness::Current);
    let cases = [
        ("no read of the service's offers", None, earlier.clone()),
        (
            "a read the service can't vouch for yet",
            Some(project(&reply, 5, Freshness::Unverified)),
            earlier.clone(),
        ),
        (
            "the watch of what's installed interrupted",
            Some(interrupted),
            earlier.clone(),
        ),
        (
            "an offer for another package",
            Some(elsewhere),
            earlier.clone(),
        ),
        (
            "an offer for another kind of package",
            Some(other_kind.clone()),
            choice_of(&other_kind, FLOW),
        ),
        (
            "an offer from a version not installed here",
            Some(other_pin.clone()),
            choice_of(&other_pin, FLOW),
        ),
    ];
    let pane = pane_of(&rt, Component::Package);
    let open = |rt: &mut Runtime<App>, choice: Choice| {
        rt.update(move |s, tx| review::open_update(s, pane, update_key_in(pane), &choice, tx));
        settle(rt, 3);
    };
    for (case, offers, choice) in cases {
        serve(&mut rt, offers);
        settle(&mut rt, 3);
        assert!(!offers_update(&rt), "{case}: the side offers an update");
        assert!(!says_an_update(&rt), "{case}: the side says an update");
        open(&mut rt, choice);
        assert!(!super::super::reviewing(&rt), "{case}: a review opened");
        assert_eq!(here.count(Op::CatalogReviewPrepare), 0, "{case}");
    }

    // The offer is current again: the opener given it opens its review.
    serve(&mut rt, Some(current));
    until(&mut rt, "the offer current again", offers_update);
    open(&mut rt, earlier.clone());
    until(&mut rt, "the update's review", super::super::reviewing);
    assert_eq!(here.sent(Op::CatalogReviewPrepare), [prepare_of("1.0.1")]);
    press(&mut rt, CANCEL);
    until(&mut rt, "the review closed", |rt| {
        !super::super::reviewing(rt)
    });

    // A removal of the flow goes out: neither the side nor the opener
    // offers the update while it hasn't ended.
    rt.update(|s, _| {
        Shown::apply(&mut s.data.cloud_catalog, |held| {
            held.removals.previewing(FLOW);
            held.removals.removing(FLOW, "plan", "removal-key".into());
            true
        });
    });
    settle(&mut rt, 3);
    assert!(!offers_update(&rt), "an update while the removal is out");
    open(&mut rt, earlier);
    assert!(
        !super::super::reviewing(&rt),
        "a review while the removal is out"
    );
    assert_eq!(here.count(Op::CatalogReviewPrepare), 1);
    assert_eq!(here.count(Op::CatalogReviewApply), 0);
}

/// Even a new button under the pointer must wait for its own click.
#[test]
fn a_press_held_while_a_new_offer_is_painted_does_not_review_the_replacement() {
    let first = dependency("1.0.1");
    let (mut rt, here) = flow_window(&first);
    serve(&mut rt, Some(project(&first, 1, Freshness::Current)));
    let [x, y, width, height] = update_at(&mut rt);
    let (x, y) = (x + width / 2., y + height / 2.);
    assert!(shows(&rt, "1.0.1 is out."));
    rt.frame(1.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    serve(
        &mut rt,
        Some(project(&dependency("1.0.2"), 2, Freshness::Current)),
    );
    until(&mut rt, "replacement release", |rt| {
        shows(rt, "1.0.2 is out.")
    });
    let [left, top, w, h] = update_at(&mut rt);
    assert!(left < x && x < left + w && top < y && y < top + h);
    rt.pointer_up(x, y);
    settle(&mut rt, 4);
    assert!(
        !super::super::reviewing(&rt),
        "release opened the new review"
    );
    assert_eq!(here.count(Op::CatalogReviewPrepare), 0);
    let key = update_key(&rt);
    super::super::press(&mut rt, &key);
    until(&mut rt, "review on fresh press", super::super::reviewing);
    assert_eq!(here.sent(Op::CatalogReviewPrepare), [prepare_of("1.0.2")]);
    assert_eq!(here.count(Op::CatalogReviewApply), 0);
}

/// A click reaches the button as it was drawn. A click drawn for 1.0.1
/// after the service offered 1.0.2 instead, one drawn for 1.0.2 after the
/// offer went and came back with the same version from a later read, and
/// one drawn before the watch of what's installed was interrupted each
/// open nothing and send nothing, and neither does one on the offer that
/// stands while it is read again. A click on the button drawn for the
/// current offer, delivered the same way, opens its review.
#[test]
fn a_click_drawn_for_an_older_read_of_the_offer_opens_nothing() {
    let first = dependency("1.0.1");
    let (mut rt, here) = flow_window(&first);
    serve(&mut rt, Some(project(&first, 1, Freshness::Current)));
    let at = update_at(&mut rt);
    assert!(shows(&rt, "1.0.1 is out."));

    let second = dependency("1.0.2");
    let superseded = project(&second, 2, Freshness::Current);
    click_as_drawn(&mut rt, at, |s| {
        stand_in_offers(s, |held| *held = Some(superseded));
    });
    assert!(!super::super::reviewing(&rt), "a press drawn for 1.0.1");
    until(&mut rt, "1.0.2 offered", |rt| shows(rt, "1.0.2 is out."));

    let at = update_at(&mut rt);
    let returned = project(&second, 3, Freshness::Current);
    click_as_drawn(&mut rt, at, |s| {
        stand_in_offers(s, |held| held.as_mut().expect("offers").invalidate());
        stand_in_offers(s, |held| *held = Some(returned));
    });
    assert!(
        !super::super::reviewing(&rt),
        "a press drawn for the same version from an earlier read"
    );
    assert!(shows(&rt, "1.0.2 is out."));

    let at = update_at(&mut rt);
    click_as_drawn(&mut rt, at, |s| {
        stand_in_offers(s, |held| held.as_mut().expect("offers").invalidate());
    });
    assert!(
        !super::super::reviewing(&rt),
        "a press drawn before the watch was interrupted"
    );
    // The offer stands while it is read again: nothing says it is gone.
    settle(&mut rt, 3);
    assert!(offers_update(&rt) && shows(&rt, "1.0.2 is out."));
    let at = update_at(&mut rt);
    click_as_drawn(&mut rt, at, |_| {});
    assert!(
        !super::super::reviewing(&rt),
        "a press while the offers are read again"
    );
    assert_eq!(here.count(Op::CatalogReviewPrepare), 0);

    serve(&mut rt, Some(project(&second, 4, Freshness::Current)));
    let at = update_at(&mut rt);
    click_as_drawn(&mut rt, at, |_| {});
    until(&mut rt, "the update's review", super::super::reviewing);
    settle(&mut rt, 5);
    assert_eq!(here.sent(Op::CatalogReviewPrepare), [prepare_of("1.0.2")]);
    assert_eq!(here.count(Op::CatalogReviewApply), 0);
}

/// An update whose answer was lost leaves its outcome unknown: the side
/// offers Check status in its place and no second update of the flow,
/// whatever the service still offers.
#[test]
fn an_update_whose_outcome_is_unknown_is_not_offered_again() {
    let reply = reported(vec![offered(FLOW, "flow", None, Some("2.0.0"))], true);
    let (mut rt, here) = flow_window(&reply);
    serve(&mut rt, Some(project(&reply, 1, Freshness::Current)));
    let key = {
        until(&mut rt, "Review update\u{2026}", offers_update);
        update_key(&rt)
    };
    super::super::press(&mut rt, &key);
    until(&mut rt, "Update ready", |rt| approve(rt) == Some(true));
    assert_eq!(here.count(Op::CatalogReviewCompare), 0);
    press(&mut rt, "catalog-update-details");
    press(&mut rt, "catalog-review-compare");
    until(&mut rt, "the comparison for Details", |_| {
        here.count(Op::CatalogReviewCompare) == 1
    });
    assert_eq!(
        here.sent(Op::CatalogReviewCompare),
        [json!({"package":FLOW,"review_id":"<review-1>"})]
    );
    until(&mut rt, "comparison finished", |rt| {
        approve(rt) == Some(true)
    });
    here.queue(Op::CatalogReviewApply, lost());
    press(&mut rt, INSTALL);
    until(&mut rt, "the update's answer lost", |rt| {
        shows(rt, alfonso_core::panes::catalog::review::words::LOST)
    });
    press(&mut rt, CANCEL);
    until(&mut rt, "the review closed", |rt| {
        !super::super::reviewing(rt)
    });
    let status = format!("catalog-{}-check-status", pane_of(&rt, Component::Package));
    until(&mut rt, "Check status on the side", |rt| {
        super::super::control(rt, &status).is_some()
    });
    assert!(!offers_update(&rt), "a second update is offered");
    assert_eq!(here.count(Op::CatalogReviewPrepare), 1);
    assert_eq!(here.count(Op::CatalogReviewApply), 1);
}

/// The second window's id.
fn id_of(rt: &Runtime<App>, key: &str) -> WindowId {
    rt.state.windows.id_of(Some(key))
}

/// The side's pane in the window `id`.
fn side_in(rt: &Runtime<App>, id: WindowId) -> u64 {
    rt.state
        .view_of(id)
        .root
        .panes()
        .into_iter()
        .find(|(_, kind)| *kind == Component::Package)
        .expect("the window's side")
        .0
}

/// Both windows show the flow and its update. A press in the first opens
/// the one review of the offered release; a press in the second brings
/// that review to it, or brings its window forward, and asks for no second
/// one. Once it closes, a click in the first window drawn before the offer
/// changed opens nothing in either window.
#[test]
fn two_windows_share_one_review_of_the_offered_release() {
    let reply = dependency("1.0.1");
    let here = Here::new(reply.clone());
    let (mut rt, other) = super::super::two_windows_of(SIZE);
    let serving = here.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        stand_by(s, &serving, vec![public(FLOW, "flow", "2.0.0")]);
        s.show_view_keyed(alfonso_core::panes::catalog::TITLE);
    });
    in_window(&mut rt, &other, |s, tx| {
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        s.open_view_keyed(alfonso_core::panes::catalog::TITLE, tx);
    });
    settle(&mut rt, 2);
    rt.update(|s, _| approval_ready_for_test(s));
    settle(&mut rt, 3);
    pick(&mut rt, FLOW, Pick::Package(FLOW.into()));
    let first = rt.state.windows.id_of(crate::state::FIRST);
    let second = id_of(&rt, &other);
    rt.update(move |s, _| {
        s.windows.get_mut(second).panes.catalog.pick = Some(Pick::Package(FLOW.into()));
    });
    serve(&mut rt, Some(project(&reply, 1, Freshness::Current)));
    let key = {
        until(&mut rt, "the first window's update", offers_update);
        update_key(&rt)
    };
    super::super::press(&mut rt, &key);
    until(
        &mut rt,
        "the first window's review",
        super::super::reviewing,
    );
    assert_eq!(here.sent(Op::CatalogReviewPrepare), [prepare_of("1.0.1")]);

    rt.with_window(&other, move |b| {
        let button = update_key_in(side_in(b, second));
        until(b, "the second window's update", |b| {
            super::super::control(b, &button).is_some()
        });
        super::super::press(b, &button);
        settle(b, 3);
    })
    .expect("the second window is open");
    settle(&mut rt, 3);
    let holders: Vec<WindowId> = [first, second]
        .into_iter()
        .filter(|&window| review::opened(&rt.state, window).is_some())
        .collect();
    assert_eq!(holders.len(), 1, "one review in all: {holders:?}");
    let shown = review::opened(&rt.state, holders[0]).map(|opened| {
        let opening = opened.dialog.opening();
        (opening.package.clone(), opening.version.clone())
    });
    assert_eq!(shown, Some((FLOW.to_owned(), "1.0.1".to_owned())));
    assert_eq!(here.count(Op::CatalogReviewPrepare), 1);
    if holders[0] == second {
        rt.with_window(&other, |b| press(b, CANCEL))
            .expect("the second window is open");
    } else {
        press(&mut rt, CANCEL);
    }
    settle(&mut rt, 3);
    assert!(
        [first, second]
            .iter()
            .all(|&window| review::opened(&rt.state, window).is_none())
    );

    let at = update_at(&mut rt);
    let later = project(&dependency("1.0.2"), 2, Freshness::Current);
    click_as_drawn(&mut rt, at, |s| {
        stand_in_offers(s, |held| *held = Some(later));
    });
    settle(&mut rt, 3);
    assert!(
        [first, second]
            .iter()
            .all(|&window| review::opened(&rt.state, window).is_none()),
        "a press drawn for 1.0.1 opened a review"
    );
    assert_eq!(here.count(Op::CatalogReviewPrepare), 1);
    assert_eq!(here.count(Op::CatalogReviewApply), 0);
}
