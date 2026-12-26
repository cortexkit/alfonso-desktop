//! An account's current limits, saved resets and reading details.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use alfonso_core::gate::Press;
use alfonso_core::pane_keys::USAGE_ACCOUNT;
use alfonso_core::panes::quotas::{
    self as rules, AccountDialog, AccountId, DialogLimit, RESET_READY_FOR, RESET_READY_LABEL,
    ResetActivation, ResetControl, ResetResult, SavedBlock, Unmetered,
};
use alfonso_core::wire::saved_reset::{Target, Tone};
use rune::{Color, Cursor, El, Key, Mods, Phase, PhysicalInput, Tx, col, el, row};

use super::{CLOSE_BUTTON, Dialog, Foot, Frame, Ground, Head};
use crate::panes::quotas::{bar, row_key, tone_ink};
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{CONTROL_LARGE, RADIUS_CONTROL, S2, S8, S12, S16};
use crate::ui::{REGULAR, SEMIBOLD, icon};
use crate::{icons, palette::Palette};

pub(crate) mod scenes;

pub struct Opened {
    pub(crate) pane: u64,
    pub(crate) id: AccountId,
    visible: Rc<RefCell<HashSet<Target>>>,
    staged: bool,
}

impl Opened {
    pub(crate) fn new(pane: u64, id: AccountId) -> Self {
        Self {
            pane,
            id,
            visible: Rc::default(),
            staged: false,
        }
    }

    /// Pictures have no keyboard events, so paint the opening focus directly.
    pub(crate) fn for_scene(pane: u64, id: AccountId) -> Self {
        Self {
            staged: true,
            ..Self::new(pane, id)
        }
    }
}

fn reading(s: &App, id: &AccountId) -> Option<AccountDialog> {
    rules::account_dialog(
        &s.data.quotas,
        id,
        &s.data.saved_resets.attempts,
        s.fleet_model().now,
        s.zone(),
    )
}

pub(crate) fn open(s: &mut App, pane: u64, id: &AccountId, tx: &mut Tx) {
    let Some(shown) = reading(s, id) else { return };
    let focus = shown.first_control().map_or_else(
        || CLOSE_BUTTON.into(),
        |control| reset_key(pane, &control.target),
    );
    s.open_dialog(
        tx.window_key(),
        Dialog::UsageAccount(Box::new(Opened::new(pane, id.clone()))),
    );
    crate::ui::focus_when_shown(tx, focus);
    tx.instant();
}

pub(crate) fn reset_key(pane: u64, target: &Target) -> String {
    format!("quota-reset-{pane}-{}", target.key())
}

/// A held button has to remain in sight and still offer the same reset.
pub(crate) fn visible(s: &App, which: impl Which, pane: u64, target: &Target) -> bool {
    offering(s, which, pane, target).is_some_and(|opened| opened.visible.borrow().contains(target))
}

fn offering<'a>(s: &'a App, which: impl Which, pane: u64, target: &Target) -> Option<&'a Opened> {
    match s.windows.get(which).dialog.as_ref() {
        Some(Dialog::UsageAccount(opened))
            if opened.pane == pane && opened.id.offers(&s.data.quotas, target) =>
        {
            Some(opened)
        }
        _ => None,
    }
}

pub(crate) fn close_if_gone(s: &mut App, tx: &mut Tx) -> bool {
    let Some(Dialog::UsageAccount(opened)) = s.windows.get(tx.window_key()).dialog.as_ref() else {
        return false;
    };
    // A row that is gone can still have something to say: a workspace now
    // served as seats keeps how the reset on its one row ended.
    if reading(s, &opened.id).is_some() {
        return false;
    }
    super::close(s, tx);
    crate::pages::notify(s, rules::ACCOUNT_GONE.into(), tx);
    true
}

