//! Setup as the whole window, on a computer where CortexKit isn't set up:
//! the sheet's parts and steps (`draw.rs`) in a frame of their own, with no
//! title bar, rail or status bar around them, since none of them works
//! before CortexKit runs. The welcome opens it; it stays until it closes.

use alfonso_core::panes::setup::{self as rules, Step};
use alfonso_core::panes::welcome;
use rune::{Cx, El, PhysicalInput, Tx, col, el, row, text};

use super::Opened;
use super::draw as sheet;
use crate::dialog::{Head, ROOT, SURFACE, hint_line};
use crate::shell::TITLE_BAR;
use crate::state::{App, InWindow, WindowId};
use crate::ui::app_icon;
use crate::ui::scale::{HEADING, S4, S8, S16, TEXT};

#[cfg(test)]
tests_in! { dialogs: mod tests; }

/// The parts list's width: wider than the sheet's, as the window has room.
pub(super) const PARTS: f32 = 340.;
/// The most the step on the right takes, its own inset included. It stands
/// in the middle of the room the parts list leaves.
pub(super) const STEP: f32 = 720.;
/// The room at the foot's two ends, as wide as the step's own inset.
pub(super) const FOOT_INSET: f32 = 28.;
pub(crate) const FOOT: &str = "setup-window-foot";
/// The band at the top that keeps the system's window buttons clear of
/// the head and moves the window.
pub(super) const BAR: &str = "setup-window-bar";

/// The whole window for the setup open over it, if it stands as the whole
/// window: the welcome's run of it, and any run while CortexKit isn't set
/// up here, as the welcome would stand in place of the window's frame.
///
/// Any other page that takes the window leaves setup as it finds it: in front
/// of the page when it was the whole window, however it was opened, and
/// otherwise a sheet, which the page hides or stands under. Such a page ends
/// the welcome, so only what was drawn last can tell the two apart.
pub(crate) fn draw(s: &InWindow, cx: &Cx<App>) -> Option<El> {
    let opened = super::standing(s, s.id())?;
    // A scene's sample page of restoring a vault stands in place of
    // setup's own step; no live run ever sets one.
    #[cfg(any(feature = "tooling", test))]
    if let Some(sample) = &opened.recovery {
        return Some(super::recovery_scenes::frame(s, sample, cx));
    }
    let page = crate::module_health::page(s);
    let welcome = matches!(page, Some(crate::module_health::Page::Welcome(_)));
    if welcome || page.is_none() {
        let whole = opened.full || welcome;
        opened.drawn_whole.set(whole);
    }
    (opened.full
        || opened.drawn_whole.get()
        || super::enrollment::page(s, &super::step(s)).is_some())
    .then(|| frame(s, opened, cx))
}

fn frame(s: &InWindow, opened: &Opened, cx: &Cx<App>) -> El {
    let p = &s.palette;
    let state = super::state(s);
    let step = super::step(s);
    let width = cx.layout_size(ROOT).map_or(0., |size| size[0]);
    let head = head(s, rules::subtitle(state));
    let enrollment = super::enrollment::page(s, &step);
    let body = if let Some(session) = enrollment {
        super::enrollment::body(s, session)
    } else {
        row()
            .key("setup-window-body")
            .w_full()
            .grow(1.)
            .min_h(0.)
            // A run that stops before setup names its parts (no plan yet, such as
            // when the release index can't be reached) has nothing for the
            // column to list, so the step stands alone instead of beside an
            // empty column.
            .children((!state.parts.is_empty()).then(|| sheet::parts(s, opened, state).w(PARTS)))
            .child(
                row()
                    .grow(1.)
                    .min_w(0.)
                    .h_full()
                    .justify_center()
                    // With the step's own room above it, its title stands as
                    // far below the head as the step's inset from its sides.
                    .child(sheet::right(s, opened, &step, state).max_w(STEP).pt(S4)),
            )
    };
    col()
        .key(SURFACE)
        .role("group")
        .label(rules::TITLE)
        .w_full()
        .h_full()
        .fill(p.sheet)
        .focusable(true)
        .no_focus_ring()
        // A sheet held the keyboard as a modal, and lost it as it became the
        // whole window. A field of setup's that has the keyboard keeps it.
        .on_mount(|_: &mut App, tx: &mut Tx| {
            if tx.focused().is_none() {
                crate::ui::focus(tx, SURFACE);
            }
        })
        .on_key_preview(super::key)
        .on_key_up(super::key_up)
        .on_physical_input(|s: &mut App, input, tx| {
            if matches!(input, PhysicalInput::FocusLost) {
                super::focus_lost(s, tx);
            }
            false
        })
        .child(el().key(BAR).w_full().h(TITLE_BAR).window_drag())
        .child(head.draw(s, width).window_drag())
        .child(body)
        .child(enrollment.map_or_else(
            || foot(s, s.id(), &step),
            |session| super::enrollment::foot(s, session),
        ))
}

/// The dialogs' own head, its title in the type of a section's, and no
/// close button: nothing stands behind the whole window to go back to.
pub(super) fn head(s: &App, subtitle: Option<String>) -> Head {
    let p = &s.palette;
    let mut head = Head::new(s, rules::TITLE).title_content(
        text(rules::TITLE)
            .font(HEADING)
            .color(p.ink)
            .role("heading")
            .min_w(0.)
            .shrink()
            .truncate(),
    );
    head.tile = Some(app_icon::head());
    head.subtitle = subtitle;
    head.close_last = true;
    head
}

/// The sheet's keys and buttons. Only the regular app can continue from
/// setup into its own frame ([`welcome::full_foot`]).
fn foot(s: &InWindow, which: WindowId, step: &Step<'_>) -> El {
    let p = &s.palette;
    let ready = sheet::words_ready(s, which, step);
    let log = super::state(s).log_path().is_some();
    let own = super::program_foot(s, step);
    let own_closes = own.is_some();
    let waiting = super::waiting_for_restart(s);
    let mut spec = own.unwrap_or_else(|| {
        if s.run().is_setup() {
            rules::foot(step, ready, log)
        } else {
            welcome::full_foot(step, ready, log)
        }
    });
    if waiting {
        spec = spec.waiting_for_restart();
    }
    let escape = spec
        .escape_hint(step)
        .filter(|_| own_closes || welcome::escape_shown(&spec))
        .map(|label| hint_line(s, (&["Esc"], sheet::lasting(label))));
    row()
        .key(FOOT)
        .w_full()
        .px(FOOT_INSET)
        .py(S16)
        .gap(S8)
        .center_y()
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        .child(
            row()
                .grow(1.)
                .min_w(0.)
                .center_y()
                .gap(S16)
                .children(
                    super::enrollment::reopen(s, step).map(crate::dialog::FootAction::into_control),
                )
                .children(
                    spec.hints
                        .iter()
                        .map(|(keys, label)| hint_line(s, (*keys, sheet::lasting(label)))),
                )
                .children(escape),
        )
        .children(waiting.then(|| {
            text(rules::WAITING_FOR_RESTART)
                .font(TEXT)
                .color(p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate()
        }))
        .children(
            spec.buttons
                .iter()
                .map(|button| sheet::action(s, which, button).into_control()),
        )
}
