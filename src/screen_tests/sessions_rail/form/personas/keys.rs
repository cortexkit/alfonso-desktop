//! The sheet that changes a computer's three personas, and the list Replace…
//! opens in it, with no pointer: a persona of the person's own put among the
//! three, saved, picked and sent with; what has the keyboard after each way
//! out; and that no key behind an open sheet saves or sends anything.

use super::replace::held;
use super::*;
use crate::rail::quick_replace::{BACK, BACK_WORDS, choose_key};
use crate::screen_tests::sessions_rail::hands::*;

const RETURN: Key = Key::Enter;

/// A form on Studio, its third persona picked, "Hello" typed and ready to go,
/// with the keyboard in its box.
fn ready() -> Desk {
    let mut desk = unplaced().on_studio().with_recorded_choices();
    desk.clicks(&persona_key(2));
    desk.types("Hello");
    desk.until_sends();
    desk.a.take_captured();
    crate::gate::take_attempted();
    desk
}

/// From the form to the sheet, to the list, to a changed draft, to a save, to
/// a message sent with the persona saved.
#[test]
fn a_persona_of_ones_own_is_chosen_saved_and_sent_with_by_keys_alone() {
    let mut desk = ready();
    assert_eq!(desk.form().picks().persona.as_deref(), Some(WEB));
    back_to(&mut desk.rig.rt, CHANGE);
    tap(&mut desk.rig.rt, RETURN);
    assert_eq!(names(&desk.rig), STARTER_NAMES);
    assert_eq!(hints(&desk.rig), strip(&[("Esc", "Cancel")]));
    assert!(holds(&desk.rig.rt, SURFACE), "at {}", at(&desk.rig.rt));

    // The list, left once by Escape and then with a persona chosen.
    tab_to(&mut desk.rig.rt, &replace_key(2));
    tap(&mut desk.rig.rt, RETURN);
    assert_eq!(sheet(&desk.rig).unwrap().replacing(), Some(2));
    assert_eq!(hints(&desk.rig), strip(&[("Esc", BACK_WORDS)]));
    tap(&mut desk.rig.rt, Key::Escape);
    assert_eq!(held(&desk.rig), [CHAT, CODE, WEB]);
    assert!(holds(&desk.rig.rt, &replace_key(2)));
    tap(&mut desk.rig.rt, RETURN);
    tab_to(&mut desk.rig.rt, &choose_key(CUSTOM));
    tap(&mut desk.rig.rt, RETURN);
    assert_eq!(held(&desk.rig), [CHAT, CODE, CUSTOM]);
    assert!(holds(&desk.rig.rt, &replace_key(2)));
    assert!(wrote(&desk.a).is_empty(), "choosing stored it");

    accepts(&desk.a.script, [CHAT, CODE, CUSTOM]);
    tab_to(&mut desk.rig.rt, SAVE);
    settle_gate(&mut desk.rig.rt);
    tap(&mut desk.rig.rt, RETURN);
    desk.until_closed();
    assert_eq!(wrote(&desk.a), [stores([CHAT, CODE, CUSTOM])]);
    assert!(holds(&desk.rig.rt, CHANGE), "at {}", at(&desk.rig.rt));
    assert_eq!(desk.box_words(), "Hello");

    // The persona picked before is none of the three now, so no Return sends
    // the message until another is picked.
    let box_key = words_key(desk.id);
    tab_to(&mut desk.rig.rt, &box_key);
    settle_gate(&mut desk.rig.rt);
    tap(&mut desk.rig.rt, RETURN);
    desk.rig.settle();
    assert!(wrote(&desk.a).is_empty(), "sent with a persona not offered");
    back_to(&mut desk.rig.rt, &persona_key(1));
    tap(&mut desk.rig.rt, Key::Right);
    assert!(holds(&desk.rig.rt, &persona_key(2)));
    assert_eq!(desk.form().picks().persona.as_deref(), Some(CUSTOM));
    tab_to(&mut desk.rig.rt, &box_key);
    desk.until_sends();
    settle_gate(&mut desk.rig.rt);
    tap(&mut desk.rig.rt, RETURN);
    desk.rig.settle();
    let sent = desk.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["persona"], CUSTOM);
    assert_eq!(sent[0]["message"]["text"], "Hello");
}

