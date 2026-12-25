use rune::Runtime;

use super::pages::{self, Bit, MODES};
use super::{BACK, GO, SCENES};
use crate::screen_tests::{rect_of, settle, window_of};
use crate::state::App;

const SIZES: [(f32, f32); 2] = [(1440., 900.), (980., 640.)];

/// The scene that draws page `mode`.
fn scene_name(mode: &str) -> String {
    match mode {
        "words" => "setup-recovery-words-entry".to_owned(),
        _ => format!("setup-recovery-{mode}"),
    }
}

fn scene(mode: &str, size: (f32, f32)) -> Runtime<App> {
    let name = scene_name(mode);
    let (_, open) = SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("there is a scene {name}"));
    let mut rt = window_of(size);
    rt.update(|s, _| open(s));
    settle(&mut rt, 4);
    rt
}

/// Every word on page `mode` that the step draws, in order.
fn page_words(mode: &str) -> Vec<&'static str> {
    let page = pages::of(mode);
    std::iter::once(page.title)
        .chain(page.bits.iter().flat_map(|bit| {
            match bit {
                Bit::Para(line) | Bit::Hint(line) | Bit::Note(line) | Bit::Field(line) => {
                    vec![*line]
                }
                Bit::Choice { label, detail, .. } => vec![*label, *detail]
                    .into_iter()
                    .filter(|w| !w.is_empty())
                    .collect(),
                Bit::File => vec![pages::FILE_NAME, pages::CHOOSE_ANOTHER_FILE],
                Bit::Words => vec![],
                Bit::Computer { name, line, remove } => {
                    let mut words = vec![*name, *line];
                    if *remove {
                        words.push(pages::REMOVE);
                    }
                    words
                }
            }
        }))
        .collect()
}

#[test]
fn every_page_has_its_scene_in_order() {
    let names: Vec<String> = MODES.iter().map(|mode| scene_name(mode)).collect();
    let scenes: Vec<&str> = SCENES.iter().map(|(name, _)| *name).collect();
    assert_eq!(scenes, names);
}

/// A scene is found by its name, so a page named like a scene the app
/// already has would draw that one instead.
#[test]
fn every_page_scene_name_is_the_only_one_of_its_name() {
    let table = crate::scene_table::picture_scenes();
    for (name, _) in SCENES {
        let count = table.iter().filter(|(other, _)| other == name).count();
        assert_eq!(count, 1, "{name} names one scene");
    }
}

#[test]
fn every_page_shows_its_words_and_buttons_inside_the_window() {
    for size in SIZES {
        for mode in MODES {
            let rt = scene(mode, size);
            let elements = rt.elements();
            let page = pages::of(mode);
            for words in page_words(mode) {
                let found = elements
                    .iter()
                    .find(|el| !el.exiting && el.text.as_deref() == Some(words))
                    .unwrap_or_else(|| panic!("{mode} at {size:?} draws {words:?}"));
                let [x, _, w, _] = found.rect;
                assert!(
                    x >= 0. && x + w <= size.0 + 0.5,
                    "{mode} at {size:?}: {words:?} stands outside the window at {:?}",
                    found.rect
                );
                // The whole page fits the larger window without scrolling.
                if size == SIZES[0] {
                    assert!(
                        found.visible[2] > 0. && found.visible[3] > 0.,
                        "{mode} at {size:?}: {words:?} is out of sight"
                    );
                }
            }
            let go = rect_of(&rt, GO).unwrap_or_else(|| panic!("{mode} has its main button"));
            assert!(
                go[0] + go[2] <= size.0 + 0.5 && go[1] + go[3] <= size.1 + 0.5,
                "{mode} at {size:?}: the main button stands outside the window"
            );
            match page.back {
                Some(_) => {
                    let back = rect_of(&rt, BACK)
                        .unwrap_or_else(|| panic!("{mode} has its second button"));
                    assert!(
                        back[0] + back[2] <= go[0],
                        "{mode} at {size:?}: the buttons overlap"
                    );
                }
                None => assert!(rect_of(&rt, BACK).is_none(), "{mode} has one button"),
            }
        }
    }
}
