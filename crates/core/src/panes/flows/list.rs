use crate::phrases::Sentences as _;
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
    held.picked_on = None;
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

fn waiting(flow: &Flow, now: i64) -> bool {
    flow.state == "enabled"
        && flow.hold.is_none()
        && flow.display.expires_at_ms.is_some()
        && flow.last_run.is_none()
        && !missed(flow, now)
}

/// How long after its time a flow with one time may still be about to run:
/// Basal starts a late one within a minute, or right after it is back itself.
const LATE_MS: i64 = 3 * 60 * 1000;

/// A one-time schedule can be in the past with no completed run. The list
/// does not tell us whether a late run is already pending.
fn missed(flow: &Flow, now: i64) -> bool {
    flow.state == "enabled"
        && flow.hold.is_none()
        && flow.last_run.is_none()
        && only_time(flow).is_some_and(|at| at.saturating_add(LATE_MS) < now)
}

/// The instant at which `flow` runs, when it runs at one instant alone.
pub(super) fn only_time(flow: &Flow) -> Option<i64> {
    let schedule = flow.display.when.as_ref()?.schedule.as_ref()?;
    (schedule.cron.is_none() && schedule.interval.is_none())
        .then(|| schedule.at_ms())
        .flatten()
}

/// A stored automation's end, as distinct from the time of a one-off reminder.
pub(super) fn ends_at(flow: &Flow) -> Option<i64> {
    (flow.stored() && flow.state != "removed" && only_time(flow).is_none())
        .then_some(flow.display.expires_at_ms)
        .flatten()
}

fn ended(flow: &Flow, now: i64) -> bool {
    ends_at(flow).is_some_and(|at| at <= now)
}

/// The Alfonso whose automation `flow` is, when it is archived and the flow
/// would run otherwise. Automations lists such a flow as if it ran.
fn resting<'a>(flow: &Flow, model: &'a Model) -> Option<&'a str> {
    let owner = model.agent(flow.owner.as_deref()?)?;
    let archived = owner
        .place
        .as_ref()
        .is_some_and(|place| place.is_archived());
    (flow.stored() && flow.state == "enabled" && archived).then_some(&owner.name)
}

