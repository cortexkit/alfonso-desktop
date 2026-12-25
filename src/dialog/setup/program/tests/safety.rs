//! The safety question of a `ck` that says what each level means, played
//! from a stream made up for these tests and the pictures.

use rune::accesskit::{Role, Toggled};

use super::*;
use crate::dialog::setup::safety::FOLD;
use crate::dialog::setup::scenes::made_up::{self, Levels};

fn open(levels: Levels, size: (f32, f32)) -> Runtime<App> {
    let mut rt = crate::app_with_state(size, (720., 480.), state)
        .headless_runtime(size, Env::new(false, 1.));
    rt.update(|s, _| {
        *s.data.stack_hint = Here::NotSetUp;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.setup_recording = Some(Recording::Stream {
            stdout: made_up::safety(levels),
            lines: usize::MAX,
            exit: None,
        });
    });
    settle(&mut rt, 3);
    press(&mut rt, Key::Enter, Mods::default());
    assert!(shows(&rt, "Safety level"));
    rt
}

fn key(at: usize) -> String {
    format!("setup-choice-{at}")
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .iter()
        .find(|el| el.focused)
        .and_then(|el| el.key.clone())
}

#[test]
fn up_and_down_move_the_level_and_what_stands_under_it() {
    let mut rt = open(Levels::Few, SIZE);
    assert!(shows(&rt, "WITH BALANCED"));
    assert!(shows(
        &rt,
        "At Balanced, a Fonso asks before it records your voice."
    ));
    press(&mut rt, Key::Down, Mods::default());
    assert!(shows(&rt, "WITH CAREFUL") && !shows(&rt, "WITH BALANCED"));
    assert!(shows(&rt, "At Careful, a Fonso asks"));
    press(&mut rt, Key::Up, Mods::default());
    press(&mut rt, Key::Up, Mods::default());
    assert!(shows(&rt, "WITH OPEN") && shows(&rt, "At Open, a Fonso asks"));
    // Return answers with the level the page shows.
    press(&mut rt, Key::Enter, Mods::default());
    let mut lines = Vec::new();
    rt.update(|s, _| lines = s.setup_run.take_inputs());
    let sent: serde_json::Value = serde_json::from_slice(lines[0].as_bytes()).unwrap();
    assert_eq!((lines.len(), &sent["choice"]), (1, &0.into()));
}

#[test]
fn every_setting_stands_behind_a_fold_the_keyboard_opens() {
    let mut rt = open(Levels::Few, SIZE);
    assert!(shows(&rt, "Show every setting") && !shows(&rt, "record_voice"));
    // Tab stops once on the levels, on the chosen one, then on the fold.
    press(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt), Some(key(1)));
    press(&mut rt, Key::Tab, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some(FOLD));
    press(&mut rt, Key::Enter, Mods::default());
    assert!(shows(&rt, "record_voice = \"prompt\""));
    press(&mut rt, Key::Enter, Mods::default());
    assert!(!shows(&rt, "record_voice"));
}

#[test]
fn a_screen_reader_hears_one_group_with_the_chosen_level_its_sentences_and_marks() {
    let rt = open(Levels::Closest, SIZE);
    let tree = rt.accessibility_tree();
    let group = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::RadioGroup)
        .expect("the levels are a group");
    assert_eq!(group.1.label(), Some("Safety level"));
    let levels: Vec<_> = tree
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::RadioButton)
        .collect();
    assert_eq!(levels.len(), 4);
    let chosen: Vec<_> = levels
        .iter()
        .filter(|(_, node)| node.toggled() == Some(Toggled::True))
        .collect();
    assert_eq!(chosen.len(), 1);
    let said = chosen[0].1.label().unwrap();
    for words in [
        "Balanced",
        "ask before anything that is hard to undo.",
        "before anything leaves this computer.",
        "Recommended · Closest to yours",
    ] {
        assert!(said.contains(words), "{said:?} leaves out {words:?}");
    }
}

#[test]
fn a_long_list_scrolls_by_key_while_the_buttons_stay_in_sight() {
    let mut rt = open(Levels::Long, (980., 640.));
    let button = rect_of(&rt, "setup-continue").expect("the button is there");
    assert!(button[1] + button[3] <= 640.);
    assert!(!shows(&rt, "Module 9"));
    for _ in 0..12 {
        press(&mut rt, Key::PageDown, Mods::default());
    }
    settle(&mut rt, 30);
    assert!(shows(&rt, "Module 9") && shows(&rt, "Show every setting"));
    assert_eq!(rect_of(&rt, "setup-continue"), Some(button));
}
