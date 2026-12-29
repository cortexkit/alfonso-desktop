//! Every key the window names is drawn by one component, `ui::key_cap`: a
//! box 18 points high that hugs its key's name with 5 points of room and a
//! 1 point border on either side, and is never narrower than it is high. In
//! the bar at the bottom `ui::bar_key` draws the same size without a border.
//! Each place checked here drew a box of its own before, with its own
//! height, padding and, in a dialog's foot, a width guessed before layout.

use alfonso_core::input::RETURN;
use rune::{ElementInfo, Runtime};

use super::{settle, window_of};
use crate::dialog::SURFACE;
use crate::state::{App, FIRST};
use crate::ui::{KEY_CAP_ID, MOD};

/// The keys in the bar at the bottom of the window.
const BAR: &str = "status-keys";

/// The size every window test here draws at.
const SIZE: (f32, f32) = (1728., 1080.);

/// What one key box measures.
#[derive(Debug)]
struct KeyBox {
    name: String,
    width: f32,
    height: f32,
    /// The width of the key's name as laid out inside the box.
    name_width: f32,
    fully_visible: bool,
}

fn inside(parent: &ElementInfo, child: &ElementInfo) -> bool {
    child
        .path
        .strip_prefix(&parent.path)
        .is_some_and(|tail| tail.starts_with('/'))
}

/// The key boxes drawn inside the element keyed `area`.
fn key_boxes(rt: &Runtime<App>, area: &str) -> Vec<KeyBox> {
    let elements = rt.elements();
    let within = elements
        .iter()
        .find(|el| !el.exiting && el.key.as_deref() == Some(area))
        .unwrap_or_else(|| panic!("{area} is not drawn"));
    elements
        .iter()
        .filter(|el| !el.exiting && el.test_id.as_deref() == Some(KEY_CAP_ID) && inside(within, el))
        .map(|cap| {
            let p = &rt.state.palette;
            // The bar's keys are only tinted, so the bar stays quiet.
            let (fill, border) = if area == BAR {
                (p.ink.alpha(0.05), None)
            } else {
                (p.raised, Some(p.control_rule))
            };
            assert_eq!((cap.fill, cap.border_color), (fill, border), "{}", cap.path);
            let name = elements
                .iter()
                .find(|el| inside(cap, el) && el.text.is_some())
                .unwrap_or_else(|| panic!("the key box {} has no name", cap.path));
            KeyBox {
                name: name.text.clone().unwrap_or_default(),
                width: cap.rect[2],
                height: cap.rect[3],
                name_width: name.rect[2],
                fully_visible: !name.text_cut
                    && cap
                        .rect
                        .iter()
                        .zip(cap.visible)
                        .all(|(at, seen)| (at - seen).abs() <= 0.5),
            }
        })
        .collect()
}

#[test]
fn longer_shortcuts_fit_the_narrow_command_list() {
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| crate::panes::commands::open(s, FIRST));
    settle(&mut rt, 4);
    let foot = [RETURN, "↑", "↓"];
    let boxes = assert_hugging(&rt, SURFACE, &foot);
    for key in foot {
        assert!(
            boxes.iter().any(|b| b.name == key && b.fully_visible),
            "{key} clipped: {boxes:?}"
        );
    }
}

/// Checks that `area` draws a key box for each of `names`, and that every
/// key box in it is 18 points high and hugs its name. Returns the boxes.
fn assert_hugging(rt: &Runtime<App>, area: &str, names: &[&str]) -> Vec<KeyBox> {
    let boxes = key_boxes(rt, area);
    for name in names {
        assert!(
            boxes.iter().any(|b| b.name == *name),
            "{area} draws no key box for {name}: {boxes:?}"
        );
    }
    for b in &boxes {
        let width = (b.name_width + 12.).max(18.);
        assert!(
            (b.width - width).abs() <= 0.5,
            "in {area}, the box of {:?} is {} wide, not {width}: {b:?}",
            b.name,
            b.width
        );
        assert!(
            (b.height - 18.).abs() < 0.01,
            "in {area}, the box of {:?} is {} high, not 18: {b:?}",
            b.name,
            b.height
        );
    }
    boxes
}

/// A window on the sample with `open` done to it, after a few frames.
fn window_with(open: impl FnOnce(&mut App)) -> Runtime<App> {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| open(s));
    settle(&mut rt, 4);
    rt
}

/// The first words at the top of the window, whole beside the shortcut
/// or, where the window buttons take that room, in the tooltip.
#[test]
fn the_command_fields_words_are_whole() {
    for size in [(980., 640.), SIZE] {
        let mut rt = window_of(size);
        rt.set_chrome_insets(rune::ChromeInsets::default());
        settle(&mut rt, 4);
        let words = "Commands, Fonsos, views";
        let field = rt
            .elements()
            .into_iter()
            .find(|element| element.text.as_deref() == Some(words))
            .expect("the field's words");
        assert!(!field.text_cut, "{size:?}: {:?}", field.rect);
        let mut chrome = rune::ChromeInsets::default();
        chrome.trailing = 138.;
        rt.set_chrome_insets(chrome);
        settle(&mut rt, 4);
        let items = rt.elements();
        let search = items
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("search"))
            .unwrap();
        let label = items
            .iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(words));
        if size == SIZE {
            assert!(!label.unwrap().text_cut);
        } else {
            assert_eq!(search.help.as_deref(), Some(words));
            assert!(label.is_none());
        }
    }
}

#[test]
fn every_key_box_is_18_points_high_and_hugs_its_name() {
    let rt = window_with(|_| {});
    let search = format!("{MOD}K");
    assert_hugging(&rt, BAR, &["Tab", "g", &search]);
    assert_hugging(&rt, "search", &[&search]);
    assert_hugging(&rt, "toggle-rail", &[&format!("{MOD}\\")]);

    // A dialog's foot, as most dialogs draw it.
    let rt = window_with(|s| crate::dialog::rename_page::open(s, FIRST));
    assert_hugging(&rt, SURFACE, &[RETURN]);

    // The command list names its rows' own keys beside its foot's.
    let rt = window_with(|s| crate::panes::commands::open(s, FIRST));
    let foot = ["↑", "↓", RETURN];
    let boxes = assert_hugging(&rt, SURFACE, &foot);
    assert!(
        boxes
            .iter()
            .any(|b| !foot.contains(&b.name.as_str()) && b.name != "Esc"),
        "no row of the command list names its key: {boxes:?}"
    );

    // An approval card's answers carry their number keys.
    let rt = window_with(|s| crate::approval_scene(s, crate::ApprovalScene::Ordinary));
    assert_hugging(&rt, SURFACE, &["1"]);
}
