//! The window's link notice, drawn from the reports the window already
//! follows, and the way from the status bar to the page about CortexKit's
//! modules on this computer. Only a live window can start another
//! connection. When CortexKit is installed here but its background service
//! isn't running, the notice says so and offers to start it. Where
//! CortexKit isn't set up at all, the welcome takes the whole window, and
//! where Subconscious doesn't recognise this copy of Alfonso, a page of its
//! own does. A copy it refuses only once the workspace is open gets a notice
//! in place of the panes ([`copy_refused`]).

use alfonso_core::panes::doctor::CalledFrom;
use alfonso_core::stack::{self, Case, Start};
use alfonso_core::views::STATUS_PAGE_PLACE;
use alfonso_core::wire::Link;
use alfonso_core::wire::reconnect::{self, Notice, Retry, Unlinked};
use rune::{Align, Color, El, Icon, TextStyle, Tx, col, el, row, text};

use crate::panes::LINE_HEIGHT;
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{CONTROL_SMALL, RADIUS_CONTROL, S4, S8, S12, S24};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, icon, label, pressable};
use crate::{icons, palette::Palette, shell::VIEW_INSET};

pub(crate) mod copy_refused;
pub(crate) mod recovery;
pub(crate) mod scenes;
#[cfg(test)]
mod tests;
pub(crate) mod welcome;

pub(crate) const DOCTOR_BUTTON: &str = "no-link-call-doctor";
/// Start CortexKit, and Try again after a start that didn't bring it up.
pub(crate) const START_BUTTON: &str = "no-link-start";
pub(crate) const CANCEL_START: &str = "no-link-cancel-start";

pub(crate) fn unlinked(s: &App) -> Option<Unlinked<'_>> {
    reconnect::unlinked(
        s.model.source,
        s.live.is_some() || *s.connection_scene,
        &s.data.link,
    )
}

pub(crate) fn offers_doctor(s: &App, which: impl Which) -> bool {
    copy_refused::replaces_view(s, which)
        || !s.data.update_outside.restarting
            && unlinked(s).is_some_and(|link| {
                link.replaces_view(s.view_of(which).works_alone())
                    && link.notice(*s.data.trying_link).doctor.is_some()
            })
}

/// Whether the notice of [`replacement`] stands where the panes would, so
/// no pane is drawn.
pub(crate) fn replaces_view(s: &App, which: impl Which) -> bool {
    recovery::restarted::replaces_view(s, which)
        || copy_refused::replaces_view(s, which)
        || unlinked(s).is_some_and(|link| link.replaces_view(s.view_of(which).works_alone()))
}

/// Whether the page about the modules can be opened: once a connection has
/// been made, as the status bar's words offer it.
pub(crate) fn opens(s: &App) -> bool {
    s.data.link.is_connected()
}

/// Shows the page about the modules on the press of the status bar's words.
/// The press also leaves the old place, as a press on the rail does.
pub(crate) fn open(s: &mut App, tx: &mut Tx) {
    if opens(s) {
        s.press_view(STATUS_PAGE_PLACE, tx);
    }
}

pub(crate) fn connect_now(s: &mut App, which: impl Which) {
    // Connecting needs no write authorization, but a window running a script
    // for pictures must not add tries to its normal schedule.
    if !s.windows.get(which).gate.looks_only()
        && let Some(live) = &*s.live
        && live.connect_now()
    {
        *s.data.trying_link = true;
    }
}

pub(crate) fn replacement(s: &InWindow) -> Option<El> {
    let notice = recovery::restarted::notice(s)
        .or_else(|| copy_refused::notice(s))
        .or_else(|| {
            let link = unlinked(s)?;
            link.replaces_view(s.view().works_alone()).then(|| {
                if s.data.update_outside.restarting {
                    notice(Notice::restarting(), &s.palette)
                } else {
                    service_notice(service_case(s, link), &s.palette)
                        .unwrap_or_else(|| notice(link.notice(*s.data.trying_link), &s.palette))
                }
            })
        })?;
    Some(
        el().key("view")
            .grow(1.)
            .shrink()
            .min_w(0.)
            .h_full()
            .pr(VIEW_INSET)
            .child(notice),
    )
}

