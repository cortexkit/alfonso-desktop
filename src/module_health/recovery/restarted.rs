//! CortexKit's service restarted under this copy on Windows or Linux and no
//! longer recognises it. The copy quits and has the installed one opened again
//! by itself, as soon as closing it loses nothing ([`crate::unfinished`]) and
//! the person has rested for a moment: what they type while no Alfonso is
//! open goes nowhere, or into the window behind it. Until then its windows
//! stay as they are, with a notice in place of the panes, and once nothing is
//! unfinished a page takes them whole. Neither comes over a text field that
//! has the keyboard, so the person can write on until this copy closes. The
//! rules and the words are core's ([`alfonso_core::service_restart`]).
//!
//! It happens once in this process, so a service that doesn't recognise the
//! next copy either never makes Alfonso close and open in a loop. A service
//! that crashes each time it has opened Alfonso could still do that, so a copy
//! it recognised for less than a minute writes the time down before it closes,
//! and the next one doesn't do it again for a while
//! ([`app_update::reopened_lately`]).
//!
//! The same goes for a copy that was opened while no service ran: the launcher
//! then starts the program itself, and the service that comes doesn't know it.
//!
//! In every other case the page of [`super`] stands, with its button. A press
//! on it goes the same way from here on ([`for_a_press`]).

use std::cell::Cell;
use std::time::Instant;

use alfonso_core::app_update::Unfinished;
use alfonso_core::gate::Operation;
use alfonso_core::service_restart::{self as rules, Next};
use alfonso_core::wire::Link;
use alfonso_core::wire::recognition::{Button, Recovery};
use rune::{Align, El, TextStyle, Tx, col, row, text};

#[cfg(test)]
pub(crate) mod tests;

use super::super::welcome::tile;
use super::super::whole::{self, Sheet};
use crate::icons;
use crate::panes::LINE_HEIGHT;
use crate::shown::Shown;
use crate::source::app_update;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{RADIUS_PANEL, S4, S12, S24};
use crate::ui::{REGULAR, SEMIBOLD, icon, pressable};

/// The page while nothing holds this copy up.
pub(crate) const REOPENING: &str = "reopening";
/// The notice's Open Alfonso again.
pub(crate) const OPEN_AGAIN: &str = "restarted-open-again";
/// The notice's list of what is unfinished.
pub(crate) const THINGS: &str = "restarted-unfinished";

/// How far this copy is with opening itself again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    /// The service still recognises it, as far as it knows.
    #[default]
    No,
    /// Something is unfinished.
    Waits,
    /// `ck` was asked to put a version in place that may wait.
    Asked,
    /// `ck` answered, and this copy quits as soon as nothing is unfinished.
    Answered(Next),
    /// `ck` gave no answer that can be read. The page comes, but never over
    /// something the person hasn't finished.
    Unanswered,
    /// It doesn't open itself: the page stands, for as long as this copy runs.
    Page,
}

#[derive(Debug, Default)]
pub(crate) struct Restarted {
    stage: Stage,
    /// What keeps it from closing now, as the last poll found it.
    unfinished: Vec<Unfinished>,
    /// The person pressed the notice's button: only work that must never be
    /// cut off still holds it up.
    pressed: bool,
    /// The service recognised this copy only for a moment, or never, since none
    /// ran as it was opened. It opens itself again only if the next copy will
    /// know of it.
    guarded: bool,
}

/// What no draw reads.
#[derive(Default)]
pub(crate) struct Clock {
    /// When Subconscious first recognised this process.
    recognised: Option<Instant>,
    /// This process found no service, before any had answered it.
    alone: bool,
    /// A service has answered this process.
    met: bool,
    /// Nothing was unfinished at the last poll either, and the person rested.
    ready: bool,
    /// Since when the service doesn't recognise this copy any more.
    forgotten: Option<Instant>,
    /// The person's own update from this copy was at work after that. They
    /// asked for what comes of it, so it waits for no one to come back.
    updated: bool,
    /// When a key or a button of the pointer last went down in any window.
    heard: Option<Instant>,
    /// The window in which an input method was putting a word together as it
    /// was last drawn. Rune hands the app no key of these.
    composing: Cell<Option<WindowId>>,
}

fn waits(state: &Restarted) -> bool {
    matches!(
        state.stage,
        Stage::Waits | Stage::Asked | Stage::Answered(_) | Stage::Unanswered
    )
}

/// Whether the windows stay as they are, with the notice, in place of the
/// page.
pub(crate) fn stands(s: &App) -> bool {
    matches!(&*s.data.link, Link::Recovery(Recovery::Installed)) && waits(&s.restarted)
}

