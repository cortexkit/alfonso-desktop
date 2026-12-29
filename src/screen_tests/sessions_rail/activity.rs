use super::*;
use crate::rail::sessions::counts;
use crate::screen_tests::quiet_motion;
use crate::source::quick_sessions::recorders::{Archive, row_of};
use alfonso_core::panes::quick_sessions::ScopeStatus;

const RING: &str = "working-ring";

fn working(rig: &Rig, mut row: Value) -> Value {
    row["activity"] = json!("working");
    row["last_activity_at_ms"] = json!(rig.rt.state.model.now - 60_000);
    row
}

fn pair(rig: &Rig) -> Vec<Value> {
    vec![
        session(rig, (A, "Studio"), "first", Some("First"), "/w/desk", 10),
        session(rig, (A, "Studio"), "second", Some("Second"), "/w/desk", 20),
    ]
}

fn row_name(rig: &Rig, id: &str) -> Option<String> {
    element(&rig.rt, &key_of(A, id)).and_then(|row| row.label)
}

#[test]
fn an_idle_session_shows_the_first_and_second_minutes_without_a_list_change() {
    let (mut rig, _, _) = two(
        (1280., 800.),
        |rig| {
            let mut rows = pair(rig);
            rows.truncate(1);
            rows[0]["last_activity_at_ms"] = json!(rig.rt.state.model.now - 25_000);
            rows
        },
        |_| vec![],
    );
    linked(&mut rig);
    let clock = std::rc::Rc::new(std::cell::Cell::new(rig.rt.state.model.now));
    rig.rt.update(|s, _| {
        s.model.source = alfonso_core::model::Source::Live;
        s.test_clock = Some(clock.clone());
    });
    rig.settle();
    let age = |rig: &Rig| {
        let [left, top, width, height] = rect_of(&rig.rt, &key_of(A, "first")).unwrap();
        rig.rt
            .elements()
            .into_iter()
            .filter_map(|e| {
                let [x, y, _, _] = e.rect;
                (!e.exiting && x >= left && x < left + width && y >= top && y < top + height)
                    .then_some(e.text)
                    .flatten()
            })
            .collect::<Vec<_>>()
    };
    assert!(age(&rig).iter().any(|text| text == "now"));
    for wanted in ["1m", "2m"] {
        clock.set(clock.get() + 60_000);
        rig.rt.frame(60.01);
        rig.settle();
        assert_eq!(rig.rt.state.model.now, clock.get());
        let row = age(&rig);
        assert!(row.iter().any(|text| text == wanted), "{wanted}: {row:?}");
    }
}

#[test]
fn the_session_that_works_stands_first_with_its_ring() {
    let (rig, _, _) = two(
        (1280., 800.),
        |rig| {
            let mut rows = pair(rig);
            rows[1] = working(rig, rows[1].clone());
            rows
        },
        |_| vec![],
    );
    assert_eq!(drawn(&rig), [key_of(A, "second"), key_of(A, "first")]);
    assert_eq!(row_name(&rig, "second").as_deref(), Some("Second, working"));
    assert_eq!(element(&rig.rt, RING).unwrap().rect[3], 10.5);
}

#[test]
fn activity_ring_changes_in_place_under_the_pointer_and_order_catches_up_on_leave() {
    let (mut rig, a, _) = two((1280., 800.), pair, |_| vec![]);
    let before = drawn(&rig);
    let before_rect = rect_of(&rig.rt, &key_of(A, "second"));
    let [x, y, w, h] = before_rect.unwrap();
    rig.rt.pointer_move(x + w / 2., y + h / 2.);
    settle(&mut rig.rt, 2);

    let mut rows = pair(&rig);
    rows[1] = working(&rig, rows[1].clone());
    a.script.set_rows(rows);
    a.notice(&json!({"version": 1, "changed": ["second"]}));
    rig.until("the working mark while still pointed at", |rig| {
        element(&rig.rt, RING).is_some()
    });
    assert_eq!(drawn(&rig), before);
    assert_eq!(rect_of(&rig.rt, &key_of(A, "second")), before_rect);

    rig.rt.pointer_move(1000., 150.);
    rig.until("most recent activity at the top after leaving", |rig| {
        drawn(rig) == [key_of(A, "second"), key_of(A, "first")]
    });
}

#[test]
fn activity_waits_for_keyboard_focus_to_leave_and_return_opens_the_focused_session() {
    let (mut rig, a) = chat::listed(chat::Runner::ModelRunner);
    let created = rig.rail(1).unwrap().rows[0].created_at_ms;
    let mut second = chat::second_row();
    second["created_at_ms"] = json!(created + 60_000);
    chat::also_listed(&mut rig, &a, 1, second.clone());
    let first = key_of(A, "qs_a");
    let before = drawn(&rig);
    assert_eq!(before.last(), Some(&first));
    focus(&mut rig.rt, &first);
    rig.rt.pointer_move(1000., 150.);

    let mut active = row_of(chat::Runner::ModelRunner.receipt(), A, "Studio", "qs_a");
    active["activity"] = json!("working");
    active["last_activity_at_ms"] = json!(created + 120_000);
    a.script.set_rows(vec![active, second]);
    a.notice(&json!({"version": 2, "changed": ["qs_a"]}));
    rig.until("working mark with keyboard in the list", |rig| {
        element(&rig.rt, RING).is_some()
    });
    assert_eq!(drawn(&rig), before);
    assert_eq!(focused(&rig.rt), Some(first.clone()));

    chat::queue_chat(&a, chat::Runner::ModelRunner, Archive::ChatV1);
    press(&mut rig.rt, Key::Enter);
    assert!(chat::shown(&rig).is_some());
    assert_eq!(selection(&rig), Some(row_key_of(A, "qs_a")));
    assert_eq!(drawn(&rig), before);

    hands::nowhere(&mut rig.rt);
    rig.until("new order after focus leaves", |rig| {
        drawn(rig).first() == Some(&first)
    });
    assert_eq!(item_selected(&rig.rt), [first]);
}

