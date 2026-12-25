//! In a narrow chat that shows everything, a call's name keeps more room than
//! anything else in its row.

use rune::Runtime;

use super::{rect_of, settle, window_of};
use crate::state::App;

/// The sample's two calls on the Focus page, by their rows and names.
const CALLS: [(&str, &str); 2] = [
    ("row-c18", "Answered the worker"),
    ("row-c19", "Run the order check on three tills"),
];

/// The texts drawn inside the row `key`, each with its width.
fn texts(rt: &Runtime<App>, key: &str) -> Vec<(String, f32)> {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter(|element| {
            let [left, top, wide, high] = element.rect;
            left >= x && left + wide <= x + w && top >= y && top + high <= y + h
        })
        .filter_map(|element| Some((element.text?, element.rect[2])))
        .collect()
}

#[test]
fn a_narrow_calls_name_keeps_the_most_room() {
    for size in [(980., 640.), (1100., 760.), (1280., 820.)] {
        let mut rt = window_of(size);
        settle(&mut rt, 6);
        for (key, name) in CALLS {
            let texts = texts(&rt, key);
            let width = |words: &str| {
                let found = texts.iter().find(|(text, _)| text == words);
                found.map(|(_, width)| *width)
            };
            let named = width(name).unwrap_or_else(|| panic!("{size:?}: {texts:?}"));
            assert!(named > 60., "{size:?}: {name:?} is {named} wide");
            for (text, width) in &texts {
                assert!(
                    text == name || *width < named,
                    "{size:?}: {text:?} is {width} wide, {name:?} {named}"
                );
            }
        }
        // The time stands beside the name only where there is room for both.
        let timed = texts(&rt, "row-c18")
            .iter()
            .any(|(text, _)| text == "41 ms");
        assert_eq!(timed, size.0 >= 1280., "{size:?}");
    }
}
