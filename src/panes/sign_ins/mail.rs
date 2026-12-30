//! A Mail shortcut opens the ordinary Google form, not a sign-in request.

use std::collections::HashMap;

use alfonso_core::sign_ins::state::{MailAnswer, WriteId};
use rune::Tx;

use super::{TITLE, actions, add};
use crate::shown::Shown;
use crate::source::mail::{SignInAnswer, SignInIntent, held_here};
use crate::state::{App, WindowId};

#[derive(Default)]
pub(super) struct Following {
    forms: HashMap<WindowId, SignInIntent>,
    active: Option<(WriteId, SignInIntent)>,
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    s.data
        .mail
        .retain_sign_in_windows(|window| s.windows.has(window));
    let held = Shown::quiet(&mut s.panes.sign_ins);
    held.mail.forms.retain(|window, _| s.windows.has(*window));
    let Some(intent) = s.data.mail.sign_in_waits(window).cloned() else {
        return false;
    };
    if s.view_of(window).template_name() != TITLE || s.windows.get(window).gate.looks_only() {
        return false;
    }
    if !held_here(s, &intent.agent) {
        s.data.mail.take_sign_in_for(window);
        return false;
    }
    if s.panes.sign_ins.vault.sign_in_open() {
        return false;
    }
    if let Some(credential) = intent.credential.as_deref() {
        if !actions::show_mail_row(s, credential, tx) {
            return false;
        }
    } else {
        const GOOGLE: &str = "oauth:google-workspace";
        if !s
            .panes
            .sign_ins
            .vault
            .add_entries("")
            .any(|entry| entry.id == GOOGLE)
        {
            return false;
        }
        add::at(s, Some(GOOGLE), tx);
        if !add::shown_in(s, window) {
            return false;
        }
    }
    s.data.mail.take_sign_in_for(window);
    Shown::quiet(&mut s.panes.sign_ins)
        .mail
        .forms
        .insert(window, intent);
    true
}

pub(super) fn started(s: &mut App, window: WindowId, id: WriteId) {
    let state = Shown::quiet(&mut s.panes.sign_ins);
    let Some(intent) = state.mail.forms.get(&window) else {
        return;
    };
    if state
        .vault
        .hold_mail_sign_in(id, intent.credential.as_deref())
    {
        state.mail.active = Some((id, intent.clone()));
    }
}

pub(super) fn answered(s: &mut App, start: WriteId, answer: MailAnswer) {
    let held = &mut Shown::quiet(&mut s.panes.sign_ins).mail;
    if held.active.as_ref().is_none_or(|(id, _)| *id != start) {
        return;
    }
    let Some((_, intent)) = held.active.take() else {
        return;
    };
    if !s.data.mail.available() || !held_here(s, &intent.agent) {
        return;
    }
    s.data
        .mail
        .sign_in_answer(intent.clone(), classify(&intent.expected_address, answer));
}

fn classify(expected: &str, answer: MailAnswer) -> SignInAnswer {
    match answer {
        MailAnswer::Mailbox(address) if expected.eq_ignore_ascii_case(&address) => {
            SignInAnswer::ExpectedMailbox
        }
        MailAnswer::Mailbox(_) | MailAnswer::AnotherMailbox => SignInAnswer::AnotherMailbox,
        MailAnswer::NoIdentity => SignInAnswer::Closed,
    }
}

#[cfg(test)]
#[test]
fn mail_sign_in_confirms_only_the_expected_mailbox() {
    let expected = "office@example.org";
    assert!(matches!(
        classify(expected, MailAnswer::Mailbox("Office@example.org".into())),
        SignInAnswer::ExpectedMailbox
    ));
    assert!(matches!(
        classify(
            expected,
            MailAnswer::Mailbox("office+elsewhere@example.org".into())
        ),
        SignInAnswer::AnotherMailbox
    ));
    assert!(matches!(
        classify(expected, MailAnswer::AnotherMailbox),
        SignInAnswer::AnotherMailbox
    ));
    assert!(matches!(
        classify(expected, MailAnswer::NoIdentity),
        SignInAnswer::Closed
    ));
}
