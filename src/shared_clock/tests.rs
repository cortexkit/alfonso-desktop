use std::cell::Cell;
use std::rc::Rc;

use rune::Runtime;

use super::*;
use crate::screen_tests::window_draws::{in_window, two_windows};

/// What the shared clock says in the window `window`, that window's own
/// clock, and the wake it would ask for ten seconds from now.
fn look(rt: &mut Runtime<App>, window: Option<&str>) -> (f64, f64, f64) {
    let seen = Rc::new(Cell::new((0., 0., 0.)));
    let out = seen.clone();
    let act = move |s: &mut App, tx: &mut Tx| {
        let now = now(s, tx);
        out.set((now.seconds(), tx.clock(), now.wake(now.seconds() + 10.)));
    };
    match window {
        None => rt.update(act),
        Some(key) => in_window(rt, key, act),
    }
    seen.get()
}

#[test]
fn a_younger_windows_time_is_the_older_ones() {
    let (mut rt, b) = two_windows();
    rt.frame(30.);
    let (first, ..) = look(&mut rt, None);
    let (second, own, wake) = look(&mut rt, Some(&b));
    assert!(own < 10., "the second window's own clock is young: {own}");
    assert!((second - first).abs() < 1., "{first} and {second}");
    assert!((wake - own - 10.).abs() < 1e-6, "woken in ten seconds");
}
