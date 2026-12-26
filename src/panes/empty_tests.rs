//! Window tests of the look a pane with nothing to show takes: its icon in
//! a grey disc, a title and a line, fitted to the pane's height, and the
//! one line a pane too short for it says instead.

use alfonso_core::panes::empty::Empty;
use alfonso_core::panes::{asks, board, cache, catalog, needs, timeline, work};
use alfonso_core::views::Component;
use rune::Runtime;

use super::{EDGE, EMPTY_DISC, EMPTY_TOP, EMPTY_TOP_LEAST, HEAD};
use crate::holder::pane_key;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::state::{App, FIRST};
use crate::views::NodeView as _;

/// The id of the window's `component` pane.
fn pane_of(rt: &Runtime<App>, component: Component) -> u64 {
    rt.state
        .view_of(FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, shown)| *shown == component)
        .expect("the pane is on the page")
        .0
}

/// The name of the Alfonso pane `pane` is about.
fn name_of(rt: &Runtime<App>, pane: u64) -> String {
    let (_, agent) = rt
        .state
        .view_of(FIRST)
        .root
        .pane_subject(pane)
        .expect("the pane's Fonso");
    rt.state.agent(agent).expect("a known Fonso").name.clone()
}

/// A window `size` points large showing `component` alone for the first
/// Alfonso on the rail, once `clear` has taken away what it would list.
fn alone(
    size: (f32, f32),
    component: Component,
    clear: impl FnOnce(&mut App) + 'static,
) -> (Runtime<App>, u64) {
    let mut rt = window_of(size);
    rt.update(move |s, _| {
        clear(s);
        crate::pane_alone(s, component);
    });
    settle(&mut rt, 4);
    let pane = pane_of(&rt, component);
    (rt, pane)
}

/// The grey disc drawn in pane `pane`, if the pane shows the look.
fn disc(rt: &Runtime<App>, pane: u64) -> Option<[f32; 4]> {
    let [x, y, w, h] = rect_of(rt, &pane_key(pane))?;
    rt.elements()
        .into_iter()
        .find(|element| {
            let [ex, ey, ew, eh] = element.rect;
            !element.exiting
                && element.fill == rt.state.palette.sheet_3
                && (ew - EMPTY_DISC).abs() < 0.5
                && (eh - EMPTY_DISC).abs() < 0.5
                && (x..x + w).contains(&ex)
                && (y..y + h).contains(&ey)
        })
        .map(|element| element.rect)
}

/// What pane `pane` shows of `empty`: the space above its disc, or none
/// for its one line. Either way, the words it shows stay inside the pane.
fn form(rt: &Runtime<App>, pane: u64, empty: &Empty) -> Option<f32> {
    let [_, top, _, high] = rect_of(rt, &pane_key(pane)).expect("the pane is drawn");
    let bottom_of = |words: &str| {
        rt.elements()
            .into_iter()
            .find(|element| !element.exiting && element.text.as_deref() == Some(words))
            .map(|element| element.rect[1] + element.rect[3])
    };
    match disc(rt, pane) {
        Some([_, y, ..]) => {
            assert!(top_of(rt, &empty.short).is_none(), "the look or the line");
            let end = bottom_of(&empty.line).expect("the look's line");
            assert!(
                end <= top + high + 0.5,
                "the look is never cut off: its line ends at {end}, the pane at {}",
                top + high
            );
            Some(y - top - EDGE - HEAD)
        }
        None => {
            assert!(top_of(rt, &empty.title).is_none(), "the line or the look");
            assert!(bottom_of(&empty.short).is_some(), "the pane says its line");
            None
        }
    }
}

/// Leaves every Alfonso's board with no lanes.
fn no_lanes(s: &mut App) {
    let agents: Vec<_> = s
        .model
        .agents
        .iter()
        .map(|agent| agent.id.clone())
        .collect();
    for agent in agents {
        s.model.boards.insert(agent, Default::default());
    }
}