/// How a flow stands, as its row in a list says it.
pub fn display_state(flow: &Flow, model: &Model) -> String {
    if flow.state == "removed" {
        return "Removed".into();
    }
    if let Some(attempt) = unsettled(flow) {
        return first_attempt_line(attempt).into();
    }
    if ended(flow, model.now) {
        return "Ended".into();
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
    if let Some(name) = resting(flow, model) {
        return format!("Rests while {name} is archived");
    }
    if waiting(flow, model.now) {
        return "Waiting".into();
    }
    if missed(flow, model.now) {
        return "Scheduled time passed".into();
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

fn matches_state(filter: StateFilter, flow: &Flow, model: &Model) -> bool {
    let now = model.now;
    // A first install that waits, was refused or can't be made out neither
    // runs nor is paused, whatever else its row says.
    if matches!(filter, StateFilter::Running | StateFilter::Paused)
        && (unsettled(flow).is_some() || ended(flow, now))
    {
        return false;
    }
    match filter {
        StateFilter::All => true,
        StateFilter::Running => {
            flow.state == "enabled"
                && flow.hold.is_none()
                && !failed(flow)
                && !waiting(flow, now)
                && !missed(flow, now)
                && resting(flow, model).is_none()
        }
        StateFilter::Paused => {
            flow.state == "disabled"
                || (flow.state == "pending_approval" && flow.move_stopped())
                || resting(flow, model).is_some()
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
    if !matches_state(filter, flow, model) {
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
    picked_over(held, &Sources::here(held), model, selection).map(|(_, flow)| flow)
}

/// The picked flow among those of `sources`, with its computer. `place` is
/// this computer's store, which holds the scope and the pick.
pub fn picked_over<'a>(
    place: &Flows,
    sources: &Sources<'a>,
    model: &Model,
    selection: Selection<'_>,
) -> Option<(Source<'a>, &'a Flow)> {
    let read = sources.read(&place.scope);
    let on = sources.of(place.picked_on.as_deref());
    let listed = on.and_then(|on| {
        let mut read = read.iter();
        read.find(|(source, _)| source.computer == on.computer)
    });
    let id = place.picked.as_deref();
    if selection.alone {
        let picked = listed.and_then(|(source, list)| {
            let mut flows = list.flows.iter();
            let flow =
                flows.find(|flow| flow.state != "removed" && Some(flow.id.as_str()) == id)?;
            Some((*source, flow))
        });
        // The first computer that has a flow offers it: another one that
        // answers later never takes the place of what is being read.
        return picked.or_else(|| {
            read.iter().find_map(|(source, list)| {
                let flow = list
                    .flows
                    .iter()
                    .filter(|flow| flow.state != "removed")
                    .min_by_key(|flow| {
                        let title = projected_heading(flow)
                            .map_or(flow.title.as_str(), |heading| heading.words);
                        (title.to_lowercase(), &flow.id)
                    })?;
                Some((*source, flow))
            })
        });
    }
    let (id, (source, list)) = (id?, listed?);
    let query = selection.query.trim().to_lowercase();
    let held = source.held;
    list.flows
        .iter()
        .find(|flow| {
            flow.id == id
                && flow.state != "removed"
                && matches_flow(held, place.filter, flow, model, &query, selection.clock)
        })
        .or_else(|| {
            if place.show_removed && shows_removed(place.filter, &query) {
                held.removed
                    .get(&place.scope)?
                    .rows
                    .iter()
                    .find(|flow| flow.id == id)
            } else {
                None
            }
        })
        .map(|flow| (*source, flow))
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
    /// The paired computer the flow runs on; none for this one.
    pub computer: Option<String>,
    pub id: String,
    pub title: String,
    pub small_title: bool,
    pub purpose: Option<String>,
    pub status: String,
    /// Where it runs, "on Reef", once more than one computer is paired.
    pub place: Option<String>,
    pub hold: Option<String>,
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
            self.place.as_deref(),
            self.hold.as_deref(),
            self.update.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .sentences()
    }

    /// The row's quiet line: how the flow stands, and last where it runs.
    pub fn quiet(&self) -> Cow<'_, str> {
        match &self.place {
            None => self.status.as_str().into(),
            Some(on) => format!("{} · {}", self.status, row_place(on)).into(),
        }
    }
}

/// What every row of one list is made with.
struct Rows<'r> {
    place: &'r Flows,
    named: bool,
    model: &'r Model,
    modules: &'r ModuleNames,
    at: NameClock,
}

fn card(rows: &Rows<'_>, source: &Source<'_>, flow: &Flow, nested: bool) -> Card {
    let (held, model, modules, at) = (source.held, rows.model, rows.modules, rows.at);
    let (title, small_title) = flow_title(held, flow, at);
    let state = display_state(flow, model);
    let mut status = vec![state.clone()];
    if flow.state == "removed" {
        status.push(last_run(flow, at.now));
    } else if !state.starts_with("Turned off for ") {
        // In a group a row carries the avatar of the Fonso it reaches, and
        // its title mostly the name, as in "Tidy Mae’s board".
        let named = nested
            && reaches_agent(flow).is_some_and(|agent| title.contains(&agent_name(model, agent)));
        if !named {
            status.push(reach_line(flow, |agent| agent_name(model, agent)));
        }
        if state != "Last run failed" && !waiting(flow, model.now) && flow.stored() {
            status.push(last_run(flow, at.now));
        }
    }
    // Nothing is installed for a hold to keep from running, or for anyone
    // to have installed, on a row that stands for an attempt alone.
    let hold = flow.hold.as_ref().filter(|_| flow.stored());
    let tone = if hold.is_some() || ended(flow, model.now) {
        Tone::Muted
    } else if let Some(attempt) = flow.first_attempt() {
        first_attempt_tone(attempt)
    } else {
        match flow.state.as_str() {
            "enabled" if resting(flow, model).is_some() => Tone::Muted,
            "enabled" if failed(flow) => Tone::Failed,
            "enabled" if waiting(flow, model.now) => Tone::Warning,
            "enabled" if missed(flow, model.now) => Tone::Muted,
            "enabled" => Tone::Running,
            "needs_reconcile" => Tone::Warning,
            _ => Tone::Muted,
        }
    };
    Card {
        computer: source.computer.map(str::to_owned),
        place: rows.named.then(|| source.on()),
        id: flow.id.clone(),
        title: title.into_owned(),
        small_title,
        purpose: purpose_below(flow).map(str::to_owned),
        status: status.join(" · "),
        hold: hold.map(|hold| held_words(hold, source.place())),
        update: update_words(flow).map(|update| update.line),
        tone,
        chip: origin(flow, model, modules, nested).filter(|_| flow.stored()),
        avatar: (nested || flow.state == "removed")
            .then(|| reaches_agent(flow))
            .flatten()
            .map(str::to_owned),
        picked: rows.place.picked.as_deref() == Some(&flow.id)
            && rows.place.picked_on.as_deref() == source.computer,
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
    /// How many there are, always with the word for them.
    pub count: String,
    pub failed: Option<String>,
    /// Where all its flows run, "on Reef", once more than one computer is
    /// paired: none while they run on several, as each row then says.
    pub place: Option<String>,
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
    /// A computer whose flows aren't all here, and why.
    Behind {
        computer: Option<String>,
        words: String,
    },
}

impl ListItem {
    pub fn key(&self) -> String {
        match self {
            Self::Warning(_) => "warning".into(),
            Self::Flow(card) => format!("flow{}", flow_key(card.computer.as_deref(), &card.id)),
            Self::Group(group) => format!("group-{}", group.key.0),
            Self::Removed { .. } => "removed".into(),
            Self::RemovedEnd(_) => "removed-end".into(),
            Self::Note(_) | Self::Empty(_) => "note".into(),
            Self::Behind { computer, .. } => {
                format!("behind {}", computer.as_deref().unwrap_or("here"))
            }
        }
    }
}

/// How the flow `id` of `computer` is told from every other in a key: two
/// computers can hold the same id. The name of a paired one stands before
/// the id with its length, so no id can be read as another computer's.
pub fn flow_key(computer: Option<&str>, id: &str) -> String {
    match computer {
        None => format!("-{id}"),
        Some(computer) => format!(" {}:{computer}-{id}", computer.len()),
    }
}

struct Members<'a> {
    key: GroupKey,
    flows: Vec<(Source<'a>, &'a Flow)>,
    chip: Chip,
}

impl<'a> Members<'a> {
    /// The template these flows are made from, as the first of their
    /// computers that names it does. A paired computer can have one this
    /// computer doesn't.
    fn named_by(&self) -> Source<'a> {
        let package = self.key.0.as_str();
        let mut sources = self.flows.iter().map(|(source, _)| *source);
        let first = self.flows[0].0;
        sources
            .find(|source| !template_title(source.held, package).1)
            .unwrap_or(first)
    }

    /// Where they all run, if that is one computer.
    fn place(&self) -> Option<String> {
        let first = self.flows[0].0;
        let mut sources = self.flows.iter();
        sources
            .all(|(source, _)| source.computer == first.computer)
            .then(|| first.on())
    }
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

/// `count` with its word: "1 Fonso", "2 Fonsos".
fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// How many copies of `package` there are, by what one of them is: a reminder
/// or a watch, as CortexKit's own templates are called, or else a flow.
fn copies(package: &str, count: usize) -> String {
    let words = package.rsplit(['/', '@']).find(|part| !part.is_empty());
    let is = |word: &str| {
        words
            .into_iter()
            .flat_map(|name| name.split(['-', '_', ' ']))
            .any(|part| part == word)
    };
    if is("remind") || is("reminder") {
        counted(count, "reminder", "reminders")
    } else if is("watch") {
        counted(count, "watch", "watches")
    } else {
        counted(count, "automation", "automations")
    }
}

/// Keep Basal's order on both sides of each disclosure, even with a filter,
/// with the groups a persona keeps before the others.
///
/// The flows of several computers are one list in the same order, which is
/// by id: Basal lists each computer's that way.
#[allow(clippy::type_complexity)]
fn groups<'a>(
    read: &[(Source<'a>, &'a Overview)],
    modules: &ModuleNames,
) -> (Vec<Members<'a>>, Vec<(Source<'a>, &'a Flow)>) {
    let mut flows: Vec<(Source<'_>, &Flow)> = Vec::new();
    for (source, overview) in read {
        let listed = overview.flows.iter().filter(|flow| flow.state != "removed");
        flows.extend(listed.map(|flow| (*source, flow)));
    }
    if read.len() > 1 {
        flows.sort_by(|(_, a), (_, b)| a.id.cmp(&b.id));
    }
    let mut slots = HashMap::new();
    let mut groups: Vec<Members<'_>> = Vec::new();
    let mut singles = Vec::new();
    for (source, flow) in flows {
        if let Some(key) = group_key(flow) {
            let slot = slots.entry(key.clone()).or_insert_with(|| {
                groups.push(Members {
                    key,
                    flows: Vec::new(),
                    chip: group_chip(OriginKind::Template),
                });
                groups.len() - 1
            });
            groups[*slot].flows.push((source, flow));
        } else {
            singles.push((source, flow));
        }
    }
    for group in &mut groups {
        let flows: Vec<&Flow> = group.flows.iter().map(|(_, flow)| *flow).collect();
        group.chip = group_origin(&flows, modules);
    }
    groups.sort_by_key(|group| group.chip.kind != OriginKind::Persona);
    (groups, singles)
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
    list_over(held, &Sources::here(held), model, modules, query, at)
}

/// [`list`] over the flows of `sources`. `place` is this computer's store,
/// which holds the scope, the state filter, the pick and the open groups.
pub fn list_over<'a>(
    place: &Flows,
    sources: &Sources<'a>,
    model: &Model,
    modules: &ModuleNames,
    query: &str,
    at: NameClock,
) -> Result<List, Notice<'a>> {
    let listed = Listed {
        scope: &place.scope,
        group: None,
        query,
        filter: place.filter,
    };
    list_of(place, sources, listed, model, modules, at)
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
    place: &Flows,
    sources: &Sources<'a>,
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
    let read = sources.read(scope);
    if read.is_empty() {
        first_notice(sources, scope)?;
    }
    let query = query.trim().to_lowercase();
    let filtered = !query.is_empty() || filter != StateFilter::All;
    let rows = Rows {
        place,
        named: sources.named,
        model,
        modules,
        at,
    };
    let mut items = Vec::new();
    if read.iter().any(|(_, overview)| overview.membership_unknown) {
        items.push(ListItem::Warning(concat!(crate::module_name!(BASAL), " couldn’t read which workspaces Fonsos belong to, so automations for a workspace may be missing.")));
    }
    let (groups, singles) = groups(&read, modules);
    let count = singles.len() + groups.iter().map(|group| group.flows.len()).sum::<usize>();
    let before = items.len();
    for members in groups {
        let package = members.key.0.as_str();
        // A group's heading says what its flows do, from the package's
        // catalog words. Where a persona's flow came from is its chip's
        // job: one persona gives its Alfonsos several packages, so a
        // heading of the persona's title would read the same over each.
        let named_by = members.named_by().held;
        let (title, small_title) = {
            let (title, small) = template_title(named_by, package);
            (title.to_owned(), small)
        };
        let catalog = template(named_by, package);
        let purpose = catalog.and_then(|entry| entry.purpose.as_deref());
        let shown = members
            .flows
            .iter()
            .copied()
            .filter(|(source, flow)| matches_flow(source.held, filter, flow, model, &query, at))
            .collect::<Vec<_>>();
        if shown.is_empty() {
            continue;
        }
        let all = members.flows.len();
        let failed = shown.iter().filter(|(_, flow)| failed(flow)).count();
        // A group a persona keeps counts the Alfonsos it serves; any other
        // group counts its copies.
        let is_persona = members.chip.kind == OriginKind::Persona;
        let count = if is_persona {
            let served = shown
                .iter()
                .filter_map(|(_, flow)| flow.owner.as_deref())
                .collect::<HashSet<_>>();
            counted(served.len(), "Fonso", "Fonsos")
        } else {
            copies(package, shown.len())
        };
        let open = filtered || place.opened.contains(&members.key);
        // What the group says of all its flows, no row in it says again.
        let said = purpose.map(str::to_owned);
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
            place: members.place().filter(|_| sources.named),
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
                    .map(|(source, flow)| card(&rows, &source, flow, true))
                    .map(|mut card| {
                        card.purpose = card.purpose.filter(|own| Some(own) != said.as_ref());
                        ListItem::Flow(card)
                    }),
            );
        }
    }
    items.extend(
        singles
            .into_iter()
            .filter(|(source, flow)| matches_flow(source.held, filter, flow, model, &query, at))
            .map(|(source, flow)| ListItem::Flow(card(&rows, &source, flow, false))),
    );
    let behind = behind(sources, scope, at);
    if items.len() == before {
        // A search or a scope that leaves nothing keeps one line: flows may
        // still be installed. A pane in an Alfonso's group shows the empty
        // look when Basal lists that Alfonso no flow at all.
        items.extend(if read.is_empty() {
            None
        } else if filtered {
            Some(ListItem::Note("No matching automations.".into()))
        } else if !behind.is_empty() {
            // A computer's flows are missing, so there may be some: only its
            // own line says so.
            None
        } else if let Some(agent) = group {
            Some(ListItem::Empty(no_flows(&agent_name(model, agent))))
        } else if let Some(agent) = scope {
            let name = agent_name(model, agent);
            Some(ListItem::Note(format!("No automations reach {name}.")))
        } else if sources.named {
            Some(ListItem::Empty(Empty::new(
                "No automations installed",
                "Automations installed on your computers show here.",
                "No automations are installed on your computers.",
            )))
        } else {
            Some(ListItem::Empty(Empty::new(
                "No automations installed",
                "Automations installed on this computer show here.",
                "No automations are installed on this computer.",
            )))
        });
    }
    if shows_removed(filter, &query) {
        items.extend(removed(&rows, &read, scope));
    }
    items.extend(behind);
    Ok(List { count, items })
}

