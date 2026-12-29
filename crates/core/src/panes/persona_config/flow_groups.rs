//! The Flows tab's groups of the flows Prefrontal's configuration lists,
//! placed by what the configuration says of each: the Catalog flows ready
//! to add, the kinds of flow the Alfonso can use (Available, split by how
//! Prefrontal marks each to run), the persona's flows its persona list says
//! are off, the other choices the person may check, and the flows this
//! computer can't serve now (Unavailable).
//!
//! A row stands where the last read puts it. Checking, unchecking or
//! reverting it changes its check and change mark, never its group, and the
//! Available count is what was saved. A row whose package is blank, or
//! whose package appears more than once across the persona's flows and this
//! computer's others, can't be told apart from another row: it gets no
//! check, and the Available count is unknown rather than a number that
//! might be wrong.
//!
//! A flow's template is found through the template id the configuration
//! row carries for it, or, for a plain package that carries none, through
//! the package itself, which is then its template id. A template is never
//! found by any other name.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    Batch, Context, Draft, FlowGroup, Item, Mode, Note, Row, Tag, Tone, flow_check, flow_group,
    missing, needs_modules,
};
use crate::wire::agent_configuration::{Configuration, Flow, Kind, Need, Runs, State};
use crate::wire::flows::Template;

/// The heading over the Catalog flows Prefrontal says the Alfonso can add
/// now.
pub const READY: &str = "Ready to add from the Catalog";
/// The Available group's heading over the flows Prefrontal marks as started
/// by the Alfonso when it needs them.
pub const ON_DEMAND: &str = "On demand";
/// The Available group's heading over the flows Prefrontal doesn't mark as
/// automatic or on demand: an older Prefrontal's, which marks none, or a
/// mark this app doesn't know.
pub const OTHER_RUNS: &str = "Other";
/// The heading over the unchecked flows the person may still pick.
pub const OTHER_CHOICES: &str = "Other choices";
/// The heading over the flows this computer can't serve now.
pub const UNAVAILABLE: &str = "Unavailable";

/// The heading over the kinds of flow the Alfonso named `name` can use.
pub fn available_title(name: &str) -> String {
    format!("Available to {name}")
}

/// The line under Automatic while every flow there is one the persona
/// declares, naming the persona by its title when it has one. A title that
/// already ends in "persona" isn't given the word twice.
pub fn set_up_by(persona: Option<&str>) -> String {
    match persona.map(str::trim).filter(|title| !title.is_empty()) {
        Some(title) if title.eq_ignore_ascii_case("persona") => "Set up by the persona.".into(),
        Some(title) if ends_in_persona(title) => format!("Set up by the {title}."),
        Some(title) => format!("Set up by the {title} persona."),
        None => "Set up by the persona.".into(),
    }
}

/// Whether a persona's title already ends in the word "persona", so the
/// words naming it don't add the word again.
pub(super) fn ends_in_persona(title: &str) -> bool {
    const SUFFIX: &str = " persona";
    title.len() > SUFFIX.len()
        && title.is_char_boundary(title.len() - SUFFIX.len())
        && title[title.len() - SUFFIX.len()..].eq_ignore_ascii_case(SUFFIX)
}

/// Checking a kind of flow permits setup, which can happen more than once.
pub fn on_demand(name: &str) -> String {
    format!(
        "These run only after {name} sets one up. Ask {name} for it. {name} can use the same automation more than once."
    )
}

/// The titles of on-demand kinds that this batch enables, as named when the
/// person pressed Save. Already checked kinds and unchecked changes don't count.
pub fn enabled_on_demand(draft: &Draft, batch: &Batch, templates: &[Template]) -> Vec<String> {
    batch
        .changes
        .iter()
        .filter(|change| change.kind == Kind::Flow && change.checked == Some(true))
        .filter_map(|change| {
            let flow = draft
                .edited()
                .flows()
                .find(|flow| flow.package == change.id)?;
            (flow.runs == Some(Runs::OnDemand)).then(|| kind_title(flow, template(flow, templates)))
        })
        .collect()
}

/// Whether a flow's package tells it apart from every other flow the
/// configuration lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Identity {
    Known,
    /// The package is blank.
    Missing,
    /// The package appears more than once across the persona's flows and
    /// this computer's others.
    Ambiguous,
}

