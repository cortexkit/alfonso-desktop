//! A Flows pane in an Alfonso's group. Every pane in a group shows that
//! group's Alfonso, so this one lists the flows Basal reads for it: the same
//! read the Flows place's Alfonso picker makes when it picks that Alfonso.
//! Which flows reach an Alfonso (those for every Alfonso, its own and its
//! workspaces') is Basal's to say; the app never works it out from the
//! whole computer's list, so the pane's count and its removed flows are that
//! Alfonso's, as Basal counts them.
//!
//! The pane has no Alfonso picker, since the group says whose flows show,
//! and no Templates tab, since templates are the whole computer's and live
//! in the Flows place. It keeps the place's search and state filter only
//! while it is tall enough for them.

use super::list::{Listed, list_of};
use super::*;
use crate::panes::empty::Empty;
use crate::wire::flows::StateFilter;

/// The least height, header included, at which a Flows pane in a group
/// shows its search and state filter: room for the pane's header, the two
/// rows of controls and about two flows under them. A shorter pane gives
/// its room to the list.
pub const GROUP_CONTROLS_FROM: f32 = 260.;

/// Whether a Flows pane in a group, last drawn `height` points tall with
/// its header, shows its search and state filter. Before its first frame
/// its height isn't known and it shows them, as the place does; the next
/// frame fits it.
pub fn group_controls(height: Option<f32>) -> bool {
    height.is_none_or(|height| height >= GROUP_CONTROLS_FROM)
}

/// The scope a Flows pane in the group of the Alfonso `agent`, by its
/// registry id, lists and has read: that Alfonso's, as the place's picker
/// reads it.
pub fn group_scope(agent: &str) -> Scope {
    Some(agent.to_owned())
}

/// What narrows the list of a Flows pane in a group: the words `query`
/// typed in its search and the state filter, while it shows them, or
/// nothing while it is too short for them (`query` none), as a list never
/// narrows by a control the person can't see.
pub fn group_narrowing<'q>(held: &Flows, query: Option<&'q str>) -> (&'q str, StateFilter) {
    match query {
        Some(query) => (query, held.filter),
        None => ("", StateFilter::All),
    }
}

/// The list of a Flows pane in the group of the Alfonso `agent`, by its
/// registry id: the overview Basal read for that Alfonso, never the one the
/// Flows place's picker holds, narrowed as [`group_narrowing`] says for
/// `query`. Until that overview is read, the pane says it is reading.
pub fn group_list<'a>(
    held: &'a Flows,
    agent: &str,
    model: &Model,
    modules: &ModuleNames,
    query: Option<&str>,
    at: NameClock,
) -> Result<List, Notice<'a>> {
    group_list_over(held, &Sources::here(held), agent, model, modules, query, at)
}

/// [`group_list`] from the computer that holds the Alfonso. `place` is this
/// computer's store, which holds the state filter and the pick.
pub fn group_list_over<'a>(
    place: &Flows,
    sources: &Sources<'a>,
    agent: &str,
    model: &Model,
    modules: &ModuleNames,
    query: Option<&str>,
    at: NameClock,
) -> Result<List, Notice<'a>> {
    let scope = group_scope(agent);
    let (query, filter) = group_narrowing(place, query);
    let listed = Listed {
        scope: &scope,
        group: Some(agent),
        query,
        filter,
    };
    list_of(place, sources, listed, model, modules, at)
}

/// What a Flows pane in the group of the Alfonso called `name` says when
/// Basal lists no flow for it.
pub fn no_flows(name: &str) -> Empty {
    Empty::new(
        "No automations yet",
        format!("Automations that run for {name} show here."),
        format!("{name} has no automations."),
    )
}
