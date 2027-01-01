//! The dialog that updates this computer: the plan first, then how far the
//! update is, then how it ended. It draws what the shared run says
//! ([`crate::source::update`]) and owns only the backup's tick, so closing it
//! changes nothing about a run, and opening it again shows the same one.
//!
//! The input gate admits Update for exactly the plan and backup choice
//! drawn, and Stop update for exactly the run drawn.

use alfonso_core::panes::settings::updates::UPDATE_FROM_APP;
use alfonso_core::panes::setup::{Follow, part_in_progress};
use alfonso_core::panes::update::{self as rules, Act, Page};
use alfonso_core::wire::update_restart;
use rune::{Key, KeyEvent, Mods, Tx};

use super::{Dialog, SURFACE};
use crate::shown::Shown;
use crate::source::update::{Driver, Outside};
use crate::state::{App, Which, WindowId};

pub(super) mod drain;
mod draw;
pub(super) use draw::draw;
pub(crate) mod scenes;
#[cfg(any(test, feature = "tooling"))]
pub(crate) use drain::scenes::SCENES as DRAIN_SCENES;
#[cfg(not(any(test, feature = "tooling")))]
pub(crate) const DRAIN_SCENES: &[crate::Scene] = &[];
#[cfg(test)]
mod tests;

/// Close, or Cancel before anything runs. Every page has it, so the
/// keyboard can stay on it from one page to the next.
const CLOSE: &str = "update-close";
const START: &str = "update-start";
const STOP: &str = "update-stop";
const BACKUP: &str = "update-backup";
const OPEN_SETUP: &str = "update-open-setup";
/// How far an arrow key moves the list of parts.
const PARTS_STEP: f32 = 48.;

pub struct Opened {
    /// The person unticked the backup.
    no_backup: bool,
    /// The controls the last poll found on the page, to notice when one
    /// goes that has the keyboard.
    controls: Vec<String>,
    heard_waits: Vec<(String, u64)>,
    /// Keeps the part at work in sight in a long list.
    follow: Follow,
    followed: Option<u64>,
    /// The path and line left by a Show details press that failed.
    pub(crate) open_failure: crate::ui::open_failure::Slot,
}

fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match Shown::peek(&s.windows.get(which).dialog) {
        Some(Dialog::Update(opened)) => Some(opened),
        _ => None,
    }
}

/// Whether any window but `except` shows the dialog, also under another.
fn shown_elsewhere(s: &App, except: Option<WindowId>) -> bool {
    let update = |dialog: &Dialog| matches!(dialog, Dialog::Update(_));
    s.windows
        .ids()
        .into_iter()
        .filter(|window| Some(*window) != except)
        .any(|window| {
            let window = s.windows.get(window);
            Shown::peek(&window.dialog).as_ref().is_some_and(update)
                || Shown::peek(&window.covered_dialogs)
                    .iter()
                    .any(|(dialog, _)| update(dialog))
        })
}

/// Opens the dialog in the window pressed in, for the row about a run: over
/// the run that is on, or over the end that nobody has seen. Nothing is
/// started.
pub(crate) fn open(s: &mut App, tx: &mut Tx) {
    let read = Shown::peek(&s.data.update);
    if read.unseen_end().is_none() {
        return open_plan(s, tx);
    }
    // Refused for a reason that a newly read plan shows.
    if let Some(note) = read.run.as_ref().and_then(rules::Run::plan_again) {
        let run = s.run();
        s.update_run
            .read_plan(&mut s.data, s.live.as_ref(), run, Some(note));
    }
    show_over(s, s.windows.id_of(tx.window_key()));
}

/// Opens the dialog in the window pressed in: over the run that is on, or
/// over a plan read afresh. A plan or a result another window shows is
/// shown here too. Nothing is started.
pub(crate) fn open_plan(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    show(s, which);
}

fn show(s: &mut App, which: WindowId) {
    if !Driver::running(&s.data) && !shown_elsewhere(s, Some(which)) {
        let run = s.run();
        s.update_run
            .read_plan(&mut s.data, s.live.as_ref(), run, None);
    }
    show_over(s, which);
}

