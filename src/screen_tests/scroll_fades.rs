//! Keyboard navigation leaves the row it reaches clear of the lower fade.

use rune::{ElementInfo, Key, Runtime};

use super::{busy_fleet, keyboard_at, press_key, rect_of, sessions_rail, settle, window_of};
use crate::holder::pane_key;
use crate::state::{App, FIRST};
use crate::views::Component;

const SIZE: (f32, f32) = (1280., 520.);
const FADE: f32 = 18.;
const TOLERANCE: f32 = 0.5;

#[derive(Clone, Copy)]
enum Pick {
    Focus,
    Selected,
    Ring,
    StrongRing,
}

struct List {
    viewport: String,
    first_focus: String,
    row_prefix: String,
    pick: Pick,
}

impl List {
    /// Some lists put the ring or selection on a card inside the row that
    /// scrolls into view. Test the bounds of the whole row, including its gap.
    fn picked(&self, rt: &Runtime<App>) -> Option<(String, [f32; 4])> {
        let elements = rt.elements();
        let p = &rt.state.palette;
        elements.iter().filter(|e| !e.exiting).find_map(|e| {
            let picked = match self.pick {
                Pick::Focus => e.focused,
                Pick::Selected => e.item_selected,
                Pick::Ring => e.border_color == Some(p.picked_rule),
                Pick::StrongRing => e.border_color == Some(p.picked_rule_strong),
            };
            if !picked {
                return None;
            }
            let mut row: &ElementInfo = e;
            loop {
                if let Some(key) = &row.key
                    && key.starts_with(&self.row_prefix)
                {
                    return Some((key.clone(), row.rect));
                }
                row = elements.get(row.parent?)?;
            }
        })
    }

    fn down(&self, rt: &mut Runtime<App>, previous: Option<&str>, name: &str) -> String {
        press_key(rt, Key::Down);
        for _ in 0..60 {
            if let Some((key, _)) = self.picked(rt)
                && Some(key.as_str()) != previous
            {
                return key;
            }
            rt.frame(1. / 60.);
        }
        panic!(
            "{name}: Down did not reach a new row after {previous:?}; keyboard at {:?}, picked {:?}",
            keyboard_at(rt),
            self.picked(rt),
        );
    }

    fn offset(&self, rt: &Runtime<App>) -> f32 {
        rt.scroll_offset_f64(&self.viewport)
            .expect("the viewport scrolls")
            .1 as f32
    }
}

#[test]
fn down_reveals_rows_clear_of_the_lower_fade() {
    for (name, component) in [
        ("Sessions", None),
        ("Fleet", Some(Component::Fleet)),
        ("Flows", Some(Component::Flows)),
        ("Artifacts", Some(Component::Artifacts)),
        ("Rooms", Some(Component::RoomList)),
        ("Shells", Some(Component::Shells)),
        ("Work", Some(Component::Work)),
        ("Asks", Some(Component::Asks)),
    ] {
        let (mut rt, list) = match component {
            Some(component) => pane(name, component),
            None => sessions(),
        };
        rt.update(|_, tx| tx.focus(list.first_focus.clone(), true));
        settle(&mut rt, 3);
        assert_eq!(
            keyboard_at(&rt).as_deref(),
            Some(list.first_focus.as_str()),
            "{name}"
        );
        // Some fixtures start with a saved pick. Begin at the first row.
        press_key(&mut rt, Key::Home);
        settle(&mut rt, 12);
        let [_, top, _, height] = rect_of(&rt, &list.viewport).expect(name);
        let bottom = top + height;
        assert!(height > 2. * FADE, "{name}: the fade must not be shortened");
        let start = list.offset(&rt);
        let mut previous = list.picked(&rt).map(|(key, _)| key);
        let mut reached = false;
        for _ in 0..40 {
            let key = list.down(&mut rt, previous.as_deref(), name);
            settle(&mut rt, 12);
            let (picked, [_, y, _, h]) = list.picked(&rt).expect("the row stays drawn");
            assert_eq!(picked, key, "{name}: the picked row changed without a key");
            let foot = y + h;
            // Translate back to the original viewport to verify that this
            // row needed a scroll even without the fade.
            if foot + list.offset(&rt) - start > bottom + TOLERANCE {
                list.down(&mut rt, Some(&key), name); // This was not the last row.
                assert!(
                    foot <= bottom - FADE + TOLERANCE,
                    "{name}: {key} ends at {foot}, below the clear edge at {}",
                    bottom - FADE,
                );
                reached = true;
                break;
            }
            previous = Some(key);
        }
        assert!(reached, "{name}: no pick beyond the original lower edge");
    }
}