/// A saved form can leave only after the writer confirmed that exact draft.
/// Unlike the general restart button it never discards another window's work.
pub(crate) fn after_draft(s: &mut App, window: crate::state::WindowId) -> bool {
    if !stands(s)
        || s.restarted.pressed
        || super::reopen::leaving(s)
        || !crate::unfinished::only_form(s, window)
    {
        return false;
    }
    s.close_dialog(window);
    for_a_press(s);
    true
}

/// Whether nothing holds this copy up any more, so that no window has to keep
/// anything in reach and the page says that Alfonso opens again. What the
/// person picked in the command list may still open a form, and a text field
/// that has the keyboard may still get words.
pub(crate) fn reopens(s: &App) -> bool {
    stands(s)
        && s.restarted.unfinished.is_empty()
        && !(s.windows.iter())
            .any(|window| window.pending_command.is_some() || window.writing.field.is_some())
}

/// The page for [`reopens`].
pub(crate) fn draw(s: &InWindow) -> El {
    let mark = tile(&s.palette, &icons::REFRESH_CCW);
    let sheet = Sheet::new(mark, rules::TITLE, rules::notice(&[]).line);
    whole::draw(s, REOPENING, Some(sheet), Vec::new(), true)
}

/// Whether the notice stands where window `which` would show its panes. A page
/// that works without the modules stays, and so does one that holds words of
/// the person's which closing Alfonso loses: they can still copy them there.
/// One stays as well for as long as a text field on it has the keyboard, since
/// the next letters would otherwise reach nothing.
pub(crate) fn replaces_view(s: &App, which: impl Which) -> bool {
    let window = s.windows.get(which);
    let writes = window.writing.field.is_some() && window.dialog.is_none();
    stands(s) && !writes && !s.view_of(which).works_alone() && !crate::unfinished::on_page(s, which)
}

/// What the status bar of window `which` says in place of the link. Where
/// neither the notice nor a bar for unapplied changes says what Alfonso waits
/// for, it says that as well.
pub(crate) fn status(s: &App, which: impl Which) -> Option<String> {
    if !stands(s) {
        return None;
    }
    if replaces_view(s, which) || crate::unfinished::in_a_bar(s, which) {
        return Some(rules::TITLE.into());
    }
    let line = rules::notice(&s.restarted.unfinished).line;
    Some(format!("{}. {line}", rules::TITLE))
}

/// Takes in what the arrivals said, before anything draws or decides from
/// them: from the frame that brings the news, either the notice stands or the
/// page.
pub(crate) fn look(s: &mut App) {
    let now = crate::gate::now(s);
    if s.data.recognised {
        clock(s).recognised.get_or_insert(now);
    }
    match Shown::peek(&s.data.link) {
        Link::Connecting => {}
        Link::Unavailable(_) => {
            let clock = clock(s);
            clock.alone |= !clock.met;
        }
        Link::Connected { .. } | Link::Recovery(_) => clock(s).met = true,
    }
    if !matches!(
        Shown::peek(&s.data.link),
        Link::Recovery(Recovery::Installed)
    ) || Shown::peek(&s.restarted).stage != Stage::No
    {
        return;
    }
    let clock = clock(s);
    clock.forgotten = Some(now);
    let long_enough = clock
        .recognised
        .is_some_and(|since| now.saturating_duration_since(since) >= rules::RECOGNISED_FOR);
    let guarded = !long_enough && (clock.alone || clock.recognised.is_some());
    // A window that a script drives sends nothing.
    let may = (long_enough || (guarded && !app_update::reopened_lately(s)))
        && !rune::quitting()
        && !s.windows.iter().any(|window| window.gate.looks_only());
    let unfinished = if may {
        crate::unfinished::list(s)
    } else {
        Vec::new()
    };
    if s.windows
        .iter()
        .any(|window| window.writing.field.is_some())
    {
        // An input method can be in the middle of a word there. The next
        // drawn frame says so.
        heard(s);
    }
    *s.restarted = Restarted {
        stage: if may { Stage::Waits } else { Stage::Page },
        unfinished,
        pressed: false,
        guarded,
    };
}

fn clock(s: &mut App) -> &mut Clock {
    &mut Shown::quiet(&mut s.window_place).restarted
}

/// A key or a button of the pointer went down in one of the windows.
pub(crate) fn heard(s: &mut App) {
    let now = crate::gate::now(s);
    clock(s).heard = Some(now);
}

/// Notes whether an input method is putting a word together in the window just
/// drawn. Only while this copy waits to close: it looks at all that is drawn.
pub(crate) fn frame_drawn(rt: &rune::Runtime<App>) {
    let s = &rt.state;
    if !waits(Shown::peek(&s.restarted)) {
        return;
    }
    let Some(window) = s.windows.id(rt.window_key()) else {
        return;
    };
    let composing = &Shown::peek(&s.window_place).restarted.composing;
    let composes = (rt.elements().iter()).any(|one| one.focused && one.preedit_range.is_some());
    if composes {
        composing.set(Some(window));
    } else if composing.get() == Some(window) {
        composing.set(None);
    }
}