/// Where a flow comes from, as far as the configuration says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Declared by the persona: a row of the persona's own flows that
    /// carries Prefrontal's list of its copies, even an empty list.
    Persona,
    /// The configuration doesn't say: a row without that list, which is
    /// how an older Prefrontal sends every flow, how this computer's other
    /// flows come, and how a Catalog flow the person added comes.
    Unknown,
}

/// One flow as the Flows tab lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowRow {
    /// The check, tag, note, change mark and install as the other tabs'
    /// rows have them. The title is the flow's own descriptive title, else
    /// its template's, else its package; the summary is its template's
    /// purpose.
    pub row: Row,
    /// The exact package, shown under the title while the title is
    /// something else.
    pub package: Option<String>,
    /// The template id the package maps to, as the row gives it or, for a
    /// plain package, the package itself. `None` when there is none to go
    /// by.
    pub template_id: Option<String>,
    /// Whether this computer serves it now, or it waits for its setup.
    pub state: State,
    pub origin: Origin,
    pub identity: Identity,
    /// The ability it comes with, by its package, which is why its check is
    /// locked. The page names the ability by its title ([`comes_with`]).
    pub from_ability: Option<String>,
}

/// Under an automation that runs because an ability is on: the ability, by
/// its title, or by its package while the abilities haven't been read.
pub fn comes_with(ability: &str) -> String {
    format!("Comes with {ability}")
}

/// The kinds of flow the Alfonso can use, by how Prefrontal marks each to
/// run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Available {
    /// How many kinds there are; `None` while a package in the read can't
    /// be told apart from another, or the read leaves out this computer's
    /// other flows, so the number can't be known.
    pub count: Option<usize>,
    pub automatic: Vec<FlowRow>,
    pub on_demand: Vec<FlowRow>,
    /// Those with no mark, or one this app doesn't know: no mark is taken
    /// to mean on demand.
    pub other: Vec<FlowRow>,
}

impl Available {
    /// Whether the line naming the persona ([`set_up_by`]) shows under
    /// Automatic: only while every flow there is one the persona declares.
    pub fn set_up_by_persona(&self) -> bool {
        !self.automatic.is_empty()
            && self
                .automatic
                .iter()
                .all(|kind| kind.origin == Origin::Persona)
    }
}

/// The Flows tab's groups, each in the read's order: the persona's flows
/// first, then this computer's others.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlowGroups {
    /// Unchecked Catalog flows Prefrontal says can be added now. Only an
    /// existing Alfonso's page has any.
    pub ready: Vec<FlowRow>,
    pub available: Available,
    /// The persona's flows its persona list says are off for the Alfonso.
    /// They are kept here, not counted as available, so a flow turned off
    /// never drops out of the tab.
    pub off: Vec<FlowRow>,
    /// Unchecked flows the person may still pick, as the other tabs offer
    /// them.
    pub other_choices: Vec<FlowRow>,
    /// Flows this computer can't serve now. One that wasn't saved checked
    /// can't be checked here; one that was keeps its uncheck.
    pub unavailable: Vec<FlowRow>,
}

impl FlowGroups {
    /// A Catalog instance either stands on its copy or keeps its configuration
    /// row. On the latter its declaration, not a draft checkbox, decides the switch.
    pub(super) fn reconcile_catalog(
        &mut self,
        in_copy: impl Fn(&str) -> bool,
        declared: impl Fn(&str) -> bool,
    ) {
        let available = &mut self.available;
        for rows in [
            &mut available.automatic,
            &mut available.on_demand,
            &mut available.other,
        ] {
            let before = rows.len();
            retain_catalog_choices(rows, &in_copy, &declared);
            if let Some(count) = &mut available.count {
                *count -= before - rows.len();
            }
        }
        for rows in [
            &mut self.ready,
            &mut self.off,
            &mut self.other_choices,
            &mut self.unavailable,
        ] {
            retain_catalog_choices(rows, &in_copy, &declared);
        }
    }

    /// Names each ability a flow comes with by the title `title` gives its
    /// package. One it doesn't know keeps its package.
    pub fn name_abilities(&mut self, title: impl Fn(&str) -> Option<String>) {
        let available = &mut self.available;
        for row in [
            &mut self.ready,
            &mut available.automatic,
            &mut available.on_demand,
            &mut available.other,
            &mut self.off,
            &mut self.other_choices,
            &mut self.unavailable,
        ]
        .into_iter()
        .flatten()
        {
            if let Some(ability) = &mut row.from_ability
                && let Some(title) = title(ability).filter(|title| !title.trim().is_empty())
            {
                *ability = title;
            }
        }
    }
}

