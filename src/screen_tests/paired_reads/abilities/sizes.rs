//! A paired computer's ability rows take the same room, and have the same
//! controls, as this computer's own, in a window as small as 980 by 640
//! points and in a wider one: only where their list comes from differs.

use std::collections::BTreeMap;

use alfonso_core::panes::persona_config::abilities::ChoicesRead;
use alfonso_core::wire::ability_access as abilities_wire;

use super::*;
use crate::shown::Shown;

/// The window `width` by `height` points with its focused Fonso on this
/// computer, the pinned list and choices set as read here, on Made of's
/// Abilities tab over its details.
fn here(width: f32, height: f32) -> Paired {
    let mut w = window_sized(width, height, |_, _, here| {
        here.reply("agent.configuration", bytes(&configuration()));
    });
    let agent = w.agent.clone();
    w.rt.update(|s, tx| details::open(s, &agent, tx));
    w.until("the details", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Details(_)))
    });
    open_abilities(&mut w);
    let agent = w.agent.clone();
    w.until("what the Fonso is made of", |rt| {
        rt.state
            .data
            .configurations
            .of(&agent)
            .is_some_and(|held| held.read.is_some())
    });
    let list = abilities_wire::listed(&bytes(&sample("list.granted"))).unwrap();
    let choices = abilities_wire::chosen(&bytes(&sample("choices.granted"))).unwrap();
    w.rt.update(move |s, _| {
        Shown::apply(&mut s.data.configurations, |held| {
            let read = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(choices))]);
            held.set_abilities(&agent, Ok(list), read);
            true
        });
    });
    w.until("this computer's abilities", |rt| {
        changeable(rt) && drawn(rt, "Reads: Work \u{b7} 1")
    });
    w
}

/// The same window with its focused Fonso on `workshop`, called Workshop.
fn there(width: f32, height: f32, workshop: &Arc<Recorder>) -> Paired {
    let computers = [(WORKSHOP, WORKSHOP_BOX, Some(workshop))];
    let mut w = on_sized((width, height), &computers, "Workshop");
    w.until("the workshop's abilities", |rt| {
        changeable(rt) && drawn(rt, "Reads: Work \u{b7} 1")
    });
    w
}

/// Where the element `key` is drawn across, and how big: its left edge,
/// width and height, to the hundredth of a point.
fn room(w: &Paired, key: &str) -> [i64; 3] {
    let [x, _, width, height] = rect_of(&w.rt, key).unwrap_or_else(|| panic!("no {key}"));
    [x, width, height].map(|value| (value * 100.).round() as i64)
}

/// What a person, or a screen reader, can do with the element `key`.
fn control(w: &Paired, key: &str) -> (String, Option<String>, bool, bool) {
    let node =
        w.rt.elements()
            .into_iter()
            .find(|node| !node.exiting && node.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no {key}"));
    (
        node.role.to_string(),
        node.label.map(|label| label.to_string()),
        node.focusable,
        node.disabled,
    )
}

#[test]
fn paired_ability_rows_take_this_computers_room_and_controls() {
    for (width, height) in [(980., 640.), (1400., 1000.)] {
        let agent = focus_agent();
        let workshop = ability_computer(&agent, "list.granted", "choices.granted");
        let mut paired = there(width, height, &workshop);
        let mut local = here(width, height);
        assert!(drawn(&paired.rt, "Abilities on Workshop"));
        assert!(drawn(&local.rt, ON_THIS_COMPUTER));
        // The lists of the one that is on open from the line that says what
        // it reads, by its key, in both.
        key_on(&mut paired, CALENDAR, "reads", Key::Enter);
        key_on(&mut local, CALENDAR, "reads", Key::Enter);
        let pick = format!("pick-calendar-{WORK_1}");
        paired.until("the workshop's lists", |rt| shows(rt, CALENDAR, &pick));
        local.until("this computer's lists", |rt| shows(rt, CALENDAR, &pick));
        let parts = [
            (CALENDAR, "row"),
            (CALENDAR, "check"),
            (CALENDAR, "reads"),
            (CALENDAR, "lists"),
            (CALENDAR, pick.as_str()),
            (CONTACTS, "row"),
            (CONTACTS, "check"),
        ];
        for (ability, part) in parts {
            let (on_paired, on_local) = (
                row_key(&paired, ability, part),
                persona_config::ability_key(ability, part),
            );
            assert_eq!(
                room(&paired, &on_paired),
                room(&local, &on_local),
                "{ability} {part} at {width}x{height}"
            );
            assert_eq!(
                control(&paired, &on_paired),
                control(&local, &on_local),
                "{ability} {part} at {width}x{height}"
            );
        }
        nothing_here(&paired);
    }
}
