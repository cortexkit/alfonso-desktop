//! The quiet marks beside a setting's control that say where its value
//! comes from, on Browser and Computer Use's page as its scenes draw it:
//! under Everywhere, and under a workspace whose values come from three
//! places. The module's default has no mark, a value set at the level
//! shown has a dot, and a value from a level above has that level's icon,
//! with the words in a tooltip and in what a screen reader says. Tags that
//! need the person's attention keep their words.

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::rows::source::Mark;

use super::nested::{eventually, shows};
use super::*;

/// A number field, set under Everywhere.
const IDLE: &str = "/browser/browser_idle_timeout_ms";
/// A choice, set under Everywhere.
const MODE: &str = "/browser/mode";
/// A choice left at the module's default.
const APPROVAL: &str = "/browser/website_approval";
/// A switch, left at the default under Everywhere and set for the
/// workspace.
const CURSOR: &str = "/computer_use/agent_cursor";
/// A choice set under Everywhere.
const APPS: &str = "/computer_use/app_use";

/// The page `open` sets up, in a window tall enough to hold every row, as
/// a person sees it: their reads are kept for the test and never answered.
fn page(open: fn(&mut App)) -> Runtime<App> {
    let mut rt = window_of((1728., 1600.));
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
    });
    rt.update(move |s, _| {
        linked(s);
        s.data.settings_browser.calls = Some(Vec::new());
        open(s);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);
    // The page's own reads may have replaced the installed settings.
    rt.update(move |s, _| open(s));
    settle(&mut rt, 4);
    let pane = pane_id(&rt.state);
    assert!(
        eventually(&mut rt, |rt| {
            [IDLE, MODE, APPROVAL, CURSOR, APPS]
                .iter()
                .all(|path| rect_of(rt, &fields::control_key(pane, path)).is_some())
        }),
        "every row's control shows"
    );
    rt
}

fn everywhere() -> Runtime<App> {
    page(|s| scenes::browser::everywhere(s, None))
}

fn workspace() -> Runtime<App> {
    page(|s| scenes::browser::workspace(s, None))
}

/// The mark the row at `path` draws beside its control, if any.
fn mark_of(rt: &Runtime<App>, pane: u64, path: &str) -> Option<Mark> {
    let slot = fields::source_key(pane, path);
    assert!(rect_of(rt, &slot).is_some(), "{path} keeps the mark's room");
    let drawn: Vec<Mark> = [Mark::Dot, Mark::Everywhere, Mark::Workspace]
        .into_iter()
        .filter(|mark| rect_of(rt, &fields::source_mark_key(&slot, *mark)).is_some())
        .collect();
    assert!(drawn.len() <= 1, "{path} draws {drawn:?}");
    drawn.first().copied()
}

/// What a screen reader says of the row titled `title`, beside its name.
fn description_of(rt: &Runtime<App>, title: &str) -> Vec<String> {
    rt.accessibility_tree()
        .nodes
        .into_iter()
        .filter(|(_, node)| node.label().is_some_and(|label| label.starts_with(title)))
        .filter_map(|(_, node)| node.description().map(str::to_owned))
        .collect()
}

fn right(rect: [f32; 4]) -> f32 {
    rect[0] + rect[2]
}

/// The control of the row at `path` as drawn, with its own frame: the
/// part of the row beside the element keyed `beside` (the mark's room or
/// the reset arrow) that holds the control's key.
fn control_beside(rt: &Runtime<App>, pane: u64, path: &str, beside: &str) -> [f32; 4] {
    let elements = rt.elements();
    let room = elements
        .iter()
        .find(|e| e.key.as_deref() == Some(beside) && !e.exiting)
        .expect("the element beside the control");
    let inner = rect_of(rt, &fields::control_key(pane, path)).expect("the control");
    let holds = |r: [f32; 4]| {
        r[0] <= inner[0] + 0.5
            && r[1] <= inner[1] + 0.5
            && right(r) >= right(inner) - 0.5
            && r[1] + r[3] >= inner[1] + inner[3] - 0.5
    };
    elements
        .iter()
        .find(|e| e.parent == room.parent && !e.exiting && holds(e.rect))
        .map(|e| e.rect)
        .expect("the control beside the mark")
}

