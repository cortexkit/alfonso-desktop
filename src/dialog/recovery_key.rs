//! The one dialog that creates, replaces or repairs the vault's recovery
//! key, opened from the strip at the top of Sign-ins & keys. Its steps and
//! what each answer does are core's ([`alfonso_core::sign_ins::recovery`]);
//! this file draws them and turns each press into exactly the change the
//! input gate let through, once.
//!
//! The words are never part of the dialog's own state: the window holds
//! them apart ([`crate::state::WindowState`]'s `recovery_words`), shows them
//! in the grid that can't be selected or copied, and wipes them when the
//! dialog moves past them or closes.

use alfonso_core::sign_ins::recovery::{self as rules, Ids, Intent, Step, words};
use alfonso_core::wire::recovery::{self as wire, Prepared};
use rune::{Color, Cursor, El, Tx, col, text};

use super::recovery_one_key::{self, Asked};
use super::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Weight, foot_action};
use crate::panes::sign_ins::recovery::{self as page, Call, Purpose};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{BODY, RADIUS_CARD, S10, S12, S16, TEXT};

/// How wide the dialog stands, wide enough for four columns of words.
pub(super) const WIDTH: f32 = 560.;

pub(crate) const CONTINUE: &str = "recovery-continue";
pub(crate) const WRITTEN: &str = "recovery-written";
pub(crate) const RESTART: &str = "recovery-restart";
pub(crate) const START_AGAIN: &str = "recovery-start-again";
pub(crate) const FINISH: &str = "recovery-finish";
pub(crate) const NEXT: &str = "recovery-next";
pub(crate) const DONE: &str = "recovery-done";
/// The grid of words.
pub(crate) const GRID: &str = "recovery-words";
/// A step's line saying why nothing changed, when there is one.
pub(crate) const NOTICE: &str = "recovery-notice";

pub struct Opened {
    pub(crate) step: Step,
    check_line: Option<String>,
    /// When "I've written them down" last went, by this computer's clock:
    /// should its answer be lost, only a vault opened after this can say
    /// whether it kept the words.
    written_at_ms: i64,
}

/// Opens the dialog over the window `which` on `step`. A new key is offered
/// the one the person's other computers share first ([`recovery_one_key`]).
pub(crate) fn open(s: &mut App, which: impl Which, step: Step) {
    if let Step::Intro {
        intent,
        checking: false,
        notice: None,
    } = step
        && let Some(target) = recovery_one_key::offered(s, None)
    {
        recovery_one_key::open(s, which, target, Asked::ForAKey(intent));
        return;
    }
    if matches!(
        step,
        Step::Intro {
            intent: Intent::Create,
            checking: false,
            notice: None
        }
    ) {
        super::recovery_choice::create(s, which);
        return;
    }
    s.open_dialog(
        which,
        Dialog::RecoveryKey(Box::new(Opened {
            step,
            check_line: None,
            written_at_ms: 0,
        })),
    );
}

/// Opens the dialog over `window` with the words of the key `prepared`, which
/// the vault made for `intent` before the person chose to make a second key.
pub(super) fn resume(s: &mut App, window: WindowId, intent: Intent, prepared: Prepared) {
    open(
        s,
        window,
        Step::Words {
            intent,
            ids: Ids::of(&prepared),
            confirming: false,
            notice: None,
        },
    );
    s.windows.get_mut(window).recovery_words = Some(prepared.words);
}

/// Opens the dialog over `window` while the vault prepares a key for
/// `intent`, which the input gate let through.
pub(super) fn prepare(s: &mut App, window: WindowId, intent: Intent, tx: &mut Tx) {
    let mut step = Step::intro(intent);
    let Some(replace) = step.continue_pressed() else {
        return;
    };
    open(s, window, step);
    page::send(
        s,
        Call::Vault(wire::prepare_request(replace)),
        Purpose::Prepare(window),
        tx,
    );
}

/// The dialog's step in the window `window`, for an answer to change.
pub(crate) fn step_mut(s: &mut App, window: WindowId) -> Option<&mut Step> {
    opened_mut(s, window).map(|opened| &mut opened.step)
}