#[test]
fn an_empty_board_reads_its_title_and_line_as_one_label_under_a_grey_disc() {
    let (rt, pane) = alone((900., 700.), Component::Board, no_lanes);
    let name = name_of(&rt, pane);
    let empty = board::empty_board(&[], &name).expect("an empty board");
    assert_eq!(empty.title, "No lanes yet");
    assert_eq!(
        empty.line,
        format!("Each piece of work {name} takes on shows here as a lane.")
    );
    let above = form(&rt, pane, &empty).expect("a tall board shows the look");
    assert!(
        (above - EMPTY_TOP).abs() < 0.5,
        "52 points above the disc, not {above}"
    );
    let ink = |words: &str| {
        rt.elements()
            .into_iter()
            .find(|element| element.text.as_deref() == Some(words))
            .and_then(|element| element.text_color)
    };
    assert_eq!(ink(&empty.title), Some(rt.state.palette.ink_2));
    assert_eq!(ink(&empty.line), Some(rt.state.palette.ink_3));
    // A screen reader hears the title and line once, as one label; the
    // disc and its icon say nothing.
    let spoken = empty.spoken();
    let tree = rt.accessibility_tree();
    let said = |words: &str| {
        tree.nodes
            .iter()
            .filter(|(_, node)| node.label() == Some(words) || node.value() == Some(words))
            .count()
    };
    assert_eq!(said(&spoken), 1, "the look reads as one label");
    assert_eq!(said(&empty.title), 0, "the title is said only in the label");
    assert_eq!(said(&empty.line), 0, "the line is said only in the label");
}

#[test]
fn the_look_shrinks_the_space_above_its_disc_then_gives_way_to_the_one_line() {
    let (mut rt, pane) = alone((900., 700.), Component::Board, no_lanes);
    let empty = board::empty_board(&[], &name_of(&rt, pane)).unwrap();
    let mut forms = Vec::new();
    for high in (150..=700).rev().step_by(10) {
        rt.set_viewport((900., high as f32), 1.);
        settle(&mut rt, 3);
        // Under 110 points the board turns into its strip, which counts
        // its lanes and says neither.
        let [_, _, _, pane_high] = rect_of(&rt, &pane_key(pane)).unwrap();
        if pane_high < 112. {
            break;
        }
        forms.push((high, form(&rt, pane, &empty)));
    }
    let full = |above: f32| (above - EMPTY_TOP).abs() < 0.5;
    let squeezed = |above: f32| (EMPTY_TOP_LEAST - 0.5..EMPTY_TOP - 0.5).contains(&above);
    // From the tallest window to the shortest: the whole look, then the
    // look with less space above its disc, then the one line, in that
    // order and never back.
    let stage = |form: Option<f32>| match form {
        Some(above) if full(above) => 0,
        Some(above) if squeezed(above) => 1,
        Some(above) => panic!("{above} points above the disc is outside 12 to 52"),
        None => 2,
    };
    let stages: Vec<_> = forms.iter().map(|&(_, form)| stage(form)).collect();
    assert!(
        stages.windows(2).all(|pair| pair[0] <= pair[1]),
        "{forms:?}"
    );
    for want in 0..3 {
        assert!(
            stages.contains(&want),
            "stage {want} never shown: {forms:?}"
        );
    }
}

/// The pane doesn't say that nothing waits before the asks were read, nor
/// while their read is refused.
#[test]
fn asks_not_read_yet_are_not_called_none() {
    let (mut rt, pane) = alone((900., 700.), Component::Asks, |s| {
        s.model.asks.clear();
        s.model.source = alfonso_core::model::Source::Live;
        s.model.asks_unread = Some("Reading…".into());
    });
    let says = |rt: &Runtime<App>, words: &str| {
        rt.elements()
            .iter()
            .any(|element| !element.exiting && element.text.as_deref() == Some(words))
    };
    let nothing = asks::empty_open(&name_of(&rt, pane));
    assert!(says(&rt, "Reading…"));
    assert!(!says(&rt, &nothing.title));

    let refused = "This computer didn’t let this app read the asks.";
    rt.update(move |s, _| s.model.asks_unread = Some(refused.into()));
    settle(&mut rt, 4);
    assert!(says(&rt, refused));
    assert!(!says(&rt, &nothing.title));

    rt.update(|s, _| s.model.asks_unread = None);
    settle(&mut rt, 4);
    assert!(says(&rt, &nothing.title));
}

/// In a narrow pane the sentence takes a second line and isn't cut off.
#[test]
fn why_the_asks_were_not_read_wraps_in_a_narrow_pane() {
    let refused = "This computer didn’t let this app read the asks.";
    let (rt, _) = alone((240., 500.), Component::Asks, move |s| {
        s.model.asks.clear();
        s.model.source = alfonso_core::model::Source::Live;
        s.model.asks_unread = Some(refused.into());
    });
    let elements = rt.elements();
    let line = elements
        .iter()
        .find(|element| element.text.as_deref() == Some(refused))
        .expect("the reason stands in the pane");
    let [x, _, w, h] = line.rect;
    assert!(x + w <= 240. && h > 24., "{:?}", line.rect);
}

