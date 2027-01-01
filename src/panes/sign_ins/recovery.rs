//! The Recovery key strip at the top of Sign-ins & keys, and the calls the
//! recovery key's dialog makes ([`crate::dialog::recovery_key`]). What the
//! strip says and what each answer does come from core's rules
//! ([`alfonso_core::sign_ins::recovery`]); this file runs the calls and
//! hands their answers to the page and to the dialog that made them.
//!
//! Once the vault has a readable key and reports no conflict or unfinished
//! change, one row opens [`crate::dialog::recovery_manage`]. That dialog lists
//! the files made for the key and offers to copy or replace it. Otherwise the
//! page keeps the warning and any available file actions in separate rows.
//! When the other computers agree on a different key, the warning opens the
//! import dialog ([`import`], [`crate::dialog::recovery_import`]). A new key
//! asked for all the same first offers theirs
//! ([`crate::dialog::recovery_one_key`]). Only one window at a time can show a
//! dialog for the recovery key.
//!
//! The vault has no watch for its recovery key, so the page reads its state
//! when the page opens, after each of the app's own changes to the key, and
//! when the daemon's connection opens again.

pub(crate) mod choice_scenes;
mod driver;
mod import;
pub(crate) mod import_scenes;
#[cfg(test)]
tests_in! { sign_ins: mod import_tests; }
pub(crate) mod manage_scenes;
#[cfg(test)]
tests_in! { sign_ins: mod manage_tests; }
mod passkey;
pub(crate) mod passkey_scenes;
pub(crate) mod transfer;
#[cfg(test)]
tests_in! { sign_ins: mod transfer_tests; }
#[cfg(test)]
tests_in! { sign_ins: mod passkey_tests; }
pub(crate) mod scenes;
#[cfg(test)]
tests_in! { sign_ins: mod tests; }

use alfonso_core::sign_ins::key_import::Target;
use alfonso_core::sign_ins::recovery::{self as rules, Action, Known, manage, words};
use rune::{El, Tx, col, row, text};

use crate::dialog::one_holder::Held;
use crate::dialog::recovery_key;
use crate::icons::{CIRCLE_CHECK, TRIANGLE_ALERT};
use crate::shown::Shown;
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{RADIUS_CARD, S2, S8, S12, TEXT, TITLE};

#[cfg(feature = "test-support")]
pub(crate) use driver::receive as receive_for_test;
pub(crate) use driver::{
    Answer, Call, Purpose, can_send, check_notice, check_ready, confirm_lock, known, make_passkey,
    next_attempt, now, poll, read, reveal, send, send_after, shown_now,
};
pub(crate) use import::open_passkey_file;

/// The strip's element, for tests and scenes.
pub(crate) const STRIP: &str = "recovery-strip";
/// The strip's button.
pub(crate) const STRIP_ACTION: &str = "recovery-strip-action";

/// What the page knows of the vault's recovery key, shared by every window
/// that shows the page.
#[derive(Default)]
pub(crate) struct Page {
    pub(crate) known: Known,
    pub(crate) driver: driver::Driver,
    pub(crate) lock_confirming: Option<driver::LockPress>,
    pub(crate) transfer: Shown<transfer::Receiving>,
    /// The other computers' key beside which the person chose to make a
    /// second one, by its id, so that the vault's answers don't ask again.
    /// It holds from that press until they ask for a key anew.
    pub(crate) second: Option<String>,
    /// The system's passkey window, which makes the passkey a passkey file
    /// opens; none on a computer without one, where the Passkey file strip
    /// isn't shown.
    pub(crate) passkey: crate::system_passkey::System,
}

/// The strip, once the vault has answered whether there is a key: for a
/// plainly kept key the compact row whose button opens Manage
/// ([`crate::dialog::recovery_manage`]), and otherwise the strip that says
/// what needs the person, with its fix.
pub(super) fn strip(s: &InWindow) -> Option<El> {
    let known = &s.panes.sign_ins.recovery.known;
    if let Some(state) = transfer::visible(s) {
        use alfonso_core::sign_ins::key_import::transfer as transfer_words;
        let conflict = state.status.as_ref().is_some_and(|status| status.conflict);
        let dialog_shows_attempt = matches!(
            s.window().dialog.as_ref(),
            Some(crate::dialog::Dialog::RecoveryImport(_))
        );
        if let Some(attempt) = state.attempt().filter(|_| !dialog_shows_attempt) {
            let line = transfer_words::waiting(&attempt.sender.name);
            let button = (!conflict)
                .then(|| strip_button(s, transfer_words::SHOW, show_transfer).key(STRIP_ACTION));
            return Some(strip_frame(s, words::TITLE, None, &line, true, None, button).key(STRIP));
        }
        if conflict {
            return Some(
                strip_frame(
                    s,
                    words::TITLE,
                    Some(words::FLEET_CONFLICT_STATUS),
                    words::FLEET_CONFLICT_LINE,
                    true,
                    None,
                    None,
                )
                .key(STRIP),
            );
        }
    }
    if let Some(row) = manage::row(known, s.zone()) {
        return Some(kept_row(s, &row));
    }
    let face = rules::strip(known)?;
    let button = face.action.map(|action| {
        strip_button(s, action.words(), move |s: &mut App, tx: &mut Tx| {
            open(s, action, tx)
        })
        .key(STRIP_ACTION)
    });
    Some(
        strip_frame(
            s,
            words::TITLE,
            Some(face.status.as_ref()),
            face.line,
            face.attention,
            None,
            button,
        )
        .key(STRIP),
    )
}