/// Whether the person has let every window be for long enough. Until then the
/// window wakes when that could be so.
fn rests(s: &mut App, tx: &mut Tx) -> bool {
    let now = crate::gate::now(s);
    let composing = clock(s).composing.get();
    if composing.is_some_and(|window| s.windows.has(window)) {
        clock(s).heard = Some(now);
    }
    let Some(heard) = clock(s).heard else {
        return true;
    };
    let left = rules::IDLE_FOR.saturating_sub(now.saturating_duration_since(heard));
    if !left.is_zero() {
        tx.wake_after(left);
    }
    left.is_zero()
}

/// Whether the person is in one of the windows, or away for so long that this
/// copy closes all the same. On Wayland the next copy can't ask to open behind
/// the program they are in, and would take the keyboard from it.
fn is_back(s: &mut App, tx: &mut Tx) -> bool {
    if clock(s).updated {
        return true;
    }
    let now = crate::gate::now(s);
    let since = clock(s).forgotten.map_or(rules::AWAY_FOR, |since| {
        now.saturating_duration_since(since)
    });
    let behind = !Shown::peek(&s.window_place).uses_wayland();
    let active = (s.windows.iter()).any(|window| *Shown::peek(&window.window_active));
    let waits = rules::waits_for_return(behind, active, since);
    if let Some(remaining) = waits {
        tx.wake_after(remaining);
    }
    waits.is_none()
}

/// Whether this copy is closing by itself, and not for a press of the person.
pub(crate) fn leaves_by_itself(s: &App) -> bool {
    super::reopen::leaving(s) && !Shown::peek(&s.restarted).pressed
}

/// Goes on once every dialog and pane has taken what came for it. Rune can
/// hand the window more input after the frame's first poll, and polls again
/// then, so nothing is done before two polls in a row found nothing
/// unfinished: a form that opens with the very answer isn't closed by it. A
/// press on the button is not waited out: the person asked for it.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let held = Shown::peek(&s.restarted);
    if !waits(held) || rune::quitting() || super::reopen::leaving(s) {
        return false;
    }
    // What the person picked in the command list opens in a later poll.
    let opens = s
        .windows
        .iter()
        .any(|window| window.pending_command.is_some());
    let mut unfinished = crate::unfinished::list(s);
    let held_press = held.pressed;
    let held_guarded = held.guarded;
    if held_press {
        unfinished.retain(|one| one.at_work());
    }
    if unfinished.contains(&Unfinished::Update) {
        clock(s).updated = true;
    }
    let clear = unfinished.is_empty() && (held_press || (rests(s, tx) && is_back(s, tx)));
    let held = Shown::peek(&s.restarted);
    let changed = held.unfinished != unfinished;
    if changed {
        s.restarted.unfinished = unfinished;
    }
    let was_ready = std::mem::replace(&mut clock(s).ready, clear && !opens);
    if !clear || opens {
        return changed;
    }
    match Shown::peek(&s.restarted).stage {
        Stage::Asked | Stage::No | Stage::Page => return changed,
        Stage::Waits | Stage::Answered(_) | Stage::Unanswered if !was_ready => {
            tx.request_poll();
            s.wake_for_poll();
        }
        // A press on Restart, for a version that waits, is under way: its own
        // answer closes Alfonso, or this goes on after it.
        Stage::Waits if app_update::awaits_answer(s) => {}
        Stage::Waits => {
            if !app_update::note_reopening(s) && held_guarded {
                // Nothing would keep the next copy from doing the same.
                s.restarted.stage = Stage::Page;
                return true;
            }
            alfonso_core::log_line!("CortexKit restarted: Alfonso opens itself again");
            s.restarted.stage = Stage::Asked;
            app_update::open_again(s);
        }
        Stage::Answered(next) => super::reopen::leave_by_itself(s, next, tx),
        // The person asked for it.
        Stage::Unanswered if held_press => super::reopen::leave_by_itself(s, Next::Ask, tx),
        Stage::Unanswered => s.restarted.stage = Stage::Page,
    }
    true
}

/// `ck`'s one line, or none. Without an answer that can be read this copy
/// stays open, and the person decides on the page.
pub(crate) fn answered(s: &mut App, line: Option<&[u8]>) {
    if Shown::peek(&s.restarted).stage != Stage::Asked {
        return;
    }
    let next = rules::after(line);
    alfonso_core::log_line!("CortexKit restarted: ck says {next:?}");
    s.restarted.stage = next.map_or(Stage::Unanswered, Stage::Answered);
    clock(s).ready = false;
}