pub(crate) fn open_setup(s: &mut App, control: &str, tx: &mut Tx) {
    // Setup can ask which parts the person wants, but has no entry for an
    // arbitrary part. Open the same sheet as Settings' Run setup again.
    super::setup::start(s, alfonso_core::setup::inputs::Entry::RunAgain, control, tx);
}

/// Opens the dialog over what is known now, reading nothing.
fn show_over(s: &mut App, which: WindowId) {
    s.open_dialog(
        which,
        Dialog::Update(Box::new(Opened {
            no_backup: false,
            controls: Vec::new(),
            heard_waits: Vec::new(),
            follow: Follow::default(),
            followed: None,
            open_failure: Default::default(),
        })),
    );
}

fn key_of(act: &Act) -> &'static str {
    match act {
        Act::Close => CLOSE,
        Act::Start { .. } => START,
        Act::Stop(_) | Act::Stopping => STOP,
        Act::ReadPlan | Act::LookAgain => "update-try-again",
        Act::OpenSetup => OPEN_SETUP,
        Act::OpenLog => "update-details",
        Act::RestartAlfonso => "update-restart",
    }
}

/// The key of "Open its settings" for the part `module`.
fn settings_key(module: &str) -> String {
    format!("update-open-settings-{module}")
}

/// Closes the dialog and shows the settings of a part that waits for the
/// person's approval. A run goes on, and a plan can be read again.
fn open_settings(s: &mut App, module: String, tx: &mut Tx) {
    super::close(s, tx);
    crate::panes::settings::open(s, alfonso_core::panes::settings::Page::Module(module), tx);
}

fn act(s: &mut App, act: Act, tx: &mut Tx) {
    match act {
        Act::Close => super::close(s, tx),
        Act::Start { digest, backup } => start(s, &digest, backup, tx),
        Act::OpenSetup => {
            if offered(s, &Act::OpenSetup, tx) {
                open_setup(s, OPEN_SETUP, tx);
            }
        }
        Act::Stop(id) => stop(s, &id, tx),
        Act::Stopping => {}
        Act::ReadPlan => {
            let run = s.run();
            s.update_run
                .read_plan(&mut s.data, s.live.as_ref(), run, None);
            crate::ui::focus(tx, CLOSE);
        }
        Act::LookAgain => {
            let run = s.run();
            s.update_run.look_again(&mut s.data, s.live.as_ref(), run);
            crate::ui::focus(tx, CLOSE);
        }
        Act::OpenLog => {
            // Reading a file the person can read anyway changes nothing; a
            // window a script drives opens nothing.
            if !s.windows.get(tx.window_key()).gate.looks_only()
                && let Some(path) = Shown::peek(&s.data.update)
                    .run
                    .as_ref()
                    .and_then(|run| run.state.log_path())
                    .map(str::to_owned)
            {
                let window = s.windows.id_of(tx.window_key());
                super::setup::show_log(
                    s,
                    window,
                    crate::ui::open_failure::Target::UpdateLog,
                    &path,
                );
            }
        }
        Act::RestartAlfonso => super::restart::open(s, tx),
    }
}

fn offered(s: &App, act: &Act, tx: &Tx) -> bool {
    let read = Shown::peek(&s.data.update);
    rules::buttons(
        &page(s),
        read.run.as_ref(),
        backup_ticked(s, tx.window_key()),
    )
    .iter()
    .any(|button| button.act == *act)
}

/// Starts the update the press was drawn for: the plan `digest` names, with
/// or without a backup. A press drawn for a plan that is no longer the one
/// shown, or for one already used, spends nothing at the gate and starts
/// nothing.
fn start(s: &mut App, digest: &str, backup: bool, tx: &mut Tx) {
    if !Driver::may_begin(&s.data, digest, backup)
        || !s.allows(START, &rules::start_operation(digest, backup), tx)
    {
        return;
    }
    let run = s.run();
    let parent = crate::source::doctor::agent::parent_window(s);
    let started = s
        .update_run
        .start(&mut s.data, s.live.as_ref(), run, (digest, backup), parent);
    if started {
        // The key that pressed may still be down. Its repeats press nothing,
        // on this button or on Close.
        crate::ui::focus(tx, CLOSE);
    }
}

