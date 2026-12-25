//! How the open rail shows who reports to whom: a report indented under the
//! Alfonso it reports to, and one whose supervisor stands elsewhere naming
//! it under its own name.

use alfonso_core::panes::rail::Sort;
use rune::{Key, Runtime};

use super::{RAIL_STEP, click, press_with, rect_of, settle, window_of};
use crate::state::App;

/// The sample fleet with Stella, Abel, Milo and Celia in one project, Abel and Milo
/// hired under Stella there, and Conrad under Clio in another project, with the
/// rail ordered by project. Each project takes a heading, so the window is tall
/// enough for every row to be in sight.
fn window() -> Runtime<App> {
    let mut rt = window_of((1400., 1500.));
    rt.update(|s, _| {
        crate::rail_scenes::reports(s);
        s.windows.first_mut().rail_list.sort = Sort::Project;
    });
    settle(&mut rt, 3);
    rt
}

fn row(rt: &Runtime<App>, id: &str) -> [f32; 4] {
    rect_of(rt, &format!("rail-{id}")).unwrap_or_else(|| panic!("{id}'s rail row"))
}

fn spoken(rt: &Runtime<App>, id: &str) -> Option<String> {
    let key = format!("rail-{id}");
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key.as_str()) && !element.exiting)
        .and_then(|element| element.label)
}

/// Whether the words `words` are drawn inside `rect`.
fn drawn_in(rt: &Runtime<App>, words: &str, [x, y, w, h]: [f32; 4]) -> bool {
    rt.elements().into_iter().any(|element| {
        let [ex, ey, ..] = element.rect;
        element.text.as_deref() == Some(words)
            && !element.exiting
            && (x..x + w).contains(&ex)
            && (y..y + h).contains(&ey)
    })
}

#[test]
fn a_report_stands_under_its_supervisor_and_the_keys_follow_the_rows() {
    let mut rt = window();
    let (subc, motor, aft) = (row(&rt, "Stella"), row(&rt, "Milo"), row(&rt, "Abel"));
    assert_eq!(motor[0] - subc[0], 30., "indented by the line's column");
    assert_eq!(aft[0], motor[0]);
    assert!(
        subc[1] < aft[1] && aft[1] < motor[1],
        "the reports follow their supervisor in name order"
    );
    assert_eq!(
        spoken(&rt, "Milo").as_deref(),
        Some("Milo, reports to Stella")
    );
    assert!(
        !drawn_in(&rt, "Stella", motor),
        "a row drawn under its supervisor doesn't name it"
    );
    let cktui = row(&rt, "Conrad");
    assert_eq!(
        cktui[0], subc[0],
        "a supervisor elsewhere leaves it in place"
    );
    assert!(drawn_in(&rt, "Clio", cktui), "and it names that supervisor");
    assert_eq!(
        spoken(&rt, "Conrad").as_deref(),
        Some("Conrad, reports to Clio")
    );

    click(&mut rt, subc);
    settle(&mut rt, 2);
    assert_eq!(*rt.state.windows.first().focus, "Stella");
    press_with(&mut rt, Key::Down, RAIL_STEP);
    assert_eq!(
        *rt.state.windows.first().focus,
        "Abel",
        "the next row down, its first report"
    );
    settle(&mut rt, 2);
    let bar = |rt: &Runtime<App>, id: &str| rect_of(rt, &format!("rail-bar-{id}")).unwrap()[0];
    assert_eq!(
        bar(&rt, "Abel"),
        bar(&rt, "Stella"),
        "an indented row's bar stays at the rail's edge"
    );
}
