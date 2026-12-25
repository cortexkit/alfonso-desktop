//! Resize handles for centred dialogs: they move without taking layout room.

use std::path::{Path, PathBuf};

use alfonso_core::panes::ask_dialog::{Edge, WidthChange, WidthKey};
use rune::{Cursor, Drag as PointerDrag, El, Key, KeyEvent, Phase, el, row};

use crate::snapshot_writer::Saves;
use crate::state::App;

pub(crate) enum Gesture {
    Start,
    Move(f32),
    Finish(f32),
    Cancel,
    Reset,
}

/// A handle uses window deltas, so moving its own bounds never changes the
/// distance measured from the original press.
pub(crate) fn handle(
    key: &'static str,
    label: &'static str,
    moved: impl Fn(&mut App, Gesture) + 'static,
) -> El {
    row()
        .key(key)
        .role("separator")
        .label(label)
        .center()
        .cursor(Cursor::ResizeColumn)
        .preserve_focus_on_press(true)
        .drag_threshold(0.)
        .on_drag(move |s: &mut App, drag: &mut PointerDrag, _| {
            let gesture = match drag.phase {
                Phase::Down if drag.clicks > 1 => Gesture::Reset,
                Phase::Down => Gesture::Start,
                Phase::Move => Gesture::Move(drag.dx),
                Phase::Up if drag.cancelled() => Gesture::Cancel,
                Phase::Up => Gesture::Finish(drag.dx),
            };
            moved(s, gesture);
        })
}

/// Reads a saved layout or returns the default if there is none to use.
pub(crate) fn load<L: serde::de::DeserializeOwned + Default>(
    dir: Option<&Path>,
    name: &str,
) -> (L, Option<PathBuf>) {
    let file = dir.map(|folder| folder.join(name));
    let layout = file
        .as_deref()
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    (layout, file)
}

/// A pointer move is only a preview. A window driven by a screenshot script
/// runs in look-only mode and must leave the person's layout files alone.
pub(crate) fn save<L: serde::Serialize>(
    saves: &Saves,
    layout: &L,
    file: Option<&Path>,
    change: WidthChange,
    looks_only: bool,
) {
    if looks_only || !change.saves() {
        return;
    }
    let Some(file) = file else { return };
    let bytes = serde_json::to_vec_pretty(layout).expect("dialog layout serializes");
    saves.save(file, bytes);
}

/// The starting layout follows the pointer even though the surface itself moves.
#[derive(Clone, Copy)]
pub(crate) struct Drag<H, L> {
    pub(crate) handle: H,
    before: L,
    span: f32,
}

impl<H: Copy + Eq, L: Copy + PartialEq> Drag<H, L> {
    pub(crate) fn follow(
        held: &mut Option<Self>,
        layout: &mut L,
        (handle, span): (H, f32),
        event: Gesture,
        move_by: impl FnOnce(L, f32, f32) -> L,
        reset: impl FnOnce(L) -> L,
        save_unchanged: bool,
    ) -> Option<WidthChange> {
        match event {
            Gesture::Start => {
                *held = Some(Self {
                    handle,
                    before: *layout,
                    span,
                });
                None
            }
            Gesture::Reset => {
                *held = None;
                *layout = reset(*layout);
                Some(WidthChange::Commit)
            }
            Gesture::Move(_) | Gesture::Finish(_) | Gesture::Cancel => {
                let drag = held.filter(|drag| drag.handle == handle)?;
                let at = |dx| {
                    if dx == 0. {
                        drag.before
                    } else {
                        move_by(drag.before, drag.span, dx)
                    }
                };
                match event {
                    Gesture::Move(dx) => {
                        *layout = at(dx);
                        Some(WidthChange::Drag)
                    }
                    Gesture::Finish(dx) => {
                        *held = None;
                        *layout = at(dx);
                        (save_unchanged || *layout != drag.before).then_some(WidthChange::Commit)
                    }
                    Gesture::Cancel => {
                        *held = None;
                        *layout = drag.before;
                        None
                    }
                    _ => unreachable!(),
                }
            }
        }
    }
}

pub(crate) fn edges(
    keys: [&'static str; 2],
    moved: impl Fn(&mut App, Edge, Gesture) + Copy + 'static,
) -> [El; 2] {
    [(Edge::Left, keys[0]), (Edge::Right, keys[1])].map(|(edge, key)| {
        let handle = handle(key, "Make the dialog wider or narrower", move |s, event| {
            moved(s, edge, event)
        })
        .w(10.);
        match edge {
            Edge::Left => handle.pin(Some(2.), Some(0.), None, Some(0.)),
            Edge::Right => handle.pin(None, Some(0.), Some(2.), Some(0.)),
        }
        .child(el().a11y_hidden())
    })
}

pub(crate) fn key_name(event: &KeyEvent) -> &str {
    match &event.key {
        Key::Command('=') => "=",
        Key::Command('+') => "+",
        Key::Command('-') => "-",
        Key::Command('0') => "0",
        Key::Text(text) => text,
        Key::Left => "left",
        Key::Right => "right",
        _ => "",
    }
}

pub(crate) fn width_key(event: &KeyEvent) -> Option<WidthKey> {
    WidthKey::from_key(key_name(event), event.mods.cmd, event.mods.alt)
}
