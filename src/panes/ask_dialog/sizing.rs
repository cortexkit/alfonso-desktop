//! The ask's saved width and column split, with its pointer and keyboard controls.

use std::path::Path;

use alfonso_core::panes::ask_dialog::{self as rules, AskLayout, Edge, WidthChange};
use rune::{Color, El, KeyEvent, el};

use super::{Dialog, Opened, State};
use crate::snapshot_writer::Saves;
use crate::state::{InWindow, Which, WindowId};
use crate::{
    dialog::resize::{self, Gesture},
    state::App,
};

impl State {
    pub fn load(&mut self, config: Option<&Path>) {
        (self.layout, self.layout_file) = resize::load(config, rules::LAYOUT_FILE);
    }

    fn save(&self, saves: &Saves, change: WidthChange, looks_only: bool) {
        resize::save(
            saves,
            &self.layout,
            self.layout_file.as_deref(),
            change,
            looks_only,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Handle {
    Edge(Edge),
    Split,
}

pub(super) type Drag = resize::Drag<Handle, AskLayout>;

fn gesture(s: &mut App, which: impl Which, handle: Handle, span: f32, event: Gesture) {
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog else {
        return;
    };
    // An approval's sheet keeps a width of its own (`AskLayout::approval`).
    let approval = opened.is_approval();
    let state = &mut s.panes.ask_dialog;
    if let Some(change) = Drag::follow(
        &mut opened.resizing,
        &mut state.layout,
        (handle, span),
        event,
        |before, span, dx| match handle {
            Handle::Edge(edge) if approval => before.with_approval(edge.width(span, dx)),
            Handle::Edge(edge) => before.with_width(edge.width(span, dx)),
            Handle::Split => before.with_right(before.right_share() - dx / span),
        },
        |mut before| {
            match handle {
                Handle::Edge(_) if approval => before.approval = None,
                Handle::Edge(_) => before.width = None,
                Handle::Split => before.right = None,
            }
            before
        },
        false,
    ) {
        state.save(&s.saves, change, s.windows.get(which).gate.looks_only());
    }
}

pub(crate) fn edges(window: WindowId, width: f32) -> [El; 2] {
    resize::edges(
        ["ask-edge-left", "ask-edge-right"],
        move |s, edge, event| {
            gesture(s, window, Handle::Edge(edge), width, event);
        },
    )
}

pub(super) fn split(s: &InWindow, opened: &Opened, height: f32, columns: f32) -> El {
    let window = s.id();
    let active = opened
        .resizing
        .is_some_and(|drag| drag.handle == Handle::Split);
    let ink = s.palette.ink_4;
    resize::handle(
        "ask-split",
        "Share the dialog between its two columns",
        move |s, event| {
            gesture(s, window, Handle::Split, columns, event);
        },
    )
    .w(rules::BETWEEN)
    .h(height)
    .on_hover_change(move |s: &mut App, over, _| {
        if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(window).dialog {
            opened.split_hovered = over;
        }
    })
    .child(el().w(1.).h_full().fill(if active || opened.split_hovered {
        ink
    } else {
        Color::TRANSPARENT
    }))
}

/// The width keys, and Alt with the arrows to share the columns. An
/// approval's sheet has one column, so only its width moves, and its reset
/// leaves the ask's width as it is, as the ask's reset leaves the sheet's.
pub(super) fn key(s: &mut App, which: impl Which, ev: &KeyEvent) -> bool {
    let approval = match &*s.windows.get(which).dialog {
        Some(Dialog::Ask(opened)) if ev.mods.cmd => opened.is_approval(),
        _ => return false,
    };
    let width = super::drawn_width(s, which);
    let state = &mut s.panes.ask_dialog;
    let layout = state.layout;
    state.layout = match (resize::width_key(ev), approval) {
        (Some(rules::WidthKey::Reset), true) => AskLayout {
            approval: None,
            ..layout
        },
        (Some(rules::WidthKey::Reset), false) => AskLayout {
            approval: layout.approval,
            ..AskLayout::default()
        },
        (Some(key), true) => AskLayout {
            approval: key.choice(width),
            ..layout
        },
        (Some(key), false) => AskLayout {
            width: key.choice(width),
            ..layout
        },
        (None, true) => return false,
        (None, false) => match (ev.mods.alt, resize::key_name(ev)) {
            (true, "left") => layout.with_right(layout.right_share() + rules::SHARE_STEP),
            (true, "right") => layout.with_right(layout.right_share() - rules::SHARE_STEP),
            _ => return false,
        },
    };
    state.save(
        &s.saves,
        WidthChange::Commit,
        s.windows.get(which).gate.looks_only(),
    );
    true
}
