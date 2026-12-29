use std::path::PathBuf;

use alfonso_core::gate::PickToken;
use alfonso_core::sign_ins::recovery::{self as create, Ids, Intent};
use alfonso_core::wire::recovery::{
    self as wire, Failure, Prepared, passkey as passkey_wire, password,
};
use rune::FileDialogOptions;

use super::{
    App, FileBytes, WindowId, key_words, opened, opened_mut, passkey, passkey_offered,
    passkey_words, rules, words,
};
use super::{CONTINUE, FIRST, Flow, MAKE, RESTART, SAVE, Scope, Step, Tx, Way};
use crate::dialog::recovery_one_key::{self, Asked};
use crate::panes::sign_ins::recovery::{self as page, Answer, Call, Purpose};

/// A reply can advance only the try that asked for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reply {
    Prepare,
    PasskeyPrepare,
    Passkey,
    PasskeySeal,
    Password,
    Confirm,
    Status,
    Restart,
    Settle(u32),
}

/// The ways the choice offers: every way of keeping a new key, or for a
/// copy of a kept key, the files this computer can make.
pub(super) fn ways(s: &App, scope: &Scope) -> &'static [Way] {
    match scope {
        Scope::Create => Way::offered(passkey_offered(s)),
        Scope::Kept(_) => Way::copies(passkey_offered(s)),
    }
}

pub(super) fn pick(s: &mut App, way: Way, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if opened(s, window).is_some_and(|opened| ways(s, &opened.flow.scope).contains(&way))
        && let Some(opened) = opened_mut(s, window)
        && matches!(
            opened.flow.step,
            Step::Choose {
                checking: false,
                ..
            }
        )
        && opened.flow.way != way
    {
        opened.flow.way = way;
        tx.instant();
    }
}

pub(super) fn back(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if on_page(s, window).is_some_and(|opened| matches!(opened.flow.step, Step::NotKept { .. })) {
        let step = create::opening(s.panes.sign_ins.recovery.known.status.as_ref());
        super::super::recovery_key::open(s, window, step);
        tx.instant();
        return;
    }
    if let Some(opened) = opened_mut(s, window)
        && matches!(opened.flow.scope, Scope::Create)
        && matches!(
            opened.flow.step,
            Step::Password {
                checking: false,
                ..
            }
        )
    {
        opened.abandon(None);
        tx.instant();
    }
}

pub(super) fn continue_pressed(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if opened(s, window).is_some_and(|opened| matches!(opened.flow.scope, Scope::Kept(_))) {
        copy_chosen(s, window, tx);
        return;
    }
    if !page::check_ready(s, page::now(s)) {
        return;
    }
    let operation = on_page(s, window).and_then(|opened| {
        (matches!(
            opened.flow.step,
            Step::Choose {
                checking: false,
                ..
            }
        ) && Way::offered(passkey_offered(s)).contains(&opened.flow.way))
        .then(|| opened.flow.way.prepare_operation())
    });
    if !super::super::recovery_key::allowed(s, CONTINUE, operation, tx) {
        return;
    }
    ask_for_a_key(s, window, tx);
    tx.instant();
}

/// Has the vault prepare a key for the way picked in `window`'s dialog, which
/// the input gate let through.
fn ask_for_a_key(s: &mut App, window: WindowId, tx: &mut Tx) {
    let attempt = page::next_attempt(s);
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    opened.attempt = attempt;
    opened.check_line = None;
    opened.flow.step = Step::Choose {
        checking: true,
        notice: None,
    };
    page::send(
        s,
        Call::Vault(wire::prepare_request(false)),
        Purpose::Choice(window, attempt, Reply::Prepare),
        tx,
    );
}

/// Opens the dialog over `window` while the vault prepares a second key, to be
/// kept by `way`. The person's press for it has passed the input gate.
pub(in crate::dialog) fn prepare(s: &mut App, window: WindowId, way: Way, tx: &mut Tx) {
    open_for(s, window, way);
    ask_for_a_key(s, window, tx);
}

