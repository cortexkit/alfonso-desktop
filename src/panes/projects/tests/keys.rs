//! The place's Tab order. The window leaves Tab to the place, which steps
//! through its own controls, the pack row's among them.

use super::{pack::*, *};

pub(super) fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

fn tab(rt: &mut Runtime<App>, back: bool) {
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: back,
            ..Mods::default()
        },
    });
    settle(rt, 2);
}

/// Tab until `control` holds the keyboard.
pub(super) fn tab_to(rt: &mut Runtime<App>, control: &str) {
    for _ in 0..20 {
        if focused(rt).as_deref() == Some(control) {
            return;
        }
        tab(rt, false);
    }
    panic!(
        "Tab never reached {control}; the keyboard is at {:?}",
        focused(rt)
    );
}

#[test]
fn projects_tab_reaches_the_pack_button_and_shift_tab_comes_back() {
    let calls = Calls::default();
    let mut rt = pack_window(&calls, entorhinal(|_, params| Ok(answer(CLEARED, params))));
    open_atlas(&mut rt);
    tab_to(&mut rt, PACK_BUTTON);
    tab(&mut rt, false);
    assert_ne!(focused(&rt).as_deref(), Some(PACK_BUTTON));
    tab(&mut rt, true);
    assert_eq!(
        focused(&rt).as_deref(),
        Some(PACK_BUTTON),
        "Shift+Tab comes back to the pack button"
    );
}

#[test]
fn projects_pack_change_works_from_the_keyboard_alone() {
    let calls = Calls::default();
    let mut rt = pack_window(&calls, entorhinal(|_, params| Ok(answer(CLEARED, params))));
    open_atlas(&mut rt);
    tab_to(&mut rt, PACK_BUTTON);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| rect_of(rt, DEFAULT_ROW).is_some());
    tab_to(&mut rt, DEFAULT_ROW);
    key(&mut rt, Key::Enter);
    tab_to(&mut rt, &use_default_key());
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| top_of(rt, DEFAULT_QUESTION).is_some());
    tab_to(&mut rt, &confirm_key());
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| top_of(rt, ON_DEFAULT).is_some());
    assert_eq!(sent(&calls, Op::ProjectClearPack).len(), 1);
}
