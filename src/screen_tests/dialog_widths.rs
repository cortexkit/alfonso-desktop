//! Exercises the width controls on actual dialog surfaces.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_core::panes::{ask_dialog as widths, document, work_side};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

use super::{click, rect_of, settle, window_of};
use crate::{
    dialog::SURFACE,
    panes::document::scenes,
    state::{App, Options},
};

#[derive(Clone, Copy, Debug)]
enum Reading {
    Reader,
    Work,
    Run,
}

const ALL: [Reading; 3] = [Reading::Reader, Reading::Work, Reading::Run];

impl Reading {
    fn show(self, rt: &mut Runtime<App>) {
        rt.update(move |s, _| match self {
            Self::Reader => scenes::standalone(s, scenes::MARKDOWN_PATH, None),
            Self::Work => crate::dialog::work::scene::show(s, "details"),
            Self::Run => crate::panes::run_chart::scene::show(s, "session"),
        });
        settle(rt, 4);
    }

    fn edges(self) -> [&'static str; 2] {
        match self {
            Self::Reader => ["reader-edge-left", "reader-edge-right"],
            Self::Work => ["work-edge-left", "work-edge-right"],
            Self::Run => ["run-edge-left", "run-edge-right"],
        }
    }

    fn file(self) -> &'static str {
        match self {
            Self::Reader => document::LAYOUT_FILE,
            Self::Work | Self::Run => work_side::LAYOUT_FILE,
        }
    }

    fn field(self) -> &'static str {
        match self {
            Self::Reader => "width",
            Self::Work => "work",
            Self::Run => "run",
        }
    }
}

fn measure(rt: &Runtime<App>) -> f32 {
    rect_of(rt, SURFACE).expect("dialog is drawn")[2]
}

fn center(rt: &Runtime<App>, edge: &str) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, edge).unwrap_or_else(|| panic!("no {edge}"));
    assert!(w > 0. && h > 0.);
    (x + w / 2., y + h / 2.)
}

fn start_drag(rt: &mut Runtime<App>, edge: &str, dx: f32) -> (f32, f32) {
    let (x, y) = center(rt, edge);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + dx, y);
    settle(rt, 2);
    (x + dx, y)
}

fn drag(rt: &mut Runtime<App>, edge: &str, dx: f32) {
    let (x, y) = start_drag(rt, edge, dx);
    rt.pointer_up(x, y);
    settle(rt, 2);
}

fn double_click(rt: &mut Runtime<App>, edge: &str) {
    let (x, y) = center(rt, edge);
    rt.pointer_move(x, y);
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
    }
    settle(rt, 2);
}

fn shortcut(rt: &mut Runtime<App>, key: Key, alt: bool) {
    rt.key(KeyEvent {
        key,
        mods: Mods {
            cmd: true,
            alt,
            ..Mods::default()
        },
    });
    settle(rt, 2);
}

#[test]
fn reader_and_work_edges_move_twice_the_pointer_travel_mirror_and_reset_within_bounds() {
    for reading in ALL {
        let mut rt = window_of((3100., 1000.));
        reading.show(&mut rt);
        let [left, right] = reading.edges();
        let before = measure(&rt);
        drag(&mut rt, right, 31.);
        assert_eq!(measure(&rt), before + 62., "{reading:?} right");
        drag(&mut rt, left, -23.);
        assert_eq!(measure(&rt), before + 108., "{reading:?} left");
        drag(&mut rt, right, 1900.);
        assert_eq!(measure(&rt), widths::WIDEST, "{reading:?} maximum");
        drag(&mut rt, left, 1300.);
        assert_eq!(measure(&rt), widths::NARROWEST, "{reading:?} minimum");
        double_click(&mut rt, right);
        assert_eq!(measure(&rt), before, "{reading:?} reset");
    }
}

#[test]
fn width_keys_step_and_reset_each_dialog_even_while_a_reader_note_is_focused() {
    for reading in ALL {
        let mut rt = window_of((1728., 1080.));
        reading.show(&mut rt);
        let before = measure(&rt);
        if matches!(reading, Reading::Reader) {
            let button = rect_of(&rt, "comment-whole-document").unwrap();
            click(&mut rt, button);
            let mut focus = None;
            rt.update(|_, tx| focus = tx.focused().map(str::to_owned));
            assert!(focus.is_some_and(|key| key.contains("note")));
        }
        shortcut(&mut rt, Key::Command('='), false);
        assert_eq!(measure(&rt), before + widths::WIDTH_STEP, "{reading:?}");
        shortcut(&mut rt, Key::Command('+'), false);
        assert_eq!(
            measure(&rt),
            before + 2. * widths::WIDTH_STEP,
            "{reading:?}"
        );
        shortcut(&mut rt, Key::Command('-'), false);
        assert_eq!(measure(&rt), before + widths::WIDTH_STEP, "{reading:?}");
        shortcut(&mut rt, Key::Command('0'), false);
        assert_eq!(measure(&rt), before, "{reading:?}");
    }
}