/// The control of the row at `path`, beside its mark's room.
fn control_of(rt: &Runtime<App>, pane: u64, path: &str) -> [f32; 4] {
    control_beside(rt, pane, path, &fields::source_key(pane, path))
}

fn middle(rect: [f32; 4]) -> f32 {
    rect[1] + rect[3] / 2.
}

#[test]
fn each_row_marks_its_value_s_source_without_words() {
    let mut rt = everywhere();
    let pane = pane_id(&rt.state);
    for (path, mark) in [
        (IDLE, Some(Mark::Dot)),
        (MODE, Some(Mark::Dot)),
        (APPS, Some(Mark::Dot)),
        (APPROVAL, None),
        (CURSOR, None),
    ] {
        assert_eq!(mark_of(&rt, pane, path), mark, "Everywhere: {path}");
    }
    assert!(!shows(&rt, words::TAG_DEFAULT), "no row says Default");
    assert!(!shows(&rt, words::TAG_SET_HERE), "no row says Set here");

    rt = workspace();
    let pane = pane_id(&rt.state);
    for (path, mark) in [
        (IDLE, Some(Mark::Everywhere)),
        (MODE, Some(Mark::Everywhere)),
        (APPS, Some(Mark::Everywhere)),
        (CURSOR, Some(Mark::Dot)),
        (APPROVAL, None),
    ] {
        assert_eq!(mark_of(&rt, pane, path), mark, "workspace: {path}");
    }
    assert!(!shows(&rt, words::FROM_EVERYWHERE), "no row says From");
}

/// Marked and unmarked rows end their controls at one edge, and each mark
/// stands 8 points left of its control, centred on it.
#[test]
fn marked_and_unmarked_controls_end_at_one_edge() {
    for rt in [everywhere(), workspace()] {
        let pane = pane_id(&rt.state);
        let rows = [IDLE, MODE, APPROVAL, CURSOR, APPS];
        let edges: Vec<(&str, f32)> = rows
            .into_iter()
            .map(|path| (path, right(control_of(&rt, pane, path))))
            .collect();
        let (_, first) = edges[0];
        for (path, edge) in &edges {
            assert!(
                (edge - first).abs() <= 0.5,
                "{path} ends at {edge}: {edges:?}"
            );
        }
        for path in rows {
            let slot = rect_of(&rt, &fields::source_key(pane, path)).unwrap();
            let control = control_of(&rt, pane, path);
            assert!(
                (control[0] - right(slot) - 8.).abs() <= 0.5,
                "{path}: mark {slot:?}, control {control:?}"
            );
            assert!(
                (middle(control) - middle(slot)).abs() <= 0.5,
                "{path}: mark {slot:?}, control {control:?}"
            );
        }
    }
}

/// The keyboard reaching a marked row's control shows the mark's words at
/// once, against the mark.
#[test]
fn keyboard_focus_on_a_marked_row_shows_its_words() {
    for (rt, said) in [
        (everywhere(), words::SET_EVERYWHERE),
        (workspace(), words::FROM_EVERYWHERE),
    ] {
        let mut rt = rt;
        // The pointer's own tooltip waits far longer than this test runs.
        rt.help_delay = 60.;
        let pane = pane_id(&rt.state);
        let before = fields::control_key(pane, CURSOR);
        rt.update(move |_, tx| crate::ui::focus(tx, before));
        settle(&mut rt, 2);
        assert_eq!(rt.help_tooltip().map(|(words, _)| words), None);
        tab_to(&mut rt, &fields::control_key(pane, APPS));
        settle(&mut rt, 2);
        let (words, tip) = rt.help_tooltip().expect("the row's words show");
        assert_eq!(words, said);
        let slot = rect_of(&rt, &fields::source_key(pane, APPS)).unwrap();
        let across = slot[0] + slot[2] / 2.;
        assert!(
            tip[0] <= across && across <= right(tip),
            "the words {tip:?} stand under the mark {slot:?}"
        );
    }
}

