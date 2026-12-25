//! The buttons a step card and a head's proposal offer beside their words,
//! in the Ask dialog's flat button style: compact plain commands whose
//! words stay whole and in sight, whose fill alone changes under the
//! pointer and while held, and which a click still gives the keyboard to,
//! as before.
//!
//! A step card offers Open System Settings… only on a Mac and only for this
//! computer's own card, so its button is checked drawn alone in a window
//! that only looks, where a press opens nothing.

use alfonso_core::panes::ask_dialog::approval::OPEN_SYSTEM_SETTINGS;
use alfonso_core::panes::hire::{CHANGE, proposal::READ};
use rune::El;

use super::*;
use crate::panes::ask_dialog::proposal;
use crate::screen_tests::buttons::{COMPACT, assert_flat, command, scene, words_of};
use crate::state::Options;
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::ACTION_MAX_WIDTH;

const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

/// The width the shared button gives `words` at the compact height.
fn compact_width(rt: &Runtime<App>, words: &str) -> f32 {
    action::draw(
        &rt.state.palette,
        words,
        Weight::Plain,
        Size::Compact,
        None,
        ACTION_MAX_WIDTH,
    )
    .1
}

/// Presses the pointer down on the button keyed `key` and says whether the
/// keyboard then went to it. The press is let go where it began when
/// `release` is true, which presses the button, and away from it otherwise.
fn click_focuses(rt: &mut Runtime<App>, key: &str, release: bool) -> bool {
    let [x, y, w, h] = command(rt, key).rect;
    let (cx, cy) = (x + w / 2., y + h / 2.);
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    settle(rt, 2);
    let focused = command(rt, key).focused;
    let (ux, uy) = if release { (cx, cy) } else { (1., 1.) };
    rt.pointer_move(ux, uy);
    rt.pointer_up(ux, uy);
    settle(rt, 3);
    focused
}

/// Open System Settings… by itself, in the middle of a small window.
fn settings_alone(s: &App, _: &mut rune::Cx<App>) -> El {
    rune::col()
        .w_full()
        .h_full()
        .center()
        .child(approval_view::open_settings_button(s))
}

#[test]
fn open_system_settings_is_a_compact_plain_command_a_click_focuses() {
    let app = App::with_config(
        Options {
            sample: true,
            ..Options::default()
        },
        None,
        false,
    );
    let mut rt = Runtime::new(app, settings_alone, (480., 160.), rune::Env::new(false, 1.));
    // Nothing a press here could start passes the gate.
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    settle(&mut rt, 2);
    let key = approval_view::OPEN_SETTINGS;
    assert_flat(&mut rt, key, Weight::Plain, COMPACT);
    let button = command(&mut rt, key);
    assert_eq!(button.label.as_deref(), Some(OPEN_SYSTEM_SETTINGS));
    assert_eq!(
        words_of(&rt, key).text.as_deref(),
        Some(OPEN_SYSTEM_SETTINGS)
    );
    assert_eq!(button.rect[2], compact_width(&rt, OPEN_SYSTEM_SETTINGS));
    assert!(button.focusable && !button.disabled);
    assert!(
        click_focuses(&mut rt, key, false),
        "a click left the keyboard where it was"
    );
}

#[test]
fn a_proposal_s_row_buttons_are_compact_plain_commands_at_every_size() {
    let read = (proposal::READ, READ);
    let change = (proposal::CHANGES, CHANGE);
    for size in SIZES {
        for (name, buttons) in [
            ("hire-persona-compose", &[read, change][..]),
            ("hire-persona-catalog", &[read][..]),
            ("hire-persona-catalog-long", &[read][..]),
        ] {
            let mut rt = scene(name, size);
            for &(key, words) in buttons {
                let at = format!("{name} at {size:?}: {key}");
                assert_flat(&mut rt, key, Weight::Plain, COMPACT);
                let button = command(&mut rt, key);
                assert_eq!(button.label.as_deref(), Some(words), "{at}");
                assert_eq!(words_of(&rt, key).text.as_deref(), Some(words), "{at}");
                assert_eq!(button.rect[2], compact_width(&rt, words), "{at}");
                assert!(button.focusable && !button.disabled, "{at}");
            }
        }
    }
}

#[test]
fn read_on_a_catalog_persona_takes_a_click_s_focus_and_opens_the_catalog() {
    let mut rt = scene("hire-persona-catalog", (1280., 800.));
    assert!(!command(&mut rt, proposal::READ).focused);
    assert!(
        click_focuses(&mut rt, proposal::READ, true),
        "a click left the keyboard where it was"
    );
    for _ in 0..60 {
        if rt.state.windows.first().dialog.is_none() {
            break;
        }
        settle(&mut rt, 1);
    }
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "the proposal stayed open"
    );
    assert!(
        rt.state.windows.first().panes.catalog.pick.is_some(),
        "the Catalog doesn't show the persona"
    );
}
