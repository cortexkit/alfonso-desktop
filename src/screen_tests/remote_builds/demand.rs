//! Which windows ask for the answer, and how windows share it. Only a
//! window a person uses, showing Settings, asks: not one a script drives
//! or one drawn for a picture, alone or beside another window, and not
//! Budgets or Sign-ins & keys on their own. Two windows share one read and
//! each keeps its own page, and a window that closes leaves the other's
//! visit standing. No connection exists throughout, so the read never
//! leaves the app.

use rune::Env;

use super::*;
use crate::placement::WindowFile;

/// A second window, registered beside the first on the first's page.
const NATIVE: &str = "remote-builds-native";

/// Window `which` goes to the place `place`.
fn go_to(rt: &mut Runtime<App>, which: Option<&str>, place: &str) {
    rt.set_window_key(which);
    rt.update(|s, tx| s.open_view_keyed(place, tx));
    rt.set_window_key(None);
    settle(rt, 3);
}

/// Budgets in Analytics, then Sign-ins & keys, each the window's only
/// place, ask for nothing; Settings then does.
#[test]
fn budgets_or_sign_ins_alone_ask_for_no_answer() {
    let mut rt = fleet(Page::Appearance);
    rt.update(crate::panes::settings::open_budgets);
    settle(&mut rt, 3);
    assert!(settings_pane(&rt.state, FIRST).is_none());
    assert!(crate::panes::analytics::budgets::shown_in(&rt.state, FIRST));
    let _watch = observe(&mut rt);
    assert!(!reads(&mut rt), "Budgets alone asks for nothing");

    go_to(&mut rt, None, alfonso_core::views::SIGN_INS_PLACE);
    assert!(
        rt.state
            .shown_panes(FIRST)
            .iter()
            .any(|(_, part)| *part == Component::SignIns)
    );
    assert!(!reads(&mut rt), "Sign-ins & keys alone asks for nothing");

    go_to(&mut rt, None, SETTINGS_PLACE);
    answer(&mut rt, positive(ACCOUNT, START));
    assert!(proof(&rt).is_some());
    assert!(crate::shown::Shown::peek(&rt.state.live).is_none());
}

/// A window a script drives asks for nothing on Settings, alone or beside
/// a window a person uses that shows another place. Once that window shows
/// Settings it asks, and the looking window draws the answer it got.
#[test]
fn a_window_that_only_looks_asks_for_no_answer_but_draws_the_one_held() {
    let mut rt = fleet(Page::Module(AFT.into()));
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let _alone = observe(&mut rt);
    assert!(!reads(&mut rt), "a looking window alone asks for nothing");

    let mut rt = fleet(Page::Module(AFT.into()));
    rt.update(|s, _| s.open_test_window(NATIVE));
    go_to(&mut rt, Some(NATIVE), crate::views::COMPUTERS_PLACE);
    assert!(settings_pane(&rt.state, Some(NATIVE)).is_none());
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let watch = observe(&mut rt);
    assert!(
        !reads(&mut rt),
        "a looking window beside one elsewhere asks for nothing"
    );
    assert!(!in_list(&rt, MOTOR));

    go_to(&mut rt, Some(NATIVE), SETTINGS_PLACE);
    answer(&mut rt, positive(ACCOUNT, START));
    wait_for(&mut rt, |rt| in_list(rt, MOTOR) && control(rt, LIMIT));
    rt.update(|s, _| watch.end(&mut s.data));
    wait_for(&mut rt, |rt| proof(rt).is_none());
    assert!(in_list(&rt, MOTOR) && control(&rt, LIMIT));
    deny(&mut rt, &watch);
    wait_for(&mut rt, |rt| !in_list(rt, MOTOR) && !control(rt, LIMIT));
}

