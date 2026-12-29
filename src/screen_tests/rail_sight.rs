//! The rail shows the row of the Fonso that a key picks, and then stays where the
//! person scrolls it.

use rune::{Key, Mods, Runtime};

use super::{press_with, rect_of, settle, window_of};
use crate::rail::sight::{FADE, LIST, row_key};
use crate::state::App;

/// A window whose rail has no room for all of the sample's Fonsos.
fn window(open: bool) -> (Runtime<App>, Vec<String>) {
    let mut rt = window_of((1280., 700.));
    rt.update(move |s, _| *s.windows.first_mut().rail_open = open);
    settle(&mut rt, 3);
    let agents = crate::rail::order(&rt.state.model, None);
    let agents = agents.into_iter().map(|agent| agent.id.clone()).collect();
    (rt, agents)
}

/// Whether the row of `agent` stands whole in the list, clear of the fade at an
/// edge the list goes on beyond.
fn in_sight(rt: &Runtime<App>, agent: &str) -> bool {
    let [_, top, _, height] = rect_of(rt, LIST).expect("the rail's list");
    let Some([_, y, _, h]) = rect_of(rt, &row_key(agent)) else {
        return false;
    };
    let rows = crate::rail::order(&rt.state.model, None);
    let ends = |row: Option<&&alfonso_core::model::Agent>| row.is_some_and(|row| row.id == agent);
    let (above, below) = (
        if ends(rows.first()) { 0. } else { FADE },
        if ends(rows.last()) { 0. } else { FADE },
    );
    y + 0.5 >= top + above && y + h <= top + height - below + 0.5
}

fn pick(rt: &mut Runtime<App>, at: usize) {
    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    let digit = char::from(b'1' + at as u8);
    press_with(rt, Key::Command(digit), command);
    settle(rt, 40);
}

#[test]
fn a_fonso_picked_by_its_number_is_in_sight_in_the_rail() {
    for open in [true, false] {
        let (mut rt, agents) = window(open);
        let last = agents.len().min(9) - 1;
        assert!(in_sight(&rt, &agents[0]), "open {open}: the first one");
        assert!(!in_sight(&rt, &agents[last]), "open {open}: too much room");
        for at in [last, 0, last / 2, last] {
            pick(&mut rt, at);
            assert!(
                in_sight(&rt, &agents[at]),
                "open {open}: number {} of {}, shown {:?}, its row {:?} in {:?}, all {:?}",
                at + 1,
                agents.len(),
                rt.state.current_agent(crate::state::FIRST),
                rect_of(&rt, &row_key(&agents[at])),
                rect_of(&rt, LIST),
                agents
                    .iter()
                    .map(|agent| rect_of(&rt, &row_key(agent)))
                    .collect::<Vec<_>>(),
            );
        }
    }
}

#[test]
fn the_rail_stays_where_the_person_scrolls_it() {
    let (mut rt, agents) = window(true);
    let last = agents.len().min(9) - 1;
    pick(&mut rt, last);
    assert!(in_sight(&rt, &agents[last]));
    let [x, y, w, h] = rect_of(&rt, LIST).unwrap();
    rt.wheel(x + w / 2., y + h / 2., 2000.);
    settle(&mut rt, 40);
    assert!(in_sight(&rt, &agents[0]));
    assert!(!in_sight(&rt, &agents[last]), "nothing brings it back");
}
