//! The Input section of Settings, Appearance: a dropdown for what each key
//! that sends from a chat's message box does while a reply runs, and one
//! for the microphone voice input records from.

use super::*;

use alfonso_core::input::{KeyChoice, SendKey};

fn appearance() -> (Runtime<App>, u64) {
    let mut rt = window_of((1400., 1300.));
    rt.update(|s, _| {
        crate::panes::settings::scene(s, crate::panes::settings::Scene::Appearance);
    });
    settle(&mut rt, 8);
    let pane = rt
        .state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::Settings)
        .expect("Settings is drawn")
        .0;
    (rt, pane)
}

fn control(pane: u64, at: usize) -> String {
    format!("settings-input-{pane}-{at}")
}

fn open(rt: &mut Runtime<App>, pane: u64, at: usize) {
    let face = rect_of(rt, &control(pane, at)).expect("the dropdown is drawn");
    click(rt, face);
    settle(rt, 2);
    assert!(
        rt.state
            .windows
            .first()
            .menu
            .as_ref()
            .is_some_and(|menu| menu.anchored_to(&control(pane, at))),
        "the menu opened from its dropdown"
    );
}

fn pick(rt: &mut Runtime<App>, row: usize) {
    let item = rect_of(rt, &format!("menu-item-{row}")).expect("the menu row is drawn");
    click(rt, item);
    settle(rt, 2);
}

#[test]
fn the_section_names_each_key_with_its_setting_and_the_microphone() {
    let (rt, _) = appearance();
    let mac = cfg!(target_os = "macos");
    assert!(top_of(&rt, "Input").is_some());
    assert!(top_of(&rt, alfonso_core::input::CAPTION).is_some());
    for (key, choice) in SendKey::ALL
        .into_iter()
        .zip(["Steer", "Queue", "Interrupt"])
    {
        assert!(top_of(&rt, key.label(mac)).is_some(), "{key:?}");
        assert!(top_of(&rt, key.about(mac)).is_some(), "{key:?}");
        assert!(
            labelled(&rt, &format!("{}, {choice}", key.label(mac))).is_some(),
            "{key:?}"
        );
    }
    assert!(labelled(&rt, "Microphone, System default").is_some());
    assert!(top_of(&rt, "Used for voice input in the message box.").is_some());
}

#[test]
fn a_key_s_menu_offers_its_choices_and_sets_the_one_picked() {
    let (mut rt, pane) = appearance();
    let mac = cfg!(target_os = "macos");
    open(&mut rt, pane, 0);
    for (row, choice) in SendKey::Return.choices().iter().enumerate() {
        assert!(rect_of(&rt, &format!("menu-item-{row}")).is_some());
        assert!(top_of(&rt, choice.about(mac)).is_some(), "{choice:?}");
    }
    pick(&mut rt, 3);
    assert_eq!(rt.state.input.plain, KeyChoice::NewLine);
    assert!(labelled(&rt, &format!("{}, New line", SendKey::Return.label(mac))).is_some());
    // ⌘Return can't start a new line: its menu has the three sending choices.
    open(&mut rt, pane, 1);
    assert!(rect_of(&rt, "menu-item-2").is_some());
    assert!(rect_of(&rt, "menu-item-3").is_none());
    pick(&mut rt, 0);
    assert_eq!(rt.state.input.command_return, KeyChoice::Steer);
}

#[test]
fn the_microphone_menu_lists_the_system_default_and_each_device() {
    let (mut rt, pane) = appearance();
    rt.update(|s, _| {
        s.microphones = || vec!["USB Microphone".into(), "Studio Display Microphone".into()];
    });
    open(&mut rt, pane, 3);
    assert!(rect_of(&rt, "menu-item-2").is_some());
    pick(&mut rt, 2);
    assert_eq!(
        rt.state.input.microphone.as_deref(),
        Some("Studio Display Microphone")
    );
    assert!(labelled(&rt, "Microphone, Studio Display Microphone").is_some());
    // Unplugged, the chosen device stays in the menu as the choice.
    rt.update(|s, _| s.microphones = Vec::new);
    open(&mut rt, pane, 3);
    assert!(rect_of(&rt, "menu-item-1").is_some());
    assert!(rect_of(&rt, "menu-item-2").is_none());
    pick(&mut rt, 0);
    assert_eq!(rt.state.input.microphone, None);
    assert!(labelled(&rt, "Microphone, System default").is_some());
}

#[test]
fn shift_tab_goes_back_through_the_dropdowns_to_the_accent() {
    let (mut rt, pane) = appearance();
    rt.update(move |_, tx| tx.focus(control(pane, 3), true));
    settle(&mut rt, 2);
    for at in [2, 1, 0] {
        press_with(&mut rt, Key::Tab, REVERSE_TAB);
        assert_eq!(keyboard_at(&rt), Some(control(pane, at)));
    }
    press_with(&mut rt, Key::Tab, REVERSE_TAB);
    if alfonso_core::panes::settings::app_icon::offered() {
        assert_eq!(keyboard_at(&rt), Some(format!("app-icon-{pane}-automatic")));
        press_with(&mut rt, Key::Tab, REVERSE_TAB);
    }
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.focused && el.label.as_deref() == Some("Ink")),
        "the accent's picked radio has the keyboard"
    );
}

#[test]
fn return_on_a_dropdown_opens_its_menu() {
    let (mut rt, pane) = appearance();
    rt.update(move |_, tx| tx.focus(control(pane, 2), true));
    settle(&mut rt, 2);
    press_key(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert!(
        rt.state
            .windows
            .first()
            .menu
            .as_ref()
            .is_some_and(|menu| menu.anchored_to(&control(pane, 2)))
    );
}
