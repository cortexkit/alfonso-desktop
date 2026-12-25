//! Which windows hold the Sessions list's computers, and how their holds go
//! when a window closes, hides, collapses its rail or shows its Fonsos.

use super::*;

/// Opens a window that the test reports on screen and showing Sessions.
fn open_showing(rig: &mut Rig, name: &'static str) {
    rig.rt.update(|s, _| {
        s.open_test_window(name);
        let id = s.windows.id(Some(name)).unwrap();
        let window = s.windows.get_mut(id);
        window.on_screen = true;
        window.quick_sessions.sessions = true;
    });
}

/// A named way for a window to stop showing the Sessions list.
type Leave = (&'static str, fn(&mut WindowState));

fn change(rig: &mut Rig, name: &'static str, change: impl FnOnce(&mut WindowState)) {
    rig.rt.update(|s, _| {
        let id = s.windows.id(Some(name)).unwrap();
        change(s.windows.get_mut(id));
    });
}

/// Three windows show A and B; the first window shows its Fonsos.
fn three_windows() -> (Rig, Arc<Recorder>, Arc<Recorder>) {
    let mut rig = Rig::new();
    let a = rig.pair("fa", A);
    let b = rig.pair("fb", B);
    a.script.set_rows(vec![row(A, "Studio", "a1")]);
    b.script.set_rows(vec![row(B, "Desk", "b1")]);
    for name in ["w2", "w3", "w4"] {
        open_showing(&mut rig, name);
    }
    rig.until("every window's rows", |rig| {
        (2..=4).all(|number| rig.rows(number, A) == ["a1"] && rig.rows(number, B) == ["b1"])
    });
    rig.settle();
    (rig, a, b)
}

#[test]
fn three_windows_share_one_watch_per_computer_until_the_last_one_lets_go() {
    let (mut rig, a, b) = three_windows();
    // This computer, A and B in each of the three windows.
    assert_eq!(rig.consumers(), 9);
    assert_eq!((a.script.watches(), b.script.watches()), (1, 1));
    assert_eq!((a.open_watches(), b.open_watches()), (1, 1));
    rig.rt.update(|s, _| {
        crate::placement::forget_window(s, Some("w2"));
        crate::placement::forget_window(s, Some("w3"));
    });
    rig.settle();
    assert_eq!(rig.consumers(), 3);
    assert_eq!((a.open_watches(), b.open_watches()), (1, 1));
    assert_eq!((a.script.watches(), b.script.watches()), (1, 1));
    let leave: [Leave; 3] = [
        ("hidden", |window| window.on_screen = false),
        ("rail collapsed", |window| *window.rail_open = false),
        ("Fonsos shown", |window| {
            window.quick_sessions.sessions = false
        }),
    ];
    for (opened, (case, leave)) in (2..).zip(leave) {
        change(&mut rig, "w4", leave);
        rig.until(case, |rig| rig.consumers() == 0);
        rig.settle();
        assert_eq!((a.open_watches(), b.open_watches()), (0, 0), "{case}");
        assert!(!wants_directory(&rig.rt.state), "{case}");
        change(&mut rig, "w4", |window| {
            window.on_screen = true;
            *window.rail_open = true;
            window.quick_sessions.sessions = true;
        });
        rig.until("watched again", |_| {
            a.script.watches() == opened && b.script.watches() == opened
        });
    }
}

#[test]
fn closing_the_last_window_showing_sessions_lets_go_at_once() {
    let (mut rig, a, b) = three_windows();
    rig.rt.update(|s, _| {
        crate::placement::forget_window(s, Some("w2"));
        crate::placement::forget_window(s, Some("w3"));
    });
    rig.settle();
    assert_eq!(rig.consumers(), 3);
    // The first window stays open on its Fonsos and draws no frame.
    rig.rt
        .update(|s, _| crate::placement::forget_window(s, Some("w4")));
    assert_eq!(rig.consumers(), 0);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while a.open_watches() + b.open_watches() > 0 {
        assert!(
            std::time::Instant::now() < deadline,
            "the watches were kept"
        );
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn losing_one_computer_leaves_the_others_watch_and_rows_alone() {
    let (mut rig, a, _) = three_windows();
    let a_sent = a.script.sent();
    let a_sequence = rig.sequence(A);
    rig.link("fb", None);
    rig.until("B out of date", |rig| {
        rig.status(2, B) == Some(ScopeStatus::Stale)
    });
    rig.settle();
    assert_eq!(a.script.sent(), a_sent);
    assert_eq!(a.open_watches(), 1);
    assert_eq!(rig.sequence(A), a_sequence);
    for number in 2..=4 {
        assert_eq!(rig.rows(number, A), ["a1"]);
        assert_eq!(rig.status(number, A), Some(ScopeStatus::Complete));
        assert_eq!(rig.rows(number, B), ["b1"]);
    }
}

#[test]
fn a_retired_row_leaves_every_window_selection_of_it_and_a_computer_leaving_takes_its_selections() {
    let (mut rig, a, _) = three_windows();
    rig.rt.update(|s, _| {
        for (name, selected) in [("w2", row_key(A, "a1")), ("w3", row_key(B, "b1"))] {
            let id = s.windows.id(Some(name)).unwrap();
            s.windows.get_mut(id).quick_sessions.selection = Some(selected);
        }
        // A window showing its Fonsos keeps its selection of record too.
        let id = s.windows.id(Some("w4")).unwrap();
        let window = s.windows.get_mut(id);
        window.quick_sessions.sessions = false;
        window.quick_sessions.selection = Some(row_key(A, "a1"));
    });
    a.script.set_rows(vec![]);
    a.notice(&json!({"version": 1, "deleted": ["a1"]}));
    rig.until("a1 retired", |rig| rig.rows(2, A).is_empty());
    let selection = |rig: &Rig, name: &str| {
        let id = rig.rt.state.windows.id(Some(name)).unwrap();
        rig.rt
            .state
            .windows
            .get(id)
            .quick_sessions
            .selection
            .clone()
    };
    assert_eq!(selection(&rig, "w2"), None);
    assert_eq!(selection(&rig, "w4"), None);
    assert_eq!(selection(&rig, "w3"), Some(row_key(B, "b1")));
    // B's pairing goes: its selection goes from every window.
    rig.inventory(&[("fa", Some(A))]);
    rig.until("B out of scope", |rig| {
        rig.record(B).last() == Some(&Standing::Exit)
    });
    assert_eq!(selection(&rig, "w3"), None);
    assert!(rig.rows(3, B).is_empty());
    // Leaving scope is no deletion: the engine still has B's row.
    assert!(rig.host().engine.row(&row_key(B, "b1")).is_some());
}