/// The removed flows of every computer read, under one switch.
fn removed(rows: &Rows<'_>, read: &[(Source<'_>, &Overview)], scope: &Scope) -> Vec<ListItem> {
    let with: Vec<&(Source<'_>, &Overview)> = read
        .iter()
        .filter(|(_, overview)| overview.removed_count.is_some_and(|count| count > 0))
        .collect();
    let count: u64 = with.iter().filter_map(|(_, list)| list.removed_count).sum();
    if count == 0 {
        return Vec::new();
    }
    let open = rows.place.show_removed;
    let mut items = vec![ListItem::Removed { count, open }];
    if !open {
        return items;
    }
    let mut shown = 0;
    let (mut error, mut more, mut reading) = (None, false, false);
    for (source, _) in with {
        let Some(pages) = source.held.removed.get(scope) else {
            reading = true;
            continue;
        };
        shown += pages.rows.len();
        let cards = pages.rows.iter();
        items.extend(cards.map(|flow| ListItem::Flow(card(rows, source, flow, false))));
        if pages.error.is_some() {
            error = error.or_else(|| pages.error.clone());
        } else if pages.cursor.is_some() {
            more = true;
        } else if !pages.loaded() {
            reading = true;
        }
    }
    let end = if error.is_some() {
        error
    } else if more {
        Some(format!(
            "Showing the newest {shown} of {count}. Scroll for more."
        ))
    } else {
        reading.then(|| "Reading…".into())
    };
    items.extend(end.map(ListItem::RemovedEnd));
    items
}

/// One line for each computer whose flows of `scope` aren't all in the list,
/// or aren't what it would say now.
fn behind(sources: &Sources<'_>, scope: &Scope, at: NameClock) -> Vec<ListItem> {
    if !sources.named {
        return Vec::new();
    }
    let line = |source: &Source<'_>| match source.computer {
        Some(_) => standing_line(source.name, source.standing, at),
        None => match source.held.lists.get(scope) {
            Some(Ok(_)) => None,
            Some(Err(reason)) => Some(reason.clone()),
            None => standing_line(source.name, Standing::Reading, at),
        },
    };
    let lines = sources.list.iter().filter_map(|source| {
        Some(ListItem::Behind {
            computer: source.computer.map(str::to_owned),
            words: line(source)?,
        })
    });
    lines.collect()
}

/// Readies the place to show `flow` picked, as a link from elsewhere in the
/// app opens it: every Alfonso's flows on the Flows tab, no state filter,
/// and the flow's group open, so its row is in the list beside its details.
pub fn show_flow(held: &mut Flows, flow: &Flow) {
    show_flow_on(held, None, flow);
}

/// [`show_flow`] for a flow of the paired computer `computer`, or of this one.
pub fn show_flow_on(held: &mut Flows, computer: Option<&str>, flow: &Flow) {
    change_scope(held, None);
    held.tab = Tab::Flows;
    held.filter = StateFilter::All;
    if let Some(key) = group_key(flow) {
        held.opened.insert(key);
    }
    pick_on(held, computer, flow.id.clone());
}

pub fn show_template_flows(held: &mut Flows, id: &str) -> String {
    change_scope(held, None);
    held.tab = Tab::Flows;
    held.filter = StateFilter::All;
    template_title(held, id).0.into()
}