/// Opens the dialog over `window` and goes on with `prepared`, the key the
/// vault made before the person chose to make a second one, to be kept by
/// `way`. For a passkey file this sends the next part of Continue's chain, so
/// that press has passed the input gate.
pub(in crate::dialog) fn resume(
    s: &mut App,
    window: WindowId,
    way: Way,
    prepared: Prepared,
    tx: &mut Tx,
) {
    open_for(s, window, way);
    let attempt = page::next_attempt(s);
    if let Some(opened) = opened_mut(s, window) {
        opened.attempt = attempt;
    }
    go_on(s, window, attempt, prepared, tx);
}

fn open_for(s: &mut App, window: WindowId, way: Way) {
    let mut flow = Flow::create(passkey_offered(s));
    flow.way = way;
    super::open(s, window, flow);
}

/// Continue on the choice of file for a copy of a kept key: the password
/// step follows in this dialog, or the passkey file's own dialog takes its
/// place. Nothing is sent, and nothing goes on for a key the page no longer
/// reads as plainly kept.
fn copy_chosen(s: &mut App, window: WindowId, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let offered = passkey_offered(s);
    let known = s.panes.sign_ins.recovery.known.clone();
    let on_page = on_page(s, window).is_some();
    let Some(opened) = opened_mut(s, window).filter(|_| on_page) else {
        return;
    };
    opened.check_line = None;
    match opened.flow.copy_chosen(&known, offered) {
        Some(Way::Passkey) => super::super::passkey_file::open(s, window),
        Some(Way::Password) => crate::ui::focus_when_shown(tx, FIRST),
        Some(Way::Paper) | None => {}
    }
    tx.instant();
}

pub(super) fn make_pressed(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let now = page::now(s);
    if expire(s, window, now) {
        tx.instant();
        return;
    }
    let operation = on_page(s, window).and_then(|opened| {
        if matches!(opened.flow.scope, Scope::Kept(_)) && !page::check_ready(s, now) {
            return None;
        }
        let [first, second] = &opened.password;
        rules::password_valid(&first.text, &second.text)
            .then(|| opened.flow.password_operation())
            .flatten()
    });
    if !super::super::recovery_key::allowed(s, MAKE, operation, tx) {
        return;
    }
    let attempt = page::next_attempt(s);
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let request = password::file_request(
        &opened.password[0].text,
        opened
            .flow
            .prepared
            .as_ref()
            .map(|ids| ids.request_id.as_str()),
    );
    opened.wipe_password();
    opened.check_line = None;
    opened.attempt = attempt;
    opened.flow.step = Step::Password {
        checking: true,
        notice: None,
    };
    page::send(
        s,
        Call::Secret(request),
        Purpose::Choice(window, attempt, Reply::Password),
        tx,
    );
    tx.instant();
}

pub(super) fn save_pressed(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || s.windows.get(window).gate.looks_only() {
        return;
    }
    if expire(s, window, page::now(s)) {
        tx.instant();
        return;
    }
    let Some(opened) = on_page(s, window) else {
        return;
    };
    let Step::Save {
        file,
        choosing: false,
        ..
    } = &opened.flow.step
    else {
        return;
    };
    let name = file.name.clone();
    let title = super::save_title(file.way);
    // Saving goes on to the vault's confirm, which can't go now.
    if opened.flow.prepared.is_some() && !page::can_send(s) {
        if let Some(opened) = opened_mut(s, window)
            && let Step::Save { notice, .. } = &mut opened.flow.step
        {
            *notice = Some(key_words::NOT_REACHED_YET.into());
        }
        tx.instant();
        return;
    }
    let permit = match &opened.flow.prepared {
        Some(ids) => {
            let ids = ids.clone();
            let operation = create::confirm_operation(&ids);
            let Some(token) = s.allows_pick(SAVE, operation.kind, &operation.target, tx) else {
                return;
            };
            Some((ids, token))
        }
        None => None,
    };
    let attempt = page::next_attempt(s);
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let Step::Save {
        choosing, notice, ..
    } = &mut opened.flow.step
    else {
        return;
    };
    *choosing = true;
    *notice = None;
    opened.attempt = attempt;
    tx.save_file(
        FileDialogOptions {
            title: title.into(),
            file_name: Some(name),
            ..Default::default()
        },
        move |s: &mut App, answer, tx| {
            use crate::ui::file_dialog::{Kind, answer as picked};
            let answer = picked(answer, Kind::Save, "recovery key: save window");
            save_chosen(s, window, attempt, permit, answer, tx)
        },
    );
    tx.instant();
}