/// Which notice stands in place of the panes: after a failed try, what the
/// installed `ck` says of the service decides it. Before the first try has
/// answered, the notice is the usual one.
fn service_case(s: &App, link: Unlinked<'_>) -> Case {
    match link {
        Unlinked::Unavailable(_) => stack::case(s.data.stack.here, s.data.stack.start),
        Unlinked::Connecting => Case::Usual,
    }
}

/// Reads whether the service runs once each time the link is lost, and
/// tries to connect as soon as a start brought it up.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    recovery::reopen::poll(s, tx);
    let changed = s.service.take(&mut s.data);
    if matches!(s.data.stack.start, Start::Failed | Start::Refused) {
        recovery::reopen::forget_start(s);
    }
    match unlinked(s) {
        Some(Unlinked::Unavailable(_)) => {
            // A window a script drives starts no program of its own.
            if !s.windows.get(tx.window_key()).gate.looks_only() {
                s.service.read_status(
                    &mut s.data,
                    s.live.as_ref(),
                    crate::instance::Run::current(),
                );
            }
        }
        // Subconscious answered, so its service runs, even where it doesn't
        // recognise this copy of Alfonso: a start under way is over, and
        // `ck` is asked nothing.
        _ if matches!(*s.data.link, Link::Connected { .. } | Link::Recovery(_)) => {
            s.service.linked(&mut s.data);
        }
        _ => {}
    }
    if std::mem::take(&mut s.service.connect_due) {
        connect_now(s, tx.window_key());
    }
    changed
}

/// Start CortexKit and its Try again: the input gate admits the press, then
/// the installed `ck` starts the service and waits for it. The same press
/// covers opening the installed copy of Alfonso, if Subconscious then says that
/// it doesn't recognise this one.
fn start(s: &mut App, tx: &mut Tx) {
    if s.data.update_outside.restarting {
        return;
    }
    if !matches!(
        unlinked(s).map(|link| service_case(s, link)),
        Some(Case::NotRunning | Case::StoppedByPerson | Case::DidntStart | Case::Refused)
    ) {
        return;
    }
    if !s.allows(START_BUTTON, &stack::start_operation(), tx) {
        return;
    }
    if s.service.start(
        &mut s.data,
        s.live.as_ref(),
        crate::instance::Run::current(),
    ) {
        recovery::reopen::allow_after_start(s);
        crate::ui::focus_when_shown(tx, CANCEL_START);
    }
}

/// Stops waiting for a start. It sends nothing: the start goes on, since
/// the service manager's call can't be interrupted. What the press on Start
/// CortexKit covered after the start is given up.
fn cancel_start(s: &mut App, tx: &mut Tx) {
    recovery::reopen::forget_start(s);
    s.service.cancel(&mut s.data);
    crate::ui::focus_when_shown(tx, START_BUTTON);
}

