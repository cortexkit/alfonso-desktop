//! Delete a password listed here for another computer. Both presses go to
//! the local vault. The other computer may no longer be reachable or paired.

use alfonso_core::sign_ins::secrets::{self as rules, there::Removal};
use alfonso_core::wire::{self, secrets::Failure};
use rune::{El, Tx};

use super::{
    Question, draw,
    driver::{self, Call, Purpose},
    there,
};
use crate::panes::sign_ins::list::command;
use crate::state::{App, WindowId};
use crate::ui::action::{Size, Weight};

fn current(s: &App, computer: &str, name: &str) -> Option<Removal> {
    let page = &s.panes.sign_ins.secrets;
    let link = s.data.sign_ins_transport_epoch?;
    if !page.selected
        || page.opened.as_deref() != Some(&there::id(computer, name))
        || page.add.is_some()
        || !driver::has_transport(s)
        || s.data.module_names.relisting()
        || !s.data.local_vault.deletes_elsewhere(Some(link))
    {
        return None;
    }
    page.book
        .removal(computer, name, &|id| there::owner(s, id), link)
}

fn still_shown(s: &App, window: WindowId, removal: &Removal) -> bool {
    super::super::windows_showing(s).contains(&window)
        && current(s, removal.computer(), removal.name()).as_ref() == Some(removal)
}

pub(super) fn action(s: &App, window: WindowId, computer: &str, name: &str) -> Option<El> {
    let page = &s.panes.sign_ins.secrets;
    let removal = current(s, computer, name)?;
    let enabled = !page.busy && !page.waits();
    if let Some(Question::DeleteThere {
        review,
        window: origin,
    }) = &page.question
    {
        if *origin != window || review.removal != removal {
            return None;
        }
        let (title, words) = review.question();
        let key = review.control();
        let drawn = key.clone();
        let button = command(
            s,
            &alfonso_core::panes::computer_check::verify_to("Delete"),
            Weight::Danger,
            Size::Form,
            enabled,
            move |s: &mut App, tx: &mut Tx| confirm(s, window, &drawn, tx),
        )
        .key(key);
        return Some(draw::question_panel(s, &title, Some(&words), button));
    }
    let key = removal.control();
    Some(
        command(
            s,
            &format!("Delete {}…", removal.subject()),
            Weight::Plain,
            Size::Compact,
            enabled && page.question.is_none(),
            move |s: &mut App, tx: &mut Tx| {
                if s.windows.id_of(tx.window_key()) != window || !still_shown(s, window, &removal) {
                    return;
                }
                let request = driver::control(s, &removal.control(), tx, |page, input| {
                    if page.question.is_some() {
                        return None;
                    }
                    removal.prepare(input)
                })
                .flatten();
                if let Some(request) = request {
                    driver::send(
                        s,
                        Call::Plain(request),
                        Purpose::PreviewThere(Box::new(removal.clone()), window),
                        tx,
                    );
                }
            },
        )
        .key(key),
    )
}

pub(super) fn failure(error: &Failure) -> &'static str {
    match error.code() {
        Some("not_found") => {
            "The password or one of its copies is no longer listed as shown. Nothing was deleted. Review the list again."
        }
        Some("sync_update_needed") => "Update the Credential Vault before deleting this password.",
        _ if *error == Failure::SetChanged => {
            "The saved copies changed. Nothing was deleted. Review the list again."
        }
        _ => rules::refusal(error),
    }
}

pub(super) fn prepared(
    s: &mut App,
    window: WindowId,
    removal: Removal,
    reply: Result<Vec<u8>, Failure>,
    tx: &mut Tx,
) {
    if !still_shown(s, window, &removal) {
        return;
    }
    match reply.and_then(|body| removal.review(&body)) {
        Ok(review) => {
            s.panes.sign_ins.secrets.question = Some(Question::DeleteThere {
                review: Box::new(review),
                window,
            });
            if s.windows.id_of(tx.window_key()) == window {
                draw::show_question(s, tx);
            }
        }
        Err(error) => {
            let page = &mut s.panes.sign_ins.secrets;
            page.notice = Some(failure(&error).into());
            if !page.book.change_home(&error) {
                driver::read_list(s, tx);
            }
        }
    }
}

pub(super) fn close_stale(s: &mut App) -> bool {
    let Some(Question::DeleteThere { review, window }) = &s.panes.sign_ins.secrets.question else {
        return false;
    };
    if still_shown(s, *window, &review.removal) {
        return false;
    }
    s.panes.sign_ins.secrets.question = None;
    true
}

fn confirm(s: &mut App, window: WindowId, key: &str, tx: &mut Tx) {
    if s.windows.id_of(tx.window_key()) != window || close_stale(s) {
        return;
    }
    let now = super::detail::delete_time(s);
    let Some(Question::DeleteThere {
        review,
        window: origin,
    }) = &s.panes.sign_ins.secrets.question
    else {
        return;
    };
    if *origin != window || review.control() != key {
        return;
    }
    let Some(current) = current(s, review.removal.computer(), review.removal.name()) else {
        return;
    };
    let result = driver::control(s, key, tx, |page, input| {
        let Some(Question::DeleteThere {
            review,
            window: origin,
        }) = &page.question
        else {
            return Ok(None);
        };
        if *origin != window || review.control() != key {
            return Ok(None);
        }
        review.commit(&current, now, input)
    });
    match result {
        Some(Ok(Some(approval))) => {
            s.panes.sign_ins.secrets.question = None;
            let request = wire::request(approval.op, &approval.params);
            driver::send(
                s,
                Call::Plain(request),
                Purpose::CommitThere {
                    subject: current.subject(),
                    approval,
                },
                tx,
            );
        }
        Some(Err(error)) => {
            let page = &mut s.panes.sign_ins.secrets;
            page.question = None;
            page.notice = Some(failure(&error).into());
            driver::read_list(s, tx);
        }
        _ => {}
    }
}