#[test]
fn the_embedded_reader_has_no_edges_and_tracks_the_ask_edges() {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| scenes::attached(s, Some(0)));
    settle(&mut rt, 4);
    assert!(rect_of(&rt, "ask-document").is_some());
    for edge in Reading::Reader.edges() {
        assert!(
            rect_of(&rt, edge).is_none(),
            "the embedded reader drew {edge}"
        );
    }
    let dialog = measure(&rt);
    let reader = rect_of(&rt, "ask-document").unwrap()[2];
    drag(&mut rt, "ask-edge-right", 35.);
    assert_eq!(measure(&rt), dialog + 70.);
    assert!(rect_of(&rt, "ask-document").unwrap()[2] > reader);
}

#[test]
fn the_run_split_drags_and_takes_keys_but_only_the_reset_key_also_restores_the_outer_width() {
    let mut rt = window_of((1728., 1080.));
    Reading::Run.show(&mut rt);
    let side = |rt: &Runtime<App>| rect_of(rt, crate::panes::run_chart::SIDE).unwrap()[2];
    let before = side(&rt);
    shortcut(&mut rt, Key::Left, true);
    assert_eq!(side(&rt), before + work_side::SPLIT_STEP);
    drag(&mut rt, "run-split", 35.);
    assert_eq!(side(&rt), before + work_side::SPLIT_STEP - 35.);
    shortcut(&mut rt, Key::Command('-'), false);
    let narrower = measure(&rt);
    double_click(&mut rt, "run-split");
    assert_eq!(measure(&rt), narrower);
    assert_eq!(side(&rt), before);
    shortcut(&mut rt, Key::Left, true);
    shortcut(&mut rt, Key::Command('0'), false);
    assert_eq!(side(&rt), before);
    assert!(measure(&rt) > narrower);
}

pub(super) struct Config(pub(super) PathBuf);

impl Config {
    pub(super) fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "alfonso-width-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub(super) fn window(&self, scripted: bool) -> Runtime<App> {
        let dir = self.0.clone();
        let mut rt = crate::app()
            .init(move || {
                let options = Options {
                    sample: true,
                    ..Options::default()
                };
                let mut s = App::with_config(options, Some(&dir), scripted);
                if scripted {
                    s.windows.first_mut().gate.look_only();
                }
                s
            })
            .headless_runtime((1728., 1080.), Env::new(false, 1.));
        rt.frame(0.);
        rt
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

#[test]
fn reader_and_work_widths_save_only_at_release_or_key_and_reopen() {
    for reading in ALL {
        let config = Config::new();
        let file = config.0.join(reading.file());
        let bytes = format!("{{\"{}\":1110.0}}\n", reading.field());
        std::fs::write(&file, &bytes).unwrap();
        let mut rt = config.window(false);
        reading.show(&mut rt);
        assert_eq!(
            measure(&rt),
            1110.,
            "{reading:?} should start with the saved width"
        );
        let (x, y) = start_drag(&mut rt, reading.edges()[1], 30.);
        assert_eq!(measure(&rt), 1170.);
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            bytes,
            "{reading:?} wrote during a drag"
        );
        rt.pointer_up(x, y);
        settle(&mut rt, 2);
        let saved =
            || serde_json::from_slice::<serde_json::Value>(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved()[reading.field()], 1170.);
        shortcut(&mut rt, Key::Command('-'), false);
        assert_eq!(saved()[reading.field()], 1170. - widths::WIDTH_STEP);
        let mut again = config.window(false);
        reading.show(&mut again);
        assert_eq!(measure(&again), measure(&rt));
    }
}

#[test]
fn a_scripted_window_changes_widths_in_memory_but_writes_no_layout_file() {
    let config = Config::new();
    for reading in ALL {
        let mut rt = config.window(true);
        reading.show(&mut rt);
        let width = measure(&rt);
        drag(&mut rt, reading.edges()[0], -20.);
        assert_eq!(measure(&rt), width + 40.);
        shortcut(&mut rt, Key::Command('-'), false);
        assert_eq!(measure(&rt), width + 40. - widths::WIDTH_STEP);
        assert!(!config.0.join(reading.file()).exists());
    }
}
