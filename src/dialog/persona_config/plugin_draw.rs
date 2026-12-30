//! The plugins the page's Alfonso may use, as core sets them out: from the
//! list read where the Alfonso is, with the words of this computer's Catalog.
//! The one list of the Abilities page draws them (`super::one_list`).

use alfonso_core::panes::persona_config::plugins::{self as rules, Body, Catalog};

use super::{AccessAt, Opened, plugin_read};
use crate::state::App;

/// The titles of the plugins with a switch that waits for Save.
pub(super) fn changed(s: &App, opened: &Opened) -> Vec<String> {
    let Some((shown, _)) = listed(s, opened) else {
        return Vec::new();
    };
    match shown.body {
        Body::Rows(rows) => rows
            .into_iter()
            .filter(|row| row.changed)
            .map(|row| row.title)
            .collect(),
        Body::Unread(_) | Body::NoneInstalled | Body::NoneThere => Vec::new(),
    }
}

/// What the page lists, with where its list was read; none before a hire.
pub(super) fn listed(s: &App, opened: &Opened) -> Option<(rules::Section, Option<AccessAt>)> {
    let agent = opened.agent.as_deref()?;
    let held = s.data.configurations.of(agent);
    let place = super::plugin_place(s, opened);
    let (read, read_at) = plugin_read(held, place.as_ref());
    let cloud = &s.data.cloud_catalog;
    let connected = crate::panes::catalog::connected_plugins(s);
    let catalog = Catalog {
        packages: cloud.packages.as_deref(),
        directory: &cloud.directory,
        connected: &connected,
    };
    let switches = opened.switches_over(place.as_ref().map(|place| &place.at));
    let gmail = alfonso_core::wire::mail::GMAIL;
    let off = super::mail_limit::for_row(s, opened, gmail).map(|_| gmail);
    Some((
        rules::section_with_off(&read, &catalog, switches, off),
        read_at.cloned(),
    ))
}
