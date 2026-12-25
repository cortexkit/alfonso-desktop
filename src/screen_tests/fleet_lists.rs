//! Fleet follows the window's rail list: its cards are the Alfonsos the
//! list admits, and the card the arrows reached is kept by its Alfonso, so
//! a card the list leaves out is reached by no key and Return never opens
//! the card that took its place.

use alfonso_core::model::Agent;
use alfonso_core::panes::rail::{Choice, RailList};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::{rect_of, settle, window_of};
use crate::state::{App, FIRST};
use crate::views::Component;

/// The sample split over two workspaces, Alder Studio and Birch Lab, on the
/// Fleet place, and the place's pane.
fn fleet() -> (Runtime<App>, u64) {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, tx| {
        crate::workspace_scene(s);
        s.open_view("Fleet", tx);
    });
    settle(&mut rt, 3);
    let pane = rt
        .state
        .view_of(FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Fleet)
        .expect("the Fleet place's pane")
        .0;
    (rt, pane)
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn in_workspace(agent: &Agent, id: &str) -> bool {
    agent.workspace.as_ref().is_some_and(|w| w.id == id)
}

/// The cards Fleet shows with every workspace, most in need first.
fn every_card(rt: &Runtime<App>) -> Vec<(String, bool)> {
    rt.state
        .model
        .by_need()
        .into_iter()
        .filter(|agent| !agent.place.as_ref().is_some_and(|p| p.is_archived()))
        .map(|agent| (agent.id.clone(), in_workspace(agent, "alder")))
        .collect()
}

fn drawn(rt: &Runtime<App>, pane: u64, id: &str) -> bool {
    rect_of(rt, &format!("fleet-{pane}-card-{id}")).is_some()
}

fn show(rt: &mut Runtime<App>, choices: Vec<Choice>) {
    rt.update(move |s, _| {
        *s.windows.first_mut().rail_list = RailList {
            choices,
            ..RailList::default()
        }
    });
    settle(rt, 3);
}

#[test]
fn fleet_shows_the_cards_the_rail_list_admits_and_keeps_its_cursor_by_alfonso() {
    let (mut rt, pane) = fleet();
    let cards = every_card(&rt);
    let alder: Vec<&str> = cards
        .iter()
        .filter(|(_, alder)| *alder)
        .map(|(id, _)| id.as_str())
        .collect();
    let birch: Vec<&str> = cards
        .iter()
        .filter(|(_, alder)| !*alder)
        .map(|(id, _)| id.as_str())
        .collect();
    assert!(drawn(&rt, pane, alder[0]) && drawn(&rt, pane, birch[0]));

    // The arrows reach the first card of Alder Studio.
    let reached = cards.iter().position(|(_, alder)| *alder).unwrap();
    assert!(
        reached < birch.len(),
        "Birch Lab has a card at the place reached, which a cursor kept by place would open"
    );
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(pane), false));
    press(&mut rt, Key::Home);
    for _ in 0..reached {
        press(&mut rt, Key::Right);
    }
    let focus = String::clone(&rt.state.windows.first().focus);
    let page = rt.state.view_of(FIRST).id.clone();

    // With Birch Lab alone, Alder Studio's cards go and Return opens nothing.
    show(&mut rt, vec![Choice::Workspace("birch".into())]);
    assert!(alder.iter().all(|id| !drawn(&rt, pane, id)));
    assert!(drawn(&rt, pane, birch[0]));
    press(&mut rt, Key::Enter);
    assert_eq!(
        *rt.state.windows.first().focus,
        focus,
        "Return opened a card"
    );
    assert_eq!(rt.state.view_of(FIRST).id, page);

    // With every workspace again, the cursor is on the card it reached, so
    // the next card along is the one Return opens.
    show(&mut rt, Vec::new());
    press(&mut rt, Key::Right);
    press(&mut rt, Key::Enter);
    assert_eq!(*rt.state.windows.first().focus, cards[reached + 1].0);
}