/// Each way out by key gives the keyboard back to what opened the sheet, or,
/// from the list alone, to the Replace… it was opened by.
#[test]
fn each_way_out_gives_the_keyboard_back_to_what_opened_it() {
    let mut desk = ready();
    back_to(&mut desk.rig.rt, CHANGE);
    for way in ["Escape", CANCEL, CLOSE_BUTTON] {
        tap(&mut desk.rig.rt, RETURN);
        desk.puts(0, FORK);
        leaves_by(&mut desk, way);
        assert!(
            sheet(&desk.rig).is_some(),
            "{way}: a changed draft went unasked"
        );
        tab_to(&mut desk.rig.rt, crate::dialog::discard::DISCARD);
        tap(&mut desk.rig.rt, RETURN);
        assert!(sheet(&desk.rig).is_none(), "{way}");
        assert!(
            holds(&desk.rig.rt, CHANGE),
            "{way}: the keyboard is at {}",
            at(&desk.rig.rt)
        );
        assert_eq!(shown(&desk.rig), Some(desk.id), "{way}: left the form");
    }
    tap(&mut desk.rig.rt, RETURN);
    for (position, way) in [(0, "Escape"), (1, BACK)] {
        tab_to(&mut desk.rig.rt, &replace_key(position));
        tap(&mut desk.rig.rt, RETURN);
        assert_eq!(sheet(&desk.rig).unwrap().replacing(), Some(position));
        leaves_by(&mut desk, way);
        assert_eq!(sheet(&desk.rig).unwrap().replacing(), None, "{way}");
        assert!(holds(&desk.rig.rt, &replace_key(position)), "{way}");
    }
    // The cross closes the whole sheet from the list too.
    tap(&mut desk.rig.rt, RETURN);
    leaves_by(&mut desk, CLOSE_BUTTON);
    assert!(sheet(&desk.rig).is_none());
    assert!(holds(&desk.rig.rt, CHANGE), "at {}", at(&desk.rig.rt));
    desk.rig.settle();
    assert!(wrote(&desk.a).is_empty());
    assert!(crate::gate::take_attempted().is_empty());
}

/// Escape, or Return on the control keyed `way`.
#[track_caller]
fn leaves_by(desk: &mut Desk, way: &str) {
    settle_gate(&mut desk.rig.rt);
    if way == "Escape" {
        tap(&mut desk.rig.rt, Key::Escape);
    } else {
        tab_to(&mut desk.rig.rt, way);
        tap(&mut desk.rig.rt, RETURN);
    }
}

/// With a changed draft ready to be saved over a message ready to go, no
/// Return on the sheet itself saves or sends, nor does any but a plain one on
/// its controls, whether it shows the three or the list. Neither do the keys
/// that delete.
#[test]
fn no_key_saves_or_sends_from_behind_the_sheets() {
    let mut desk = ready();
    back_to(&mut desk.rig.rt, CHANGE);
    tap(&mut desk.rig.rt, RETURN);
    desk.puts(2, CUSTOM);
    assert!(takes(&desk.rig.rt, SAVE));
    let the_three = [
        SURFACE.to_owned(),
        CLOSE_BUTTON.to_owned(),
        replace_key(2),
        RESTORE.to_owned(),
        CANCEL.to_owned(),
        SAVE.to_owned(),
    ];
    let the_list = [
        SURFACE.to_owned(),
        CLOSE_BUTTON.to_owned(),
        choose_key(FORK),
        BACK.to_owned(),
    ];
    for (list, controls) in [(false, &the_three[..]), (true, &the_list[..])] {
        if list {
            tab_to(&mut desk.rig.rt, &replace_key(1));
            tap(&mut desk.rig.rt, RETURN);
        }
        for control in controls {
            let mut keys: Vec<(&str, Key, Mods)> = RETURNS
                .into_iter()
                .filter(|(name, _)| control == SURFACE || *name != "Return")
                .map(|(name, mods)| (name, RETURN, mods))
                .collect();
            keys.push(("Delete", Key::Delete, Mods::default()));
            keys.push(("Backspace", Key::Backspace, Mods::default()));
            for (name, pressed, mods) in keys {
                let case = format!("{name} on {control}");
                if control != SURFACE {
                    tab_to(&mut desk.rig.rt, control);
                }
                settle_gate(&mut desk.rig.rt);
                tap_with(&mut desk.rig.rt, pressed, mods);
                let open = sheet(&desk.rig).unwrap_or_else(|| panic!("{case}: closed it"));
                assert_eq!(open.replacing().is_some(), list, "{case}");
                assert_eq!(held(&desk.rig), [CHAT, CODE, CUSTOM], "{case}");
            }
        }
    }
    desk.rig.settle();
    assert!(wrote(&desk.a).is_empty(), "something was sent");
    let attempted = crate::gate::take_attempted();
    assert!(attempted.is_empty(), "{attempted:?}");
    assert_eq!(desk.box_words(), "Hello");
}

/// A Return held down as the sheet opens, as a list opens, and as a persona is
/// chosen acts once each time, and never goes on to Save.
#[test]
fn a_held_return_never_goes_on_to_save() {
    let mut desk = ready();
    back_to(&mut desk.rig.rt, CHANGE);
    settle_gate(&mut desk.rig.rt);
    holds_return(&mut desk.rig.rt, 1.5);
    assert_eq!(sheet(&desk.rig).expect("the sheet").replacing(), None);
    tab_to(&mut desk.rig.rt, &replace_key(2));
    holds_return(&mut desk.rig.rt, 1.5);
    assert_eq!(sheet(&desk.rig).unwrap().replacing(), Some(2));
    assert_eq!(held(&desk.rig), [CHAT, CODE, WEB]);
    tab_to(&mut desk.rig.rt, &choose_key(CUSTOM));
    holds_return(&mut desk.rig.rt, 1.5);
    assert_eq!(held(&desk.rig), [CHAT, CODE, CUSTOM]);
    assert_eq!(sheet(&desk.rig).unwrap().replacing(), None);
    desk.rig.settle();
    assert!(wrote(&desk.a).is_empty());
    assert!(crate::gate::take_attempted().is_empty());
}
