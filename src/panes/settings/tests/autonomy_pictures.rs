//! The number Fonsos go by for unanswered questions on Agent Coordination's
//! Settings page, in each state with a reference picture, drawn and cropped
//! for `crates/design-check` as [`crate::screen_tests::questions_design`]
//! says: at Everywhere on the module's default, at a project following
//! Everywhere's number, and at Everywhere with a number of its own, each at
//! the window size its part of the picture was drawn at. Then, only checked
//! here and drawn to be looked at: each state at both ordinary window
//! sizes, the row's keyboard order and labels, a long exact number and a
//! mistake at the smaller size, and the row in a dark palette. The settings
//! are the synthetic Questions group the row's other tests serve, unless
//! `QUESTIONS_SETTINGS_SCHEMA` names a copy of a module's served settings
//! (a `schema.reply.json`), whose `schema` is served instead. Its file sits
//! with the Settings pane's other tests.

use crate::screen_tests::questions_design::{
    Approved, Board, Camera, assert_apart, darken, differing,
};

use super::*;

const BOARD: &str = "settings-questions";
const PICTURE: &str = "stops/Settings.png";
/// The two ordinary window sizes.
const SIZES: [(f32, f32); 2] = [(980., 640.), (1280., 800.)];

/// The settings served: the copy `QUESTIONS_SETTINGS_SCHEMA` names, or the
/// synthetic ones without their other setting, so the number's group opens
/// the page as it does in the reference picture.
fn served_schema() -> Value {
    match std::env::var_os("QUESTIONS_SETTINGS_SCHEMA") {
        Some(path) => {
            let reply: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            reply["schema"].clone()
        }
        None => {
            let mut alone = schema(served());
            alone["properties"].as_object_mut().unwrap().remove("other");
            alone
        }
    }
}

/// One reference state: its name, its scope, the read of that scope and of
/// the one above it, the window size its part was drawn at, and the part.
struct State {
    name: &'static str,
    scope: Level,
    shown: (Value, Value),
    above: (Value, Value),
    size: (f32, f32),
    approved: Approved,
}

fn states() -> [State; 3] {
    [
        State {
            name: "fresh",
            scope: Level::User,
            shown: settings(json!(0), None),
            above: settings(json!(0), None),
            size: (1420., 4800.),
            approved: Approved {
                file: PICTURE,
                rect: [0, 0, 796, 166],
            },
        },
        State {
            name: "inherited",
            scope: Level::Project("A".into()),
            shown: settings(json!(0.4), Some("user")),
            above: settings(json!(0.4), Some("user")),
            size: (1280., 800.),
            approved: Approved {
                file: PICTURE,
                rect: [21, 182, 775, 348],
            },
        },
        State {
            name: "custom",
            scope: Level::User,
            shown: settings(json!(0.372), Some("user")),
            above: settings(json!(0), None),
            size: (980., 640.),
            approved: Approved {
                file: PICTURE,
                rect: [50, 364, 746, 526],
            },
        },
    ]
}

/// The page of `state` in a window of `size`, with nothing holding the
/// keyboard, and what pictures the window.
fn drawn(state: &State, size: (f32, f32)) -> (Bench, Camera) {
    let mut bench = Bench::new(Setup {
        key: DraftKey::new(MODULE, state.scope.clone()),
        schema: served_schema(),
        watch: module_watch(MODULE, 0, false),
        generation: 0,
        shown: state.shown.clone(),
        above: state.above.clone(),
    });
    wait_for(&mut bench.rt, |rt| rect_of(rt, &value(rt, PATH)).is_some());
    bench.rt.set_viewport(size, 1.);
    settle(&mut bench.rt, 4);
    bench.rt.update(|_, tx| tx.blur());
    settle(&mut bench.rt, 3);
    (bench, Camera::new(size))
}

/// The key of the row's own box, inside its card.
fn row_of(rt: &Runtime<App>) -> String {
    fields::row_key(pane_id(&rt.state), PATH)
}

