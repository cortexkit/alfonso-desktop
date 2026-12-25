use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::panes::empty::Empty;
use crate::wire::flows::{GroupKey, Keeper, Maker, StateFilter, Tab};
use crate::wire::persona_flows::{Declaration, Kind, Override};

use super::*;

pub const STATE_FILTERS: [(StateFilter, &str); 4] = [
    (StateFilter::All, "All"),
    (StateFilter::Running, "Running"),
    (StateFilter::Paused, "Paused"),
    (StateFilter::Failed, "Failed"),
];

pub fn change_scope(held: &mut Flows, scope: Scope) {
    held.move_scope(scope);
    held.picked = None;
    held.armed = None;
    held.show_removed = false;
}

/// The package a flow is made from: its template, or else the package its
/// persona installs. Every flow of one package is one group in the list.
pub fn flow_package(flow: &Flow) -> Option<&str> {
    flow.display.template.as_deref().or_else(|| {
        flow.display
            .persona
            .as_ref()
            .map(|persona| persona.package.as_str())
    })
}

pub fn group_key(flow: &Flow) -> Option<GroupKey> {
    flow_package(flow).map(|package| GroupKey(package.to_owned()))
}

/// The title of the persona that keeps a copy in place, trimmed, when Basal
/// sends one: module text the person reads, so a blank title is no title.
fn keeper_title(flow: &Flow) -> Option<&str> {
    match flow.display.managed_by.as_ref()? {
        Keeper::Persona { title, .. } => title
            .as_deref()
            .map(str::trim)
            .filter(|title| !title.is_empty()),
        _ => None,
    }
}

/// What keeps a copy in place, for its chip: a persona as "Alfonso
/// persona", or a module by the name Settings gives it. None when nothing
/// keeps the copy, and when what keeps it is something this app can't name.
fn keeper_chip(flow: &Flow, modules: &ModuleNames) -> Option<Chip> {
    match flow.display.managed_by.as_ref()? {
        Keeper::Persona { .. } => {
            let mut chip = group_chip(OriginKind::Persona);
            if let Some(title) = keeper_title(flow) {
                chip.label = format!("{title} persona");
            }
            Some(chip)
        }
        Keeper::Module { module } => Some(Chip {
            kind: OriginKind::Installed,
            label: module_name(modules, module),
        }),
        Keeper::Unknown => None,
    }
}

/// A persona flow's display title from basal, trimmed: module text the person
/// reads, so blank titles count as no title and the caller keeps its words.
pub fn persona_name(flow: &Flow) -> Option<&str> {
    flow.display
        .persona
        .as_ref()
        .and_then(|persona| persona.title.as_deref())
        .map(str::trim)
        .filter(|title| !title.is_empty())
}

/// The name Basal gives a flow, unless it is blank.
pub(super) fn named(flow: &Flow) -> Option<&Name> {
    flow.display
        .name
        .as_ref()
        .filter(|name| !name.text.trim().is_empty())
}