pub(crate) fn origin(opened: &Opened, s: &App) -> String {
    if opened.id.exists(&s.data.quotas) {
        row_key(opened.pane, &opened.id)
    } else {
        crate::holder::pane_key(opened.pane)
    }
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let shown = reading(s, &opened.id);
    let name = shown
        .as_ref()
        .map_or_else(String::new, |view| view.name.clone());
    let mut head = Head::new(s, &name);
    head.close_on_return = true;
    head.close_last = true;
    let mut body = col().w_full().min_w(0.).px(20.).py(S16).gap(20.);
    let mut hints = &[][..];
    if let Some(shown) = shown {
        let first = shown.first_control().map(|control| control.target.clone());
        head.subtitle = shown.provider;
        if let Some(note) = shown.note {
            body = body.child(words(note, 13., REGULAR, p.page_warning).wrap());
        }
        if let Some(result) = shown.result {
            body = body.child(ended(result, p));
        }
        if !shown.limits.is_empty() || !shown.unmetered.is_empty() {
            body = body.child(
                section(rules::LIMITS_CAPTION, 12., p)
                    .children(shown.limits.into_iter().map(|limit| draw_limit(limit, p)))
                    .children(
                        shown
                            .unmetered
                            .into_iter()
                            .map(|pool| draw_unmetered(pool, p)),
                    ),
            );
        }
        if !shown.saved.is_empty() {
            if shown.saved.iter().any(|block| block.control.is_some()) {
                hints = USAGE_ACCOUNT;
            }
            body = body.child(
                section(rules::SAVED_CAPTION, 16., p).children(
                    shown
                        .saved
                        .into_iter()
                        .map(|block| saved_block(s, opened, block, first.as_ref())),
                ),
            );
        }
        if !shown.reading.is_empty() {
            body = body.child(section(rules::READING_CAPTION, 4., p).children(
                shown.reading.into_iter().map(|(name, value)| {
                    row()
                        .w_full()
                        .min_w(0.)
                        .gap(S12)
                        .child(words(name, 12., REGULAR, p.ink_3).w(92.))
                        .child(words(value, 12., REGULAR, p.ink).min_w(0.).shrink().wrap())
                }),
            ));
        }
    }
    Frame {
        width: 520.,
        label: name,
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head,
        body,
        foot: Foot::new(hints.iter().copied()),
    }
}

fn words(line: impl Into<String>, size: f32, weight: f32, ink: Color) -> El {
    super::frame_text(line, size, size + 5., weight, ink)
}

fn section(caption: &str, gap: f32, p: &Palette) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(gap)
        .child(words(caption.to_uppercase(), 10.5, SEMIBOLD, p.ink_3).role("heading"))
}

fn draw_limit(shown: DialogLimit, p: &Palette) -> El {
    let mut limit = shown.limit;
    let ink = match limit.bar.tone {
        rules::Tone::Tight => p.page_warning,
        tone => tone_ink(tone, p),
    };
    // Keep a short mark at the start of the bar when a reset has just made it empty.
    limit.bar.fraction = limit.bar.fraction.max(0.015);
    col()
        .w_full()
        .min_w(0.)
        .gap(5.)
        .child(limit_head(limit.name, limit.line, ink, p))
        .child(bar(limit.bar, p))
        .children(
            shown
                .starts_over
                .map(|line| words(line, 12., REGULAR, p.ink_3).wrap()),
        )
}

/// A limit's name, and at the row's end what it says of its use.
fn limit_head(name: String, line: impl Into<String>, ink: Color, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S8)
        .child(
            words(name, 13., SEMIBOLD, p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(el().grow(1.))
        .child(words(line, 12., REGULAR, ink).min_w(0.).shrink().truncate())
}

/// A pool the provider doesn't measure: a limit's heading line with no bar
/// under it, since nothing says how much of it is used.
fn draw_unmetered(shown: Unmetered, p: &Palette) -> El {
    limit_head(shown.name, shown.line, p.ink_2, p)
}

fn ended(result: ResetResult, p: &Palette) -> El {
    let ink = match result.tone {
        Tone::Done => p.ok,
        Tone::Nothing => p.ink_2,
        Tone::Warning => p.page_warning,
        Tone::Failed => p.danger,
    };
    words(result.text, 12., REGULAR, ink)
        .min_w(0.)
        .wrap()
        .wrap_anywhere()
}

fn saved_block(s: &InWindow, opened: &Opened, block: SavedBlock, first: Option<&Target>) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            col()
                .gap(S2)
                .child(words(block.count, 13., REGULAR, p.ink).wrap())
                .children(
                    block
                        .expires
                        .map(|line| words(line, 12., REGULAR, p.ink_3).wrap()),
                ),
        )
        .children(block.control.map(|control| {
            let initial = first == Some(&control.target);
            reset_control(s, opened, control, initial)
        }))
        .children(block.result.map(|result| ended(result, p)))
}

