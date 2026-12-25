//! The Advanced tab: the module's whole list of settings, as its page shows
//! them where routing doesn't serve a page of its own, with the draft,
//! review, scopes and search of every module's page. While the other tabs'
//! draft holds a change, every control of it is off and says so.

use alfonso_core::panes::settings::routing_page::words;
use alfonso_core::wire::settings::DraftKey;
use rune::El;

use super::super::{Fit, note, pages};
use super::{locks, module};
use crate::palette::Palette;
use crate::state::{App, InWindow};

pub(super) fn page(s: &InWindow, pane: u64, fit: Fit) -> El {
    pages::module_page(s, pane, module(), fit.width)
}

/// Over the settings of `key`, on the module's page and on a setting's own:
/// why their controls are off.
pub(in crate::panes::settings) fn controls_off(s: &App, key: &DraftKey, p: &Palette) -> Option<El> {
    says_locked(s, key).map(|why| note(why, p).role("status").label(why))
}

/// The same words for a sheet or a dialog that is open over those settings.
pub(in crate::panes::settings) fn says_locked(s: &App, key: &DraftKey) -> Option<&'static str> {
    locks(s, key).then_some(words::FINISH_ON_TABS)
}