/// The key of the card the row is drawn on, which the reference picture
/// crops to: the smallest of the page's row cards round the row's box.
fn card_of(rt: &Runtime<App>) -> String {
    let [x, y, w, h] = rect_of(rt, &row_of(rt)).expect("the row is drawn");
    let cards = format!("settings-row-{}-", pane_id(&rt.state));
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|key| key.starts_with(&cards)))
        .filter(|e| {
            let [ex, ey, ew, eh] = e.rect;
            ex <= x && ey <= y && ex + ew >= x + w && ey + eh >= y + h
        })
        .min_by(|a, b| (a.rect[2] * a.rect[3]).total_cmp(&(b.rect[2] * b.rect[3])))
        .and_then(|e| e.key)
        .expect("the row sits on a card")
}

/// The row's parts, by the names the comparison gives their boxes.
fn parts(rt: &Runtime<App>) -> Vec<(&'static str, String)> {
    let pane = pane_id(&rt.state);
    let mut parts = vec![
        ("row", row_of(rt)),
        ("box", value(rt, PATH)),
        ("slider", slider(rt)),
        ("source", fields::source_key(pane, PATH)),
    ];
    for (at, id) in ["stop-0", "stop-1", "stop-2", "stop-3"]
        .into_iter()
        .enumerate()
    {
        parts.push((id, level::stop_key(&level_key(pane, PATH), at)));
    }
    if rect_of(rt, &arrow(rt)).is_some() {
        parts.push(("reset", arrow(rt)));
    }
    parts
}

/// The keys of the parts drawn inside the row.
fn keys(parts: &[(&str, String)]) -> Vec<String> {
    parts.iter().skip(1).map(|(_, key)| key.clone()).collect()
}

#[test]
#[ignore = "writes pictures for design-check; requires a headless graphics adapter"]
fn questions_design_settings_states() {
    let board = Board::new(BOARD);
    for state in states() {
        let (mut bench, mut camera) = drawn(&state, state.size);
        let rt = &mut bench.rt;
        assert_eq!(
            rect_of(rt, &arrow(rt)).is_some(),
            state.name == "custom",
            "{}: only a number of the scope's own has the arrow",
            state.name
        );
        let parts = parts(rt);
        assert_apart(rt, state.size, &row_of(rt), &keys(&parts));
        let card = card_of(rt);
        let bounds = board.write(rt, &mut camera, state.name, &card, &parts, state.approved);
        println!("settings {}: the card {card} at {bounds:?}", state.name);
        assert!(untouched(&bench), "{}: drawing stages nothing", state.name);
        assert_eq!(sent_plans(&bench), 0);
    }
}

/// Each state at both ordinary window sizes: drawn whole, its parts in
/// sight and apart, and a stop picked there staging its number, then the
/// number read chosen again staging nothing.
#[test]
#[ignore = "draws the row for design-check's pictures; requires a headless graphics adapter"]
fn questions_design_settings_states_at_both_sizes() {
    let board = Board::new(BOARD);
    for state in states() {
        for size in SIZES {
            let (mut bench, mut camera) = drawn(&state, size);
            let parts = parts(&bench.rt);
            assert_apart(&bench.rt, size, &row_of(&bench.rt), &keys(&parts));
            let name = format!("{}-{}", state.name, size.0);
            board.extra(&mut bench.rt, &mut camera, &name);
            pick(&mut bench.rt, 2);
            assert_eq!(box_text(&bench.rt).as_deref(), Some("0.9"), "{name}");
            assert_eq!(
                action_at(&bench.rt, PATH),
                Some(EditAction::Set(json!(0.9)))
            );
            match state.name {
                "fresh" => pick(&mut bench.rt, 0),
                "inherited" => pick(&mut bench.rt, 1),
                _ => {
                    let field = value(&bench.rt, PATH);
                    type_over(&mut bench.rt, &field, "0.372");
                }
            }
            assert_eq!(action_at(&bench.rt, PATH), None, "{name}");
            assert_eq!(sent_plans(&bench), 0);
        }
    }
}

/// The focused element's key.
fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