fn cancel_pick(s: &mut App, window: WindowId, permit: Option<(Ids, PickToken)>) {
    if let Some((_, token)) = permit
        && s.windows.has(window)
    {
        s.windows.get_mut(window).gate.cancel_pick(token);
    }
}

fn save_chosen(
    s: &mut App,
    window: WindowId,
    attempt: u64,
    permit: Option<(Ids, PickToken)>,
    chosen: Result<Option<PathBuf>, &'static str>,
    tx: &mut Tx,
) {
    let live = current(s, window, attempt)
        && !s.windows.get(window).gate.looks_only()
        && !expire(s, window, page::now(s));
    let ids = permit.as_ref().map(|(ids, _)| ids);
    let may_confirm = ids.is_none() || page::can_send(s);
    let Some(opened) =
        opened_mut(s, window).filter(|opened| live && opened.flow.prepared.as_ref() == ids)
    else {
        cancel_pick(s, window, permit);
        return;
    };
    let Step::Save {
        file,
        choosing: choosing @ true,
        notice,
    } = &mut opened.flow.step
    else {
        cancel_pick(s, window, permit);
        return;
    };
    *choosing = false;
    if let Err(words) = chosen {
        *notice = Some(words.into());
    }
    let chosen = chosen.ok().flatten();
    if chosen.is_some() && !may_confirm {
        *notice = Some(key_words::NOT_REACHED_YET.into());
    }
    let Some(path) = chosen.filter(|_| may_confirm) else {
        cancel_pick(s, window, permit);
        tx.instant();
        return;
    };
    let Some(bytes) = &opened.file else {
        cancel_pick(s, window, permit);
        return;
    };
    let home = dirs::home_dir().map(|home| home.to_string_lossy().into_owned());
    let folder = path
        .parent()
        .map(|folder| {
            passkey::folder_words(
                &folder.to_string_lossy(),
                home.as_deref(),
                std::path::MAIN_SEPARATOR,
            )
        })
        .unwrap_or_default();
    if let Err(error) = alfonso_core::saved_copies::write_picked(&path, bytes.bytes()) {
        alfonso_core::log_line!("recovery key: the file couldn't be saved: {error}");
        *notice = Some(passkey_words::not_saved(&folder));
        cancel_pick(s, window, permit);
        tx.instant();
        return;
    }
    let saved = rules::Saved {
        file: rules::File {
            way: file.way,
            name: path.file_name().map_or_else(
                || file.name.clone(),
                |name| name.to_string_lossy().into_owned(),
            ),
            size: file.size,
        },
        path,
        folder,
    };
    let Some((ids, token)) = permit else {
        opened.file = None;
        opened.flow.step = Step::Saved {
            saved,
            showing_words: false,
        };
        tx.instant();
        return;
    };
    let sent_at_ms = page::now(s);
    if expire(s, window, sent_at_ms) {
        s.windows.get_mut(window).gate.cancel_pick(token);
        tx.instant();
        return;
    }
    // Saving is local. Only the picker that saved this request's file can
    // spend the Save press's authorization for the vault's confirm.
    if !s.spends_pick(window, token, &create::confirm_operation(&ids)) {
        return;
    }
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    opened.file = None;
    opened.flow.step = Step::Confirming { saved, sent_at_ms };
    page::send(
        s,
        Call::Vault(wire::confirm_request(&ids.request_id, &ids.recovery_key_id)),
        Purpose::Choice(window, attempt, Reply::Confirm),
        tx,
    );
    tx.instant();
}

pub(super) fn toggle_words(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if let Some(opened) = opened_mut(s, window)
        && opened.words.is_some()
        && let Step::Saved { showing_words, .. } = &mut opened.flow.step
    {
        *showing_words = !*showing_words;
        tx.instant();
    }
}

pub(super) fn reveal(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !tx.key_repeat()
        && let Some(opened) = opened(s, window)
        && let Step::Saved { saved, .. } = &opened.flow.step
    {
        page::reveal(s, window, saved.path.clone());
    }
}