/// Two windows a person uses, A on AFT's page and B on Remote Builds',
/// share one read. While B's next visit reads again, the answer held stays
/// drawn in both, and the same account's renewal changes nothing. A relist
/// retires proof without moving either page. After B closes, A still
/// renews at the deadline without hiding the group.
#[test]
fn two_windows_share_one_answer_and_keep_their_own_pages() {
    let _ = crate::state::OPTIONS.set(crate::state::Options {
        sample: true,
        ..crate::state::Options::default()
    });
    crate::windows::let_tests_open_windows();
    let file = WindowFile::chosen(None, Vec::new());
    let app = crate::placement::start(crate::app(), file, &[], false);
    let mut rt = app.headless_runtime((1728., 1080.), Env::new(false, 1.));
    rt.set_wheel_glide(false);
    rt.frame(0.);
    rt.update(|s, _| set_up(s, Page::Module(AFT.into())));
    settle(&mut rt, 3);
    rt.update(crate::windows::new_window);
    let keys = rt.shared_window_keys();
    assert_eq!(keys.len(), 1, "one window beside A");
    let b = keys[0].to_owned();
    let at_b = Some(b.as_str());
    rt.update(|s, _| {
        s.windows.get_mut(at_b).panes.settings.page = Page::Module(MOTOR.into());
        let now = crate::gate::now(s);
        for window in s.windows.iter_mut() {
            *window.gate = Gate::settled(now);
        }
    });
    let draw = |rt: &mut Runtime<App>| {
        settle(rt, 3);
        rt.with_window(&b, |window| settle(window, 3));
    };
    draw(&mut rt);
    let in_b = |rt: &mut Runtime<App>, path: &str| {
        let pane = settings_pane(&rt.state, at_b).expect("B shows Settings");
        rt.with_window(&b, |window| {
            rect_of(window, &control_key(pane, path)).is_some()
        })
        .expect("B is open")
    };
    let b_page = |rt: &Runtime<App>| {
        (
            rt.state.windows.get(at_b).panes.settings.page.clone(),
            crate::panes::settings::shown_page(&rt.state, at_b).clone(),
        )
    };
    let motor = Page::Module(MOTOR.into());
    assert_eq!(b_page(&rt), (motor.clone(), Page::Appearance));

    let watch = observe(&mut rt);
    answer(&mut rt, positive(ACCOUNT, START));
    draw(&mut rt);
    assert!(!reads(&mut rt), "both windows took one read");
    assert!(control(&rt, LIMIT) && in_b(&mut rt, POOL));
    assert_eq!(b_page(&rt), (motor.clone(), motor.clone()));

    let held = proof(&rt);
    let b_goes = |rt: &mut Runtime<App>, place: &'static str| {
        rt.with_window(&b, |window| {
            window.update(|s, tx| s.open_view_keyed(place, tx))
        })
        .expect("B is open");
        draw(rt);
    };
    b_goes(&mut rt, crate::views::COMPUTERS_PLACE);
    assert!(!reads(&mut rt), "leaving asks for nothing");
    let renewed = START + 50;
    clock(&rt).set(renewed);
    b_goes(&mut rt, SETTINGS_PLACE);
    assert!(
        control(&rt, LIMIT) && in_b(&mut rt, POOL),
        "shown while read"
    );
    answer(&mut rt, positive(ACCOUNT, renewed));
    assert_eq!(proof(&rt), held, "the same account's renewal");

    rt.update(|s, _| watch.end(&mut s.data));
    draw(&mut rt);
    assert!(control(&rt, LIMIT) && in_b(&mut rt, POOL));
    assert_eq!(proof(&rt), None);
    assert_eq!(b_page(&rt), (motor.clone(), motor));
    rt.update(|s, _| watch.relist(&mut s.data));
    answer(&mut rt, positive(ACCOUNT, renewed));
    draw(&mut rt);
    assert!(control(&rt, LIMIT) && in_b(&mut rt, POOL));

    assert!(rt.request_close_window(&b));
    settle(&mut rt, 3);
    clock(&rt).set(renewed + VALID);
    settle(&mut rt, 3);
    assert_eq!(proof(&rt), None);
    assert!(control(&rt, LIMIT));
    answer(&mut rt, positive(ACCOUNT, renewed + VALID));
    wait_for(&mut rt, |rt| control(rt, LIMIT));
    assert_eq!(applies(&rt), 0);
}