/// Focus a press put on a marked row's control doesn't force the words
/// open: they wait for the pointer to rest, as any tooltip does.
#[test]
fn pointer_focus_on_a_marked_row_does_not_force_its_words() {
    let mut rt = everywhere();
    rt.help_delay = 60.;
    let pane = pane_id(&rt.state);
    let field = fields::control_key(pane, IDLE);
    let at = rect_of(&rt, &field).unwrap();
    click(&mut rt, at);
    settle(&mut rt, 4);
    assert!(focused(&rt, &field), "the press focused the number");
    assert!(
        rt.state.panes.settings.source_focus.is_some(),
        "the row knows its control holds focus"
    );
    assert_eq!(rt.help_tooltip().map(|(words, _)| words), None);
}

/// Every row says where its value comes from to a screen reader, the
/// module's default included.
#[test]
fn every_row_says_its_source_aloud() {
    let rt = everywhere();
    for (title, said_as) in [
        ("Close an unused browser after", words::SET_EVERYWHERE),
        ("Fonso browser", words::SET_EVERYWHERE),
        ("How the agent uses apps", words::SET_EVERYWHERE),
        ("Website approval", words::TAG_DEFAULT),
        ("Show the agent", words::TAG_DEFAULT),
    ] {
        let said = description_of(&rt, title);
        assert!(
            said.iter().any(|d| d == said_as),
            "Everywhere: {title}: {said:?}"
        );
    }
    let rt = workspace();
    for (title, said_as) in [
        ("Close an unused browser after", words::FROM_EVERYWHERE),
        ("How the agent uses apps", words::FROM_EVERYWHERE),
        ("Show the agent", words::SET_FOR_WORKSPACE),
        ("Website approval", words::TAG_DEFAULT),
    ] {
        let said = description_of(&rt, title);
        assert!(
            said.iter().any(|d| d == said_as),
            "workspace: {title}: {said:?}"
        );
    }
}

/// Rows whose tag keeps its words keep the mark's room too, empty, so every
/// reset arrow stands as far from its control whether its row shows words
/// or a mark.
#[test]
fn arrows_stand_as_far_from_their_controls_on_rows_with_words_and_marks() {
    let rt = page(scenes::browser::attention);
    let pane = pane_id(&rt.state);
    let key = DraftKey::new(alfonso_core::panes::settings::browser::MODULE, Level::User);
    let gaps: Vec<(&str, f32)> = [IDLE, APPROVAL, MODE, APPS]
        .into_iter()
        .map(|path| {
            let arrow = fields::ResetTarget {
                key: key.clone(),
                pane,
                path: path.into(),
            }
            .anchor();
            let at = rect_of(&rt, &arrow).expect("a reset arrow");
            let control = control_beside(&rt, pane, path, &arrow);
            (path, control[0] - right(at))
        })
        .collect();
    let (_, first) = gaps[0];
    for (path, gap) in &gaps {
        assert!(
            (gap - first).abs() <= 0.5,
            "{path}'s arrow stands {gap} from its control: {gaps:?}"
        );
    }
}

/// A change not yet approved, and a number out of its range, keep their
/// words beside the control, with no mark in its room.
#[test]
fn edited_and_out_of_range_keep_their_words() {
    let rt = page(scenes::browser::attention);
    let pane = pane_id(&rt.state);
    assert!(shows(&rt, words::TAG_EDITED));
    assert!(shows(&rt, words::TAG_OUT_OF_RANGE));
    assert_eq!(mark_of(&rt, pane, APPROVAL), None);
    assert_eq!(mark_of(&rt, pane, IDLE), None);
    // The rows around them keep their quiet marks.
    assert_eq!(mark_of(&rt, pane, MODE), Some(Mark::Dot));
}