pub(super) fn restart(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let operation = opened(s, window).and_then(|opened| {
        matches!(
            opened.flow.step,
            Step::Verify {
                restarting: false,
                ..
            }
        )
        .then(create::restart_operation)
    });
    if !super::super::recovery_key::allowed(s, RESTART, operation, tx) {
        return;
    }
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let Step::Verify {
        restarting, notice, ..
    } = &mut opened.flow.step
    else {
        return;
    };
    *restarting = true;
    *notice = None;
    let attempt = opened.attempt;
    page::send(
        s,
        Call::Restart,
        Purpose::Choice(window, attempt, Reply::Restart),
        tx,
    );
    tx.instant();
}

fn on_page(s: &App, window: WindowId) -> Option<&super::Opened> {
    opened(s, window).filter(|opened| opened.view == s.view_of(window).id)
}

fn current(s: &App, window: WindowId, attempt: u64) -> bool {
    on_page(s, window).is_some_and(|opened| opened.attempt == attempt)
}

fn expire(s: &mut App, window: WindowId, now: i64) -> bool {
    if !opened(s, window).is_some_and(|opened| opened.flow.expired(now)) {
        return false;
    }
    let Some(opened) = opened_mut(s, window) else {
        return false;
    };
    opened.abandon(Some(words::EXPIRED));
    true
}

/// Ends a try whose ten minutes are up while the dialog sits idle, closes a
/// dialog whose page was left, and settles what a lost link cut off. The
/// time read here is the one the window draws with, which moves once a
/// minute so an idle window isn't redrawn; a press or a reply that could
/// send a write checks the real time against the deadline again.
pub(crate) fn update(s: &mut App, disconnected: bool) -> bool {
    let mut changed = false;
    for window in s.windows.ids() {
        let Some(opened) = opened(s, window) else {
            continue;
        };
        if opened.view != s.view_of(window).id {
            s.close_dialog(window);
            changed = true;
            continue;
        }
        changed |= expire(s, window, page::shown_now(s));
        if disconnected && let Some(opened) = opened_mut(s, window) {
            match opened.flow.step {
                Step::Confirming { .. } => {
                    opened.flow.confirmed(Err(Failure::Lost));
                    changed = true;
                }
                Step::Choose { checking: true, .. }
                | Step::Passkey(_)
                | Step::Password { checking: true, .. } => {
                    opened.abandon(Some(key_words::UNREACHABLE));
                    changed = true;
                }
                _ => {}
            }
        }
    }
    changed
}

fn after_prepare(
    s: &mut App,
    window: WindowId,
    attempt: u64,
    body: Result<Vec<u8>, subc_client_rs::CallError>,
    tx: &mut Tx,
) {
    let now = page::now(s);
    let prepared = wire::decode_prepare(body);
    let line = prepared
        .as_ref()
        .err()
        .and_then(|failure| page::check_notice(s, failure, "Nothing was kept."));
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    if !matches!(opened.flow.step, Step::Choose { checking: true, .. }) {
        return;
    }
    let mut prepared = match prepared {
        Ok(prepared) => prepared,
        Err(failure) => {
            opened.abandon(Some(words::refusal(&failure)));
            opened.check_line = line;
            return;
        }
    };
    prepared.expires_at_ms = prepared
        .expires_at_ms
        .min(now.saturating_add(passkey::LIFETIME_MS));
    if now >= prepared.expires_at_ms {
        opened.abandon(Some(words::EXPIRED));
        return;
    }
    let way = opened.flow.way;
    if let Some(target) = recovery_one_key::offered(s, Some(&prepared)) {
        let asked = Asked::Prepared {
            intent: Intent::Create,
            way: Some(way),
            key: Some(prepared),
        };
        recovery_one_key::open(s, window, target, asked);
        return;
    }
    go_on(s, window, attempt, prepared, tx);
}

/// On from the choice with the key the vault prepared, by the way picked.
fn go_on(s: &mut App, window: WindowId, attempt: u64, prepared: Prepared, tx: &mut Tx) {
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let ids = Ids::of(&prepared);
    let way = opened.flow.way;
    if way == Way::Paper {
        super::super::recovery_key::open(
            s,
            window,
            create::Step::Words {
                intent: Intent::Create,
                ids,
                confirming: false,
                notice: None,
            },
        );
        s.windows.get_mut(window).recovery_words = Some(prepared.words);
        return;
    }
    opened.flow.prepared(&prepared);
    opened.words = Some(prepared.words);
    match way {
        Way::Password => crate::ui::focus_when_shown(tx, FIRST),
        Way::Passkey => page::send(
            s,
            Call::Vault(passkey_wire::prepare_for_create_request(&ids.request_id)),
            Purpose::Choice(window, attempt, Reply::PasskeyPrepare),
            tx,
        ),
        Way::Paper => unreachable!(),
    }
}

