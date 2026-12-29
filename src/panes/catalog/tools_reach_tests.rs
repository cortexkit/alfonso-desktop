//! The tool area on the Catalog's side as its scenes draw it
//! (`tools_scenes`), at the two window sizes of its reference pictures:
//! each of their states, the review's sentence, long unbroken words, and
//! hundreds of tools reached through the side's own scrolling by keyboard
//! and by pointer, within the page's mounted element budget.

use alfonso_core::panes::connections::tools::write::outcome_words;
use alfonso_core::panes::connections::tools::{self as rules, StateControl};
use alfonso_core::wire::connections::tools::{Refusal, Tool};
use rune::accesskit::Action as Access;
use rune::{ElementInfo, Key, KeyEvent, Mods, Pick, Runtime};
use serde_json::Value;

use super::manage::remove_key;
use super::scenes::side_pane;
use super::side::scroll_key;
use super::tools_scenes::{MANY, SCENES};
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::state::App;

/// The reference window sizes of the tool area, in points (drawn at twice
/// as many pixels).
pub(crate) const SIZES: [(f32, f32); 2] = [(980., 640.), (1280., 800.)];

/// The most elements a page may mount: the budget
/// `screen_tests::mounted_budget` holds every page to.
const BUDGET: usize = 3_000;

// The keys the tool area draws under (`tools.rs` and `tools/actions.rs`).
// A row's keys name its tool, never its place in the list.

fn area_key(pane: u64) -> String {
    format!("catalog-{pane}-tools")
}

fn row_key(pane: u64, id: &str) -> String {
    format!("catalog-{pane}-tool-{id}")
}

fn control_key(pane: u64, id: &str, control: &str) -> String {
    format!("catalog-{pane}-tool-{id}-{control}")
}

fn draft_key(pane: u64, control: &str) -> String {
    format!("catalog-{pane}-tools-draft-{control}")
}

/// The part of the keys of the row of the tool listed at `index`, whose
/// name no other listed tool has.
fn id(rt: &Runtime<App>, index: usize) -> String {
    let s = &rt.state;
    let target = super::tools::target(s, s.windows.first_id()).expect("the scene's target");
    super::tools::tool_id(&target, &listed(rt)[index].name, 0)
}

/// The row of the tool listed at `index`.
fn row_at(rt: &Runtime<App>, pane: u64, index: usize) -> String {
    row_key(pane, &id(rt, index))
}

/// The control `control` of the row of the tool listed at `index`.
fn control_at(rt: &Runtime<App>, pane: u64, index: usize, control: &str) -> String {
    control_key(pane, &id(rt, index), control)
}

/// A window `size` points big showing the tool scene `name`, once its tool
/// area is drawn, and the window's Package pane.
pub(crate) fn scene(name: &str, size: (f32, f32)) -> (Runtime<App>, u64) {
    let show = SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no tool scene {name}"))
        .1;
    let mut rt = window_of(size);
    rt.update(|s, _| show(s));
    let pane = side_pane(&rt.state);
    let area = area_key(pane);
    wait(
        &mut rt,
        &format!("{name} at {size:?} draws its tool area"),
        |rt| rect_of(rt, &area).is_some(),
    );
    // One more frame, for rows laid out for the width the first measured.
    rt.frame(1. / 60.);
    (rt, pane)
}

/// Every tool scene's name.
pub(crate) fn names() -> impl Iterator<Item = &'static str> {
    SCENES.iter().map(|(name, _)| *name)
}

/// Scrolls the side of pane `pane` until its tool area starts at the top
/// of the side's sight, as far as the side scrolls.
pub(crate) fn tools_at_top(rt: &mut Runtime<App>, pane: u64) {
    let side = scroll_key(pane);
    let view = element(rt, &side).expect("the side scrolls");
    let [_, top, _, _] = rect_of(rt, &area_key(pane)).expect("the tool area is drawn");
    let offset = view.scrolled[1] + top - view.rect[1];
    rt.update(move |_, tx| tx.scroll_to_y(side, offset));
    settle(rt, 3);
}

