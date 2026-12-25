//! A test's stand-in for the calls of [`super`]: each call is recorded as
//! it goes instead of leaving, and the test may answer it at once with the
//! event its reply would have brought.

use std::sync::Arc;

use alfonso_core::panes::projects::folders::{
    jobs::{Computer, JobRef},
    vault::Out as VaultOut,
};
use alfonso_core::wire::projects::folder_jobs::AddRequest;

use super::Event;
use crate::{shown::Shown, state::App};

/// The test's answers: the event a call brings back, if any.
pub(crate) type Calls = Arc<dyn Fn(&Sent) -> Option<Event> + Send + Sync>;

/// One call, as it would have gone.
#[derive(Clone, Debug)]
pub(crate) enum Sent {
    Vault(VaultOut),
    Add {
        computer: Computer,
        key: String,
        request: AddRequest,
    },
    Status(JobRef),
    Cancel(JobRef),
    Watch {
        computer: Computer,
        number: u64,
    },
    Readback(JobRef, u64),
}

/// Records `call` and hands the test's answer to the poll. `true` while a
/// test plays the calls back, when nothing leaves.
pub(crate) fn sent(s: &mut App, call: Sent) -> bool {
    let Some(calls) = Shown::peek(&s.data.project_folders).calls.clone() else {
        return false;
    };
    let answer = calls(&call);
    let held = Shown::quiet(&mut s.data.project_folders);
    held.sent.push(call);
    if let Some(event) = answer {
        held.events.push(event);
    }
    s.wake_for_poll();
    true
}