fn after_passkey_prepare(
    s: &mut App,
    window: WindowId,
    attempt: u64,
    body: Result<Vec<u8>, subc_client_rs::CallError>,
) {
    let now = page::now(s);
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let (
        Step::Passkey(
            step @ passkey::Step::Intro {
                preparing: true, ..
            },
        ),
        Some(ids),
    ) = (&mut opened.flow.step, &opened.flow.prepared)
    else {
        return;
    };
    let prepared = match passkey_wire::decode_prepare(body.as_deref()) {
        Ok(prepared)
            if prepared.recovery_key_id == ids.recovery_key_id && prepared.expires_at_ms > now =>
        {
            prepared
        }
        Ok(_) => {
            opened.abandon(Some(key_words::CHANGED));
            return;
        }
        Err(failure) => {
            opened.abandon(Some(words::refusal(&failure)));
            return;
        }
    };
    let Ok(handle) = passkey::user_handle() else {
        opened.abandon(Some(key_words::THIS_COPY));
        return;
    };
    if let Some(ask) = step.prepared(Ok(prepared), now, handle) {
        page::make_passkey(s, ask, Purpose::Choice(window, attempt, Reply::Passkey));
    }
}

fn after_passkey(s: &mut App, window: WindowId, attempt: u64, made: passkey::Made, tx: &mut Tx) {
    let now = page::now(s);
    let link = page::can_send(s);
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let Step::Passkey(step @ passkey::Step::Passkey { .. }) = &mut opened.flow.step else {
        return;
    };
    if !link {
        opened.abandon(Some(key_words::UNREACHABLE));
        return;
    }
    if matches!(made, passkey::Made::NoPrf) {
        opened.abandon(Some(words::PASSKEY_UNSUPPORTED));
        return;
    }
    if let Some(seal) = step.passkey_made(made, now) {
        let request =
            passkey_wire::seal_request(&seal.request_id, &seal.credential_id, &seal.prf_output);
        page::send(
            s,
            Call::Secret(request),
            Purpose::Choice(window, attempt, Reply::PasskeySeal),
            tx,
        );
    } else if let passkey::Step::Intro { notice, .. } = step {
        let notice = *notice;
        opened.abandon(notice);
    }
}

fn after_seal(s: &mut App, window: WindowId, body: Result<Vec<u8>, subc_client_rs::CallError>) {
    let now = page::now(s);
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let Step::Passkey(step @ passkey::Step::Checking { .. }) = &mut opened.flow.step else {
        return;
    };
    let sealed = passkey_wire::decode_seal_body(body);
    if let Err(failure) = &sealed {
        opened.abandon(Some(words::refusal(failure)));
        return;
    }
    if let Some(bytes) = step.sealed(sealed, now)
        && let passkey::Step::Save { file, .. } = step
    {
        let file = rules::File {
            way: Way::Passkey,
            name: file.name.clone(),
            size: file.size,
        };
        opened.file = Some(FileBytes::from_vec(bytes));
        opened.flow.ready(file);
    } else if let passkey::Step::Intro { notice, .. } = step {
        let notice = *notice;
        opened.abandon(notice);
    }
}