fn reset_control(s: &InWindow, opened: &Opened, shown: ResetControl, initial: bool) -> El {
    let window = s.id();
    let p = &s.palette;
    let ready = shown.enabled();
    let pane = opened.pane;
    let key = reset_key(pane, &shown.target);
    let ink = if ready { p.ink } else { p.ink_3 };
    let progress = s
        .windows
        .get(window)
        .holds
        .progress(&shown.target.hold_key())
        .or_else(|| {
            s.panes
                .quotas
                .preview
                .as_ref()
                .and_then(|(target, value)| (target == &shown.target).then_some(*value))
        });
    let visible = opened.visible.clone();
    let target = shown.target.clone();
    let border = if initial && opened.staged {
        p.picked_rule_strong
    } else {
        p.control_rule
    };
    let label = if s
        .panes
        .quotas
        .confirmation
        .ready(&target, crate::state::opened())
    {
        RESET_READY_LABEL.into()
    } else {
        shown.label
    };
    let control = row()
        .key(&key)
        .role("button")
        .label(label)
        .focusable(ready)
        .disabled(!ready)
        .keyboard_focus_only()
        .cursor(if ready {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .tab_index(super::BODY_TAB)
        .min_w(0.)
        .shrink()
        .h(CONTROL_LARGE)
        .px(S12)
        .gap(S8)
        .center_y()
        .radius(RADIUS_CONTROL)
        .clip_rounded(6.)
        .border(1., border)
        .border_layout()
        .on_visible_any(move |on, tx| {
            if on {
                visible.borrow_mut().insert(target.clone());
            } else {
                visible.borrow_mut().remove(&target);
            }
            tx.live_only();
        })
        .children(progress.map(|progress| {
            el().absolute(0., 0.)
                .w_frac(progress)
                .h_full()
                .fill(p.warn.alpha(0.20))
                .a11y_hidden()
        }))
        .child(icon(&icons::REFRESH_CCW, 14., p.ink_2).a11y_hidden())
        .child(
            words(shown.shown, 12., SEMIBOLD, ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    let control = if ready {
        let pointer = shown.target.clone();
        let keyboard = shown.target.clone();
        control
            .on_press(move |s: &mut App, tx: &mut Tx| activate_reset(s, pane, &shown.target, tx))
            .on_drag(move |s: &mut App, drag, tx| match drag.phase {
                Phase::Down => s.begin_reset_hold(
                    pane,
                    &pointer,
                    false,
                    Press::of_pointer(false, drag.clicks as usize),
                    tx,
                ),
                Phase::Up => {
                    s.release_reset(false, Some(&key), tx);
                }
                Phase::Move => {}
            })
            .on_key(move |s: &mut App, ev, tx| {
                if ev.key != Key::Enter || ev.mods != Mods::default() {
                    return false;
                }
                if !tx.key_repeat() {
                    let press = s.key_press(tx);
                    s.begin_reset_hold(pane, &keyboard, true, press, tx);
                }
                true
            })
            .on_key_up(move |s: &mut App, ev, tx| {
                ev.key == Key::Enter && s.release_reset(true, None, tx)
            })
            .on_physical_input(move |s: &mut App, input, tx| {
                if matches!(input, PhysicalInput::FocusLost) {
                    s.reset_focus_lost(tx);
                }
                false
            })
    } else {
        control
    };
    col()
        .gap(5.)
        .child(row().w_full().min_w(0.).child(control))
        .child(words(shown.warning, 12., REGULAR, p.ink_3).wrap())
        .children(shown.result.map(|result| ended(result, p)))
}

// A screen reader sends no release and cannot hold. Its first activation
// readies the control, and at a second on the same button the computer asks
// the person. The one after their answer spends the reset.
fn activate_reset(s: &mut App, pane: u64, target: &Target, tx: &mut Tx) {
    if !tx.assistive_press() || offering(s, tx.window_key(), pane, target).is_none() {
        tx.live_only();
        return;
    }
    crate::source::screen_reader::settle(s, tx.window_key());
    let busy = s.data.saved_resets.account_busy(target)
        || s.windows.get(tx.window_key()).holds.is_holding();
    let now = crate::gate::now(s);
    let clock = crate::shared_clock::now(s, tx);
    let state = &mut s.panes.quotas;
    match state.confirmation.activate(
        target,
        busy,
        &mut s.windows.get_mut(tx.window_key()).gate,
        now,
    ) {
        ResetActivation::Ignored => tx.live_only(),
        ResetActivation::Ready => {
            let wake = clock.seconds() + RESET_READY_FOR.as_secs_f64();
            state.confirmation_due = Some((wake, now + RESET_READY_FOR));
            tx.wake_at(clock.wake(wake));
        }
        ResetActivation::Submit => {
            state.confirmation_due = None;
            crate::source::place_writes::reset(s, target.clone());
        }
    }
}
