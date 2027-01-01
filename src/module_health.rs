//! The pages that take the whole window while nothing else in it could work:
//! which one stands ([`page`]), what may stand over it ([`stands_over`]), and
//! the ways from it back to the workspace. What the window showed before stays
//! as it was behind such a page, undrawn, and comes back once the page goes.
//! Also the way from the status bar to the page about CortexKit's modules on
//! this computer. Only a live window can start another connection.

use alfonso_core::panes::welcome::Welcome;
use alfonso_core::stack::{self, Case, Start};
use alfonso_core::views::STATUS_PAGE_PLACE;
use alfonso_core::wire::Link;
use alfonso_core::wire::copy_refused::Refusal;
use alfonso_core::wire::recognition::Recovery;
use alfonso_core::wire::reconnect::outage::{Lost, Stage};
use alfonso_core::wire::reconnect::{self, Unlinked};
use rune::{Cx, El, Tx, el};

use self::no_link::NoLink;
use crate::dialog::Dialog;
use crate::shell::VIEW_INSET;
use crate::shown::Shown;
use crate::state::{App, InWindow, Which};

pub(crate) mod copy_refused;
pub(crate) mod machine;
pub(crate) mod no_link;
pub(crate) mod recovery;
pub(crate) mod scenes;
#[cfg(test)]
mod tests;
pub(crate) mod welcome;
mod whole;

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