/// How big the mark before a plainly kept key's name stands.
const KEPT_MARK: f32 = 18.;
/// The tick before a plainly kept key's name, for tests.
pub(crate) const KEPT_TICK: &str = "recovery-kept-tick";
/// The warning in its place while the passkey files open an earlier key.
pub(crate) const KEPT_WARNING: &str = "recovery-kept-warning";

/// A passkey file for an earlier key needs a warning instead of a tick.
fn kept_row(s: &InWindow, row: &manage::Row) -> El {
    let p = &s.palette;
    let (glyph, ink, key) = if row.older_file {
        (&TRIANGLE_ALERT, p.warn, KEPT_WARNING)
    } else {
        (&CIRCLE_CHECK, p.ok, KEPT_TICK)
    };
    let button = strip_button(
        s,
        words::MANAGE_ACTION,
        crate::dialog::recovery_manage::open,
    )
    .key(STRIP_ACTION);
    strip_frame(
        s,
        words::TITLE,
        Some(row.status.as_ref()),
        row.line,
        false,
        Some(icon(glyph, KEPT_MARK, ink).key(key).a11y_hidden()),
        Some(button),
    )
    .key(STRIP)
}

/// The Passkey file strip under the recovery key's, where this computer can
/// make a recovery passkey and the key isn't plainly kept: Manage lists a
/// plainly kept key's files and makes more.
pub(super) fn passkey_strip(s: &InWindow) -> Option<El> {
    if s.panes
        .sign_ins
        .recovery
        .known
        .status
        .as_ref()
        .is_some_and(manage::plainly_kept)
    {
        return None;
    }
    passkey::strip(s)
}

pub(crate) const PASSWORD_STRIP: &str = "password-file-strip";
pub(crate) const PASSWORD_ACTION: &str = "password-file-action";

/// The Password file strip, while the key is kept but not plainly, as the
/// Passkey file strip stands.
pub(super) fn password_strip(s: &InWindow) -> Option<El> {
    use alfonso_core::sign_ins::recovery_choice::{self as choice, Flow, words};
    let status = s.panes.sign_ins.recovery.known.status.as_ref()?;
    if manage::plainly_kept(status) {
        return None;
    }
    let face = choice::password_strip(Some(status), s.model.now, s.zone())?;
    let key_id = status.recovery_key_id.clone()?;
    let button = strip_button(s, face.action, move |s: &mut App, tx: &mut Tx| {
        if tx.key_repeat() || s.forward_to_holder(&Held::RecoveryKey, tx) {
            return;
        }
        let window = s.windows.id_of(tx.window_key());
        crate::dialog::recovery_choice::open(s, window, Flow::kept(key_id.clone()));
        crate::ui::focus_when_shown(tx, crate::dialog::recovery_choice::FIRST);
        tx.instant();
    })
    .key(PASSWORD_ACTION);
    Some(
        strip_frame(
            s,
            words::STRIP_TITLE,
            face.status.as_deref(),
            face.line,
            false,
            None,
            Some(button),
        )
        .key(PASSWORD_STRIP),
    )
}

/// A strip's button, compact beside the strip's words as a row's are.
fn strip_button<M>(s: &App, words: &str, press: impl rune::IntoPressHandler<M>) -> El {
    super::list::command(s, words, Weight::Plain, Size::Compact, true, press)
}

/// A strip at the top of the page: a mark, its name, a few words beside
/// it, a line under them and its button. `attention` draws it in the soft
/// amber of things that need the person.
fn strip_frame(
    s: &InWindow,
    title: &'static str,
    status: Option<&str>,
    line: &str,
    attention: bool,
    mark: Option<El>,
    button: Option<El>,
) -> El {
    let p = &s.palette;
    let words_in = |words: &str, style, ink| text(words).font(style).color(ink);
    row()
        .role("group")
        .label(title)
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .px(S12)
        .py(S12)
        .radius(RADIUS_CARD)
        .fill(if attention { p.ask_wash_quiet } else { p.sheet })
        .border(1., if attention { p.ask_rule_quiet } else { p.rule })
        .border_layout()
        .children(mark)
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S2)
                .child(
                    row()
                        .min_w(0.)
                        .gap(S8)
                        .center_y()
                        .child(words_in(title, TITLE, p.ink).nowrap())
                        .children(status.map(|status| {
                            words_in(status, TEXT, p.ink_3)
                                .min_w(0.)
                                .shrink()
                                .truncate()
                        })),
                )
                .child(words_in(line, TEXT, p.ink_2).min_w(0.).wrap()),
        )
        .children(button)
}