/// The page's Open Alfonso again was pressed, or the press on Start CortexKit
/// stands for it. The person decided, so nothing they left unfinished holds it
/// up, only work that must never be cut off. `ck` is asked first here as well,
/// since a version can wait for this very close.
pub(super) fn for_a_press(s: &mut App) {
    let mut unfinished = crate::unfinished::list(s);
    unfinished.retain(|one| one.at_work());
    *s.restarted = Restarted {
        stage: Stage::Asked,
        unfinished,
        pressed: true,
        guarded: false,
    };
    app_update::open_again(s);
}

/// The quit this copy asked for didn't happen. It doesn't try again.
pub(super) fn stayed_open(s: &mut App) {
    if waits(Shown::peek(&s.restarted)) {
        s.restarted.stage = Stage::Page;
    }
}

/// Open Alfonso again: the person gives up what the notice named as they
/// pressed.
fn press(s: &mut App, drawn: &[Unfinished], tx: &mut Tx) {
    if !stands(s)
        || super::reopen::leaving(s)
        || s.restarted.pressed
        || crate::unfinished::list(s) != drawn
        || !s.allows(OPEN_AGAIN, &Operation::open_installed(), tx)
    {
        return;
    }
    s.restarted.pressed = true;
    s.restarted.unfinished.retain(|one| one.at_work());
}

/// The notice has one tab stop in either direction. A separate press is
/// still needed to give up anything the person left unfinished.
pub(crate) fn tab(s: &App, mods: rune::Mods, tx: &mut Tx) -> bool {
    if mods.cmd
        || mods.alt
        || mods.ctrl
        || mods.logo
        || !rules::notice(&s.restarted.unfinished).button
    {
        return false;
    }
    crate::ui::focus(tx, OPEN_AGAIN);
    true
}

/// The notice in place of the panes, where it stands.
pub(crate) fn notice(s: &InWindow) -> Option<El> {
    replaces_view(s, s.id()).then(|| {
        let p = &s.palette;
        let unfinished = s.restarted.unfinished.clone();
        let words = rules::notice(&unfinished);
        let center = |words: &str, size, weight, color| {
            text(words)
                .font(TextStyle::new(size, weight).lh(size * LINE_HEIGHT))
                .color(color)
                .w_full()
                .align(Align::Center)
                .wrap()
        };
        let spoken = std::iter::once(format!("{}. {}", rules::TITLE, words.line))
            .chain(words.unfinished.iter().map(|one| (*one).to_owned()))
            .collect::<Vec<_>>()
            .join(" ");
        col()
            .key("no-link")
            .role("status")
            .label(spoken)
            .w_full()
            .h_full()
            .center()
            .radius(RADIUS_PANEL)
            .fill(p.sheet)
            .border(1., p.rule)
            .border_layout()
            .child(
                col()
                    .w_full()
                    .max_w(480.)
                    .px(S24)
                    .items_center()
                    .gap(S12)
                    .child(icon(&icons::REFRESH_CCW, 28., p.ink_3).a11y_hidden())
                    .child(center(rules::TITLE, 18., SEMIBOLD, p.ink).a11y_hidden())
                    .child(center(words.line, 14., REGULAR, p.ink_2).a11y_hidden())
                    .children((!words.unfinished.is_empty()).then(|| {
                        col().key(THINGS).w_full().gap(S4).a11y_hidden().children(
                            words
                                .unfinished
                                .iter()
                                .map(|one| center(one, 14., REGULAR, p.ink)),
                        )
                    }))
                    .children(words.button.then(|| {
                        // A press begun on one list never lands on the button
                        // of another.
                        let list = format!("restarted-button-{unfinished:?}");
                        row().key(list).pt(S4).center_y().child(pressable(
                            action::pointer_focus(
                                p,
                                Button::OpenAgain.label(),
                                Weight::Primary,
                                Size::Form,
                                None,
                                true,
                            )
                            .key(OPEN_AGAIN),
                            move |s: &mut App, tx: &mut Tx| press(s, &unfinished, tx),
                        ))
                    })),
            )
    })
}

/// The notice over what a scene made unfinished, for a picture.
#[cfg(any(feature = "tooling", test))]
pub(crate) fn scene(s: &mut App) {
    *s.data.link = Link::Recovery(Recovery::Installed);
    *s.restarted = Restarted {
        stage: Stage::Waits,
        unfinished: crate::unfinished::list(s),
        pressed: false,
        guarded: false,
    };
}

/// The page, while `ck` is asked how the installed copy opens.
#[cfg(any(feature = "tooling", test))]
pub(crate) fn scene_asked(s: &mut App) {
    scene(s);
    s.restarted.stage = Stage::Asked;
}