/// The notice about the service for `case`, or none where the usual notice
/// stands: CortexKit answers slowly or the app can't tell. Where CortexKit
/// isn't set up, the welcome stands in place of the whole window
/// ([`welcome`]), and there is nothing to start.
fn service_notice(case: Case, p: &Palette) -> Option<El> {
    let doctor = (
        stack::OPEN_DOCTOR,
        DOCTOR_BUTTON,
        open_doctor as fn(&mut App, &mut Tx),
    );
    let (glyph, glyph_ink, title, reason, buttons): (_, _, _, _, Vec<ServiceButton>) = match case {
        Case::Usual | Case::NotSetUp => return None,
        Case::NotRunning | Case::StoppedByPerson => (
            &icons::PLAY,
            p.ink_3,
            if case == Case::StoppedByPerson {
                stack::STOPPED
            } else {
                stack::NOT_RUNNING
            },
            if case == Case::StoppedByPerson {
                stack::STOPPED_REASON
            } else {
                stack::NOT_RUNNING_REASON
            },
            vec![
                ServiceButton::main(stack::START, START_BUTTON, start),
                ServiceButton::plain(doctor),
            ],
        ),
        Case::Starting => (
            &icons::LOADER_CIRCLE,
            p.ink_3,
            stack::STARTING_TITLE,
            stack::STARTING_REASON,
            vec![
                ServiceButton::waiting(stack::STARTING),
                ServiceButton::plain((stack::CANCEL, CANCEL_START, cancel_start)),
            ],
        ),
        Case::DidntStart | Case::Refused => (
            &icons::CIRCLE_ALERT,
            p.danger,
            stack::DIDNT_START,
            if case == Case::Refused {
                stack::REFUSED_REASON
            } else {
                stack::DIDNT_START_REASON
            },
            vec![
                ServiceButton::main(doctor.0, doctor.1, doctor.2),
                ServiceButton::plain((stack::TRY_AGAIN, START_BUTTON, start)),
            ],
        ),
    };
    Some(notice_box(
        p,
        440.,
        (glyph, glyph_ink),
        title,
        reason,
        None,
        buttons,
    ))
}