#[test]
fn activity_ring_paints_ticks_without_building_the_list_or_any_row() {
    let (mut rig, _, _) = two(
        (1280., 800.),
        |rig| {
            let mut rows = pair(rig);
            rows[1] = working(rig, rows[1].clone());
            rows
        },
        |_| vec![],
    );
    linked(&mut rig);
    rig.until("visible ring", |rig| {
        element(&rig.rt, RING).is_some_and(|ring| ring.visible[3] > 0.)
    });
    rig.rt.frame(2.);
    let before = (counts::built(), rig.rt.stats.commits);
    for _ in 0..4 {
        let tick = rig.rt.next_wake().expect("visible spinner").as_secs_f64();
        assert!((tick - 1. / 30.).abs() < 0.000_001, "spinner tick: {tick}");
        rig.rt.frame(tick);
        assert_eq!((counts::built(), rig.rt.stats.commits), before);
    }
    quiet_motion(&mut rig.rt);
    assert!(element(&rig.rt, RING).is_some());
    assert!(
        rig.rt
            .next_wake()
            .is_none_or(|wake| wake.as_secs_f64() > 1. / 30.)
    );
}

#[test]
fn activity_reorder_keeps_the_top_visible_session_when_scrolled() {
    for offset in [8., 250.] {
        keeps_scroll_place(offset);
    }
}

fn keeps_scroll_place(to: f32) {
    fn rows(rig: &Rig) -> Vec<Value> {
        (0..35)
            .map(|i| {
                session(
                    rig,
                    (A, "Studio"),
                    &format!("s{i}"),
                    Some("Session"),
                    "/w/desk",
                    10 + i,
                )
            })
            .collect()
    }
    fn top(rig: &Rig) -> Option<(String, f32)> {
        drawn_rows(&rig.rt)
            .into_iter()
            .find(|row| row.visible[3] > 0.)
            .and_then(|row| Some((row.key?, row.rect[1])))
    }
    let (mut rig, a, _) = two((1280., 800.), rows, |_| vec![]);
    rig.rt.update(|_, tx| tx.scroll_to_instant(LIST, 0., to));
    rig.until("the list has scrolled", |rig| {
        rig.rt
            .scroll_offset_f64(LIST)
            .is_some_and(|(_, y)| y >= f64::from(to))
    });
    let (anchor, y) = top(&rig).unwrap();
    let mut rows = rows(&rig);
    rows[34] = working(&rig, rows[34].clone());
    let offset = rig.rt.scroll_offset_f64(LIST).unwrap().1;
    a.script.set_rows(rows);
    a.notice(&json!({"version": 1, "changed": ["s34"]}));
    rig.until("offset adjusted after reorder", |rig| {
        rig.rt
            .scroll_offset_f64(LIST)
            .is_some_and(|(_, next)| next > offset)
    });
    let after_y = rect_of(&rig.rt, &anchor).unwrap()[1];
    assert!((after_y - y).abs() <= 1., "{after_y} vs {y}");
    if to > 100. {
        assert_eq!(top(&rig).unwrap().0, anchor);
        rig.rt.frame(2.);
        assert!(
            rig.rt
                .next_wake()
                .is_none_or(|wake| wake.as_secs_f64() > 1. / 30.),
            "the scrolled-out ring must not wake the window"
        );
    }
}

#[test]
fn activity_of_a_paired_computer_is_hidden_after_a_failed_read_or_disconnect() {
    for disconnect in [false, true] {
        let (mut rig, _, b) = two(
            (1280., 800.),
            |_| vec![],
            |rig| {
                vec![working(
                    rig,
                    session(rig, (B, "Workshop"), "peer", Some("Peer"), "/w/notes", 10),
                )]
            },
        );
        rig.until("the paired computer's ring", |rig| {
            element(&rig.rt, RING).is_some()
        });
        let status = if disconnect {
            rig.link("fb", None);
            ScopeStatus::Stale
        } else {
            b.script
                .queue_page(json!({"result": {"sessions": "not a list"}}));
            b.notice(&json!({"version": 1, "changed": ["peer"]}));
            ScopeStatus::IncompleteOrFailed
        };
        rig.until("peer's row without its ring", |rig| {
            rig.status(1, B) == Some(status)
                && element(&rig.rt, RING).is_none()
                && element(&rig.rt, &key_of(B, "peer"))
                    .and_then(|row| row.label)
                    .as_deref()
                    == Some("Peer")
        });
    }
}