/// What a flow is called, and whether that is only its id, drawn small.
pub fn flow_title<'a>(held: &'a Flows, flow: &'a Flow, at: NameClock) -> (Cow<'a, str>, bool) {
    if let Some(name) = named(flow) {
        return (flow_name(name, at), false);
    }
    if let Some(heading) = projected_heading(flow) {
        return (Cow::Borrowed(heading.words), false);
    }
    if let Some(package) = flow_package(flow) {
        if let Some(title) = template(held, package)
            .and_then(|entry| entry.title.as_deref())
            .filter(|title| !title.trim().is_empty())
        {
            return (Cow::Borrowed(title), false);
        }
        return (Cow::Borrowed(&flow.id), true);
    }
    let id_only = flow.title.trim().is_empty();
    (
        Cow::Borrowed(if id_only { &flow.id } else { &flow.title }),
        id_only,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OriginKind {
    /// A persona keeps the flows in place, one for each Alfonso with it.
    Persona,
    /// Copies an Alfonso made from a template, or copies nothing this app
    /// can name keeps.
    Template,
    /// A module or an Alfonso installed the flow, or a module keeps the
    /// copies in place.
    Installed,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Chip {
    pub kind: OriginKind,
    pub label: String,
}

/// Where a flow came from, for a row that stands outside a group, such as a
/// removed copy. A copy of a package says what its group would; a flow
/// installed on its own says who installed it, a module by the name
/// Settings gives it.
pub fn origin(
    flow: &Flow,
    model: &Model,
    modules: &ModuleNames,
    inside_group: bool,
) -> Option<Chip> {
    if inside_group {
        return None;
    }
    if group_key(flow).is_some() {
        return Some(
            keeper_chip(flow, modules).unwrap_or_else(|| group_chip(OriginKind::Template)),
        );
    }
    let by = match flow.display.made_by.as_ref()? {
        Maker::Agent { agent_id } => model.agent(agent_id)?.name.clone(),
        Maker::Module { module } => module_name(modules, module),
        Maker::Operator => "you".into(),
    };
    Some(Chip {
        kind: OriginKind::Installed,
        label: format!("Installed by {by}"),
    })
}

fn group_chip(kind: OriginKind) -> Chip {
    let label = match kind {
        OriginKind::Persona => "Fonso persona",
        OriginKind::Template => "Template",
        OriginKind::Installed => unreachable!(),
    };
    Chip {
        kind,
        label: label.into(),
    }
}

pub fn reaches_agent(flow: &Flow) -> Option<&str> {
    match &flow.audience {
        Some(Audience::Agent(agent)) if agent != SELF => Some(agent),
        None | Some(Audience::Agent(_)) => flow.owner.as_deref(),
        _ => None,
    }
}

/// Whether a flow's last run failed.
pub(crate) fn failed(flow: &Flow) -> bool {
    flow.last_run
        .as_ref()
        .is_some_and(|run| run.outcome == "failed")
}

fn waiting(flow: &Flow) -> bool {
    flow.state == "enabled"
        && flow.hold.is_none()
        && flow.display.expires_at_ms.is_some()
        && flow.last_run.is_none()
}

/// How a flow stands, as its row in a list says it.
pub fn display_state(flow: &Flow, model: &Model) -> String {
    if flow.state == "removed" {
        return "Removed".into();
    }
    if let Some(attempt) = unsettled(flow) {
        return first_attempt_line(attempt).into();
    }
    if flow
        .display
        .persona
        .as_ref()
        .is_some_and(|persona| persona.off)
        && let Some(agent) = flow.owner.as_deref()
    {
        return format!("Turned off for {}", agent_name(model, agent));
    }
    if waiting(flow) {
        return "Waiting".into();
    }
    if flow.state == "enabled" && flow.hold.is_none() && failed(flow) {
        return "Last run failed".into();
    }
    standing(flow)
}

/// How a flow stands, as its details say it: the list's words, with why a
/// first install was refused.
pub(super) fn state_words_in_full(flow: &Flow, model: &Model) -> String {
    match unsettled(flow) {
        Some(attempt) if flow.state != "removed" => first_attempt_words(attempt).into(),
        _ => display_state(flow, model),
    }
}

fn matches_state(filter: StateFilter, flow: &Flow) -> bool {
    // A first install that waits, was refused or can't be made out neither
    // runs nor is paused, whatever else its row says.
    if matches!(filter, StateFilter::Running | StateFilter::Paused) && unsettled(flow).is_some() {
        return false;
    }
    match filter {
        StateFilter::All => true,
        StateFilter::Running => {
            flow.state == "enabled" && flow.hold.is_none() && !failed(flow) && !waiting(flow)
        }
        StateFilter::Paused => {
            flow.state == "disabled"
                || flow
                    .display
                    .persona
                    .as_ref()
                    .is_some_and(|persona| persona.off)
        }
        StateFilter::Failed => failed(flow),
    }
}

fn value_matches(value: &Value, query: &str) -> bool {
    match value {
        Value::Array(values) => values.iter().any(|v| value_matches(v, query)),
        Value::Object(values) => values.values().any(|v| value_matches(v, query)),
        Value::String(value) => matches(value, query),
        Value::Null => false,
        value => matches(&value.to_string(), query),
    }
}

fn matches(words: &str, query: &str) -> bool {
    words.to_lowercase().contains(query)
}

fn matches_flow(
    held: &Flows,
    filter: StateFilter,
    flow: &Flow,
    model: &Model,
    query: &str,
    at: NameClock,
) -> bool {
    if !matches_state(filter, flow) {
        return false;
    }
    if query.is_empty()
        || matches(&flow_title(held, flow, at).0, query)
        || matches(&flow.purpose, query)
        || matches(&reached(flow, |id| agent_name(model, id)).0, query)
    {
        return true;
    }
    if let Some(package) = flow_package(flow) {
        let group = template(held, package);
        if matches(template_title(held, package).0, query)
            || persona_name(flow).is_some_and(|name| matches(name, query))
            || keeper_title(flow).is_some_and(|name| matches(name, query))
            || group
                .and_then(|entry| entry.purpose.as_deref())
                .is_some_and(|purpose| matches(purpose, query))
        {
            return true;
        }
    }
    let template = flow
        .display
        .template
        .as_deref()
        .and_then(|id| template(held, id));
    flow.display.params.as_ref().is_some_and(|params| {
        params.iter().any(|(key, value)| {
            value_matches(value, query)
                || value.as_str().is_some_and(|code| {
                    template.is_some_and(|entry| {
                        entry
                            .params
                            .iter()
                            .find(|p| &p.name == key)
                            .and_then(|p| p.labels.as_ref()?.get(code))
                            .is_some_and(|words| matches(words, query))
                    })
                })
        })
    })
}

/// Whether a list narrowed by `filter` and the words `query` offers the
/// removed flows: only one nothing narrows.
pub fn shows_removed(filter: StateFilter, query: &str) -> bool {
    query.trim().is_empty() && filter == StateFilter::All
}

#[derive(Clone, Copy)]
pub struct Selection<'a> {
    pub query: &'a str,
    pub alone: bool,
    pub clock: NameClock,
}

/// A details pane on its own still offers a first installed flow on arrival.
pub fn picked<'a>(held: &'a Flows, model: &Model, selection: Selection<'_>) -> Option<&'a Flow> {
    let list = overview(held, &held.scope).ok()?;
    let id = held.picked.as_deref();
    if selection.alone {
        return list
            .flows
            .iter()
            .find(|flow| flow.state != "removed" && Some(flow.id.as_str()) == id)
            .or_else(|| {
                list.flows
                    .iter()
                    .filter(|flow| flow.state != "removed")
                    .min_by_key(|flow| {
                        let title = projected_heading(flow)
                            .map_or(flow.title.as_str(), |heading| heading.words);
                        (title.to_lowercase(), &flow.id)
                    })
            });
    }
    let id = id?;
    let query = selection.query.trim().to_lowercase();
    list.flows
        .iter()
        .find(|flow| {
            flow.id == id
                && flow.state != "removed"
                && matches_flow(held, held.filter, flow, model, &query, selection.clock)
        })
        .or_else(|| {
            if held.show_removed && shows_removed(held.filter, &query) {
                held.removed
                    .get(&held.scope)?
                    .rows
                    .iter()
                    .find(|flow| flow.id == id)
            } else {
                None
            }
        })
}

pub struct PersonaSwitch {
    pub request: Override,
    pub label: String,
    pub busy: bool,
    pub refused: bool,
}

/// Only Prefrontal's matching instance declaration can authorize the
/// switch, and only on a flow Basal stores.
pub fn persona_switch(held: &Flows, flow: &Flow, model: &Model) -> Option<PersonaSwitch> {
    if !flow.stored() {
        return None;
    }
    let persona = flow.display.persona.as_ref()?;
    let agent = flow.owner.as_ref()?;
    let list = held.personas.get(agent)?.as_ref().ok()?;
    if list.agent_id != *agent || list.persona.as_ref()?.id != persona.id {
        return None;
    }
    let declaration = list
        .flows
        .iter()
        .find(|row| row.package == persona.package && switchable(row))?;
    Some(declaration_switch(held, agent, declaration, model))
}

/// Only an instance can change. Old lists used one permission for both
/// directions; on a new list the opposite permission cannot stand in.
pub fn switchable(declaration: &Declaration) -> bool {
    use crate::wire::agent_configuration::Need;
    if declaration.kind != Kind::Instance {
        return false;
    }
    match (
        &declaration.need,
        declaration.can_turn_on,
        declaration.can_turn_off,
    ) {
        (None, None, legacy) => legacy.unwrap_or(true),
        (Some(Need::Mandatory | Need::Optional), Some(true), Some(false)) => declaration.off,
        (Some(Need::Optional), Some(false), Some(true)) => !declaration.off,
        _ => false,
    }
}

/// Turning the persona flow `declaration` off, or back on, for the Alfonso
/// `agent`, with how the last press on it stands. The press sends exactly
/// `request`; a flow Basal no longer lists, because it is off, is switched
/// by Prefrontal's row alone.
pub fn declaration_switch(
    held: &Flows,
    agent: &str,
    declaration: &Declaration,
    model: &Model,
) -> PersonaSwitch {
    use crate::wire::flows::PersonaWrite;

    let write = held
        .persona_writes
        .get(&(agent.to_owned(), declaration.package.clone()));
    let verb = if declaration.off {
        "Turn on"
    } else {
        "Turn off"
    };
    PersonaSwitch {
        label: format!("{verb} for {}", agent_name(model, agent)),
        request: Override {
            agent: agent.to_owned(),
            package: declaration.package.clone(),
            clear: declaration.off,
        },
        busy: matches!(write, Some(PersonaWrite::Sending | PersonaWrite::Rereading)),
        refused: write == Some(&PersonaWrite::Refused),
    }
}

pub struct Card {
    pub id: String,
    pub title: String,
    pub small_title: bool,
    pub purpose: Option<String>,
    pub status: String,
    pub hold: Option<&'static str>,
    /// How an update stands beside the version the status is about, on a
    /// line of its own under it.
    pub update: Option<String>,
    pub tone: Tone,
    pub chip: Option<Chip>,
    pub avatar: Option<String>,
    pub picked: bool,
    pub nested: bool,
}

impl Card {
    /// Everything the row shows, in its order, for a screen reader.
    pub fn spoken(&self) -> String {
        [
            Some(self.title.as_str()),
            self.chip.as_ref().map(|chip| chip.label.as_str()),
            self.purpose.as_deref(),
            Some(self.status.as_str()),
            self.hold,
            self.update.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(". ")
    }
}

fn card(
    held: &Flows,
    flow: &Flow,
    model: &Model,
    modules: &ModuleNames,
    at: NameClock,
    nested: bool,
) -> Card {
    let (title, small_title) = flow_title(held, flow, at);
    let state = display_state(flow, model);
    let mut status = vec![state.clone()];
    if flow.state == "removed" {
        status.push(last_run(flow, at.now));
    } else if !state.starts_with("Turned off for ") {
        status.push(reach_line(flow, |agent| agent_name(model, agent)));
        if state != "Last run failed" && !waiting(flow) && flow.stored() {
            status.push(last_run(flow, at.now));
        }
    }
    // Nothing is installed for a hold to keep from running, or for anyone
    // to have installed, on a row that stands for an attempt alone.
    let hold = flow.hold.as_ref().filter(|_| flow.stored());
    let tone = if hold.is_some() {
        Tone::Muted
    } else if let Some(attempt) = flow.first_attempt() {
        first_attempt_tone(attempt)
    } else {
        match flow.state.as_str() {
            "enabled" if failed(flow) => Tone::Failed,
            "enabled" if waiting(flow) => Tone::Warning,
            "enabled" => Tone::Running,
            "needs_reconcile" => Tone::Warning,
            _ => Tone::Muted,
        }
    };
    Card {
        id: flow.id.clone(),
        title: title.into_owned(),
        small_title,
        purpose: purpose_below(flow).map(str::to_owned),
        status: status.join(" · "),
        hold: hold.map(held_words),
        update: update_words(flow).map(|update| update.line),
        tone,
        chip: origin(flow, model, modules, nested).filter(|_| flow.stored()),
        avatar: (nested || flow.state == "removed")
            .then(|| reaches_agent(flow))
            .flatten()
            .map(str::to_owned),
        picked: held.picked.as_deref() == Some(&flow.id),
        nested,
    }
}

pub struct Group {
    pub key: GroupKey,
    pub title: String,
    pub small_title: bool,
    pub purpose: Option<String>,
    pub icon: Option<String>,
    pub chip: Chip,
    pub open: bool,
    pub can_toggle: bool,
    pub count: String,
    pub failed: Option<String>,
}

pub enum ListItem {
    Warning(&'static str),
    Flow(Card),
    Group(Group),
    Removed {
        count: u64,
        open: bool,
    },
    RemovedEnd(String),
    Note(String),
    /// No flow is installed on this computer at all.
    Empty(Empty),
}

impl ListItem {
    pub fn key(&self) -> String {
        match self {
            Self::Warning(_) => "warning".into(),
            Self::Flow(card) => format!("flow-{}", card.id),
            Self::Group(group) => format!("group-{}", group.key.0),
            Self::Removed { .. } => "removed".into(),
            Self::RemovedEnd(_) => "removed-end".into(),
            Self::Note(_) | Self::Empty(_) => "note".into(),
        }
    }
}

struct Members<'a> {
    key: GroupKey,
    flows: Vec<&'a Flow>,
    chip: Chip,
}

/// Where a group's flows come from, for its chip, which also decides its
/// count: what keeps every one of them in place, when one keeper's chip
/// fits them all, and "Template" otherwise, as it does for copies an
/// Alfonso made. Two personas may share a title, such as `alfonso` and
/// `alfonso-say`, both "Alfonso": their copies read as one persona's.
pub(super) fn group_origin(flows: &[&Flow], modules: &ModuleNames) -> Chip {
    let mut chips = flows.iter().map(|flow| keeper_chip(flow, modules));
    match chips.next().flatten() {
        Some(first) if chips.all(|other| other.as_ref() == Some(&first)) => first,
        _ => group_chip(OriginKind::Template),
    }
}

/// Keep Basal's order on both sides of each disclosure, even with a filter,
/// with the groups a persona keeps before the others.
fn groups<'a>(overview: &'a Overview, modules: &ModuleNames) -> (Vec<Members<'a>>, Vec<&'a Flow>) {
    let mut slots = HashMap::new();
    let mut groups: Vec<Members<'_>> = Vec::new();
    let mut singles = Vec::new();
    for flow in overview.flows.iter().filter(|flow| flow.state != "removed") {
        if let Some(key) = group_key(flow) {
            let slot = slots.entry(key.clone()).or_insert_with(|| {
                groups.push(Members {
                    key,
                    flows: Vec::new(),
                    chip: group_chip(OriginKind::Template),
                });
                groups.len() - 1
            });
            groups[*slot].flows.push(flow);
        } else {
            singles.push(flow);
        }
    }
    for group in &mut groups {
        group.chip = group_origin(&group.flows, modules);
    }
    groups.sort_by_key(|group| group.chip.kind != OriginKind::Persona);
    (groups, singles)
}

/// Every flow `overview` holds but the removed ones, in the order the list
/// shows them with every group open: the groups a persona keeps, then the
/// other groups, each in Basal's order, then the flows outside a group.
pub fn place_order<'a>(overview: &'a Overview, modules: &ModuleNames) -> Vec<&'a Flow> {
    let (groups, singles) = groups(overview, modules);
    groups
        .into_iter()
        .flat_map(|group| group.flows)
        .chain(singles)
        .collect()
}