/// A notice in place of the panes, its words in a column at most `width` wide:
/// its icon and that icon's colour, its title, one paragraph, the command it
/// names where it names one, and its buttons.
fn notice_box(
    p: &Palette,
    width: f32,
    (glyph, glyph_ink): (&'static Icon, Color),
    title: &str,
    reason: &str,
    command: Option<(&str, El)>,
    buttons: Vec<ServiceButton>,
) -> El {
    let (command, command_row) = command.unzip();
    let spoken = [
        Some(format!("{title}. {reason}")),
        command.map(str::to_owned),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");
    let center = |words: &str, size, weight, color| {
        text(words)
            .font(TextStyle::new(size, weight).lh(size * LINE_HEIGHT))
            .color(color)
            .w_full()
            .align(Align::Center)
            .wrap()
    };
    col()
        .key("no-link")
        .role("status")
        .label(spoken)
        .w_full()
        .h_full()
        .center()
        .radius(12.)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .child(
            col()
                .w_full()
                .max_w(width)
                .px(S24)
                .items_center()
                .gap(S12)
                .child(icon(glyph, 28., glyph_ink).a11y_hidden())
                .child(center(title, 18., SEMIBOLD, p.ink).a11y_hidden())
                .child(
                    center(reason, 14., REGULAR, p.ink_2)
                        .key("no-link-reason")
                        .a11y_hidden(),
                )
                .children(command_row)
                .child(
                    row()
                        .pt(S4)
                        .gap(S8)
                        .center_y()
                        .children(buttons.into_iter().map(|button| button.draw(p))),
                ),
        )
}

/// A button on the notice about the service, it can be one of three kinds: the
/// filled main one, a plain one with an edge, or one that waits.
struct ServiceButton {
    words: &'static str,
    key: Option<&'static str>,
    main: bool,
    press: Option<fn(&mut App, &mut Tx)>,
}

impl ServiceButton {
    fn main(words: &'static str, key: &'static str, press: fn(&mut App, &mut Tx)) -> Self {
        Self {
            words,
            key: Some(key),
            main: true,
            press: Some(press),
        }
    }

    fn plain((words, key, press): (&'static str, &'static str, fn(&mut App, &mut Tx))) -> Self {
        Self {
            words,
            key: Some(key),
            main: false,
            press: Some(press),
        }
    }

    fn waiting(words: &'static str) -> Self {
        Self {
            words,
            key: None,
            main: true,
            press: None,
        }
    }

    /// The main button while its last press is under way: it takes no other,
    /// but keeps the keyboard for the next.
    fn busy(words: &'static str, key: &'static str) -> Self {
        Self {
            key: Some(key),
            ..Self::waiting(words)
        }
    }

    fn draw(self, p: &Palette) -> El {
        let (fill, ink) = match (self.main, self.press.is_some()) {
            (_, false) => (p.sheet_3, p.ink_3),
            (true, true) => (p.main_fill, p.main_ink),
            (false, true) => (p.sheet, p.ink),
        };
        let keyed = self.key.is_some();
        let mut button = row()
            .role("button")
            .label(self.words)
            .h(30.)
            .px(14.)
            .radius(RADIUS_CONTROL)
            .center()
            .fill(fill)
            .child(label(self.words, 13., MEDIUM, ink).a11y_hidden());
        if let Some(key) = self.key {
            button = button.key(key);
        }
        if !self.main {
            button = button.border(1., p.control_rule).border_layout();
        }
        match self.press {
            Some(press) => pressable(
                button.focusable(true).hover(if self.main {
                    fill.alpha(0.9)
                } else {
                    p.sheet_2
                }),
                press,
            ),
            // Rune takes the keyboard off a disabled control, so one that
            // keeps it is only said to be unavailable.
            None if keyed => button.focusable(true).aria_disabled(true),
            None => button.disabled(true).focusable(false),
        }
    }
}

fn notice(notice: Notice<'_>, p: &Palette) -> El {
    let Notice {
        title,
        reason,
        retry,
        doctor,
    } = notice;
    let center = |words: &str, size, weight, color| {
        text(words)
            .font(TextStyle::new(size, weight).lh(size * LINE_HEIGHT))
            .color(color)
            .w_full()
            .align(Align::Center)
            .wrap()
    };
    col()
        .key("no-link")
        .role("status")
        .label(format!("{title}. {reason}"))
        .w_full()
        .h_full()
        .center()
        .radius(12.)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .child(
            col()
                .w_full()
                .max_w(420.)
                .px(S24)
                .items_center()
                .gap(S12)
                .child(icon(&icons::UNPLUG, 28., p.ink_3))
                .child(center(title, 18., SEMIBOLD, p.ink))
                .child(center(reason, 14., REGULAR, p.ink_2).key("no-link-reason"))
                .children(retry.into_iter().flat_map(|retry| {
                    [
                        center(retry.after, 12.5, REGULAR, p.ink_3),
                        row()
                            .center_y()
                            .gap(S8)
                            .child(retry_button(retry, p))
                            .children(doctor.map(|label| doctor_button(label, p))),
                    ]
                })),
        )
}

fn retry_button(retry: Retry, p: &Palette) -> El {
    let button = notice_button("connect-now", retry.label, p.ink)
        .border(1., p.rule)
        .border_layout()
        .fill(p.sheet);
    if retry.disabled {
        button.disabled(true).focusable(false)
    } else {
        pressable(button.hover(p.sheet_2), |s, tx| {
            connect_now(s, tx.window_key())
        })
    }
}

fn doctor_button(words: &'static str, p: &Palette) -> El {
    pressable(
        notice_button(DOCTOR_BUTTON, words, p.sheet)
            .fill(p.notice_main_fill)
            .hover(p.notice_main_fill.alpha(0.9)),
        open_doctor,
    )
}

fn open_doctor(s: &mut App, tx: &mut Tx) {
    if offers_doctor(s, tx.window_key()) {
        s.open_doctor(
            tx.window_key(),
            CalledFrom::CantReach,
            None,
            Some(crate::dialog::doctor::ReturnTo::Notice),
        );
    }
}

fn notice_button(key: &'static str, words: &'static str, ink: Color) -> El {
    row()
        .key(key)
        .role("button")
        .label(words)
        .focusable(true)
        .h(CONTROL_SMALL)
        .px(S8)
        .radius(RADIUS_CONTROL)
        .center()
        .child(
            label(words, 12., REGULAR, ink)
                .font(TextStyle::new(12., REGULAR).lh(12. * LINE_HEIGHT)),
        )
}
