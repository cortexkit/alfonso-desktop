//! The keyboard on a control bound to the Remote Builds answer it was
//! drawn with, in two windows a person uses. When one window takes another
//! account's answer, Return queued in the other window before it draws
//! that answer turns on nothing hidden: the control lets go of the keyboard
//! and the Settings pane takes it. A renewal of the same answer and a
//! setting the rule never hides keep the keyboard, and Return acts.

use rune::Env;

use super::*;
use crate::placement::WindowFile;

/// A third window whose visit makes the read ask again; it is only
/// registered, never drawn.
const THIRD: &str = "remote-builds-third";
/// Another account than [`ACCOUNT`].
const REPLACEMENT: &str = "00000000000000bb";

/// Two windows a person uses, A and B (the key returned), each on AFT's
/// page with a positive answer for [`ACCOUNT`] drawn.
fn two() -> (Runtime<App>, String) {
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
        s.windows.get_mut(at_b).panes.settings.page = Page::Module(AFT.into());
        let now = crate::gate::now(s);
        for window in s.windows.iter_mut() {
            *window.gate = Gate::settled(now);
        }
    });
    let _watch = observe(&mut rt);
    answer(&mut rt, positive(ACCOUNT, START));
    rt.with_window(&b, |window| settle(window, 3));
    assert!(control(&rt, ENABLED), "A draws the group");
    let pane = settings_pane(&rt.state, at_b).expect("B shows Settings");
    let drawn = rt
        .with_window(&b, |window| {
            rect_of(window, &control_key(pane, ENABLED)).is_some()
        })
        .expect("B is open");
    assert!(drawn, "B draws the group");
    (rt, b)
}

/// Runs `act` in window B when `in_b`, else in A.
fn in_window<R>(
    rt: &mut Runtime<App>,
    b: &str,
    in_b: bool,
    act: impl FnOnce(&mut Runtime<App>) -> R,
) -> R {
    if in_b {
        rt.with_window(b, act).expect("B is open")
    } else {
        act(rt)
    }
}

/// The key of the control for the setting at `path` in window B when
/// `in_b`, else in A.
fn control_in(rt: &Runtime<App>, b: &str, in_b: bool, path: &str) -> String {
    let which = if in_b { Some(b) } else { FIRST };
    let pane = settings_pane(&rt.state, which).expect("the window shows Settings");
    control_key(pane, path)
}

/// The key of the Settings pane in window B when `in_b`, else in A.
fn pane_in(rt: &Runtime<App>, b: &str, in_b: bool) -> String {
    let which = if in_b { Some(b) } else { FIRST };
    crate::holder::pane_key(settings_pane(&rt.state, which).expect("the window shows Settings"))
}

/// The keyboard goes to the control for `path` in the holding window (B
/// when `holder_b`, else A). The third window's visit asks again, and
/// `account`'s answer, checked after the one held, waits for a poll; the
/// other window draws first and its poll takes the answer. Return then
/// reaches the holding window before it draws that answer. Says where the
/// holding window's keyboard is afterwards.
fn return_after_the_other_takes(
    rt: &mut Runtime<App>,
    b: &str,
    holder_b: bool,
    path: &str,
    account: &str,
) -> Option<String> {
    let control = control_in(rt, b, holder_b, path);
    in_window(rt, b, holder_b, |window| {
        window.update(|_, tx| tx.focus(control.clone(), true));
        settle(window, 3);
        assert_eq!(
            focused(window),
            Some(control.clone()),
            "the control holds the keyboard"
        );
    });
    let before = proof(rt);
    clock(rt).set(START + 50);
    rt.update(|s, _| s.open_test_window(THIRD));
    let reply = reply(Some(true), Some(account), START + 50);
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let mut answered = false;
        rt.update(|s, _| answered = offline::answer(&mut s.data, &reply));
        if answered {
            break;
        }
        assert!(Instant::now() < until, "no Remote Builds read started");
        in_window(rt, b, !holder_b, |window| window.frame(0.));
    }
    in_window(rt, b, !holder_b, |window| window.frame(0.));
    assert!(proof(rt).is_some());
    assert_eq!(
        proof(rt) == before,
        account == ACCOUNT,
        "the other window took a renewal or a replacement"
    );
    in_window(rt, b, holder_b, |window| {
        window.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        settle(window, 3);
        focused(window)
    })
}

/// In either window, Return on the switch of a setting the rule can hide,
/// queued before the window draws another account's answer that the other
/// window took, turns nothing on, and the window's Settings pane holds the
/// keyboard; a fresh Return on the switch drawn with the new answer turns
/// it on. Across a renewal of the same answer the switch keeps the keyboard
/// and Return acts. A setting the rule never hides keeps the keyboard, and
/// Return acts, across either.
#[test]
fn return_queued_in_one_window_before_it_draws_the_others_new_answer_turns_on_nothing_hidden() {
    for holder_b in [false, true] {
        for account in [REPLACEMENT, ACCOUNT] {
            let renewed = account == ACCOUNT;
            let case = format!("holder {}, {account}", if holder_b { "B" } else { "A" });

            let (mut rt, b) = two();
            let at = return_after_the_other_takes(&mut rt, &b, holder_b, ENABLED, account);
            assert_eq!(
                change(&rt, AFT, ENABLED).is_some(),
                renewed,
                "{case}: the hidden setting's switch"
            );
            let control = control_in(&rt, &b, holder_b, ENABLED);
            if renewed {
                assert_eq!(at, Some(control), "{case}: the switch keeps the keyboard");
            } else {
                assert_eq!(
                    at,
                    Some(pane_in(&rt, &b, holder_b)),
                    "{case}: the pane holds it"
                );
                in_window(&mut rt, &b, holder_b, |window| {
                    window.update(|_, tx| tx.focus(control.clone(), true));
                    settle(window, 3);
                    push(window, Key::Enter);
                });
                assert!(
                    change(&rt, AFT, ENABLED).is_some(),
                    "{case}: a fresh Return acts"
                );
            }

            let (mut rt, b) = two();
            let at = return_after_the_other_takes(&mut rt, &b, holder_b, NESTED, account);
            assert!(
                change(&rt, AFT, NESTED).is_some(),
                "{case}: a setting the rule never hides is not held back"
            );
            assert_eq!(
                at,
                Some(control_in(&rt, &b, holder_b, NESTED)),
                "{case}: it keeps the keyboard"
            );
        }
    }
}