/// The page that takes the whole window.
#[derive(Clone, Copy)]
pub(crate) enum Page<'a> {
    /// Subconscious doesn't recognise this copy of Alfonso ([`recovery`]).
    Unrecognised(&'a Recovery),
    /// This copy is about to open itself again and loses nothing by it
    /// ([`recovery::restarted`]).
    Reopening,
    /// CortexKit recognizes the app but may not start its workspace here.
    Machine,
    /// CortexKit isn't set up here ([`welcome`]).
    Welcome(Welcome),
    /// CortexKit refuses what this copy asks for ([`copy_refused`]).
    Refused(&'a Refusal),
    /// CortexKit hasn't finished checking this copy, and no module has answered it.
    StillChecking,
    NoLink(NoLink<'a>),
}

/// The page that takes every window now, if one does. This is the one place
/// that decides it. Where several could, the first here stands. Setup that is a
/// window's whole content stands in front of all of them, in that window alone
/// ([`welcome::covers`]).
pub(crate) fn page(s: &App) -> Option<Page<'_>> {
    recovery::shows(s)
        .map(Page::Unrecognised)
        .or_else(|| recovery::restarted::reopens(s).then_some(Page::Reopening))
        .or_else(|| s.data.machine.shows().then_some(Page::Machine))
        .or_else(|| welcome::shows(s).map(Page::Welcome))
        .or_else(|| copy_refused::stands(s).map(Page::Refused))
        // A service that stops while it checks this copy never finishes, and
        // that page has nothing to press. So a lost connection comes first.
        .or_else(|| no_link::stands(s).map(Page::NoLink))
        .or_else(|| (*s.data.copy_still_checking).then_some(Page::StillChecking))
}

/// Whether a page takes the window, and the workspace waits behind it.
pub(crate) fn takes_window(s: &App) -> bool {
    page(s).is_some()
}

/// Whether `dialog` stands over `page`. Any other dialog belongs to the
/// workspace and waits with it.
fn stands_over(page: &Page<'_>, dialog: &Dialog) -> bool {
    match (page, dialog) {
        (_, Dialog::Doctor(_)) => true,
        // A copy that isn't recognised can neither run an update nor be asked
        // to restart into one, and its page hides a setup drawn as a sheet.
        (Page::Unrecognised(_), _) => false,
        (
            _,
            Dialog::Setup(_)
            | Dialog::Update(_)
            | Dialog::RestartAlfonso(_)
            | Dialog::CloseAlfonso(_),
        ) => true,
        _ => false,
    }
}

/// Whether the dialog open in window `which` stands over the page there.
pub(crate) fn dialog_stands_over(s: &App, which: impl Which) -> bool {
    page(s).is_some_and(|page| {
        (s.windows.get(which).dialog.as_ref()).is_some_and(|dialog| stands_over(&page, dialog))
    })
}

/// Whether the page hides the dialog open in the window `tx` runs in, so that
/// dialog holds no keyboard. In front of the page for a copy that isn't
/// recognised setup stands only as the whole window, and has the keyboard only
/// then.
pub(crate) fn hides_dialog(s: &App, tx: &Tx) -> bool {
    let Some(page) = page(s) else {
        return false;
    };
    match &*s.windows.get(tx.window_key()).dialog {
        None => false,
        Some(Dialog::Setup(_)) if matches!(page, Page::Unrecognised(_)) => {
            tx.focus_within(recovery::RECOVERY)
        }
        Some(dialog) => !stands_over(&page, dialog),
    }
}

/// `page` as the whole window, with the dialog that stands over it in `layer`.
fn draw(s: &InWindow, cx: &mut Cx<App>, page: Page<'_>, layer: &mut Vec<El>) -> El {
    whole::dialog(s, cx, &page, layer);
    match page {
        Page::Unrecognised(state) => recovery::draw(s, state),
        Page::Reopening => recovery::restarted::draw(s),
        Page::Machine => machine::draw(s),
        Page::Welcome(welcome) => welcome::draw(s, welcome),
        Page::Refused(refusal) => copy_refused::draw(s, refusal),
        Page::StillChecking => copy_refused::draw_still_checking(s),
        Page::NoLink(page) => no_link::draw(s, page),
    }
}

/// Whether the page that stands offers the doctor under [`DOCTOR_BUTTON`].
pub(crate) fn offers_doctor(s: &App) -> bool {
    match page(s) {
        Some(Page::Refused(_)) => true,
        Some(Page::NoLink(page)) => page.offers_doctor(),
        _ => false,
    }
}

/// Whether the notice of [`replacement`] stands where window `which` would
/// show its panes: the one case in which nothing works and the window keeps
/// its frame, because something unfinished in it has to stay in reach.
pub(crate) fn replaces_view(s: &App, which: impl Which) -> bool {
    recovery::restarted::replaces_view(s, which)
}

/// Whether window `which` draws none of its panes for one of the reasons this
/// file knows, so nobody sees what is in them.
pub(crate) fn hides_panes(s: &App, which: impl Which) -> bool {
    welcome::covers(s, which) || replaces_view(s, which)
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
    if s.windows.get(which).gate.looks_only() || *Shown::peek(&s.data.trying_link) {
        return;
    }
    let broke = no_link::lost(s) == Some(Lost::Broke);
    if let Some(live) = &*s.live
        // The connection that broke is the client's to make anew: there is no
        // first try to repeat.
        && if broke { live.connect_anew() } else { live.connect_now() }
    {
        *s.data.trying_link = true;
    }
}

/// The notice in place of the panes, where it stands ([`replaces_view`]).
pub(crate) fn replacement(s: &InWindow) -> Option<El> {
    let notice = recovery::restarted::notice(s)?;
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

/// Takes in what the arrivals said of the connection, before anything draws or
/// decides from them, and wakes the window for when a page comes or changes by
/// itself. Every window polls, so each has its own wake. Returns whether the
/// window has to draw something else.
pub(crate) fn follow(s: &mut App, tx: &mut Tx) -> bool {
    let before = crate::shown::write_stamp();
    machine::poll(s, tx);
    recovery::restarted::look(s);
    let now = crate::gate::now(s);
    let mut watch = Shown::peek(&s.outage).watch;
    let lost = no_link::lost(s);
    let broke = lost == Some(Lost::Broke);
    let stage = watch.look(lost, lost.is_none() && !takes_window(s), now);
    if Shown::peek(&s.outage).stage != stage {
        s.outage.stage = stage;
    }
    Shown::quiet(&mut s.outage).watch = watch;
    if let Some(at) = watch.deadline() {
        tx.wake_after(at.saturating_duration_since(now));
    }
    // Nobody knows yet why the connection stays away. An update that restarts
    // the service is reason enough, and `ck` is asked once that is over.
    if broke && stage != Stage::Kept && !Shown::peek(&s.data.update_outside).restarting {
        read_status(s, tx);
        // The connection comes back without a word of ours, so nothing else
        // wakes the window to ask again.
        if let Some(next) = read_status_again(s, tx) {
            tx.wake_after(next);
        }
    }
    // In every window at once, before anything takes an answer that a press in
    // the workspace waits for. A window the system doesn't draw now would hear
    // of the page only later. Setup may stand in front of the page, and what
    // was pressed in it stays: where it doesn't, the page says so itself as it
    // mounts.
    let first = [no_link::TRY_NOW, START_BUTTON, CANCEL_START];
    let on_first = tx.focused().is_some_and(|key| first.contains(&key));
    Shown::quiet(&mut s.outage).on_first = on_first;
    let hides = takes_window(s);
    if hides && !Shown::peek(&s.outage).hid {
        for window in s.windows.ids() {
            if !matches!(
                Shown::peek(&s.windows.get(window).dialog),
                Some(Dialog::Setup(_))
            ) {
                crate::gate::workspace_hidden(s, window);
            }
        }
    }
    Shown::quiet(&mut s.outage).hid = hides;
    // Rune forgets where a list stood once it isn't drawn. While the workspace
    // waits, it keeps each place, and gives them back in the frame that draws
    // the workspace again.
    let window = tx.window_key();
    let waits = welcome::covers(s, window);
    let kept = &mut s.windows.get_mut(window).scrolls_kept;
    if *kept != waits {
        *kept = waits;
        tx.keep_scrolls(waits);
    }
    crate::shown::write_stamp() != before
}

/// Asks the installed `ck` whether the service runs, once each time the
/// connection is lost. A window a script drives starts no program of its own.
fn read_status(s: &mut App, tx: &Tx) {
    if !s.windows.get(tx.window_key()).gate.looks_only() {
        let now = crate::gate::now(s);
        s.service.read_status(
            &mut s.data,
            s.live.as_ref(),
            crate::instance::Run::current(),
            now,
        );
    }
}

/// Asks it again after a while, for as long as the page for no connection is in
/// sight: a service that `ck` still saw running can be stopped by now, and the
/// page then offers to start it. Returns how long until the next question.
fn read_status_again(s: &mut App, tx: &Tx) -> Option<std::time::Duration> {
    if s.windows.get(tx.window_key()).gate.looks_only()
        || !tx.window_visible()
        || !matches!(page(s), Some(Page::NoLink(_)))
    {
        return None;
    }
    let now = crate::gate::now(s);
    let run = crate::instance::Run::current();
    Some(s.service.read_status_again(s.live.as_ref(), run, now))
}

/// Reads whether the service runs after a failed try, and tries to connect as
/// soon as a start brought it up.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    recovery::reopen::poll(s, tx);
    let changed = s.service.take(&mut s.data);
    if matches!(s.data.stack.start, Start::Failed | Start::Refused) {
        recovery::reopen::forget_start(s);
    }
    match no_link::lost(s) {
        Some(Lost::Failed(_)) => {
            read_status(s, tx);
            // Each try to connect wakes the window, and they come more often.
            read_status_again(s, tx);
        }
        // [`follow`] asks, once the connection stays away.
        Some(Lost::Broke) => {}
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
    let Some(Page::NoLink(NoLink::Service(
        from @ (Case::NotRunning | Case::StoppedByPerson | Case::DidntStart | Case::Refused),
    ))) = page(s)
    else {
        return;
    };
    if !s.allows(START_BUTTON, &stack::start_operation(), tx) {
        return;
    }
    if s.service.start(
        &mut s.data,
        s.live.as_ref(),
        crate::instance::Run::current(),
    ) {
        recovery::reopen::allow_after_start(s);
        s.outage.starting_from = Some(from);
        crate::ui::focus_when_shown(tx, START_BUTTON);
    }
}

/// Stops waiting for a start. It sends nothing: the start goes on, since
/// the service manager's call can't be interrupted. What the press on Start
/// CortexKit covered after the start is given up.
fn cancel_start(s: &mut App, tx: &mut Tx) {
    recovery::reopen::forget_start(s);
    s.service.cancel(&mut s.data);
    s.outage.starting_from = None;
    crate::ui::focus_when_shown(tx, START_BUTTON);
}
