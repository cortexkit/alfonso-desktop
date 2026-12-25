//! The commands in Install MCP server…'s body, in the Ask dialog's flat
//! button style: Open file… and the other commands of the first page at the
//! row height, Check again on its own line at the form height. Each wears the
//! shared face and its hover and pressed fills, stays whole in sight at
//! the three window sizes the app is checked at, and Check again, pressed,
//! reads the list once and then waits dimmed, unchanged under the pointer,
//! until the read answers.

use super::*;
use crate::screen_tests::buttons::{
    COMPACT, FEEDBACK_FRAMES, FORM, assert_flat, command, scene, words_of,
};
use crate::ui::action::Weight;

/// The window sizes every command must stay whole and in sight at.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

/// Scrolls the control keyed `key` into sight in whatever scrolls it.
fn reveal(rt: &mut Runtime<App>, key: &'static str) {
    rt.update(move |_, tx| tx.scroll_into_view(key));
    settle(rt);
}

#[test]
fn the_body_s_commands_wear_the_shared_face_at_their_heights() {
    let mut rt = scene("add-server-http", (1280., 800.));
    assert_flat(&mut rt, keys::OPEN_FILE, Weight::Plain, COMPACT);
    let mut rt = scene("add-server-stdio-filled", (1280., 800.));
    for key in [
        keys::ADD_ARGUMENT,
        keys::CHOOSE_FOLDER,
        keys::ADD_VARIABLE,
        keys::CHANGE_SANDBOX,
    ] {
        reveal(&mut rt, key);
        assert_flat(&mut rt, key, Weight::Plain, COMPACT);
    }
}

#[test]
fn the_body_s_commands_stay_whole_in_sight_at_each_window_size() {
    for size in SIZES {
        for (name, key, height) in [
            ("add-server-http", keys::OPEN_FILE, COMPACT),
            ("add-server-stdio", keys::ADD_ARGUMENT, COMPACT),
            ("add-server-stdio-filled", keys::CHOOSE_FOLDER, COMPACT),
            ("add-server-stdio-filled", keys::CHANGE_SANDBOX, COMPACT),
        ] {
            let mut rt = scene(name, size);
            reveal(&mut rt, key);
            let button = command(&mut rt, key);
            assert_eq!(button.rect[3], height, "{name} {size:?}: {key}'s height");
            assert_eq!(
                button.visible, button.rect,
                "{name} {size:?}: {key} isn't whole in sight"
            );
            let words = words_of(&rt, key);
            let [wx, _, ww, _] = words.visible;
            let [bx, _, bw, _] = button.rect;
            assert!(
                wx >= bx && wx + ww <= bx + bw && !words.text_cut,
                "{name} {size:?}: {key}'s words {:?} aren't whole inside it {:?}",
                words.visible,
                button.rect
            );
        }
    }
}

#[test]
fn check_again_reads_once_and_then_waits_dimmed_and_unchanged_under_the_pointer() {
    let mut rt = window();
    review(&mut rt, By::Pointer, URL, Way::None, &[]);
    press(&mut rt, keys::ADD);
    answer(&mut rt, "connections.add_mcp", lost());
    answer(&mut rt, "connections.overview", lost());
    assert!(shows(&rt, words::UNKNOWN));
    assert_eq!(count("connections.overview"), 1);
    reveal(&mut rt, keys::CHECK_ADD);
    assert_flat(&mut rt, keys::CHECK_ADD, Weight::Plain, FORM);
    assert_eq!(count("connections.overview"), 1, "a press let go away acts");
    // A click reads the list once more.
    press(&mut rt, keys::CHECK_ADD);
    assert_eq!(count("connections.overview"), 2, "Check again reads once");
    let waiting = command(&mut rt, keys::CHECK_ADD);
    assert!(
        waiting.disabled && !waiting.focusable,
        "Check again can be pressed while it checks"
    );
    assert_eq!(waiting.rect[3], FORM);
    assert_eq!(waiting.opacity, 0.55, "a waiting plain command is dimmed");
    let [x, y, w, h] = waiting.rect;
    let (cx, cy) = (x + w / 2., y + h / 2.);
    rt.pointer_move(cx, cy);
    crate::screen_tests::settle(&mut rt, FEEDBACK_FRAMES);
    let over = command(&mut rt, keys::CHECK_ADD);
    assert_eq!(
        over.effective_fill, waiting.effective_fill,
        "lit up while waiting"
    );
    rt.pointer_down(cx, cy);
    crate::screen_tests::settle(&mut rt, FEEDBACK_FRAMES);
    let held = command(&mut rt, keys::CHECK_ADD);
    assert_eq!(
        held.effective_fill, waiting.effective_fill,
        "darkened while waiting"
    );
    assert!(held.disabled && !held.focused);
    rt.pointer_up(cx, cy);
    settle(&mut rt);
    assert_eq!(count("connections.overview"), 2, "one read at a time");
}
