//! Pause, Resume and Uninstall of a flow on a paired computer.
//!
//! Each is called only after the press has spent the input gate's
//! authorization for exactly this computer, flow and action. It goes once,
//! over the link the pressed button was drawn for, or not at all: when that
//! link is replaced first, nothing is sent and the flow's details say so.
//! A lost answer is never a reason to send it again; a read of that
//! computer's list says what became of it.

use std::sync::Arc;

use alfonso_core::panes::flows::{Act, changed_words, not_reached};
use alfonso_core::wire::conn::{CancelWrite, Write};
use alfonso_core::wire::flows::{
    self, Changed, Scope, TOGGLE_WAIT, Toggle, ToggleFollowup, ToggleReply,
};
use tokio::time::Instant;

use super::App;
use crate::shown::{Shown, ShownBy};
use crate::source::computer_lists::paired_conn;

/// The paired computer a button was drawn for, by the link it was reached
/// over then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pressed {
    pub(crate) computer: String,
    pub(crate) number: u64,
    pub(crate) name: String,
}

/// The write for `at`'s link and the number of the store it is about, or
/// none once the link is gone, when the flow `id` says that nothing was sent.
fn write(s: &mut App, at: &Pressed, id: &str) -> Option<(Write, u64)> {
    let cancel = Arc::<CancelWrite>::default();
    let made = Shown::peek(&s.live)
        .as_ref()
        .and_then(|live| live.write_to_computer(&mut s.data, &at.computer, at.number, &cancel));
    let serial = ShownBy::peek(&s.data.flows_there)
        .get(&at.computer)
        .map(|there| there.serial);
    if let (Some(write), Some(serial)) = (made, serial) {
        return Some((write, serial));
    }
    let failed = Some((id.to_owned(), not_reached(&at.name)));
    s.data
        .change_flows(Some(&at.computer), |held| held.failed = failed);
    None
}

/// Sends the uninstall of the flow `id`, pressed in the list of `scope`.
pub(crate) fn uninstall_there(s: &mut App, at: &Pressed, id: String, scope: Scope) {
    let Some((write, serial)) = write(s, at, &id) else {
        return;
    };
    s.data
        .change_flows(Some(&at.computer), |held| held.begin_uninstall(&id));
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    let (out, computer, name) = (live.out.clone(), at.computer.clone(), at.name.clone());
    live.runtime.spawn(async move {
        let changed = flows::uninstall_there(&write, &id).await;
        out.change(move |data| {
            data.change_there(&computer, serial, |there| {
                let words = |changed: &Changed| changed_words(&name, Act::Uninstall, changed);
                there.uninstalled(&id, &scope, changed, words);
                true
            });
        });
    });
}

/// Sends the pause or resume of the flow `id`, pressed in the list of `scope`.
pub(crate) fn toggle_there(s: &mut App, at: &Pressed, id: String, scope: Scope, action: Toggle) {
    let Some((write, serial)) = write(s, at, &id) else {
        return;
    };
    let mut begun = None;
    s.data.change_flows(Some(&at.computer), |held| {
        begun = held.begin_toggle(id, scope, action);
    });
    let (Some((attempt, settled)), Some(live)) = (begun, Shown::peek(&s.live).as_ref()) else {
        return;
    };
    let deadline = Instant::now() + TOGGLE_WAIT;
    let (out, runtime) = (live.out.clone(), live.runtime.handle().clone());
    let (computer, name) = (at.computer.clone(), at.name.clone());
    live.runtime.spawn(async move {
        let sent = async {
            match flows::toggle_there(&write, action, &attempt.id).await {
                Changed::Done { changed } => ToggleReply::Accepted { changed },
                Changed::Unanswered => ToggleReply::Unanswered,
                no => ToggleReply::Refused(changed_words(&name, Act::Toggle(action), &no)),
            }
        };
        match flows::follow_toggle(deadline, settled, sent).await {
            ToggleFollowup::Confirmed => {}
            ToggleFollowup::Refused(reason) => {
                out.change(move |data| {
                    data.change_there(&computer, serial, |there| {
                        there.flows.refuse_toggle(&attempt, reason)
                    });
                });
            }
            ToggleFollowup::Read => {
                out.clone().change(move |data| {
                    let mut begun = None;
                    data.change_there(&computer, serial, |there| {
                        begun = there.flows.begin_toggle_reread(&attempt);
                        false
                    });
                    let Some(read) = begun else {
                        return;
                    };
                    let link = Shown::peek(&data.computer_bindings).get(&computer);
                    let conn = link.and_then(|link| paired_conn(data, link));
                    runtime.spawn(async move {
                        let list = match conn {
                            Some(conn) => flows::fetch_list_there(&conn, &attempt.scope)
                                .await
                                .map_err(|trouble| format!("{trouble:?}")),
                            None => Err("no link to the other computer".into()),
                        };
                        out.change(move |data| {
                            data.change_there(&computer, serial, |there| {
                                there.flows.end_toggle_reread(&attempt, read, list)
                            });
                        });
                    });
                });
            }
        }
    });
}
