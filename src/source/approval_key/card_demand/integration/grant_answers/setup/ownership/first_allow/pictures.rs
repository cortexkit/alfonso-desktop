//! Every step of a first Allow as the dialogs draw it, on a permission and
//! on a card about this computer's settings, over the Permissions page's
//! offline scene. Each window is brought to its step by the same press and
//! the same replies as in the tests beside this file. Every run checks that
//! nothing is cut at either size; with `ALFONSO_PERMISSION_PICTURES` naming a
//! folder, each picture is written to its `first-allow` folder at two pixels
//! a point.

use std::any::Any;
use std::path::PathBuf;

use super::super::native::{assert_footer_whole, inside, served_case};
use super::*;
use crate::panes::ask_dialog::permission_scenes;
use crate::screen_tests::gpu::Pictures;

const SIZES: [(u32, u32); 2] = [(980, 640), (1280, 800)];
const SCALE: u32 = 2;

/// Held replies, which would otherwise come as soon as their sender goes.
type Held = Vec<Box<dyn Any>>;

/// A window over the page, with the renderer that draws it from its first
/// frame on, so every glyph it uploaded is there for the picture.
fn window((width, height): (u32, u32)) -> (Window, Option<Pictures>) {
    let mut rt = crate::screen_tests::window_at_scale((width as f32, height as f32), SCALE as f32);
    let mut pictures = folder().map(|_| Pictures::sized(width * SCALE, height * SCALE));
    if let Some(pictures) = &mut pictures {
        pictures.capture(&mut rt);
    }
    rt.update(|s, _| permission_scenes::backdrop(s));
    rt.frame(0.);
    (Window::over(rt), pictures)
}

fn folder() -> Option<PathBuf> {
    let folder = std::env::var_os("ALFONSO_PERMISSION_PICTURES")?;
    Some(PathBuf::from(folder).join("first-allow"))
}

/// Draws the window as it stands, with the page behind it the sample's.
fn draw(w: &mut Window, id: &str, pictures: Option<Pictures>, name: &str, size: (u32, u32)) {
    w.rt.pointer_leave();
    w.rt.update(|s, _| permission_scenes::sample_with(s, id));
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    let name = format!("{name}-{}", size.0);
    assert_footer_whole(w, &name);
    for drawn in inside(w, crate::dialog::SURFACE) {
        assert!(!drawn.text_cut || drawn.text.is_none(), "{name}: {drawn:?}");
    }
    let (Some(folder), Some(mut pictures)) = (folder(), pictures) else {
        return;
    };
    pictures.capture(&mut w.rt);
    let rgba = pictures.capture(&mut w.rt);
    std::fs::create_dir_all(&folder).expect("the pictures' folder");
    rune::render::write_png(
        &folder.join(format!("{name}.png")),
        size.0 * SCALE,
        size.1 * SCALE,
        &rgba,
    )
    .expect("the picture");
}

/// Brings a pressed review to one step.
type Step = fn(&mut First, &mut Held);

const PERMISSION: [(&str, Step); 9] = [
    ("1-offered", |_, _| {}),
    ("2-first-question", |f, held| {
        held.push(Box::new(f.service.holds(REGISTER)));
        f.press();
        f.asked_for(REGISTER, 1);
        f.says(KEY_LINE);
    }),
    ("3-moment", |f, held| {
        held.push(Box::new(f.service.holds(LIST)));
        f.press();
        f.asked_for(LIST, 1);
        f.says(MOMENT);
    }),
    ("4-second-question", |f, _| {
        f.press();
        f.asks_the_person();
        f.says(REQUEST_LINE);
    }),
    ("5-sending", |f, held| {
        held.push(Box::new(f.service.holds(ANSWER)));
        f.press();
        f.asks_the_person();
        f.prompt.answer(CheckOutcome::Approved);
        f.asked_for(ANSWER, 1);
        f.says(Status::Sending.words());
    }),
    ("6-declined-first", |f, _| {
        f.service.says(REGISTER, Say::declined());
        f.press();
        f.says(NOT_CONFIRMED);
    }),
    ("7-declined-second", |f, _| {
        f.press();
        f.asks_the_person();
        f.prompt.answer(CheckOutcome::CancelledOrDeclined);
        f.over_with(NOT_CONFIRMED);
    }),
    ("8-vault-not-ready", |f, _| {
        let refusal = json!({"error": {"code": "key_not_proven", "class": "permanent"}});
        f.service.says(TOLD, Say::Body(refusal));
        f.press();
        f.over_with(UNFINISHED);
    }),
    ("9-typed", |f, _| {
        f.service.says(REGISTER, Say::typed());
        f.press();
        f.w.until("Confirm painted", input::confirm_painted);
    }),
];