fn stop(s: &mut App, id: &str, tx: &mut Tx) {
    if !Driver::may_stop(&s.data, id) || !s.allows(STOP, &rules::stop_operation(id), tx) {
        return;
    }
    let run = s.run();
    if s.update_run.stop(&mut s.data, s.live.as_ref(), run, id) {
        crate::ui::focus(tx, CLOSE);
    }
}

fn backup_ticked(s: &App, which: impl Which) -> bool {
    opened(s, which).is_none_or(|opened| !opened.no_backup)
}

fn toggle_backup(s: &mut App, tx: &mut Tx) {
    let window = s.windows.get_mut(tx.window_key());
    if let Some(Dialog::Update(opened)) = &mut *window.dialog {
        opened.no_backup = !opened.no_backup;
    }
}

fn page(s: &App) -> Page<'_> {
    let read = Shown::peek(&s.data.update);
    rules::page(&read.plan, read.run.as_ref())
}

/// The keys that move the list of parts, wherever the keyboard is in the
/// dialog: none of its controls takes them.
fn scroll_parts(ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    match ev.key {
        Key::Up => tx.scroll_by(draw::PARTS, 0., -PARTS_STEP),
        Key::Down => tx.scroll_by(draw::PARTS, 0., PARTS_STEP),
        Key::PageUp => tx.scroll_page(draw::PARTS, -1),
        Key::PageDown => tx.scroll_page(draw::PARTS, 1),
        Key::Home => tx.scroll_to_instant(draw::PARTS, 0., 0.),
        Key::End => tx.scroll_to_bottom_instant(draw::PARTS),
        _ => return false,
    }
    true
}

/// Return while the dialog itself has the keyboard presses the plan's main
/// button, as the foot says. On every other page it does nothing.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if scroll_parts(ev, tx) {
        return true;
    }
    if ev.key != Key::Enter || ev.mods != Mods::default() || tx.focused() != Some(SURFACE) {
        return false;
    }
    let ticked = backup_ticked(s, tx.window_key());
    let page = page(s);
    let buttons = rules::buttons(&page, Shown::peek(&s.data.update).run.as_ref(), ticked);
    let main = rules::return_button(&page, &buttons);
    if let Some(main) = main.filter(|_| !tx.key_repeat()) {
        act(s, main.act, tx);
    }
    true
}

/// Takes what `ck` said, keeps the words the window says outside the dialog,
/// and moves the keyboard when a page change took the control it was on.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let run = s.run();
    let shown = shown_elsewhere(s, None);
    s.update_run.unwatched = !shown;
    let clock = crate::shared_clock::now(s, tx);
    let now_ms = (clock.seconds() * 1000.).round() as u64;
    let mut changed = s
        .update_run
        .take_at(&mut s.data, s.live.as_ref(), run, now_ms as i64);
    // Without a link the services may be stopped for an update that runs.
    let no_link = UPDATE_FROM_APP && crate::module_health::no_link::stays_away(s);
    s.update_run
        .find_running(&mut s.data, s.live.as_ref(), run, no_link);
    if shown {
        s.update_run.saw(&mut s.data);
    }
    changed |= drain::poll(s, which, clock, now_ms, shown, tx);
    changed |= outside(s, tx, clock, now_ms);
    if !shown {
        s.update_run.forget(&mut s.data);
    }
    settle_keyboard(s, which, tx);
    follow_parts(s, which, tx);
    changed
}

