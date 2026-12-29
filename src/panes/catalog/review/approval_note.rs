//! The effective action approval setting for a computer's Catalog review.

use alfonso_core::panes::catalog::review::present;
use alfonso_core::wire::settings::{DraftKey, Level};

use super::Opened;
use crate::source::catalog_reads::reviews::HERE;
use crate::source::settings_reads::Driver;
use crate::state::{App, WindowId};

const MODULE: &str = "plexus";
const PATH: &str = "/approvals/ask_first_writes";

fn key() -> DraftKey {
    DraftKey::new(MODULE, Level::User)
}

pub(super) fn version<'a>(s: &'a App, opened: &Opened) -> Option<&'a str> {
    // The Settings driver and the running module roster describe only this
    // computer. Neither is evidence about the computer of a paired review.
    if opened.dialog.opening().route != HERE {
        return None;
    }
    s.data.module_names.running_version(MODULE)
}

/// Follow the effective setting while a review has action rows that need
/// the explanation. A scripted window may show a setting already read for
/// another window but does not request it.
pub(crate) fn followed(s: &App, window: WindowId) -> Option<DraftKey> {
    if s.windows.get(window).gate.looks_only() {
        return None;
    }
    let opened = super::opened(s, window)?;
    let reviewed = opened.dialog.reviewed()?;
    (present::supports_open_approvals(version(s, opened)?)
        && reviewed
            .assessment()
            .plugins()
            .any(present::has_asking_actions))
    .then(key)
}

pub(super) fn effective<'a>(s: &'a App, opened: &Opened) -> Option<&'a str> {
    if opened.dialog.opening().route != HERE {
        return None;
    }
    let reads = Driver::level_reads(&s.data);
    let key = key();
    if reads.status(&key).retry_reason().is_some() {
        return None;
    }
    reads
        .shown(&s.data.settings, &key)?
        .value_at(PATH)?
        .as_str()
}