fn retain_catalog_choices(
    rows: &mut Vec<FlowRow>,
    in_copy: impl Fn(&str) -> bool,
    declared: impl Fn(&str) -> bool,
) {
    rows.retain_mut(|kind| {
        let package = &kind.row.item.id;
        if kind.identity == Identity::Known && declared(package) {
            kind.row.checkable = false;
            return !in_copy(package);
        }
        true
    });
}

/// Where a flow of the read stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Ready,
    Available(FlowGroup),
    Off,
    OtherChoice,
    Unavailable,
}

/// The groups of the configuration's flows. `off` holds the packages the
/// persona list says the persona has turned off for this Alfonso; the
/// caller passes only a list read for this Alfonso and its current persona.
/// In the hire form's preview nothing takes a press and nothing offers an
/// install.
pub fn flow_groups(
    mode: Mode,
    draft: &Draft,
    context: &Context<'_>,
    off: &BTreeSet<String>,
) -> FlowGroups {
    let read = draft.read();
    let counts = package_counts(read, draft.edited());
    let mut groups = FlowGroups::default();
    let mut every_known = true;
    for (flow, listed) in in_order(read) {
        let identity = match counts.get(flow.package.as_str()) {
            _ if flow.package.trim().is_empty() => Identity::Missing,
            Some(count) if *count > 1 => Identity::Ambiguous,
            _ => Identity::Known,
        };
        every_known &= identity == Identity::Known;
        let place = place(mode, flow, listed, identity, off, context);
        let row = flow_row(flow, listed, identity, mode, draft, context);
        match place {
            Place::Ready => groups.ready.push(row),
            Place::Available(FlowGroup::Automatic) => groups.available.automatic.push(row),
            Place::Available(FlowGroup::OnDemand) => groups.available.on_demand.push(row),
            Place::Available(FlowGroup::Unmarked) => groups.available.other.push(row),
            Place::Off => groups.off.push(row),
            Place::OtherChoice => groups.other_choices.push(row),
            Place::Unavailable => groups.unavailable.push(row),
        }
    }
    // Without this computer's other flows, a package could appear there too
    // and so be ambiguous: the count can't be known.
    let complete = read.other.is_some() && draft.edited().other.is_some();
    let available = &mut groups.available;
    let kinds = available.automatic.len() + available.on_demand.len() + available.other.len();
    available.count = (every_known && complete).then_some(kinds);
    groups
}

/// Every flow of `config` with whether the persona lists it, the persona's
/// first.
fn in_order(config: &Configuration) -> impl Iterator<Item = (&Flow, bool)> {
    config.listed.flows.iter().map(|flow| (flow, true)).chain(
        config
            .other
            .iter()
            .flat_map(|other| &other.flows)
            .map(|flow| (flow, false)),
    )
}

/// How often each package appears in the read, or in the person's copy of
/// it, whichever has it more often.
fn package_counts<'a>(
    read: &'a Configuration,
    edited: &'a Configuration,
) -> BTreeMap<&'a str, usize> {
    let count = |config: &'a Configuration| {
        let mut counts = BTreeMap::new();
        for flow in config.flows() {
            *counts.entry(flow.package.as_str()).or_insert(0) += 1;
        }
        counts
    };
    let mut counts = count(read);
    for (package, seen) in count(edited) {
        let held = counts.entry(package).or_insert(0);
        *held = (*held).max(seen);
    }
    counts
}

/// Whether the configuration says this computer can serve a flow now, or
/// will once its setup is done. Any other state, including one this app
/// doesn't know, says it can't.
pub(super) fn servable(state: &State) -> bool {
    matches!(state, State::Served | State::NeedsSetup)
}

fn place(
    mode: Mode,
    flow: &Flow,
    listed: bool,
    identity: Identity,
    off: &BTreeSet<String>,
    context: &Context<'_>,
) -> Place {
    let known = identity == Identity::Known;
    if known && listed && off.contains(&flow.package) {
        Place::Off
    } else if !servable(&flow.state) {
        Place::Unavailable
    } else if flow.checked {
        Place::Available(flow_group(flow))
    } else if known && mode == Mode::Alfonso && !listed && ready(flow, context) {
        Place::Ready
    } else {
        Place::OtherChoice
    }
}

