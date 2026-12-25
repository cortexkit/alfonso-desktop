//! The PDF preview in whole windows, with the scripted renderer standing in
//! for the real one: it answers when a test says, from another thread, as
//! the real renderer's answers arrive. Only `real_renderer` runs the real
//! renderer program, in tests an ordinary run leaves out.

mod failures;
mod keys;
mod real_renderer;
mod review;
mod routes;
mod scenes;
mod side_reader;
mod wake;
mod windows;

use rune::{Key, KeyEvent, Mods, Runtime};

use super::{Preview, transport::Scripted};
use crate::panes::document::pdf_scenes;
use crate::screen_tests::rect_of;
use crate::state::App;

/// A window `size` points large with the sample ask open on its attached
/// PDF, read by `renderer`.
pub(super) fn ask_window(size: (f32, f32), renderer: &Scripted) -> Runtime<App> {
    let mut rt = crate::screen_tests::window_of(size);
    let renderer = renderer.clone();
    rt.update(move |s, _| {
        s.pdf.install(renderer);
        open_ask(s);
    });
    rt.frame(0.);
    rt
}

/// Opens the sample ask on its attached PDF in the first window.
pub(super) fn open_ask(s: &mut App) {
    let id = pdf_scenes::ask(s);
    crate::panes::ask_dialog::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
    crate::panes::ask_dialog::set_reading(s, Some(0), None);
}

/// The preview the first window's reader shows.
pub(super) fn preview(rt: &Runtime<App>) -> Option<&Preview> {
    crate::panes::document::pdf_in(&rt.state, rt.state.windows.first_id())
}

/// The first window's preview key, once it shows one.
pub(super) fn key_of(rt: &Runtime<App>) -> u64 {
    preview(rt).expect("the reader shows a PDF").key
}

/// Where the first window draws page `page` of its preview.
pub(super) fn page_rect(rt: &Runtime<App>, page: usize) -> Option<[f32; 4]> {
    let key = preview(rt)?.key;
    rect_of(rt, &format!("pdf-{key}-page-{page}"))
}

/// Where the first window draws its preview's paper.
pub(super) fn paper_rect(rt: &Runtime<App>) -> Option<[f32; 4]> {
    let key = preview(rt)?.key;
    rect_of(rt, &super::draw::paper_key(key))
}

/// The current page, counted from zero, and the zoom the toolbar shows.
pub(super) fn place(rt: &Runtime<App>) -> Option<(usize, String)> {
    let view = preview(rt)?.rules.view()?;
    Some((view.page(), view.zoom_label()))
}

/// Draws frames until `ready` holds, failing with `what` after a limit.
pub(super) fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if ready(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    panic!("never came: {what}");
}

/// Answers what the renderer was asked, then draws until the first page's
/// picture is shown.
pub(super) fn answer_until_shown(rt: &mut Runtime<App>, renderer: &Scripted) {
    until(rt, "the page sizes are asked for", |_| {
        renderer.viewers() > 0
    });
    for _ in 0..4 {
        renderer.answer(None);
        rt.frame(1. / 60.);
        rt.frame(1. / 60.);
    }
    until(rt, "the first page's picture is shown", |rt| {
        preview(rt).is_some_and(|p| p.pictures.contains_key(&0)) && page_rect(rt, 0).is_some()
    });
}

/// Gives the paper the keyboard, as a press on it does.
pub(super) fn focus_paper(rt: &mut Runtime<App>) {
    let key = key_of(rt);
    rt.update(move |_, tx| crate::ui::focus(tx, super::draw::paper_key(key)));
    rt.frame(0.);
}

/// The key, with `mods`, and the frame after it.
pub(super) fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.);
    rt.frame(1. / 60.);
}

pub(super) const PLAIN: Mods = Mods {
    shift: false,
    alt: false,
    cmd: false,
    ctrl: false,
    logo: false,
};

pub(super) const SHIFT: Mods = Mods {
    shift: true,
    ..PLAIN
};

/// A turn of the wheel over the middle of the paper, `dy` points, negative
/// towards the document's end, and the frame after it.
pub(super) fn wheel(rt: &mut Runtime<App>, dy: f32) {
    let [x, y, w, h] = paper_rect(rt).expect("the paper is drawn");
    rt.wheel_event(rune::WheelEvent::new(0., dy).at(x + w / 2., y + h / 2.));
    rt.frame(0.);
    rt.frame(1. / 60.);
}

/// Whether `words` are drawn anywhere in the window.
pub(super) fn shows(rt: &Runtime<App>, words: &str) -> bool {
    crate::screen_tests::top_of(rt, words).is_some()
}