#[test]
fn empty_asks_show_a_grey_look_on_both_lists() {
    let (mut rt, pane) = alone((900., 700.), Component::Asks, |s| {
        s.model.asks.clear();
        s.model.closed_asks.clear();
    });
    let open = asks::empty_open(&name_of(&rt, pane));
    assert_eq!(open.title, "Nothing waits on you");
    assert!(form(&rt, pane, &open).is_some(), "the open asks' look");
    // Grey like every other empty pane, though nothing waiting is good news.
    let fill = rt
        .elements()
        .into_iter()
        .find(|element| Some(element.rect) == disc(&rt, pane))
        .map(|element| element.fill);
    assert_eq!(fill, Some(rt.state.palette.sheet_3));
    let closed = rt
        .elements()
        .into_iter()
        .find(|element| !element.exiting && element.text.as_deref() == Some("Closed"))
        .expect("the switch to the closed asks")
        .rect;
    click(&mut rt, closed);
    settle(&mut rt, 3);
    let Some(alfonso_core::panes::empty::Quiet::Empty(closed)) = asks::empty_closed(None, false)
    else {
        panic!("a sample's closed asks are empty");
    };
    assert_eq!(closed.title, "No closed asks yet");
    assert!(form(&rt, pane, &closed).is_some(), "the closed asks' look");
    assert!(top_of(&rt, &open.title).is_none());
}

#[test]
fn delegated_work_looks_empty_for_all_kinds_but_says_one_line_for_one_kind() {
    let (mut rt, pane) = alone((900., 700.), Component::Work, |s| s.model.work.clear());
    let Some(alfonso_core::panes::empty::Quiet::Empty(all)) =
        work::empty_words(work::Filter::All, true, false, &name_of(&rt, pane))
    else {
        panic!("no work of any kind is empty");
    };
    assert_eq!(all.title, "No delegated work");
    assert!(form(&rt, pane, &all).is_some(), "the look for all kinds");
    let masons = rect_of(&rt, &format!("work-filter-{pane}-masons")).expect("the Masons chip");
    click(&mut rt, masons);
    settle(&mut rt, 3);
    assert!(top_of(&rt, "No delegated work of this kind.").is_some());
    assert!(
        disc(&rt, pane).is_none(),
        "a kind with nothing keeps its line"
    );
    assert!(top_of(&rt, &all.title).is_none());
}

#[test]
fn a_strip_keeps_its_one_line_while_a_tall_pane_beside_it_shows_the_look() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        let (_, focus) = super::empty_scenes::SCENES[0];
        focus(s);
    });
    settle(&mut rt, 4);
    let strip = pane_of(&rt, Component::Cache);
    let [_, _, _, high] = rect_of(&rt, &pane_key(strip)).unwrap();
    assert!(
        high < 70.,
        "Focus draws its cache as a strip, {high} points high"
    );
    let name = name_of(&rt, strip);
    let cache = cache::Subject::Sample.empty_look(&name);
    assert!(
        top_of(&rt, &cache.short).is_some(),
        "the strip says its line"
    );
    assert!(top_of(&rt, &cache.title).is_none());
    assert!(disc(&rt, strip).is_none());
    let lanes = board::empty_board(&[], &name).unwrap();
    assert!(form(&rt, pane_of(&rt, Component::Board), &lanes).is_some());
}

#[test]
fn timeline_artifacts_asks_and_catalog_show_the_look_too() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        let (_, more) = super::empty_scenes::SCENES[2];
        more(s);
    });
    settle(&mut rt, 4);
    let name = name_of(&rt, 2);
    let artifacts = |whose: &str| {
        Empty::new(
            "No artifacts yet",
            format!("Documents, pages and pictures {whose} for you show here."),
            "No artifacts yet.",
        )
    };
    let shown = [
        (2, timeline::empty_list(&[], &name).unwrap()),
        // The Alfonso's own list names it; the place's names them all.
        (3, artifacts(&format!("{name} makes"))),
        (4, needs::nothing_waits()),
        (5, artifacts("your Fonsos make")),
        (6, catalog::empty(catalog::Chip::All, "").unwrap()),
    ];
    for (pane, empty) in shown {
        assert!(form(&rt, pane, &empty).is_some(), "pane {pane}: {empty:?}");
        assert!(top_of(&rt, &empty.line).is_some(), "pane {pane}: {empty:?}");
    }
}