fn wait(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..120 {
        if ready(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(ready(rt), "{what}");
}

fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// Whether some of the element keyed `key` is in the window's sight.
fn in_sight(rt: &Runtime<App>, key: &str) -> bool {
    element(rt, key).is_some_and(|e| e.visible[3] >= 1.)
}

/// Whether the whole of the element keyed `key` is in sight.
fn wholly_in_sight(rt: &Runtime<App>, key: &str) -> bool {
    element(rt, key).is_some_and(|e| {
        e.rect[3] > 0.
            && e.visible
                .iter()
                .zip(e.rect)
                .all(|(seen, drawn)| (seen - drawn).abs() <= 0.5)
    })
}

/// Whether words `words` are drawn anywhere in the window.
fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// Whether the control keyed `key` is drawn and can be pressed.
fn enabled(rt: &Runtime<App>, key: &str) -> bool {
    element(rt, key).is_some_and(|e| !e.disabled)
}

/// The tools the scene's window lists.
fn listed(rt: &Runtime<App>) -> Vec<Tool> {
    let s = &rt.state;
    let target = super::tools::target(s, s.windows.first_id()).expect("the scene's target");
    s.data
        .connection_tools
        .shared
        .view(&target)
        .and_then(|view| view.list())
        .expect("the scene's list")
        .tools
        .clone()
}

/// Lays the page out again and fails when it mounts more than the budget.
fn within_budget(rt: &mut Runtime<App>, what: &str) -> usize {
    rt.update(|_, _| {});
    rt.frame(0.);
    let count = rt.stats.layout_nodes;
    assert!(
        (1..=BUDGET).contains(&count),
        "{what}: the page mounts {count} elements (budget {BUDGET})"
    );
    count
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

/// What assistive technology hears of an element: its role and name, by
/// the element's key.
fn spoken(rt: &Runtime<App>) -> Vec<(String, String, String)> {
    fn walk(node: &Value, found: &mut Vec<(String, String, String)>) {
        if let Some(key) = node["key"].as_str() {
            found.push((
                key.to_owned(),
                node["role"].as_str().unwrap_or_default().to_owned(),
                node["name"].as_str().unwrap_or_default().to_owned(),
            ));
        }
        for child in node["children"].as_array().into_iter().flatten() {
            walk(child, found);
        }
    }
    let mut found = Vec::new();
    walk(&rt.accessibility_json(), &mut found);
    found
}

/// The day and the counts of the recorded change stand once, over the search
/// and the rows, and a list that never changed says nothing of it.
#[test]
fn a_plugin_whose_service_changed_its_tools_says_so_over_them() {
    let changed = |pane: u64| format!("{}-changed", area_key(pane));
    for size in SIZES {
        let (mut rt, pane) = scene("server-tools-replaced", size);
        tools_at_top(&mut rt, pane);
        assert!(shows(
            &rt,
            "Linear changed its tools on 21 December: 135 new, 81 gone."
        ));
        let said = rect_of(&rt, &changed(pane)).expect("the line is drawn");
        let row = rect_of(&rt, &row_at(&rt, pane, 0)).expect("the first tool is drawn");
        assert!(said[1] + said[3] <= row[1], "{size:?}");
        assert!(wholly_in_sight(&rt, &changed(pane)), "{size:?}");
        let (rt, pane) = scene("server-tools", size);
        assert!(rect_of(&rt, &changed(pane)).is_none(), "{size:?}");
    }
}

/// A side too narrow for a column of labels beside the titles (the
/// smaller window) puts each label under its title, lined up with it, and
/// keeps the row's switch or Review… whole at the row's end; a wide one
/// (the larger window) puts the label on the title's line.
#[test]
fn a_narrow_side_puts_each_label_under_its_title_and_keeps_its_control_whole() {
    for (size, narrow) in [(SIZES[0], true), (SIZES[1], false)] {
        let (mut rt, pane) = scene("server-tools", size);
        tools_at_top(&mut rt, pane);
        for (index, control) in [(0, "review"), (1, "turn-off")] {
            let at = format!("row {index} at {size:?}");
            let rect = |key: &str| {
                rect_of(&rt, &control_at(&rt, pane, index, key))
                    .unwrap_or_else(|| panic!("{at}: {key} is drawn"))
            };
            let (line, title, label, end) =
                (rect("line"), rect("open"), rect("label"), rect(control));
            let title_words = rt
                .elements()
                .into_iter()
                .find(|e| {
                    !e.exiting && e.text.as_deref() == Some(listed(&rt)[index].title.as_str())
                })
                .expect("the title is drawn")
                .rect;
            if narrow {
                assert!(
                    label[1] >= title[1] + title[3] - 0.5,
                    "{at}: the label stands under the title"
                );
                assert!(
                    (label[0] - title_words[0]).abs() <= 0.5,
                    "{at}: the label lines up with the title's words"
                );
            } else {
                assert!(
                    label[1] < title[1] + title[3] && title[1] < label[1] + label[3],
                    "{at}: the label stands on the title's line"
                );
                assert!(label[0] > title_words[0] + title_words[2], "{at}");
            }
            assert!(
                end[0] >= line[0] - 0.5
                    && end[0] + end[2] <= line[0] + line[2] + 0.5
                    && end[1] >= line[1] - 0.5
                    && end[1] + end[3] <= line[1] + line[3] + 0.5,
                "{at}: {control} lies whole in the row's line {line:?}: {end:?}"
            );
            assert!(
                !overlaps(label, end) && !overlaps(title, end),
                "{at}: nothing is drawn over {control}"
            );
        }
    }
}

/// Each of the five reference scenes draws the state its reference picture
/// shows, at both reference sizes.
#[test]
fn each_reference_scene_draws_its_state_at_both_sizes() {
    let changed = outcome_words(rules::write::Action::Approve, Refusal::RevisionChanged);
    for size in SIZES {
        let (rt, pane) = scene("server-tools", size);
        for words in [rules::ON, rules::DESTRUCTIVE, rules::READ_ONLY] {
            assert!(shows(&rt, words), "server-tools at {size:?} says {words}");
        }
        // The held tool offers its review and the tool on its switch on
        // their lines; the rest waits among each row's details.
        for (index, control) in [(0, "review"), (0, "open"), (1, "turn-off"), (1, "open")] {
            let control = control_at(&rt, pane, index, control);
            assert!(
                enabled(&rt, &control),
                "server-tools at {size:?}: {control}"
            );
        }

        let (rt, pane) = scene("server-review", size);
        assert!(shows(&rt, "Approve this version of Remove an item?"));
        assert!(enabled(&rt, &draft_key(pane, "approve")));
        assert!(enabled(&rt, &draft_key(pane, "cancel")));
        assert!(rect_of(&rt, &control_at(&rt, pane, 0, "review")).is_none());

        let (rt, pane) = scene("server-changed", size);
        assert!(
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.role == "status" && e.label.as_deref() == Some(changed)),
            "server-changed at {size:?} says why the approval didn't go through"
        );
        assert!(enabled(&rt, &control_at(&rt, pane, 0, "review")));

        let (rt, pane) = scene("server-label", size);
        assert!(shows(&rt, "How should this tool be treated?"));
        assert!(
            !enabled(&rt, &draft_key(pane, "save")),
            "Save waits for another label than the tool's own"
        );

        let (rt, pane) = scene("server-off", size);
        assert!(shows(&rt, rules::OFF));
        assert!(!shows(&rt, rules::HELD_UNDERNEATH));
        assert!(enabled(&rt, &control_at(&rt, pane, 0, "turn-on")));
        assert!(rect_of(&rt, &control_at(&rt, pane, 0, "review")).is_none());
    }
}

/// The review says the pictured deletion sentence on a destructive tool,
/// and the confirmation sentence on any other, in sight in the row.
#[test]
fn a_review_says_the_deletion_sentence_only_on_a_destructive_tool() {
    for size in SIZES {
        for (name, says, never) in [
            (
                "server-review",
                rules::DELETION_SENTENCE,
                rules::CONFIRM_SENTENCE,
            ),
            (
                "server-review-write",
                rules::CONFIRM_SENTENCE,
                rules::DELETION_SENTENCE,
            ),
            (
                "server-tools-long",
                rules::DELETION_SENTENCE,
                rules::CONFIRM_SENTENCE,
            ),
        ] {
            let (mut rt, pane) = scene(name, size);
            tools_at_top(&mut rt, pane);
            // Under an open row's details the review may start below the
            // side's sight: the side's own scrolling brings it in.
            let (side, whole) = (scroll_key(pane), draft_key(pane, "whole"));
            rt.update(move |_, tx| tx.scroll_into_view_in(side, whole));
            settle(&mut rt, 3);
            let review = rect_of(&rt, &draft_key(pane, "whole"))
                .unwrap_or_else(|| panic!("{name} at {size:?} has its review open"));
            let sentence = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some(says))
                .unwrap_or_else(|| panic!("{name} at {size:?} says {says:?}"));
            let [x, y, w, h] = sentence.rect;
            assert!(
                x >= review[0] - 0.5
                    && y >= review[1] - 0.5
                    && x + w <= review[0] + review[2] + 0.5
                    && y + h <= review[1] + review[3] + 0.5,
                "{name} at {size:?}: the sentence lies in the review"
            );
            assert!(
                sentence.visible[3] >= h - 0.5,
                "{name} at {size:?}: the sentence is in sight"
            );
            assert!(!shows(&rt, never), "{name} at {size:?} says {never:?}");
        }
    }
}

/// The controls the row of `tool`, open and with no draft on it, offers by
/// key, with the role and name a screen reader hears for each: its switch
/// or Review… on its line, and Change label… and a Turn off its line
/// has no switch for among its details.
fn offered(pane: u64, id: &str, tool: &Tool) -> Vec<(String, &'static str, String)> {
    let face = rules::face(tool);
    let mut controls = Vec::new();
    match face.state_control() {
        StateControl::Switch {
            on,
            pressable: true,
        } => controls.push((
            control_key(pane, id, if on { "turn-off" } else { "turn-on" }),
            "switch",
            tool.title.clone(),
        )),
        StateControl::Review => controls.push((
            control_key(pane, id, "review"),
            "button",
            rules::REVIEW.into(),
        )),
        _ => {}
    }
    if face.offer.label {
        controls.push((
            control_key(pane, id, "change-label"),
            "button",
            rules::CHANGE_LABEL.into(),
        ));
    }
    if face.turn_off_in_details() {
        controls.push((
            control_key(pane, id, "turn-off"),
            "button",
            rules::TURN_OFF.into(),
        ));
    }
    controls
}

/// Where the words of `e` are drawn, inside its padding.
fn text_box(e: &ElementInfo) -> Option<[f32; 4]> {
    let [w, h] = e.text_size?;
    e.text.as_deref().filter(|text| !text.trim().is_empty())?;
    let [left, top, _, _] = e.inset;
    Some([e.rect[0] + left, e.rect[1] + top, w, h])
}

/// Whether a press at the middle of `rect` lands on what is drawn there,
/// with nothing pressable drawn over it; or where it lands instead.
fn lands_within(rt: &Runtime<App>, [x, y, w, h]: [f32; 4]) -> Result<(), String> {
    let hit = rt
        .element_at_with(x + w / 2., y + h / 2., Pick::new().interactive(true))
        .ok_or("nothing")?;
    let [hx, hy, hw, hh] = hit.rect();
    if hx >= x - 0.5 && hy >= y - 0.5 && hx + hw <= x + w + 0.5 && hy + hh <= y + h + 0.5 {
        Ok(())
    } else {
        Err(hit.path().to_owned())
    }
}

fn overlaps([ax, ay, aw, ah]: [f32; 4], [bx, by, bw, bh]: [f32; 4]) -> bool {
    ax < bx + bw - 0.5 && bx < ax + aw - 0.5 && ay < by + bh - 0.5 && by < ay + ah - 0.5
}

/// With long unbroken words in every place the server's words go, and
/// every row open, each row's controls stay whole in the row and in sight,
/// a press at each lands on it, no words are drawn over it, and assistive
/// technology hears each row's full title and name and each control's own
/// role and name.
#[test]
fn long_unbroken_words_hide_no_control_and_keep_every_spoken_name() {
    for size in SIZES {
        let (mut rt, pane) = scene("server-tools-long", size);
        let tools = listed(&rt);
        assert_eq!(tools.len(), 4);
        let side = scroll_key(pane);
        for (index, tool) in tools.iter().enumerate() {
            let id = id(&rt, index);
            let controls = if index == 0 {
                vec![
                    (draft_key(pane, "cancel"), "button", "Cancel".to_owned()),
                    (
                        draft_key(pane, "approve"),
                        "button",
                        rules::APPROVE.to_owned(),
                    ),
                ]
            } else {
                offered(pane, &id, tool)
            };
            assert!(
                !controls.is_empty(),
                "row {index} at {size:?} offers controls"
            );
            let group = row_key(pane, &id);
            for (control, role, words) in controls {
                let (view, reach) = (side.clone(), control.clone());
                rt.update(move |_, tx| tx.scroll_into_view_in(view, reach));
                wait(
                    &mut rt,
                    &format!("{control} at {size:?} comes into sight"),
                    |rt| wholly_in_sight(rt, &control),
                );
                let at = &format!("{control} at {size:?}");
                let drawn = element(&rt, &control).unwrap();
                let row = element(&rt, &group).unwrap();
                let pane_box = rect_of(&rt, &side).unwrap();
                let [x, _, w, _] = drawn.rect;
                assert!(
                    x >= row.rect[0] - 0.5 && x + w <= row.rect[0] + row.rect[2] + 0.5,
                    "{at} lies across its row {:?}: {:?}",
                    row.rect,
                    drawn.rect
                );
                assert!(
                    x >= pane_box[0] - 0.5 && x + w <= pane_box[0] + pane_box[2] + 0.5,
                    "{at} lies outside the side {pane_box:?}: {:?}",
                    drawn.rect
                );
                if let Err(on) = lands_within(&rt, drawn.rect) {
                    panic!("{at}: a press at its middle lands on {on}");
                }
                let inside = format!("{}/", drawn.path);
                let covered: Vec<String> = rt
                    .elements()
                    .iter()
                    .filter(|e| !e.exiting && e.path != drawn.path && !e.path.starts_with(&inside))
                    .filter(|e| text_box(e).is_some_and(|words| overlaps(words, drawn.rect)))
                    .filter_map(|e| e.text.clone())
                    .collect();
                assert!(covered.is_empty(), "{at}: words drawn over it: {covered:?}");
                let heard = spoken(&rt);
                // The tool's title follows the words of its row's buttons.
                let with_title =
                    alfonso_core::spoken::about(&words, "", sentences::Language::English);
                assert!(
                    heard.iter().any(|(key, heard_role, name)| *key == control
                        && heard_role == role
                        && (*name == words
                            || name
                                .strip_prefix(&with_title)
                                .is_some_and(|t| !t.is_empty()))),
                    "{at} is heard as a {role} saying {words:?}"
                );
                let (_, role, name) = heard
                    .iter()
                    .find(|(key, _, _)| *key == group)
                    .unwrap_or_else(|| panic!("row {index} at {size:?} is heard"));
                assert_eq!(role, "group", "row {index} at {size:?}");
                let full = format!("{} ({}).", tool.title, tool.name);
                assert!(
                    name.starts_with(&full),
                    "row {index} at {size:?} is heard as {name:?}"
                );
                for words in tool.description.iter() {
                    assert!(name.contains(words.as_str()), "row {index} at {size:?}");
                }
            }
        }
    }
}

/// Moves the side of the window by the wheel, a bit at a time in the
/// direction of `down`, until `ready`; fails after `steps` moves.
fn wheel_until(
    rt: &mut Runtime<App>,
    pane: u64,
    down: bool,
    what: &str,
    ready: impl Fn(&Runtime<App>) -> bool,
) {
    let [x, y, w, h] = rect_of(rt, &scroll_key(pane)).expect("the side scrolls");
    let by = if down { -h / 3. } else { h / 3. };
    for _ in 0..2_000 {
        if ready(rt) {
            return;
        }
        rt.wheel(x + w / 2., y + h / 2., by);
        rt.frame(0.);
    }
    assert!(ready(rt), "the wheel brought {what} into sight");
}

/// Presses the control keyed `key` with the pointer. The caller has
/// brought the whole of it into sight: a click outside the side's sight
/// would land on something else.
fn press(rt: &mut Runtime<App>, key: &str) {
    assert!(wholly_in_sight(rt, key), "{key} is in sight to press");
    click(rt, rect_of(rt, key).unwrap());
    settle(rt, 2);
}

/// Wheels the open draft's Cancel into sight under the row it expanded,
/// presses it, and checks that the draft closed and that nothing asked
/// the input gate. `what` names the draft for the failure.
fn cancel(rt: &mut Runtime<App>, pane: u64, what: &str) {
    let cancel = draft_key(pane, "cancel");
    wheel_until(rt, pane, true, &format!("Cancel of {what}"), |rt| {
        wholly_in_sight(rt, &cancel)
    });
    press(rt, &cancel);
    assert!(
        rect_of(rt, &draft_key(pane, "whole")).is_none(),
        "Cancel closes {what}"
    );
    assert!(
        crate::gate::take_attempted().is_empty(),
        "opening and cancelling {what} asked the gate nothing"
    );
}

/// With hundreds of tools, the wheel over the side reaches the first, the
/// middle and the last rows, and the side's sections after the tools. A
/// review opens and an editor picks a label near the end, and Cancel closes
/// each without asking the input gate anything. The page mounts no more
/// than the budget at the top, scrolled, or with a draft open.
#[test]
fn hundreds_of_tools_reach_their_first_middle_and_last_rows_by_pointer() {
    for size in SIZES {
        let (mut rt, pane) = scene("server-tools-many", size);
        assert_eq!(listed(&rt).len(), MANY);
        within_budget(&mut rt, &format!("{size:?} at the top"));
        crate::gate::take_attempted();
        let first = control_at(&rt, pane, 0, "review");
        wheel_until(&mut rt, pane, true, "the first row's Review…", |rt| {
            wholly_in_sight(rt, &first)
        });
        press(&mut rt, &first);
        assert!(
            rect_of(&rt, &draft_key(pane, "whole")).is_some(),
            "{size:?}: the first review opens"
        );
        cancel(&mut rt, pane, &format!("the first review at {size:?}"));

        // The middle tool waits for approval: a press on its title opens
        // the row, and Change label… among its details the label editor.
        let middle = MANY / 2;
        let title = control_at(&rt, pane, middle, "open");
        wheel_until(&mut rt, pane, true, "the middle row", |rt| {
            wholly_in_sight(rt, &title)
        });
        within_budget(&mut rt, &format!("{size:?} in the middle"));
        press(&mut rt, &title);
        let label = control_at(&rt, pane, middle, "change-label");
        wheel_until(
            &mut rt,
            pane,
            true,
            "the middle row's Change label…",
            |rt| wholly_in_sight(rt, &label),
        );
        press(&mut rt, &label);
        assert!(
            shows(&rt, "How should this tool be treated?"),
            "{size:?}: the editor opens"
        );
        cancel(&mut rt, pane, &format!("the middle editor at {size:?}"));

        // The last tool waiting for approval, its review open near the end.
        let held = (0..MANY).rev().find(|at| at % 4 == 0).unwrap();
        let review = control_at(&rt, pane, held, "review");
        wheel_until(&mut rt, pane, true, "the last Review…", |rt| {
            wholly_in_sight(rt, &review)
        });
        press(&mut rt, &review);
        let approve = draft_key(pane, "approve");
        wheel_until(&mut rt, pane, true, "the last review's Approve…", |rt| {
            wholly_in_sight(rt, &approve)
        });
        assert!(enabled(&rt, &approve));
        within_budget(
            &mut rt,
            &format!("{size:?} with a review open near the end"),
        );
        cancel(&mut rt, pane, &format!("the last review at {size:?}"));

        // The last tool's label editor: another label chosen, then Cancel.
        let title = control_at(&rt, pane, MANY - 1, "open");
        wheel_until(&mut rt, pane, true, "the last row", |rt| {
            wholly_in_sight(rt, &title)
        });
        press(&mut rt, &title);
        let last = control_at(&rt, pane, MANY - 1, "change-label");
        wheel_until(&mut rt, pane, true, "the last row's Change label…", |rt| {
            wholly_in_sight(rt, &last)
        });
        press(&mut rt, &last);
        let choice = draft_key(pane, "label-destructive");
        wheel_until(&mut rt, pane, true, "the last editor's choices", |rt| {
            wholly_in_sight(rt, &choice)
        });
        press(&mut rt, &choice);
        let save = draft_key(pane, "save");
        wheel_until(&mut rt, pane, true, "the last editor's Save", |rt| {
            wholly_in_sight(rt, &save)
        });
        assert!(enabled(&rt, &save), "{size:?}: another label can be saved");
        within_budget(&mut rt, &format!("{size:?} with an editor open at the end"));
        cancel(&mut rt, pane, &format!("the last editor at {size:?}"));

        // The side's sections after the tools.
        let remove = remove_key(pane);
        wheel_until(&mut rt, pane, true, "Remove…", |rt| {
            wholly_in_sight(rt, &remove)
        });
        if let Err(on) = lands_within(&rt, rect_of(&rt, &remove).unwrap()) {
            panic!("{size:?}: a press on Remove… lands on {on}");
        }
        within_budget(&mut rt, &format!("{size:?} at the end"));

        // And back to the first row.
        let first_row = row_at(&rt, pane, 0);
        wheel_until(&mut rt, pane, false, "the first row", |rt| {
            in_sight(rt, &first_row)
        });
    }
}

/// With hundreds of tools, the side's own keys reach the last row and the
/// sections after the tools (End), the first (Home) and the middle (Down,
/// a step at a time). There the keyboard opens a row's label editor, moves
/// its choice and closes it with Escape, and near the end opens a review.
/// The page mounts no more than the budget all along.
#[test]
fn hundreds_of_tools_reach_their_first_middle_and_last_rows_by_keyboard() {
    for size in SIZES {
        let (mut rt, pane) = scene("server-tools-many", size);
        let holder = crate::holder::pane_key(pane);
        rt.update(move |_, tx| crate::ui::focus(tx, holder));
        rt.frame(0.);

        // The rows near the end are measured as they are built, so the end
        // may move once they are; End again goes to where it is now.
        let (last, remove) = (row_at(&rt, pane, MANY - 1), remove_key(pane));
        for _ in 0..10 {
            key(&mut rt, Key::End);
            settle(&mut rt, 2);
            if in_sight(&rt, &last) && wholly_in_sight(&rt, &remove) {
                break;
            }
        }
        assert!(in_sight(&rt, &last), "{size:?}: End shows the last tool");
        assert!(wholly_in_sight(&rt, &remove), "{size:?}: End shows Remove…");
        within_budget(&mut rt, &format!("{size:?} at the end"));

        let held = (0..MANY).rev().find(|at| at % 4 == 0).unwrap();
        let review = control_at(&rt, pane, held, "review");
        for _ in 0..2_000 {
            if wholly_in_sight(&rt, &review) {
                break;
            }
            key(&mut rt, Key::Up);
        }
        assert!(rt.accessibility_action(&review, Access::Focus, None));
        rt.frame(0.);
        key(&mut rt, Key::Text(" ".into()));
        settle(&mut rt, 2);
        assert!(
            rect_of(&rt, &draft_key(pane, "whole")).is_some(),
            "{size:?}: Space on Review… opens the review near the end"
        );
        within_budget(
            &mut rt,
            &format!("{size:?} with a review open near the end"),
        );
        key(&mut rt, Key::Escape);
        settle(&mut rt, 2);
        assert!(rect_of(&rt, &draft_key(pane, "whole")).is_none());

        let first = row_at(&rt, pane, 0);
        key(&mut rt, Key::Home);
        settle(&mut rt, 2);
        assert!(in_sight(&rt, &first), "{size:?}: Home shows the first tool");

        let middle = MANY / 2;
        let title = control_at(&rt, pane, middle, "open");
        for _ in 0..2_000 {
            if wholly_in_sight(&rt, &title) {
                break;
            }
            key(&mut rt, Key::Down);
        }
        assert!(
            wholly_in_sight(&rt, &title),
            "{size:?}: Down reaches the middle tool"
        );
        within_budget(&mut rt, &format!("{size:?} in the middle"));
        // Space on the title opens the row; Change label… stands among its
        // details.
        assert!(rt.accessibility_action(&title, Access::Focus, None));
        rt.frame(0.);
        key(&mut rt, Key::Text(" ".into()));
        settle(&mut rt, 2);
        let label = control_at(&rt, pane, middle, "change-label");
        for _ in 0..200 {
            if wholly_in_sight(&rt, &label) {
                break;
            }
            key(&mut rt, Key::Down);
        }
        assert!(
            wholly_in_sight(&rt, &label),
            "{size:?}: Space on the title opened the row"
        );
        assert!(rt.accessibility_action(&label, Access::Focus, None));
        rt.frame(0.);
        key(&mut rt, Key::Text(" ".into()));
        settle(&mut rt, 2);
        assert!(
            shows(&rt, "How should this tool be treated?"),
            "{size:?}: Space on Change label… opens the editor"
        );
        let picked = |rt: &Runtime<App>| {
            ["read", "write", "destructive"].into_iter().find(|choice| {
                element(rt, &draft_key(pane, &format!("label-{choice}"))).is_some_and(|e| e.focused)
            })
        };
        let before = picked(&rt);
        assert!(
            before.is_some(),
            "{size:?}: the keyboard is on the tool's own label"
        );
        key(&mut rt, Key::Up);
        settle(&mut rt, 2);
        assert_ne!(picked(&rt), before, "{size:?}: an arrow moves the choice");
        assert!(enabled(&rt, &draft_key(pane, "save")));
        within_budget(
            &mut rt,
            &format!("{size:?} with an editor open in the middle"),
        );
        key(&mut rt, Key::Escape);
        settle(&mut rt, 2);
        assert!(rect_of(&rt, &draft_key(pane, "whole")).is_none());
        assert!(
            element(&rt, &label).is_some_and(|e| e.focused),
            "{size:?}: Escape gives the keyboard back to Change label…"
        );
    }
}