/// The row's keyboard order and labels, a long exact number that stays
/// whole and as typed, and a mistake whose warning stays in sight, at the
/// smaller size; then the box with the keyboard and with a mistake in a
/// dark palette.
#[test]
#[ignore = "draws the row for design-check's pictures; requires a headless graphics adapter"]
fn questions_design_settings_keyboard_long_number_and_dark() {
    let board = Board::new(BOARD);
    let size = SIZES[0];
    let [_, _, custom] = states();
    let (mut bench, mut camera) = drawn(&custom, size);
    let field = value(&bench.rt, PATH);
    focus(&mut bench.rt, &field);
    push(&mut bench.rt, Key::Tab);
    assert_eq!(
        focused(&bench.rt),
        Some(slider(&bench.rt)),
        "the slider follows the box"
    );
    for key in [field.clone(), slider(&bench.rt)] {
        let label = bench
            .rt
            .accessibility_tree()
            .nodes
            .iter()
            .find(|(_, node)| node.author_id() == Some(key.as_str()))
            .and_then(|(_, node)| node.label().map(str::to_owned));
        assert_eq!(label.as_deref(), Some(TITLE), "{key}");
    }

    let long = "0.1234567890123456";
    type_over(&mut bench.rt, &field, long);
    assert_eq!(box_text(&bench.rt).as_deref(), Some(long), "never rounded");
    assert_eq!(
        action_at(&bench.rt, PATH),
        Some(EditAction::Set(json!(0.1234567890123456)))
    );
    let row = row_of(&bench.rt);
    assert_apart(&bench.rt, size, &row, &keys(&parts(&bench.rt)));
    board.extra(&mut bench.rt, &mut camera, "long");

    type_over(&mut bench.rt, &field, "1.5");
    assert!(has(&bench.rt, INVALID), "the warning shows");
    let [x, y, w, h] = rect_of(&bench.rt, &row).unwrap();
    let warning = bench
        .rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(INVALID) && !e.exiting)
        .unwrap()
        .rect;
    assert!(
        warning[0] >= x
            && warning[1] >= y
            && warning[0] + warning[2] <= x + w + 0.5
            && warning[1] + warning[3] <= (y + h).min(size.1) + 0.5,
        "the warning is in sight on the row: {warning:?}"
    );
    assert_apart(&bench.rt, size, &row, &keys(&parts(&bench.rt)));
    board.extra(&mut bench.rt, &mut camera, "invalid");

    // In the dark palette: the box at rest, with the keyboard, holding a
    // mistake, and holding a mistake with the keyboard.
    bench.rt.update(|s, _| darken(s));
    type_over(&mut bench.rt, &field, "0.372");
    bench.rt.update(|_, tx| tx.blur());
    settle(&mut bench.rt, 3);
    let box_rect = rect_of(&bench.rt, &field).unwrap();
    let width = size.0 as u32;
    let plain = board.extra(&mut bench.rt, &mut camera, "dark-plain");
    // Back from the slider to the box by the keyboard, as a person reaches
    // it.
    let knob = slider(&bench.rt);
    focus(&mut bench.rt, &knob);
    press(
        &mut bench.rt,
        Key::Tab,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(focused(&bench.rt), Some(field.clone()));
    let with_keyboard = board.extra(&mut bench.rt, &mut camera, "dark-focused");
    let ring = differing(&plain, &with_keyboard, width, box_rect, 3.);
    // The ordinary Settings box marks the keyboard with its caret alone;
    // the count says how much of the picture that is.
    println!("settings dark: {ring} pixels round the box change with the keyboard");
    assert!(ring > 0, "the box shows that it has the keyboard");
    type_over(&mut bench.rt, &field, "1.5");
    bench.rt.update(|_, tx| tx.blur());
    settle(&mut bench.rt, 3);
    let invalid = board.extra(&mut bench.rt, &mut camera, "dark-invalid");
    let edge = differing(&plain, &invalid, width, box_rect, 1.);
    println!("settings dark: {edge} pixels of the box change when out of range");
    assert!(edge >= 40, "the box's warning edge shows: {edge} pixels");
    bench.rt.update(|_, tx| tx.focus(field.clone(), true));
    settle(&mut bench.rt, 3);
    let both = board.extra(&mut bench.rt, &mut camera, "dark-invalid-focused");
    let over = differing(&invalid, &both, width, box_rect, 3.);
    println!("settings dark: {over} pixels round the box change with the keyboard over a mistake");
}
