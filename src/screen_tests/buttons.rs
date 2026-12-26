//! Shared window checks for the flat action buttons. The expected colours, type and
//! geometry are stated in the checks themselves, not taken from a second render of
//! the button.

use std::time::{Duration, Instant};

use rune::{ElementInfo, Runtime};

use crate::screen_tests::{settle, window_of};
use crate::state::App;
use crate::ui::MEDIUM;
use crate::ui::action::Weight;
use crate::ui::scale::{CONTROL_REGULAR, CONTROL_SMALL, RADIUS_CONTROL};

/// A form's or a card's answers, and a page's main command.
pub(crate) const FORM: f32 = CONTROL_REGULAR;
/// A command beside a row or a line of words.
pub(crate) const COMPACT: f32 = CONTROL_SMALL;
/// Half a second of frames: the fill under the pointer or a press eases in
/// over a few frames before it holds its colour.
pub(crate) const FEEDBACK_FRAMES: usize = 30;

/// The sample scene `name` in a window of `size`.
pub(crate) fn scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    let (_, scene) = crate::scene_table::picture_scenes()
        .iter()
        .find(|(key, _)| *key == name)
        .unwrap_or_else(|| panic!("there is no scene {name}"));
    rt.update(|s, _| scene(s));
    settle(&mut rt, 3);
    rt
}

/// Where the live button named `id` is among `elements`: `id` is its test
/// id, its spoken label, or the end of its key.
///
/// A row's button has a spoken label that goes on with the row's name, so one
/// that only begins with `id` counts where nothing else is called that.
pub(crate) fn find(elements: &[ElementInfo], id: &str) -> Option<usize> {
    let button = |e: &ElementInfo| e.role == "button" && !e.exiting;
    elements
        .iter()
        .position(|e| {
            button(e)
                && (e.test_id.as_deref() == Some(id)
                    || e.label.as_deref() == Some(id)
                    || e.key.as_deref().is_some_and(|key| key.ends_with(id)))
        })
        .or_else(|| {
            elements
                .iter()
                .position(|e| button(e) && super::offers(e, id))
        })
}

/// The button named `id`, once it is drawn; a scene's reads can take a few
/// frames to answer.
pub(crate) fn command(rt: &mut Runtime<App>, id: &str) -> ElementInfo {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let elements = rt.elements();
        if let Some(at) = find(&elements, id) {
            return elements[at].clone();
        }
        assert!(Instant::now() < deadline, "{id} was never drawn");
        rt.frame(0.01);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The words drawn inside the button named `id`.
pub(crate) fn words_of(rt: &Runtime<App>, id: &str) -> ElementInfo {
    let elements = rt.elements();
    let at = find(&elements, id).unwrap_or_else(|| panic!("{id} is not drawn"));
    elements
        .iter()
        .find(|e| e.parent == Some(at) && e.text.is_some())
        .unwrap_or_else(|| panic!("{id} draws no words"))
        .clone()
}

/// Checks that the button named `id` is the shared flat command of
/// `weight`, `height` tall: its fill, border and ink, its words whole and
/// in sight at the command type, and that hovering and then holding it
/// change only its fill. The press is let go away from it, so it acts on
/// nothing.
pub(crate) fn assert_flat(rt: &mut Runtime<App>, id: &str, weight: Weight, height: f32) {
    let p = *rt.state.palette;
    let (fill, border, ink, hover, held) = match weight {
        Weight::Primary => (
            p.main_fill,
            None,
            p.main_ink,
            Some(p.action_hover),
            Some(p.action_pressed),
        ),
        Weight::Plain => (
            p.sheet,
            Some(p.action_rule),
            p.ink,
            Some(p.sheet_2),
            Some(p.sheet_3),
        ),
        Weight::PlainDanger => (
            p.sheet,
            Some(p.action_rule),
            p.danger,
            Some(p.sheet_2),
            Some(p.sheet_3),
        ),
        Weight::Danger => (
            p.danger,
            None,
            p.sheet,
            Some(p.danger.alpha(0.9)),
            Some(p.danger),
        ),
        Weight::Preparing => (p.rule_2, None, p.ink_3, None, None),
    };
    let rest = command(rt, id);
    assert_eq!(rest.rect[3], height, "{id}: height");
    assert_eq!(rest.radius, RADIUS_CONTROL, "{id}: corners");
    assert_eq!(rest.fill, fill, "{id}: fill");
    assert_eq!(rest.border_color, border, "{id}: border");
    assert_eq!(rest.visible, rest.rect, "{id}: cut off by what holds it");
    let words = words_of(rt, id);
    assert_eq!(words.text_color, Some(ink), "{id}: ink");
    let style = words.text_style.as_ref().expect("words have a style");
    assert_eq!((style.size, style.weight), (12., MEDIUM), "{id}: type");
    assert!(!words.text_cut, "{id}: words {:?} cut short", words.text);
    let [x, y, w, h] = words.visible;
    let [bx, by, bw, bh] = rest.rect;
    assert!(
        x >= bx && y >= by && x + w <= bx + bw && y + h <= by + bh,
        "{id}: words {:?} stand outside the button {:?}",
        words.visible,
        rest.rect
    );
    if rest.disabled {
        return;
    }
    let (cx, cy) = (bx + bw / 2., by + bh / 2.);
    rt.pointer_move(cx, cy);
    settle(rt, FEEDBACK_FRAMES);
    let over = command(rt, id);
    assert_eq!(over.rect, rest.rect, "{id}: moved under the pointer");
    if let Some(hover) = hover {
        assert_eq!(over.effective_fill, Some(hover), "{id}: hover fill");
    }
    rt.pointer_down(cx, cy);
    settle(rt, FEEDBACK_FRAMES);
    let down = command(rt, id);
    assert_eq!(down.rect, rest.rect, "{id}: moved while held");
    if let Some(held) = held {
        assert_eq!(down.effective_fill, Some(held), "{id}: pressed fill");
    }
    rt.pointer_move(1., 1.);
    rt.pointer_up(1., 1.);
    settle(rt, 2);
}