pub struct List {
    pub count: usize,
    pub items: Vec<ListItem>,
}

/// The Flows place's list: the flows read for the Alfonso its picker
/// holds, or every Alfonso's, narrowed by the words `query` typed in its
/// search and by its state filter.
pub fn list<'a>(
    held: &'a Flows,
    model: &Model,
    modules: &ModuleNames,
    query: &str,
    at: NameClock,
) -> Result<List, Notice<'a>> {
    let listed = Listed {
        scope: &held.scope,
        group: None,
        query,
        filter: held.filter,
    };
    list_of(held, listed, model, modules, at)
}

/// Which overview a list shows, and what narrows it.
pub(super) struct Listed<'q> {
    /// The scope whose overview, and whose removed flows, the list shows.
    pub scope: &'q Scope,
    /// The Alfonso of the group the list's pane sits in, by registry id;
    /// none for the Flows place's list.
    pub group: Option<&'q str>,
    /// The words typed in the list's search.
    pub query: &'q str,
    pub filter: StateFilter,
}

pub(super) fn list_of<'a>(
    held: &'a Flows,
    listed: Listed<'_>,
    model: &Model,
    modules: &ModuleNames,
    at: NameClock,
) -> Result<List, Notice<'a>> {
    let Listed {
        scope,
        group,
        query,
        filter,
    } = listed;
    let overview = overview(held, scope)?;
    let query = query.trim().to_lowercase();
    let filtered = !query.is_empty() || filter != StateFilter::All;
    let mut items = Vec::new();
    if overview.membership_unknown {
        items.push(ListItem::Warning(concat!(crate::module_name!(BASAL), " couldn’t read which workspaces Fonsos belong to, so flows for a workspace may be missing.")));
    }
    let (groups, singles) = groups(overview, modules);
    let count = singles.len() + groups.iter().map(|group| group.flows.len()).sum::<usize>();
    let before = items.len();
    for members in groups {
        let package = members.key.0.as_str();
        // A group's heading says what its flows do, from the package's
        // catalog words. Where a persona's flow came from is its chip's
        // job: one persona gives its Alfonsos several packages, so a
        // heading of the persona's title would read the same over each.
        let (title, small_title) = {
            let (title, small) = template_title(held, package);
            (title.to_owned(), small)
        };
        let catalog = template(held, package);
        let purpose = catalog.and_then(|entry| entry.purpose.as_deref());
        let shown = members
            .flows
            .iter()
            .copied()
            .filter(|flow| matches_flow(held, filter, flow, model, &query, at))
            .collect::<Vec<_>>();
        if shown.is_empty() {
            continue;
        }
        let all = members.flows.len();
        let failed = shown.iter().filter(|flow| failed(flow)).count();
        // A group a persona keeps counts the Alfonsos it serves; any other
        // group counts its copies.
        let is_persona = members.chip.kind == OriginKind::Persona;
        let count = if is_persona {
            let count = shown
                .iter()
                .filter_map(|flow| flow.owner.as_deref())
                .collect::<HashSet<_>>()
                .len();
            if count == 1 {
                "1 Fonso".into()
            } else {
                format!("{count} Fonsos")
            }
        } else {
            shown.len().to_string()
        };
        let open = filtered || held.opened.contains(&members.key);
        let purpose = if filtered {
            let suffix = if filter == StateFilter::Failed {
                "failed"
            } else {
                "match"
            };
            Some(format!("{} of {all} {suffix}", shown.len()))
        } else {
            purpose.map(str::to_owned)
        };
        items.push(ListItem::Group(Group {
            title,
            key: members.key,
            small_title,
            purpose,
            icon: catalog.and_then(|entry| entry.icon.clone()),
            chip: members.chip,
            count,
            failed: (failed != 0).then(|| format!("{failed} failed")),
            open,
            can_toggle: !filtered,
        }));
        if open {
            items.extend(
                shown
                    .into_iter()
                    .map(|flow| ListItem::Flow(card(held, flow, model, modules, at, true))),
            );
        }
    }
    items.extend(
        singles
            .into_iter()
            .filter(|flow| matches_flow(held, filter, flow, model, &query, at))
            .map(|flow| ListItem::Flow(card(held, flow, model, modules, at, false))),
    );
    if items.len() == before {
        // A search or a scope that leaves nothing keeps one line: flows may
        // still be installed. A pane in an Alfonso's group shows the empty
        // look when Basal lists that Alfonso no flow at all.
        items.push(if filtered {
            ListItem::Note("No matching flows.".into())
        } else if let Some(agent) = group {
            ListItem::Empty(no_flows(&agent_name(model, agent)))
        } else if let Some(agent) = scope {
            ListItem::Note(format!("No flows reach {}.", agent_name(model, agent)))
        } else {
            ListItem::Empty(Empty::new(
                "No flows installed",
                "Flows installed on this computer show here.",
                "No flows are installed on this computer.",
            ))
        });
    }
    if shows_removed(filter, &query)
        && let Some(count) = overview.removed_count.filter(|count| *count > 0)
    {
        items.push(ListItem::Removed {
            count,
            open: held.show_removed,
        });
        if held.show_removed {
            let pages = held.removed.get(scope);
            if let Some(pages) = pages {
                items.extend(
                    pages
                        .rows
                        .iter()
                        .map(|flow| ListItem::Flow(card(held, flow, model, modules, at, false))),
                );
            }
            let end = match pages {
                Some(pages) if pages.error.is_some() => pages.error.clone(),
                Some(pages) if pages.cursor.is_some() => Some(format!(
                    "Showing the newest {} of {count}. Scroll for more.",
                    pages.rows.len()
                )),
                Some(pages) if pages.loaded() => None,
                _ => Some("Reading…".into()),
            };
            if let Some(end) = end {
                items.push(ListItem::RemovedEnd(end));
            }
        }
    }
    Ok(List { count, items })
}

/// Readies the place to show `flow` picked, as a link from elsewhere in the
/// app opens it: every Alfonso's flows on the Flows tab, no state filter,
/// and the flow's group open, so its row is in the list beside its details.
pub fn show_flow(held: &mut Flows, flow: &Flow) {
    change_scope(held, None);
    held.tab = Tab::Flows;
    held.filter = StateFilter::All;
    if let Some(key) = group_key(flow) {
        held.opened.insert(key);
    }
    pick(held, flow.id.clone());
}

pub fn show_template_flows(held: &mut Flows, id: &str) -> String {
    change_scope(held, None);
    held.tab = Tab::Flows;
    held.filter = StateFilter::All;
    template_title(held, id).0.into()
}
