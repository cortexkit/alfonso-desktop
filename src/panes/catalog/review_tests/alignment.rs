//! The update review lines up: over every picture of a plugin update whose
//! connected Google Workspace row offers its saved accounts, at both
//! reference widths, every label-and-value row starts its value at one x,
//! every card's words start at one x, every one-line row is as tall as
//! every other, and each saved account is a radio button that says whether
//! it is picked.

use rune::Runtime;
use rune::accesskit::{Role, Toggled};

use crate::screen_tests::{settle, window_of};
use crate::state::App;

/// The pictures of the update review this test measures, with the saved
/// accounts each lists and whether each is picked; `added` lists none.
const SCENES: [(&str, &[(&str, bool)]); 6] = [
    (
        "catalog-plugin-rescope-two",
        &[("ada@example.com", false), ("ada@work.example", false)],
    ),
    (
        "catalog-plugin-rescope-picked",
        &[("ada@example.com", false), ("ada@work.example", true)],
    ),
    ("catalog-plugin-rescope-one", &[("ada@example.com", false)]),
    (
        "catalog-plugin-rescope-changed",
        &[("ada@example.com", false), ("ada@new-work.example", false)],
    ),
    ("catalog-plugin-rescope-long", &[("ada@example.com", false)]),
    ("catalog-plugin-rescope-added", &[]),
];

const SIZES: [(f32, f32); 2] = [(1280., 800.), (980., 640.)];

/// How far two edges may differ and still count as one.
const SAME: f32 = 0.5;

fn drawn(name: &str, size: (f32, f32)) -> Runtime<App> {
    let (_, scene) = crate::scene_table::picture_scenes()
        .iter()
        .find(|(key, _)| *key == name)
        .unwrap_or_else(|| panic!("there is no scene {name}"));
    let mut rt = window_of(size);
    rt.update(|s, _| scene(s));
    settle(&mut rt, 3);
    rt
}

/// The boxes of every element the review drew with test id `id`.
fn boxes(rt: &Runtime<App>, id: &str) -> Vec<[f32; 4]> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.test_id.as_deref() == Some(id))
        .map(|e| e.rect)
        .collect()
}

/// Every left edge in `edges` is the first one's, within [`SAME`].
fn one_edge(edges: &[f32], what: &str, case: &str) {
    let first = edges
        .first()
        .copied()
        .unwrap_or_else(|| panic!("{case}: no {what}"));
    for edge in edges {
        assert!(
            (edge - first).abs() <= SAME,
            "{case}: {what} start at {edges:?}, not at one x"
        );
    }
}

#[test]
fn the_update_review_lines_up_its_values_cards_and_rows() {
    use super::super::review::{ROW_TEST, VALUE_TEST};
    use crate::panes::ask_dialog::approval_view::CONTENT_TEST;

    for (name, accounts) in SCENES {
        for size in SIZES {
            let case = format!("{name} at {}", size.0);
            let rt = drawn(name, size);

            let values: Vec<f32> = boxes(&rt, VALUE_TEST).iter().map(|b| b[0]).collect();
            one_edge(&values, "values", &case);

            let rows = boxes(&rt, ROW_TEST);
            let mut edges: Vec<f32> = rows.iter().map(|b| b[0]).collect();
            edges.extend(boxes(&rt, CONTENT_TEST).iter().map(|b| b[0]));
            one_edge(&edges, "card contents", &case);

            // A one-line row is as tall as the shortest; any other row holds
            // more than one line, so it is taller by at least a line.
            let lowest = rows.iter().map(|b| b[3]).fold(f32::INFINITY, f32::min);
            for row in &rows {
                let height = row[3];
                assert!(
                    (height - lowest).abs() <= SAME || height >= lowest + 12.,
                    "{case}: a one-line row is {height} tall beside one {lowest} tall"
                );
            }

            let radios: Vec<(String, Option<Toggled>)> = rt
                .accessibility_tree()
                .nodes
                .into_iter()
                .filter(|(_, node)| node.role() == Role::RadioButton)
                .filter_map(|(_, node)| Some((node.label()?.to_owned(), node.toggled())))
                .filter(|(label, _)| label.contains('@'))
                .collect();
            for (account, picked) in accounts {
                let state = radios
                    .iter()
                    .find(|(label, _)| label.starts_with(account))
                    .unwrap_or_else(|| panic!("{case}: {account} is no radio in {radios:?}"))
                    .1;
                let want = if *picked {
                    Toggled::True
                } else {
                    Toggled::False
                };
                assert_eq!(state, Some(want), "{case}: {account}");
            }
            if accounts.is_empty() {
                assert!(radios.is_empty(), "{case}: {radios:?}");
            }
        }
    }
}

/// The value column holds the widest label the review shows beside a
/// value, with its icon where it has one, and room after it, so no label
/// wraps or runs into its value.
#[test]
fn the_value_column_holds_the_widest_label() {
    use alfonso_core::panes::catalog::review::present::{self, RowChange};
    use rune::TextStyle;

    use crate::ui::SEMIBOLD;
    use crate::ui::scale::{BODY, PACKAGE_ICON, REVIEW_VALUE_COLUMN, S6, S8, TEXT};

    let width = |label: &str, style: TextStyle| rune::text::measure(label, &[], style, None).0;
    let strong = TextStyle {
        weight: SEMIBOLD,
        ..BODY
    };
    let mut widest: Vec<(f32, &str)> = [
        present::CAN_READ,
        present::CAN_CHANGE,
        present::ADDRESS,
        present::BEFORE,
        present::AFTER,
        present::READ_TOOLS,
        present::WRITE_TOOLS,
        present::TOOLS,
        present::INCLUDED_SKILLS,
        present::SIGN_IN,
        present::REMOVED_SIGN_IN,
        present::NEW_SIGN_IN,
        present::SIGN_IN_BEFORE,
        present::SIGN_IN_AFTER,
    ]
    .into_iter()
    .map(|label| (PACKAGE_ICON + S6 + width(label, BODY), label))
    .collect();
    widest.push((width(present::FONSO_ACCESS, strong), present::FONSO_ACCESS));
    for change in [RowChange::New, RowChange::Changed] {
        widest.push((width(change.words(), strong), change.words()));
    }
    for change in [RowChange::Removed, RowChange::Kept] {
        widest.push((width(change.words(), TEXT), change.words()));
    }
    let (most, label) = widest.into_iter().fold(
        (0., ""),
        |kept, one| if one.0 > kept.0 { one } else { kept },
    );
    println!("widest label: {label}, {most} pt with its icon");
    assert!(
        most + S8 <= REVIEW_VALUE_COLUMN,
        "{label} needs {most} pt and the room after it; the column is {REVIEW_VALUE_COLUMN}"
    );
}
