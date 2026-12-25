//! Each window's input gate is its own. A window opened beside another
//! starts unsettled, and a press in one window never lets through an
//! operation that another window showed, however settled that one is.

use alfonso_core::gate::{Gate, Operation, Press, Refusal};

use super::window_draws::{in_window, two_windows};

/// The main window, as a handler running in a headless main window names
/// it.
const A: Option<&str> = None;

fn answer(choice: &str) -> Operation {
    Operation {
        kind: "ask.answer",
        target: "ask_1".into(),
        choice: choice.into(),
    }
}

#[test]
fn focus_and_movement_name_the_window_that_owns_the_press() {
    let (mut rt, b) = two_windows();
    let main = rt.state.windows.number(A);
    let beside = rt.state.windows.number(Some(b.as_str()));
    assert_ne!(main, beside);
    let exercise = |s: &mut crate::state::App, tx: &mut rune::Tx| {
        let which = s.windows.id_of(tx.window_key());
        let own = s.windows.number(which);
        let other = if own == main { beside } else { main };
        *s.windows.get_mut(which).gate = Gate::default();
        crate::gate::focus(s, true, tx);
        s.gate_clock += 1.;
        let now = crate::gate::now(s);
        let op = answer("Yes");
        let gate = &mut s.windows.get_mut(which).gate;
        gate.authorize(op.clone(), Press::Direct, now).unwrap();
        // A movement from the other window cannot spend this press. One
        // from the window that received focus must retire it immediately.
        gate.moved(other, now);
        assert!(gate.authorized(&op, now));
        gate.moved(own, now);
        assert!(!gate.authorized(&op, now), "wrong window for focus: {own}");
        crate::gate::placed(s, which, [0., 0., 1200., 800.]);
        s.gate_clock += 1.;
        let next = crate::gate::now(s);
        s.windows
            .get_mut(which)
            .gate
            .authorize(op.clone(), Press::Direct, next)
            .unwrap();
        crate::gate::placed(s, which, [1., 0., 1200., 800.]);
        assert_eq!(
            s.windows.get_mut(which).gate.consume(&op, next),
            Err(Refusal::NotAuthorized)
        );
    };
    rt.update(exercise);
    in_window(&mut rt, &b, exercise);
}

#[test]
fn a_press_in_one_window_never_lets_through_what_another_shows() {
    let (mut rt, b) = two_windows();
    let in_b = Some(b.as_str());
    rt.update(|s, _| *s.windows.get_mut(A).gate = Gate::settled(crate::gate::now(s)));
    assert_eq!(
        rt.state
            .windows
            .get(in_b)
            .gate
            .check_press(Press::Direct, crate::gate::now(&rt.state)),
        Err(Refusal::TooSoon),
        "a window opened beside another starts unsettled"
    );
    in_window(&mut rt, &b, |s, tx| {
        assert!(
            !s.allows_press(tx.window_key(), "answer", &answer("Yes"), Press::Direct),
            "B's press passed A's settled gate"
        );
    });

    // What a press in A authorized is A's: B can't use it.
    rt.update(|s, _| {
        let now = crate::gate::now(s);
        s.windows
            .get_mut(A)
            .gate
            .authorize(answer("Yes"), Press::Direct, now)
            .expect("A is settled");
    });
    let now = crate::gate::now(&rt.state);
    assert_eq!(
        rt.state
            .windows
            .get_mut(in_b)
            .gate
            .consume(&answer("Yes"), now),
        Err(Refusal::NotAuthorized),
        "B used A's authorization"
    );
    rt.update(|s, tx| {
        assert!(
            s.allows_press(tx.window_key(), "answer", &answer("Yes"), Press::Direct),
            "A's own press passes"
        );
    });
}
