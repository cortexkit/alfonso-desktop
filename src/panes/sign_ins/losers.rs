//! Which Fonsos lose their model with the entry a removal is about: what the
//! question says of them, and whose details it needs read for that.
//!
//! Prefrontal's list of the Fonsos doesn't say which model each one uses; only
//! a Fonso's details do. They are read for the Fonsos of this computer while
//! the question is open and nothing else is left for the entry's provider, by
//! the same reads a page makes that names Fonsos without showing them. Until
//! all of them are known the question names none.

use alfonso_core::sign_ins::last_entry;
use alfonso_core::wire::connectors::{Connector, Kind};
use rune::{Color, El, col};

use super::note;
use crate::shown::Shown;
use crate::source::Data;
use crate::state::App;
use crate::ui::scale::{S8, TEXT};

/// The vault's list while the app holds it: read, over the connection there is
/// now, and followed. What was read before the last page that needs it closed
/// can be old, so it doesn't count.
pub(crate) fn held_rows(s: &App) -> Option<&[Connector]> {
    let state = Shown::peek(&s.panes.sign_ins);
    if state.preview.is_some() {
        return state.vault.rows();
    }
    state
        .route
        .is_open()
        .then(|| state.vault.latest_good_list())
        .flatten()
        .map(|(_, _, rows)| rows)
}

/// The Fonsos of this computer that a runner may host, by id and name, in the
/// fleet's order. None while the fleet isn't read. An archived one takes no
/// messages, and one without a chat has no model yet.
fn here(s: &App) -> Option<Vec<(&str, &str)>> {
    let agents = s.placed_model().agents.iter();
    if s.sample() {
        // The sample has no chats of its own to go by.
        let known = agents.filter(|agent| s.data.details_of(&agent.id).is_some());
        return Some(
            known
                .map(|agent| (agent.id.as_str(), agent.name.as_str()))
                .collect(),
        );
    }
    let fleet = &s.data.fleet;
    if !fleet.read || fleet.failed.is_some() {
        return None;
    }
    Some(
        agents
            .filter(|agent| {
                !s.data.elsewhere(&agent.id)
                    && s.data
                        .place_of(&agent.id)
                        .is_none_or(|place| !place.is_archived())
                    && s.data.may_be_on_a_runner(&agent.id)
            })
            .map(|agent| (agent.id.as_str(), agent.name.as_str()))
            .collect(),
    )
}

/// The provider whose models the open question's entry is the last to run.
fn provider(s: &App) -> Option<String> {
    let state = &s.panes.sign_ins;
    let key = state.remove.as_ref()?;
    last_entry::last_for(state.vault.rows()?, key.id())
}

/// The Fonsos whose details the open question needs.
pub(crate) fn needed(s: &App) -> Vec<String> {
    if Shown::peek(&s.panes.sign_ins).remove.is_none() || provider(s).is_none() {
        return Vec::new();
    }
    let here = here(s).unwrap_or_default();
    here.into_iter().map(|(id, _)| id.to_owned()).collect()
}

/// The names of those set to a model of `provider`; none while the model of
/// any of them isn't known.
fn names<'a>(data: &Data, here: &[(&str, &'a str)], provider: &str) -> Option<Vec<&'a str>> {
    let mut names = Vec::new();
    for (id, name) in here {
        let details = data.details_of(id)?;
        if let Some((_, model)) = &details.head
            && model.provider == provider
        {
            names.push(*name);
        }
    }
    Some(names)
}

/// What the question about `row` says of who loses it, and that work which is
/// running keeps it until its end. The tallest words that can still come keep
/// their room, so that the button under them stays where it is when the names
/// come.
pub(super) fn sentence(s: &App, row: &Connector) -> El {
    let account = row.kind != Kind::ApiKey;
    let provider = provider(s);
    let here = provider.as_ref().and_then(|_| here(s)).unwrap_or_default();
    let losers = provider
        .and_then(|provider| names(&s.data, &here, &provider))
        .and_then(|names| last_entry::losers(&names, account));
    // A copy’s question already names every computer it disappears from.
    let unnamed = if row.home_computer.is_some() {
        last_entry::RUNNING
    } else {
        last_entry::EVERYTHING
    };
    if here.is_empty() {
        return note(s, unnamed);
    }
    let every: Vec<&str> = here.iter().map(|(_, name)| *name).collect();
    // Only which is the widest matters, and that is the same at every size.
    let width = |words: &str| rune::text::measure(words, &[], TEXT, None).0;
    let widest = last_entry::widest(&every, account, width)
        .into_iter()
        .max_by(|a, b| width(a).total_cmp(&width(b)));
    // The names have the line about running work under them. Without names it
    // is part of the one sentence there is.
    let words = || col().w_full().min_w(0.).gap(S8);
    let room = |said: &str| note(s, said).color(Color::TRANSPARENT).w_full();
    let said = match losers {
        Some(losers) => words()
            .child(note(s, &losers))
            .child(note(s, last_entry::RUNNING)),
        None => words().child(note(s, unnamed)),
    };
    col()
        .key("sign-ins-losers")
        .w_full()
        .min_w(0.)
        .children(widest.map(|widest| {
            words()
                .a11y_hidden()
                .child(room(&widest))
                .child(room(last_entry::RUNNING))
        }))
        .child(said.absolute(0., 0.))
}