fn opened_mut(s: &mut App, window: WindowId) -> Option<&mut Opened> {
    if !s.windows.has(window) {
        return None;
    }
    match s.windows.get_mut(window).dialog.as_mut()? {
        Dialog::RecoveryKey(opened) => Some(opened),
        _ => None,
    }
}

/// The connection that the calls of the dialog in `window` went over is gone.
/// Returns whether the dialog waited for one of them, and so changed.
pub(crate) fn link_lost(s: &mut App, window: WindowId) -> bool {
    opened_mut(s, window).is_some_and(|opened| opened.step.link_lost(opened.written_at_ms))
}

pub(crate) fn check_line(s: &mut App, window: WindowId, line: String) {
    if let Some(opened) = opened_mut(s, window) {
        opened.check_line = Some(line);
    }
}

fn step_in(s: &App, window: WindowId) -> Option<&Step> {
    match s.windows.get(window).dialog.as_ref()? {
        Dialog::RecoveryKey(opened) => Some(&opened.step),
        _ => None,
    }
}

pub(super) fn para(s: &App, words: &str) -> El {
    text(words)
        .font(BODY)
        .color(s.palette.ink_2)
        .w_full()
        .min_w(0.)
        .wrap()
}

/// A line in a quiet box: why nothing changed, or, with `attention`, what
/// to keep in mind while something is unsettled.
pub(super) fn notice(s: &App, words: &str, attention: bool) -> El {
    let p = &s.palette;
    let fill: Color = if attention {
        p.ask_wash_quiet
    } else {
        p.sheet_2
    };
    col()
        .w_full()
        .min_w(0.)
        .px(S12)
        .py(S10)
        .radius(RADIUS_CARD)
        .fill(fill)
        .child(
            text(words)
                .font(TEXT)
                .color(p.ink_2)
                .w_full()
                .min_w(0.)
                .wrap(),
        )
}

fn grid(s: &InWindow) -> Option<El> {
    let words = s.windows.get(s.id()).recovery_words.as_ref()?;
    Some(crate::ui::secret_words::shown_grid(
        s,
        GRID,
        words::WORDS_LABEL,
        words.each(),
    ))
}

/// A foot button, waiting while what it started is on its way.
pub(super) fn button(
    s: &App,
    key: &'static str,
    label: &'static str,
    ready: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> FootAction {
    foot_action(
        s,
        key,
        label,
        if ready {
            Weight::Primary
        } else {
            Weight::Preparing
        },
    )
    .bind(|el| {
        el.focusable(ready)
            .disabled(!ready)
            .tab_index(BODY_TAB)
            .press_on_return()
            .cursor(if ready {
                Cursor::Pointer
            } else {
                Cursor::Default
            })
            .on_press(press)
    })
}

fn intro_words(intent: Intent) -> (&'static str, [&'static str; 2]) {
    match intent {
        Intent::Create => (words::CREATE_TITLE, words::CREATE_BODY),
        Intent::Replace => (words::REPLACE_TITLE, words::REPLACE_BODY),
        Intent::ReplaceUnreadable => (words::REPLACE_TITLE, words::UNREADABLE_BODY),
    }
}