/// Whether an unchecked flow of this computer's others is one Prefrontal
/// says the Alfonso can add now: an optional, unlocked Catalog flow with
/// its template id, marked to run automatically, waiting only for the setup
/// Automations does when it is checked, and needing no module this
/// computer isn't known to run.
fn ready(flow: &Flow, context: &Context<'_>) -> bool {
    flow.need == Need::Optional
        && !flow.locked
        && flow
            .template_id
            .as_deref()
            .is_some_and(|id| !id.trim().is_empty())
        && flow.runs == Some(Runs::Automatic)
        && flow.state == State::NeedsSetup
        && flow
            .requires
            .iter()
            .flat_map(|requires| &requires.modules)
            .all(|module| (context.runs)(module) == Some(true))
}

/// The template id `flow` maps to: the one its row gives, or a plain
/// package's own. A blank one gives none.
fn template_id(flow: &Flow) -> Option<&str> {
    match &flow.template_id {
        Some(id) => Some(id.as_str()),
        None => Some(flow.package.as_str()),
    }
    .filter(|id| !id.trim().is_empty())
}

/// The one template named by `flow`'s template id; none where two share
/// the name.
fn template<'a>(flow: &Flow, templates: &'a [Template]) -> Option<&'a Template> {
    let id = template_id(flow)?;
    let mut named = templates.iter().filter(|template| template.name == id);
    let found = named.next()?;
    named.next().is_none().then_some(found)
}

/// A flow's title: its own when that says more than its package or
/// template id, else its template's, else its package.
fn kind_title(flow: &Flow, template: Option<&Template>) -> String {
    let own = flow.title.trim();
    if !own.is_empty() && own != flow.package && Some(own) != template_id(flow) {
        return own.to_owned();
    }
    template
        .and_then(|template| template.title.as_deref())
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .unwrap_or(&flow.package)
        .to_owned()
}

/// The row of `read`, one flow of the read, with the check and change mark
/// the person's copy of the configuration gives it.
fn flow_row(
    read: &Flow,
    listed: bool,
    identity: Identity,
    mode: Mode,
    draft: &Draft,
    context: &Context<'_>,
) -> FlowRow {
    let known = identity == Identity::Known;
    // The person's copy holds the read's rows with only their checks
    // changed. A row that can't be told apart from another is shown as read.
    let shown = if known {
        draft
            .edited()
            .flows()
            .find(|flow| flow.package == read.package)
            .unwrap_or(read)
    } else {
        read
    };
    let item = Item::flow(&shown.package);
    let missing = missing(shown, context);
    let greyed = !missing.is_empty();
    let template = template(shown, context.templates);
    let title = kind_title(shown, template);
    let preview = mode == Mode::Preview;
    let editable = !preview && !greyed && draft.flow_toggles(&read.package);
    FlowRow {
        package: (!shown.package.trim().is_empty() && shown.package != title)
            .then(|| shown.package.clone()),
        template_id: template_id(shown).map(str::to_owned),
        state: read.state.clone(),
        origin: if known && listed && read.flow_ids.is_some() {
            Origin::Persona
        } else {
            Origin::Unknown
        },
        identity,
        from_ability: read
            .from_ability
            .clone()
            .filter(|ability| !ability.trim().is_empty()),
        row: Row {
            title,
            tag: Tag::of(&shown.need, listed),
            summary: template
                .and_then(|template| template.purpose.clone())
                .filter(|purpose| !purpose.trim().is_empty()),
            tools: None,
            check: flow_check(shown, greyed, editable),
            checkable: editable,
            fixed: None,
            delivery: None,
            served_by: None,
            opens: false,
            open: false,
            note: greyed.then(|| Note {
                text: needs_modules(&missing),
                tone: Tone::Warn,
            }),
            changed: known && draft.changed(&item),
            refused: false,
            tool_rows: Vec::new(),
            tools_unread: false,
            install: if preview {
                None
            } else {
                shown
                    .requires
                    .iter()
                    .flat_map(|requires| &requires.modules)
                    .find(|module| (context.runs)(module) == Some(false))
                    .cloned()
            },
            item,
        },
    }
}

#[cfg(test)]
mod tests;
