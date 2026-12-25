//! The Workspace heads section of a workspace's page: the heads as a tree,
//! each with Open, then "Hire a workspace head…", by keyboard as by pointer,
//! and the heads whose details the page reads for their personas.

use alfonso_core::gate::Gate;

use super::keys::{focused, tab_to};
use super::*;

fn heads_window() -> Runtime<App> {
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| {
        super::super::heads_scenes::heads(s, false);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    until(&mut rt, |rt| rect_of(rt, "projects-heads").is_some());
    crate::gate::take_authorized();
    rt
}

fn shown(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

#[test]
fn a_workspace_page_lists_its_heads_under_the_heads_they_report_to() {
    let rt = heads_window();
    for words in [
        "WORKSPACE HEADS",
        alfonso_core::panes::heads::ABOUT,
        "Alfonso · Built in · reports to you",
        "Engineering lead · @cortexkit/engineering-lead 1.2.0",
        "Head of bakery-orders",
        "Head of phrasebook",
        "Marketing lead",
        alfonso_core::panes::heads::HIRE,
    ] {
        assert!(shown(&rt, words), "{words} is shown");
    }
    assert!(
        rect_of(&rt, "projects-fact:cto").is_none(),
        "the section takes the single Workspace head row's place"
    );
    // Top to bottom: Juno, then Ada under Juno with the two project heads
    // under her, then Mira under Juno, then Leo.
    let order: Vec<f32> = ["Theodore", "Colin", "Clio", "Mae", "Conrad", "Alma"]
        .iter()
        .map(|id| {
            rect_of(&rt, &format!("projects-head:{id}")).unwrap_or_else(|| panic!("{id} is listed"))
                [1]
        })
        .collect();
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    // The page reads the details of its workspace heads, for their personas.
    let mut named = crate::panes::projects::heads_in_sight(&rt.state, crate::state::FIRST);
    named.sort();
    assert_eq!(named, ["Alma", "Colin", "Conrad", "Theodore"]);
}

#[test]
fn tab_reaches_each_heads_open_then_hire_and_return_presses_them() {
    let mut rt = heads_window();
    tab_to(&mut rt, &Action::Agent("Theodore".into()).id());
    let mut reached = vec![focused(&rt).unwrap()];
    for _ in 0..6 {
        key(&mut rt, Key::Tab);
        settle(&mut rt, 2);
        reached.extend(focused(&rt));
    }
    let open = |id: &str| Action::Agent(id.into()).id();
    assert_eq!(
        reached,
        [
            open("Theodore"),
            open("Colin"),
            open("Clio"),
            open("Mae"),
            open("Conrad"),
            open("Alma"),
            Action::HireCto("ck".into()).id(),
        ]
    );
    // Return on "Hire a workspace head…" opens its form.
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(crate::dialog::Dialog::Hire(_))
        )
    });

    // Return on a head's Open shows its page.
    let mut rt = heads_window();
    tab_to(&mut rt, &open("Colin"));
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        rt.state.windows.first().focus.as_str() == "Colin"
    });
}