fn next_words(intent: Intent) -> (&'static str, &'static str) {
    match intent {
        Intent::Create => (words::FINISHED_CREATE, words::CREATE_ACTION),
        Intent::Replace | Intent::ReplaceUnreadable => {
            (words::FINISHED_REPLACE, words::REPLACE_ACTION)
        }
    }
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let mut foot = Foot::new([]);
    let mut body = Vec::new();
    let notice_of =
        |line: &Option<&'static str>| line.map(|line| notice(s, line, false).key(NOTICE));
    let check_notice = |line: &Option<&'static str>| {
        opened
            .check_line
            .as_deref()
            .or(*line)
            .map(|line| notice(s, line, false).key(NOTICE))
    };
    let title = match &opened.step {
        Step::Intro {
            intent,
            checking,
            notice,
        } => {
            let (title, lines) = intro_words(*intent);
            body.extend(lines.map(|line| para(s, line)));
            body.extend(check_notice(notice));
            foot.cancel = true;
            foot.note = checking.then(|| words::CHECKING.into());
            foot.actions.push(button(
                s,
                CONTINUE,
                words::CONTINUE,
                !checking && page::check_ready(s, page::shown_now(s)),
                continue_pressed,
            ));
            title
        }
        Step::Words {
            ids,
            confirming,
            notice,
            ..
        } => {
            body.push(para(s, words::WORDS_BODY));
            body.extend(grid(s));
            body.extend(notice_of(notice));
            foot.cancel = true;
            foot.note = Some(words::deadline(&alfonso_core::model::clock(
                ids.expires_at_ms,
                s.zone(),
            )));
            foot.actions.push(button(
                s,
                WRITTEN,
                words::WRITTEN,
                !confirming,
                written_pressed,
            ));
            words::WORDS_TITLE
        }
        Step::Kept { replaced } => {
            body.push(para(
                s,
                if *replaced {
                    words::REPLACED_BODY
                } else {
                    words::KEPT_BODY
                },
            ));
            foot.actions
                .push(button(s, DONE, words::DONE, true, super::close));
            if *replaced {
                words::KEPT_TITLE
            } else {
                alfonso_core::sign_ins::recovery_choice::words::KEPT_TITLE
            }
        }
        Step::Unsure {
            restarting, notice, ..
        } => {
            body.push(para(s, words::UNSURE_BODY));
            body.push(self::notice(s, words::UNSURE_NOTICE, true));
            body.extend(grid(s));
            body.extend(notice_of(notice));
            foot.note = restarting.then(|| words::RESTARTING.into());
            foot.actions.push(button(
                s,
                RESTART,
                words::RESTART,
                !restarting,
                restart_pressed,
            ));
            words::UNSURE_TITLE
        }
        Step::Discarded { notice } => {
            body.push(para(s, words::DISCARDED_BODY));
            body.extend(notice_of(notice));
            foot.cancel = true;
            foot.actions.push(button(
                s,
                START_AGAIN,
                words::START_AGAIN,
                true,
                start_again,
            ));
            words::DISCARDED_TITLE
        }
        Step::Finish {
            checking, notice, ..
        } => {
            body.push(para(s, words::FINISH_BODY));
            body.extend(check_notice(notice));
            foot.cancel = true;
            foot.note = checking.then(|| words::CHECKING.into());
            foot.actions.push(button(
                s,
                FINISH,
                words::FINISH,
                !checking && page::check_ready(s, page::shown_now(s)),
                finish_pressed,
            ));
            words::FINISH_TITLE
        }
        Step::Finished { next } => {
            let (line, action) = next_words(*next);
            body.push(para(s, words::FINISHED_BODY));
            body.push(para(s, line));
            let next = *next;
            foot.actions
                .push(button(s, NEXT, action, true, move |s, tx| {
                    go_on(s, tx, Step::intro(next));
                }));
            words::FINISHED_TITLE
        }
    };
    Frame {
        width: WIDTH,
        label: title.into(),
        ground: Ground::Flat(s.palette.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, title),
        body: col()
            .w_full()
            .min_w(0.)
            .padding(S16)
            .gap(S12)
            .children(body),
        foot,
    }
}

/// Moves the dialog in the window `tx` runs in to `step`, with nothing sent.
fn go_on(s: &mut App, tx: &mut Tx, step: Step) {
    let window = s.windows.id_of(tx.window_key());
    let first = matches!(step, Step::Intro { .. });
    let create = matches!(
        step,
        Step::Intro {
            intent: Intent::Create,
            ..
        }
    );
    if create || (first && recovery_one_key::offered(s, None).is_some()) {
        open(s, window, step);
    } else if let Some(at) = step_mut(s, window) {
        *at = step;
    }
    s.windows.get_mut(window).recovery_words = None;
    tx.instant();
}