fn sessions() -> (Runtime<App>, List) {
    use crate::rail::sessions::LIST;
    use crate::source::quick_sessions::tests::A;

    let (rig, _, _) = sessions_rail::two(
        SIZE,
        |rig| {
            (0..60)
                .map(|n| {
                    sessions_rail::session(
                        rig,
                        (A, "Studio"),
                        &format!("session-{n}"),
                        Some("Rehearsal"),
                        "/w/rehearsal",
                        n,
                    )
                })
                .collect()
        },
        |_| Vec::new(),
    );
    let list = List {
        viewport: LIST.into(),
        first_focus: sessions_rail::key_of(A, "session-0"),
        row_prefix: format!("{LIST}-slot/"),
        pick: Pick::Focus,
    };
    (rig.rt, list)
}

fn pane(name: &str, component: Component) -> (Runtime<App>, List) {
    use Component::*;

    let mut rt = match component {
        Shells | Work | Asks => {
            let mut rt = window_of(SIZE);
            rt.update(move |s, _| {
                let agent = crate::rail::order(&s.model, None)[0].id.clone();
                match component {
                    Shells => shell_rows(s, &agent),
                    Work => work_rows(s, &agent),
                    Asks => ask_rows(s, &agent),
                    _ => unreachable!(),
                }
                s.show_pane_alone(agent, component);
            });
            rt
        }
        _ => busy_fleet::window(name),
    };
    rt.set_viewport(SIZE, 1.);
    settle(&mut rt, 5);
    let (pane, _) = rt
        .state
        .view_of(FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, kind)| *kind == component)
        .expect(name);
    let (viewport, row_prefix, pick) = match component {
        Fleet => (
            format!("fleet-scroll-{pane}"),
            format!("fleet-{pane}-row-"),
            Pick::Selected,
        ),
        Flows => (
            format!("flows-{pane}"),
            format!("flows-slot-{pane}-"),
            Pick::Selected,
        ),
        Artifacts => (
            format!(
                "artifacts-{pane}-{}",
                crate::panes::artifacts::place_key(&rt.state, FIRST)
            ),
            format!("artifact-{pane}-"),
            Pick::Selected,
        ),
        RoomList => (
            format!("rooms-{pane}"),
            format!("room-card-{pane}-"),
            Pick::Selected,
        ),
        Shells => (
            format!("shells-scroll-{pane}"),
            format!("shell-{pane}-"),
            Pick::Ring,
        ),
        Work => (
            format!("work-list-{pane}"),
            format!("work-{pane}-Mason-"),
            Pick::Ring,
        ),
        Asks => (
            format!("asks-scroll-{pane}"),
            "ask-clearance-".into(),
            Pick::StrongRing,
        ),
        _ => unreachable!(),
    };
    let list = List {
        viewport,
        first_focus: pane_key(pane),
        row_prefix,
        pick,
    };
    (rt, list)
}

fn shell_rows(s: &mut App, agent: &str) {
    use alfonso_core::wire::shells::{WatchFrame, watch_frame};
    use serde_json::Value;

    let sample: Value = serde_json::from_str(include_str!(
        "../../fixtures/shells-v1-samples-3/watch.json"
    ))
    .unwrap();
    let WatchFrame::Resync { rows, .. } =
        watch_frame(&serde_json::to_vec(&sample["reply"][0]).unwrap()).unwrap()
    else {
        panic!("the first frame lists a running command");
    };
    let rows = (0..60)
        .map(|n| {
            let mut row = rows[0].clone();
            row.task_id = format!("bash-test-{n:02}");
            row
        })
        .collect();
    crate::shown::Shown::quiet(&mut s.data.shells).hold_recorded(
        agent,
        [WatchFrame::Resync {
            part: 0,
            final_part: true,
            rows,
            cursor: None,
        }],
    );
}

fn work_rows(s: &mut App, agent: &str) {
    let seed = s.model.work[agent][0].clone();
    let rows = (0..60)
        .map(|n| {
            let mut work = seed.clone();
            work.kind = "Mason".into();
            work.id = format!("bg_test_{n:02}");
            work.title = format!("Prepare handout {n}");
            (work.model, work.parent) = (None, None);
            work
        })
        .collect();
    s.model.work.insert(agent.into(), rows);
}

fn ask_rows(s: &mut App, agent: &str) {
    let seed = (*s.model.open_asks(Some(agent))[0]).clone();
    s.model.asks = (0..60)
        .map(|n| {
            let mut ask = seed.clone();
            ask.id = format!("clearance-{n:02}");
            ask.q = format!("Is group {n} ready to rehearse?");
            ask
        })
        .collect();
}
