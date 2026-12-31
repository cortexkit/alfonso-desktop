//! Where things stand on a project's page while there is no model to pick, and
//! on the run's page for a row that stopped, measured on the pictures drawn of
//! them.

use alfonso_core::panes::import049::run as run_rules;

use super::*;
use crate::dialog::empty_models::tests::{
    assert_asks_for_no_model, assert_level, assert_line_under, at, scene, words_at,
};

const SIZES: [(f32, f32); 2] = [(1280., 900.), (980., 689.)];

#[test]
fn a_program_without_a_model_ends_with_the_row_over_it_and_has_one_line_under_it() {
    for size in SIZES {
        let rt = scene("import049-walk-no-model", size);
        let program = labelled_at(&rt, "Harness, OpenCode 2");
        let name = at(&rt, &name_key(0));
        let change = at(&rt, &super::super::avatar::change_key(0));
        assert!((program[0] - name[0]).abs() < 0.6);
        let ends = [program, change].map(|[x, _, w, _]| x + w);
        assert!((ends[0] - ends[1]).abs() < 0.6, "{program:?} {change:?}");
        let words = "No sign-in or key here works with OpenCode 2.";
        assert_line_under(&rt, program, words, &model_key(0));
        assert_level(words_at(&rt, "Runs"), program, "Runs");
        assert_level(words_at(&rt, "Name"), name, "Name");
        assert_asks_for_no_model(&rt);
    }
}

/// Where the first element with this spoken name is, also one that takes no
/// keyboard.
fn labelled_at(rt: &Runtime<App>, label: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|element| element.label.as_deref() == Some(label) && !element.exiting)
        .unwrap_or_else(|| panic!("{label:?} is drawn"))
        .rect
}

/// While the list is read, and with models, the creature and every row stand
/// at the same height as with none.
#[test]
fn a_card_keeps_its_rows_in_place_whatever_the_list_says() {
    let mut rt = scene("import049-project", (1280., 900.));
    let places = |rt: &Runtime<App>| {
        let program = labelled_at(rt, "Harness, OpenCode 2");
        [at(rt, &name_key(0))[1], program[1]]
    };
    let with = places(&rt);
    let next = at(&rt, "import049-alfonso-1")[1];
    let listed = rt.state.data.import049.models["opencode2"].clone();
    let hold = |rt: &mut Runtime<App>, list: Listing| {
        rt.update(move |s, _| {
            s.data
                .import049
                .models
                .insert("opencode2".into(), list.clone());
        });
        settle(rt, 3);
    };
    hold(&mut rt, Listing::InFlight);
    assert_eq!(places(&rt), with);
    assert_eq!(at(&rt, "import049-alfonso-1")[1], next);
    hold(&mut rt, Listing::plain(&[]));
    assert_eq!(places(&rt), with);
    // Models that come after the line stood there move nothing back.
    let after = at(&rt, "import049-alfonso-1")[1];
    assert!(after > next);
    hold(&mut rt, listed.clone());
    assert!(rect_of(&rt, &super::no_model::key(0)).is_none());
    assert_eq!(places(&rt), with);
    assert_eq!(at(&rt, "import049-alfonso-1")[1], after);
}

/// The dashes of a row's progress, which are drawn as marks of one size.
fn dashes(rt: &Runtime<App>, row: [f32; 4]) -> usize {
    rt.elements()
        .into_iter()
        .filter(|element| {
            let [x, y, w, h] = element.rect;
            !element.exiting
                && (w, h) == (14., 6.)
                && y >= row[1]
                && y <= row[1] + row[3]
                && x >= row[0]
        })
        .count()
}

/// A row that stopped has no dashes. What it says reaches the row's end, its
/// buttons stand in a line of their own under that, and its mark, its name and
/// its headline share one line.
#[test]
fn a_stopped_row_says_why_over_its_whole_width_with_its_buttons_under_it() {
    for size in SIZES {
        for (name, row, title, headline, why) in [
            (
                "import049-persona-catalog",
                "r-hook",
                "Hook",
                "Couldn’t make the Fonso.",
                Some(run_rules::UNTRUSTED_PERSONA),
            ),
            (
                "import049-copy-stopped",
                "r-ledger",
                "Ledger",
                "Couldn’t copy its undo history.",
                None,
            ),
            (
                "import049-name-conflict",
                "r-hook",
                "Hook",
                "Another Fonso is already called Hook.",
                None,
            ),
        ] {
            let rt = scene(name, size);
            let whole = at(&rt, &row_key(row));
            assert_eq!(dashes(&rt, whole), 0, "{name}");
            let said = words_at(&rt, headline);
            let end = whole[0] + whole[2] - 12.;
            assert!((said[0] + said[2] - end).abs() < 0.6, "{name}: {said:?}");
            assert_level(words_at(&rt, title), said, name);
            let again = at(&rt, &row_button_key(row));
            let mut over = said;
            if let Some(why) = why {
                over = words_at(&rt, why);
                assert!((over[0] - said[0]).abs() < 0.6);
                assert!(over[3] < 24., "{name}: the reason takes one line");
                let catalog = at(&rt, &row_catalog_key(row));
                assert_level(catalog, again, "the two buttons");
                assert_eq!(catalog[0], said[0], "at the text's left edge");
                assert_eq!(again[0], catalog[0] + catalog[2] + 8.);
                assert!((catalog[1] - (over[1] + over[3]) - 8.).abs() < 0.6);
            } else {
                assert_eq!(again[0], said[0], "{name}: at the text's left edge");
            }
            assert!(again[1] >= over[1] + over[3] + 7.4, "{name}");
        }
    }
    // One that goes on keeps its dashes.
    let rt = scene("import049-persona-catalog", SIZES[0]);
    assert!(dashes(&rt, at(&rt, &row_key("r-ledger"))) > 0);
}