/// Whether the press `tx` handles on `control` may do `operation`, when
/// the dialog's step `ready` says it can and a call can go now. A press
/// the gate lets through is spent, so the caller sends at once.
pub(super) fn allowed(
    s: &mut App,
    control: &str,
    operation: Option<alfonso_core::gate::Operation>,
    tx: &Tx,
) -> bool {
    let Some(operation) = operation else {
        return false;
    };
    if tx.key_repeat() || !page::can_send(s) {
        return false;
    }
    s.allows(control, &operation, tx)
}

/// Continue: the vault makes new words, after this computer's check.
fn continue_pressed(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !page::check_ready(s, page::now(s)) {
        return;
    }
    let operation = match step_in(s, window) {
        Some(Step::Intro {
            intent,
            checking: false,
            ..
        }) => Some(rules::prepare_operation(intent.replaces())),
        _ => None,
    };
    if !allowed(s, CONTINUE, operation, tx) {
        return;
    }
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let Some(replace) = opened.step.continue_pressed() else {
        return;
    };
    opened.check_line = None;
    page::send(
        s,
        Call::Vault(wire::prepare_request(replace)),
        Purpose::Prepare(window),
        tx,
    );
    tx.instant();
}

/// "I've written them down": the vault keeps the words.
fn written_pressed(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let sent_at_ms = page::now(s);
    if expire_create(s, window, sent_at_ms) {
        tx.instant();
        return;
    }
    let operation = match step_in(s, window) {
        Some(Step::Words {
            ids,
            confirming: false,
            ..
        }) => Some(rules::confirm_operation(ids)),
        _ => None,
    };
    if !allowed(s, WRITTEN, operation, tx) {
        return;
    }
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let Some(ids) = opened.step.confirm_pressed() else {
        return;
    };
    opened.written_at_ms = sent_at_ms;
    let request = wire::confirm_request(&ids.request_id, &ids.recovery_key_id);
    page::send(
        s,
        Call::Vault(request),
        Purpose::Confirm { window, sent_at_ms },
        tx,
    );
    tx.instant();
}

/// A paper copy still uses the words step; an expired first creation goes
/// back to the choice just as an expired file does.
pub(crate) fn expire_create(s: &mut App, window: WindowId, now: i64) -> bool {
    if !matches!(step_in(s, window), Some(Step::Words { intent: Intent::Create, ids, confirming: false, .. }) if now >= ids.expires_at_ms)
    {
        return false;
    }
    s.windows.get_mut(window).recovery_words = None;
    super::recovery_choice::create(s, window);
    if let Some(opened) = super::recovery_choice::opened_mut(s, window) {
        opened.flow.abandon(Some(
            alfonso_core::sign_ins::recovery_choice::words::EXPIRED,
        ));
    }
    true
}

/// "Restart the vault and check": the daemon restarts the vault, and the
/// app reads its state once it has opened again.
fn restart_pressed(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let operation = match step_in(s, window) {
        Some(Step::Unsure {
            restarting: false, ..
        }) => Some(rules::restart_operation()),
        _ => None,
    };
    if !allowed(s, RESTART, operation, tx) {
        return;
    }
    if !step_mut(s, window).is_some_and(Step::restart_pressed) {
        return;
    }
    page::send(s, Call::Restart, Purpose::Restart(window), tx);
    tx.instant();
}

/// Throws away the change that didn't finish, after this computer's check.
fn finish_pressed(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !page::check_ready(s, page::now(s)) {
        return;
    }
    let operation = match step_in(s, window) {
        Some(Step::Finish {
            checking: false, ..
        }) => Some(rules::discard_operation()),
        _ => None,
    };
    if !allowed(s, FINISH, operation, tx) {
        return;
    }
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    if !opened.step.finish_pressed() {
        return;
    }
    opened.check_line = None;
    page::send(
        s,
        Call::Vault(wire::discard_request()),
        Purpose::Discard(window),
        tx,
    );
    tx.instant();
}

/// Start again, after the vault didn't keep the words: the first step for
/// the key as the page last read it.
fn start_again(s: &mut App, tx: &mut Tx) {
    let step = rules::opening(s.panes.sign_ins.recovery.known.status.as_ref());
    go_on(s, tx, step);
}