pub(crate) fn take_reply(
    s: &mut App,
    window: WindowId,
    attempt: u64,
    reply: Reply,
    mut answer: Answer,
    tx: &mut Tx,
) {
    if !current(s, window, attempt)
        || s.windows.get(window).gate.looks_only()
        || expire(s, window, page::now(s))
    {
        if let Answer::Vault(Ok(bytes)) = &mut answer {
            drop(FileBytes::from_vec(std::mem::take(bytes)));
        }
        if matches!(reply, Reply::Confirm) {
            // Closing a dialog cannot undo a confirm that was already sent.
            page::read(s, tx);
        }
        return;
    }
    match (reply, answer) {
        (Reply::Prepare, Answer::Vault(body)) => after_prepare(s, window, attempt, body, tx),
        (Reply::PasskeyPrepare, Answer::Vault(body)) => {
            after_passkey_prepare(s, window, attempt, body)
        }
        (Reply::Passkey, Answer::Passkey(made)) => after_passkey(s, window, attempt, made, tx),
        (Reply::PasskeySeal, Answer::Vault(body)) => after_seal(s, window, body),
        (Reply::Password, Answer::Vault(body)) => {
            let result = password::decode_file(body);
            let line = if opened(s, window)
                .is_some_and(|opened| matches!(opened.flow.scope, Scope::Kept(_)))
            {
                result
                    .as_ref()
                    .err()
                    .and_then(|failure| page::check_notice(s, failure, "No file was made."))
            } else {
                None
            };
            let Some(opened) = opened_mut(s, window) else {
                return;
            };
            let file = opened.flow.password_file(result);
            opened.check_line = line;
            if opened.flow.prepared.is_none() {
                opened.words = None;
            }
            if let Some(file) = file {
                opened.file = Some(FileBytes::from_vec(file));
            } else if matches!(opened.flow.step, Step::Password { .. }) {
                crate::ui::focus_when_shown(tx, FIRST);
            }
        }
        (Reply::Confirm, Answer::Vault(body)) => {
            let Some(opened) = opened_mut(s, window) else {
                return;
            };
            if !matches!(opened.flow.step, Step::Confirming { .. }) {
                return;
            }
            opened.flow.confirmed(wire::decode_confirm(body.as_deref()));
            if matches!(opened.flow.step, Step::Verify { .. }) {
                page::send(
                    s,
                    Call::Vault(wire::status_request()),
                    Purpose::Choice(window, attempt, Reply::Status),
                    tx,
                );
                return;
            }
        }
        (Reply::Status | Reply::Settle(_), Answer::Vault(body)) => {
            let status = wire::decode_status(body.as_deref());
            if let Ok(status) = &status {
                checked(s, window, status, false);
                page::known(s, Ok(status.clone()));
            }
            if let Reply::Settle(left) = reply
                && let Some(opened) = opened_mut(s, window)
                && let Step::Verify {
                    restarting: restarting @ true,
                    notice,
                    ..
                } = &mut opened.flow.step
            {
                if left > 0 {
                    settle(s, window, attempt, left - 1, tx);
                } else {
                    *restarting = false;
                    *notice = Some(key_words::NOT_BACK);
                }
            }
        }
        (Reply::Restart, Answer::Restarted(Ok(true))) => {
            settle(s, window, attempt, create::SETTLE_READS, tx)
        }
        (Reply::Restart, Answer::Restarted(_)) => {
            if let Some(opened) = opened_mut(s, window)
                && let Step::Verify {
                    restarting, notice, ..
                } = &mut opened.flow.step
            {
                *restarting = false;
                *notice = Some(key_words::RESTART_REFUSED);
            }
        }
        _ => unreachable!("recovery replies match what was sent"),
    }
    if matches!(
        reply,
        Reply::Prepare
            | Reply::PasskeyPrepare
            | Reply::PasskeySeal
            | Reply::Password
            | Reply::Confirm
    ) {
        page::read(s, tx);
    }
}

pub(crate) fn checked(s: &mut App, window: WindowId, status: &wire::Status, only_matching: bool) {
    if !opened(s, window).is_some_and(|opened| matches!(opened.flow.step, Step::Verify { .. })) {
        return;
    }
    if let Some(opened) = opened_mut(s, window) {
        // A page read may have gone before the confirm's refusal. Only a
        // matching key is conclusive on that read; a fresh check can show it was not kept.
        if only_matching
            && opened
                .flow
                .prepared
                .as_ref()
                .map(|ids| &ids.recovery_key_id)
                != status.recovery_key_id.as_ref()
        {
            return;
        }
        opened.flow.checked(status);
        if matches!(opened.flow.step, Step::NotKept { .. }) {
            opened.words = None;
        }
    }
}

fn settle(s: &mut App, window: WindowId, attempt: u64, left: u32, tx: &mut Tx) {
    page::send_after(
        s,
        Call::Vault(wire::status_request()),
        Purpose::Choice(window, attempt, Reply::Settle(left)),
        create::SETTLE_PAUSE,
        tx,
    );
}
