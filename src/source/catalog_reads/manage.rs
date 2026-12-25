//! What uses an installed package and its removal, as the Catalog side
//! reads and sends them. An update is reviewed and approved as an install
//! is (`reviews`).
//!
//! The removal plan goes out at the press that opens it, and once more when
//! Entorhinal says what the person was shown has changed. The local catalog
//! reader also checks what uses a picked package and refreshes it when the
//! package changes. The input gate checks that the person pressed the
//! control before a removal goes out. The app never sends a write again on
//! its own.

use alfonso_core::panes::catalog::remove;
use alfonso_core::wire::projects::catalog_remove as removal;

// Reads go out the way the place's writes do: once, with the test's
// stand-in for Entorhinal answering at once where there is one.
use super::{Event, write};
use crate::shown::Shown;
use crate::state::App;

/// A read an answer calls for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FollowUp {
    /// The removal's plan, again.
    Plan(String),
    /// The package changed: what uses it is read again, and so is what's
    /// installed.
    Changed(String),
}

pub(super) fn after_removal(answered: &remove::Answered) -> Vec<FollowUp> {
    let plan = answered.preview.clone().map(FollowUp::Plan);
    let changed = answered.finished.clone().map(FollowUp::Changed);
    plan.into_iter().chain(changed).collect()
}

/// Starts the reads the answers called for; true when a package changed,
/// so what's installed is read again.
pub(super) fn follow_up(s: &mut App) -> bool {
    let follow_ups = std::mem::take(&mut Shown::quiet(&mut s.data.cloud_catalog).follow_ups);
    let mut changed = false;
    for follow_up in follow_ups {
        match follow_up {
            // The plan's state already says it is out again.
            FollowUp::Plan(package) => send_plan(s, package),
            FollowUp::Changed(package) => {
                Shown::quiet(&mut s.data.cloud_catalog)
                    .used_by
                    .changed(&package);
                changed = true;
            }
        }
    }
    changed
}

/// Reads what removing `package` would do. The caller has marked it as out.
pub(crate) fn send_plan(s: &mut App, package: String) {
    let request = removal::preview(&package);
    write(s, request, move |result| {
        Event::Plan(package, removal::preview_reply(result))
    });
}

/// Sends the removal of `package` by the plan whose digest is `digest`,
/// under `key`. The caller has let the press through the input gate and
/// marked it as out.
pub(crate) fn send_remove(s: &mut App, package: &str, digest: &str, key: String) {
    let request = removal::remove(package, digest, &key);
    write(s, request, move |result| {
        Event::Remove(key, removal::remove_reply(result))
    });
}