/// What the status bar, the title bar, the panes and the Updates page say of
/// the run, written only when it differs.
fn outside(s: &mut App, tx: &mut Tx, clock: crate::shared_clock::Now, now_ms: u64) -> bool {
    let link_up =
        Shown::peek(&s.data.link).is_connected() && !Shown::peek(&s.data.health).link_dropped();
    let shown = Shown::peek(&s.data.update).run.as_ref();
    let restarting = s.update_run.restart.look(
        shown.and_then(rules::Run::restart_state),
        link_up,
        clock.seconds(),
    );
    let ended = Shown::peek(&s.data.update).unseen_end();
    let line = shown.and_then(|run| run.outside_line_at(now_ms));
    let unfinished = shown.is_some_and(rules::unfinished);
    if let Some(run) = shown.filter(|run| run.over()) {
        let left = rules::end_row(run).filter(|_| unfinished);
        let read = Shown::peek(&s.data.update);
        let id = run.id().filter(|_| left.is_some());
        if read.left != left || read.left_run.as_deref() != id {
            let id = id.map(str::to_owned);
            let read = Shown::quiet(&mut s.data.update);
            read.left = left;
            read.left_run = id;
        }
    } else if shown.is_none()
        && let alfonso_core::wire::updates::Report::Snapshot(status) =
            &Shown::peek(&s.data.software).0
        && let Some(id) = alfonso_core::wire::updates::partly_installed(status)
        && Shown::peek(&s.data.update).left_run.as_deref() != Some(id)
    {
        // The app missed this run's stream. Keep any more specific account
        // of this same run that the dialog or the startup check already saw.
        let read = Shown::quiet(&mut s.data.update);
        read.left = Some(rules::remaining_parts());
        read.left_run = Some(id.to_owned());
    }
    let next = Outside {
        line,
        unfinished: ended.is_some() && unfinished,
        left: (Shown::peek(&s.data.update).left.clone())
            .filter(|_| crate::panes::settings::updates_page::says_unfinished(s)),
        ended,
        restarting,
    };
    if let Some(deadline) = s.update_run.restart.deadline() {
        tx.wake_at(clock.wake(deadline));
    }
    // Failed calls get their words on other threads. Only a window with a
    // connection of its own has such calls.
    if Shown::peek(&s.live).is_some() {
        update_restart::tell(s.update_run.restart.expected());
    }
    if *Shown::peek(&s.data.update_outside) == next {
        return false;
    }
    *s.data.update_outside = next;
    true
}

/// A page that comes without a press, such as the plan once it is read or
/// the end of a run, leaves the keyboard where it is. Only when the control
/// it was on went with the old page does it go to Close, and presses
/// nothing.
fn settle_keyboard(s: &mut App, which: WindowId, tx: &mut Tx) {
    if opened(s, which).is_none() {
        return;
    }
    let ticked = backup_ticked(s, which);
    let page = page(s);
    let backup = matches!(&page, Page::Review { plan, .. } if plan.backup.possible);
    let run = Shown::peek(&s.data.update).run.as_ref();
    let now: Vec<_> = rules::buttons(&page, run, ticked)
        .iter()
        .map(|button| key_of(&button.act).to_owned())
        .chain(backup.then(|| BACKUP.to_owned()))
        .chain(
            rules::stays(&page, run)
                .iter()
                .map(|part| settings_key(&part.module_id)),
        )
        .chain(
            Shown::peek(&s.data.update)
                .waiting
                .iter()
                .filter_map(|row| row.key.as_ref().map(drain::row_key)),
        )
        .collect();
    let Some(Dialog::Update(opened)) = Shown::quiet(&mut s.windows.get_mut(which).dialog) else {
        return;
    };
    let gone = tx.focused().is_some_and(|on| {
        let held = |keys: &[String]| keys.iter().any(|key| key == on);
        held(&opened.controls) && !held(&now)
    });
    opened.controls = now;
    if gone {
        crate::ui::focus(tx, CLOSE);
    }
}

/// Keeps the part at work in sight in a list too long for the window.
fn follow_parts(s: &mut App, which: WindowId, tx: &mut Tx) {
    if opened(s, which).is_none() {
        return;
    }
    let version = Shown::version(&s.data.update);
    let at_work = Shown::peek(&s.data.update)
        .run
        .as_ref()
        .and_then(|run| part_in_progress(&run.state));
    let now = tx.clock();
    let Some(Dialog::Update(opened)) = Shown::quiet(&mut s.windows.get_mut(which).dialog) else {
        return;
    };
    if opened.followed.replace(version) != Some(version)
        && let Some(at) = opened.follow.next(at_work, now)
    {
        tx.scroll_into_view_in(draw::PARTS, draw::part_key(at));
    }
}