/// The strip's button: the dialog opens on the step for what the strip
/// offers, unless another window shows a dialog for the recovery key, which
/// is brought forward instead. Opening it changes nothing yet.
fn show_transfer(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() || s.forward_to_holder(&Held::RecoveryKey, tx) {
        return;
    }
    let Some(state) = transfer::visible(s)
        .filter(|state| state.status.as_ref().is_some_and(|status| !status.conflict))
    else {
        return;
    };
    let Some(attempt) = state.attempt() else {
        return;
    };
    let joining = s
        .panes
        .sign_ins
        .recovery
        .known
        .status
        .as_ref()
        .is_some_and(|status| status.recovery_key_id.is_none());
    let target = alfonso_core::sign_ins::key_import::Target {
        expect_id: attempt.recovery_key_id.clone(),
        joining,
    };
    crate::dialog::recovery_import::open(s, tx.window_key(), target);
    tx.instant();
}

fn open(s: &mut App, action: Action, tx: &mut Tx) {
    if action == Action::Import {
        if transfer::visible(s)
            .is_some_and(|held| held.status.as_ref().is_some_and(|status| status.conflict))
        {
            return;
        }
        if let Some(target) = s
            .panes
            .sign_ins
            .recovery
            .known
            .status
            .as_ref()
            .and_then(alfonso_core::sign_ins::key_import::offered)
        {
            open_import(s, target, tx);
        }
        return;
    }
    if tx.key_repeat() || s.forward_to_holder(&Held::RecoveryKey, tx) {
        return;
    }
    asks_anew(s);
    let status = s.panes.sign_ins.recovery.known.status.as_ref();
    let step = match action {
        Action::Finish => rules::Step::finish(),
        Action::Create | Action::Replace => rules::opening(status),
        Action::Import => unreachable!("import opens its own dialog"),
    };
    recovery_key::open(s, tx.window_key(), step);
    tx.instant();
}

/// Opens the existing import flow. Backup can name the account's key even
/// when no paired computer has advertised it to the vault.
pub(crate) fn open_import(s: &mut App, target: Target, tx: &mut Tx) {
    if tx.key_repeat() || s.forward_to_holder(&Held::RecoveryKey, tx) {
        return;
    }
    asks_anew(s);
    crate::dialog::recovery_import::open(s, tx.window_key(), target);
    tx.instant();
}

/// The person asks for a recovery key: whatever they chose the last time
/// about their other computers' key is asked again.
pub(crate) fn asks_anew(s: &mut App) {
    Shown::quiet(&mut s.panes.sign_ins).recovery.second = None;
}

/// The person makes a second key beside their other computers' key `id`.
pub(crate) fn chose_second(s: &mut App, id: String) {
    Shown::quiet(&mut s.panes.sign_ins).recovery.second = Some(id);
}

/// Shows Sign-ins & keys in the window `tx` runs in, on its list rather than
/// its Secrets tab, with this strip brought into sight and its button given
/// the keyboard once the strip is drawn: for a press on another page about
/// the vault's recovery key (Backup & Restore's Recovery card). It opens no
/// dialog and changes nothing.
pub(crate) fn open_strip(s: &mut App, tx: &mut Tx) {
    s.press_view(super::TITLE, tx);
    super::secrets::select(s, false, tx);
    if let Some((pane, _)) = s
        .shown_panes(tx.window_key())
        .into_iter()
        .find(|(_, component)| *component == alfonso_core::views::Component::SignIns)
    {
        tx.scroll_into_view_in(super::viewport_key(pane), STRIP);
    }
    crate::ui::focus_when_shown(tx, STRIP_ACTION);
}

/// The strip, as [`open_strip`] shows it, with the dialog that makes the key
/// opened over it, as the strip's own button does. A window that already shows
/// a dialog for the recovery key comes forward instead.
pub(crate) fn open_new_key(s: &mut App, tx: &mut Tx) {
    start_new_key(s, tx, true);
}

pub(crate) fn open_new_key_here(s: &mut App, tx: &mut Tx) {
    start_new_key(s, tx, false);
}

fn start_new_key(s: &mut App, tx: &mut Tx, show_strip: bool) {
    if s.forward_to_holder(&Held::RecoveryKey, tx) {
        return;
    }
    if show_strip {
        open_strip(s, tx);
    }
    asks_anew(s);
    let step = rules::opening(s.panes.sign_ins.recovery.known.status.as_ref());
    recovery_key::open(s, tx.window_key(), step);
    tx.instant();
}