#[test]
fn every_step_on_a_permission_is_drawn_whole_at_both_sizes() {
    for size in SIZES {
        for (name, step) in PERMISSION {
            let (w, pictures) = window(size);
            let mut f = first_over(w, card(ID), |_| {});
            let mut held = Held::new();
            step(&mut f, &mut held);
            f.rest();
            draw(&mut f.w, ID, pictures, &format!("permission-{name}"), size);
        }
        let (w, pictures) = window(size);
        let mut f = first_over(w, served_case("keep-existing-37-rows"), |_| {});
        assert!(
            element(&f.w, ALLOW)
                .and_then(|row| row.label)
                .is_some_and(|label| label.starts_with("Keep all 37 permissions"))
        );
        draw(&mut f.w, ID, pictures, "permission-keep-37", size);
        for name in ["offered", "second-question", "declined"] {
            let (w, pictures) = window(size);
            let mut f = first_over(w, super::super::super::super::bundle::recorded(), |_| {});
            if name != "offered" {
                f.press();
                f.asks_the_person();
                f.says(REQUEST_LINE);
            }
            if name == "declined" {
                f.prompt.answer(CheckOutcome::CancelledOrDeclined);
                f.w.until("the ordinary answers", allow);
            }
            f.rest();
            let name = format!("bundle-{name}");
            draw(&mut f.w, "el_1", pictures, &name, size);
        }
        let (w, pictures) = window(size);
        let mut f = first_over(w, card(ID), |s| s.data.approval_keys.test_turned_off(true));
        draw(&mut f.w, ID, pictures, "permission-turned-off-before", size);
    }
}

#[test]
fn every_step_on_a_settings_card_is_drawn_whole_at_both_sizes() {
    use super::settings::{Card, card_over};
    type Step = fn(&mut Card, &mut Held);
    const STEPS: [(&str, Step); 6] = [
        ("1-offered", |_, _| {}),
        ("2-first-question", |c, held| {
            held.push(Box::new(c.service.holds(REGISTER)));
            c.press();
            c.asked_for(REGISTER);
            c.shows(KEY_LINE);
        }),
        ("3-moment", |c, held| {
            held.push(Box::new(c.service.holds(LIST)));
            c.press();
            c.asked_for(LIST);
            c.shows(MOMENT);
        }),
        ("4-second-question", |c, _| {
            c.press();
            c.asks_the_person();
            c.shows(REQUEST_LINE);
        }),
        ("6-declined-first", |c, _| {
            c.service.says(REGISTER, Say::declined());
            c.press();
            c.shows(NOT_CONFIRMED);
        }),
        ("7-declined-second", |c, _| {
            c.press();
            c.asks_the_person();
            c.prompt.answer(CheckOutcome::CancelledOrDeclined);
            c.shows(NOT_CONFIRMED);
        }),
    ];
    for size in SIZES {
        for (name, step) in STEPS {
            let (w, pictures) = window(size);
            let mut c = card_over(w);
            let mut held = Held::new();
            step(&mut c, &mut held);
            c.rest();
            let id = c.id.clone();
            draw(&mut c.w, &id, pictures, &format!("settings-{name}"), size);
        }
    }
}
