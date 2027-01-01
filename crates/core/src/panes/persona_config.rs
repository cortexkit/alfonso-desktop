//! What an Alfonso is made of, in tabs: its persona's capabilities (tools
//! grouped by what they do) and the ones on this computer the persona doesn't
//! list; its flows, grouped by how Prefrontal marks each to run; its skills,
//! the persona's and this computer's others; the role each kind of worker it
//! starts runs ([`workers`], which are only shown); and what it may use: the
//! plugins installed on its computer ([`plugins`]) and that computer's own
//! abilities, with what each may reach ([`abilities`]).
//! The person checks and unchecks items, picks how a capability reaches the
//! model (Direct, Pinned or Search) and which module serves it, unchecks
//! single tools, and switches plugins on and off; Save sends every change
//! to Prefrontal as one batch, and each plugin switch to Service
//! Connections as its own call. A flow is only checked or unchecked: the
//! page neither shows nor sends the values of its template's inputs.
//!
//! The window with an Alfonso's details shows the tabs as pages of its own.
//! Before a hire, when the Alfonso doesn't exist yet, three of them are a page
//! over the hire form. A saved change doesn't apply at once: it
//! waits as the Alfonso's next plan, which the plan-change view shows, so
//! this page says nothing about when it applies.
//!
//! Every title, summary and tool name is Prefrontal's; modules are named by
//! the names they declare in the catalog.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use self::plugins::PluginSave;
use crate::gate::Operation;
use crate::phrases::and_list;
use crate::wire::agent_configuration::{
    AlwaysOn, Capability, Change, Configuration, Configured, Delivery, Flow, Kind, Need, Refused,
    Runs, Skill, State, Tool, configure, configure_with_skills,
};
use crate::wire::agent_details::Request;
use crate::wire::flows::Template;
use crate::wire::health::ModuleNames;

pub mod abilities;
pub mod copies;
pub mod flow_groups;
pub mod plugins;
pub mod skills;
pub mod workers;

pub const WIDTH: f32 = 860.;

/// The heading over what the persona lists, in the Tools and Skills tabs.
pub const FROM_PERSONA: &str = "From the persona";
pub const OTHER_TOOLS: &str = "Other tools";
pub const OTHER_ABOUT: &str = "Tools on this computer the persona doesn\u{2019}t list.";
pub const OTHER_SKILLS: &str = "Other skills";
pub const OTHER_SKILLS_ABOUT: &str = "Skills on this computer the persona doesn\u{2019}t list.";
/// The heading over the flows Prefrontal marks as set up for the Alfonso.
pub const AUTOMATIC: &str = "Automatic";
/// The heading over the flows Prefrontal doesn't mark as automatic or as
/// started when needed: an older Prefrontal's, which marks none, or a mark
/// this app doesn't know.
pub const FLOWS: &str = "Automations";
/// The heading over what this computer has, in the Plugins and Abilities
/// tabs.
pub const ON_THIS_COMPUTER: &str = "On this computer";
/// What a mandatory capability says where the others offer a choice.
pub const ALWAYS: &str = "Always in the tool list";
/// Whose the memory pack is, on the page about memory.
pub const FROM_PROJECT: &str = "From the project";
pub const SERVED_BY: &str = "Served by";
/// A tool can be absent from the current plan without a saved choice.
pub const TOOL_OFF: &str = "Off";
/// What an opened capability says in place of its tools when the module
/// the person picked has tools that can't be read right now.
pub const TOOLS_UNREAD: &str =
    "Its tools can\u{2019}t be read right now. They\u{2019}ll all be on.";
pub const INSTALL: &str = "Install\u{2026}";
pub const SAVE: &str = "Save";
pub const SAVING: &str = "Saving\u{2026}";
pub const DONE: &str = "Done";
pub const USE_DEFAULTS: &str = "Use the defaults";
/// The head's way back to the hire form the page opened from.
pub const HIRE_FORM: &str = "Hire form";
/// The foot's note in the hire form while nothing is changed.
pub const DEFAULTS: &str = "The persona\u{2019}s defaults";
pub const READING: &str = "Reading what it is made of\u{2026}";
/// Named in the status bar's hints.
pub const NEXT_HINT: &str = "Next";
pub const CHECK_HINT: &str = "Check";
pub const BACK_HINT: &str = "Back";
/// The words for Prefrontal's refusal while it takes no configuration
/// changes on this computer yet; the page stays fully readable.
pub const WRITES_UNAVAILABLE: &str = concat!(
    "Saving waits for an update to ",
    crate::module_name!(PREFRONTAL),
    "."
);
/// What a row says after Prefrontal refused a batch because two picked
/// modules would give tools of one name. Prefrontal doesn't say which, so
/// every row whose module changed says it.
pub const CLASH_REFUSED: &str = "Two picked modules would put tools with the same name in the tool list. Pick another module, or uncheck a tool.";

/// The page's title for the Alfonso (agent) named `name`: "What Clio is
/// made of".
pub fn title(name: &str) -> String {
    format!("What {name} is made of")
}

/// The line under the title before a hire: which persona, and that nothing
/// exists yet.
pub fn persona_line(persona: &str) -> String {
    format!("{persona} persona \u{b7} nothing is made until you hire")
}

/// These lists describe the saved choice, not necessarily what runs now.
pub fn waiting_persona(read: &Configuration) -> Option<String> {
    let active = read.persona_in_effect.as_ref()?;
    let title = if !active.id.starts_with("local:")
        && let Some(version) = &active.version
    {
        format!("{} {version}", active.title)
    } else {
        active.title.clone()
    };
    Some(format!(
        "This list is for the selected persona. {title} is still in use."
    ))
}

/// One tab of the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    /// The persona's capabilities, then this computer's others.
    #[default]
    Tools,
    Flows,
    Skills,
    Workers,
    Abilities,
}

impl Tab {
    /// Every tab, in the order the strip shows them.
    pub const ALL: [Self; 5] = [
        Self::Tools,
        Self::Flows,
        Self::Skills,
        Self::Workers,
        Self::Abilities,
    ];

    pub fn words(self) -> &'static str {
        match self {
            Self::Tools => "Tools",
            Self::Flows => "Automations",
            Self::Skills => "Skills",
            Self::Workers => "Workers",
            Self::Abilities => "Abilities",
        }
    }

    /// Its place in [`Tab::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }
}

/// The tabs the page shows, in order: every tab for an Alfonso. Before a
/// hire there are only Tools, Flows and Skills: workers, plugins and
/// abilities are an existing Alfonso's, so those tabs would have nothing to
/// hold.
pub fn tabs(mode: Mode) -> &'static [Tab] {
    match mode {
        Mode::Alfonso => &Tab::ALL,
        Mode::Hire | Mode::Preview => &Tab::ALL[..3],
    }
}

/// A key that moves along the tab strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Previous,
    Next,
    First,
    Last,
}

/// The tab `step` moves to from `at`, among the page's `tabs`: the next or
/// the previous one, round from the last to the first and back, or one of
/// the ends. From a tab the page doesn't show, it moves to the first.
pub fn moved(tabs: &[Tab], at: Tab, step: Move) -> Tab {
    let (Some(&first), Some(&last)) = (tabs.first(), tabs.last()) else {
        return at;
    };
    let Some(place) = tabs.iter().position(|tab| *tab == at) else {
        return first;
    };
    match step {
        Move::First => first,
        Move::Last => last,
        Move::Next => tabs[(place + 1) % tabs.len()],
        Move::Previous => tabs[(place + tabs.len() - 1) % tabs.len()],
    }
}

/// The line under a section's heading, with the byte ranges of the words it
/// sets in a stronger weight.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    pub words: String,
    pub strong: Vec<Range<usize>>,
    pub details: Vec<String>,
}

impl About {
    fn plain(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            strong: Vec::new(),
            details: Vec::new(),
        }
    }
}

/// How the persona named `name` finds tools, with the longer explanation.
pub fn tools_about(name: &str) -> About {
    About {
        words: format!("How {name} finds each tool. This gives no permission."),
        strong: Vec::new(),
        details: vec![
            "Direct lists a tool in the prompt.".into(),
            format!("Pinned adds a short note, so {name} can call it from code."),
            format!(
                "Search lets {name} find it when it’s needed. What workers can use doesn’t change."
            ),
        ],
    }
}

/// The line under the flows set up for the Alfonso named `name`.
pub fn automatic_about(name: &str) -> String {
    format!(
        "CortexKit sets these up for {name}. They use {name}\u{2019}s project when a project is \
         needed."
    )
}

/// The heading over the flows the Alfonso named `name` starts when it
/// needs them.
pub fn on_demand_title(name: &str) -> String {
    format!("Started by {name} when needed")
}

/// The line under the flows the Alfonso named `name` starts when it needs
/// them.
pub fn on_demand_about(name: &str) -> String {
    format!("{name} supplies the details, such as a repository or branch, each time.")
}

/// What the Flows or the Skills tab says once a read has answered with none
/// at all: for the Alfonso named `name`, or, before a hire, when `name` is
/// `None`, for the persona. Other tabs say nothing of the kind.
pub fn nothing_in(tab: Tab, name: Option<&str>) -> Option<String> {
    let what = match tab {
        Tab::Flows => "automations",
        Tab::Skills => "skills",
        _ => return None,
    };
    Some(match name {
        Some(name) => format!("No {what} are available for {name}."),
        None => format!("No {what} are available for this persona."),
    })
}

/// "14 capabilities", or "1 capability".
pub fn capabilities(count: usize) -> String {
    if count == 1 {
        "1 capability".into()
    } else {
        format!("{count} capabilities")
    }
}

/// "2 changes", or "1 change".
pub fn changes(count: usize) -> String {
    if count == 1 {
        "1 change".into()
    } else {
        format!("{count} changes")
    }
}

/// What a flow says while a module it needs doesn't run on this computer.
pub fn needs_modules(names: &[&str]) -> String {
    format!(
        "Needs {}, which this computer doesn\u{2019}t run.",
        and_list(names)
    )
}

/// What a capability says while the module that provides its tools isn't
/// running.
pub fn provider_down(module: Option<&str>) -> String {
    match module {
        Some(name) => format!("{name} isn\u{2019}t running right now."),
        None => "The module that serves it isn\u{2019}t running right now.".into(),
    }
}

/// The tag after a row's title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    Mandatory,
    Recommended,
    Optional,
    /// An item on this computer that the persona doesn't list.
    NotInPersona,
}

impl Tag {
    pub fn words(self) -> &'static str {
        match self {
            Self::Mandatory => "Mandatory",
            Self::Recommended => "Recommended",
            Self::Optional => "Optional",
            Self::NotInPersona => "Not in the persona",
        }
    }

    /// The tag for an item that needs `need`; `listed` says whether the
    /// persona lists it. A need this app doesn't know has no tag.
    pub fn of(need: &Need, listed: bool) -> Option<Self> {
        if !listed {
            return Some(Self::NotInPersona);
        }
        match need {
            Need::Mandatory => Some(Self::Mandatory),
            Need::Recommended => Some(Self::Recommended),
            Need::Optional => Some(Self::Optional),
            Need::Other(_) => None,
        }
    }
}

/// The check at a row's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// There is no switch for tools that every Fonso gets.
    Absent,
    /// On, and the person can't turn it off.
    Locked,
    On,
    Off,
    /// This computer can't serve it, so it can't be checked.
    Greyed,
}

/// The three ways a capability reaches the model, in the order the choice
/// shows them.
pub const DELIVERIES: [Delivery; 3] = [Delivery::Direct, Delivery::Pinned, Delivery::Search];

pub fn delivery_words(delivery: &Delivery) -> &str {
    match delivery {
        Delivery::Direct => "Direct",
        Delivery::Pinned => "Pinned",
        Delivery::Search => "Search",
        Delivery::Other(word) => word,
    }
}

/// One item of the page, by its kind and Prefrontal's id for it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Item {
    pub kind: Kind,
    pub id: String,
}

impl Item {
    pub fn capability(tag: &str) -> Self {
        Self {
            kind: Kind::Capability,
            id: tag.to_owned(),
        }
    }

    pub fn flow(package: &str) -> Self {
        Self {
            kind: Kind::Flow,
            id: package.to_owned(),
        }
    }

    pub fn skill(id: &str) -> Self {
        Self {
            kind: Kind::Skill,
            id: id.to_owned(),
        }
    }
}

/// Whether the person may check or uncheck an item: never a mandatory or
/// locked one, nor one this computer can't serve.
pub fn checkable(need: &Need, locked: bool, greyed: bool) -> bool {
    !locked && *need != Need::Mandatory && !greyed
}

/// Whether the person may pick how a capability or skill reaches the
/// model: only while it is checked and theirs to change.
pub fn delivery_changes(need: &Need, locked: bool, checked: bool) -> bool {
    checked && !locked && *need != Need::Mandatory
}

/// The tools of a capability that are in its tool list, as the row's line
/// names them.
pub fn tool_line(capability: &Capability) -> String {
    capability
        .tools
        .iter()
        .filter(|tool| !tool.unticked)
        .map(|tool| tool.name.as_str())
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

/// The person's changes over what Prefrontal last said: a working copy of
/// the configuration, compared with the read to make the batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    read: Configuration,
    edited: Configuration,
    /// The tools each capability showed under a module the person picked
    /// another one over, by tag and then module id, with the checks as the
    /// person left them, so picking that module again brings them back.
    left: BTreeMap<String, BTreeMap<String, Vec<Tool>>>,
    /// The person's choices for the skills of the read's inventory, kept
    /// out of `edited` so what is saved stays in sight ([`skills`]).
    skills: skills::SkillDrafts,
}

impl Draft {
    pub fn new(read: Configuration) -> Self {
        Self {
            edited: read.clone(),
            read,
            left: BTreeMap::new(),
            skills: skills::SkillDrafts::default(),
        }
    }

    /// What Prefrontal last said.
    pub fn read(&self) -> &Configuration {
        &self.read
    }

    /// What the person made of it.
    pub fn edited(&self) -> &Configuration {
        &self.edited
    }

    /// Takes a newer read, keeping the person's changes on top of it. A
    /// change the newer read already holds is no longer one.
    pub fn reread(&mut self, read: Configuration) -> bool {
        if read == self.read {
            return false;
        }
        let changes = self.changes();
        self.edited = apply(&read, &changes);
        // The checks left under another module were made over the older
        // read; the newer one may have saved others, which picking that
        // module again must show rather than send back. A skill inventory
        // or a change to the tools every Fonso gets says nothing about
        // the tools of the module the person picked.
        if !same_but_separate_lists(&self.read, &read) {
            self.left.clear();
        }
        self.skills.reread(read.skill_inventory.as_deref());
        self.read = read;
        true
    }

    /// Forgets every change: the persona's defaults in the hire form. What
    /// the page says of changes a newer read made it forget goes with them.
    pub fn reset(&mut self) -> bool {
        self.left.clear();
        let skills = self.skills.clear();
        if self.edited == self.read {
            return skills;
        }
        self.edited = self.read.clone();
        true
    }

    /// The changes to the working copy: each changed item once, with only
    /// what changed, capabilities first, then flows, then skills from a
    /// persona's own list. Choices for an existing Alfonso's skills are kept
    /// apart ([`Draft::skill_changes`]).
    pub fn changes(&self) -> Vec<Change> {
        diff(&self.read, &self.edited)
    }

    /// Everything Save sends for the page as it stands: the changes, the
    /// choices for skills, and the revision of each read they were made
    /// against. `None` when nothing changed, or before a read has given the
    /// configuration's revision.
    pub fn batch(&self) -> Option<Batch> {
        let batch = Batch {
            changes: self.changes(),
            revision: self.read.revision?,
            skills: self.skill_batch(),
        };
        (!batch.is_empty()).then_some(batch)
    }

    /// How many changes wait for Save: those of [`Draft::changes`], and the
    /// person's choices for skills.
    pub fn change_count(&self) -> usize {
        self.changes().len() + self.skill_changes().len()
    }

    /// Whether the person has a change waiting for Save.
    pub fn dirty(&self) -> bool {
        self.change_count() > 0
    }

    /// Whether `item` differs from what was read.
    pub fn changed(&self, item: &Item) -> bool {
        self.changes()
            .iter()
            .any(|change| change.kind == item.kind && change.id == item.id)
    }

    fn capability_mut(&mut self, tag: &str) -> Option<&mut Capability> {
        capability_mut(&mut self.edited, tag)
    }

    /// Whether a press may check or uncheck the flow `package` as the
    /// person's copy has it now: see [`flow_check_allowed`].
    fn flow_toggles(&self, package: &str) -> bool {
        self.edited
            .flows()
            .find(|flow| flow.package == package)
            .is_some_and(|now| flow_check_allowed(&self.read, &self.edited, package, !now.checked))
    }

    /// Checks or unchecks `item`, if the person may. `greyed` says whether
    /// this computer can't serve it.
    pub fn toggle(&mut self, item: &Item, greyed: bool) -> bool {
        let (need, locked, checked) = match item.kind {
            Kind::Capability => match self.capability_mut(&item.id) {
                Some(found) => (found.need.clone(), found.locked, &mut found.checked),
                None => return false,
            },
            Kind::Flow => {
                if greyed || !self.flow_toggles(&item.id) {
                    return false;
                }
                let Some(flow) = flow_mut(&mut self.edited, &item.id) else {
                    return false;
                };
                flow.checked = !flow.checked;
                return true;
            }
            Kind::Skill => match skill_mut(&mut self.edited, &item.id) {
                Some(found) => (found.need.clone(), found.locked, &mut found.checked),
                None => return false,
            },
        };
        if !checkable(&need, locked, greyed) {
            return false;
        }
        *checked = !*checked;
        true
    }

    /// Picks how a checked capability reaches the model, among those it
    /// allows.
    pub fn pick_delivery(&mut self, tag: &str, delivery: Delivery) -> bool {
        let Some(found) = self.capability_mut(tag) else {
            return false;
        };
        if !delivery_changes(&found.need, found.locked, found.checked)
            || !found.deliveries.contains(&delivery)
            || found.delivery == delivery
        {
            return false;
        }
        found.delivery = delivery;
        true
    }

    /// Picks the module that serves a capability, among the candidates. The
    /// capability's tools become that module's own: as the person last left
    /// them under it in this draft, else as saved for the module that serves
    /// it now, else all on. A module whose tools can't be read gives none
    /// ([`Draft::tools_unread`]).
    pub fn pick_served_by(&mut self, tag: &str, module: &str) -> bool {
        let Some(saved) = self.read.capabilities().find(|was| was.tag == tag) else {
            return false;
        };
        let first = first_tools(saved, module);
        let Some(found) = capability_mut(&mut self.edited, tag) else {
            return false;
        };
        if found.locked
            || !found.candidates.iter().any(|candidate| candidate == module)
            || found.served_by.as_deref() == Some(module)
        {
            return false;
        }
        let visited = self.left.entry(tag.to_owned()).or_default();
        if let Some(before) = found.served_by.take() {
            visited.insert(before, found.tools.clone());
        }
        let tools = visited.get(module).cloned().unwrap_or(first);
        found.tools = tools;
        found.served_by = Some(module.to_owned());
        true
    }

    /// Whether the person picked a module for the capability `tag` whose
    /// tools Prefrontal couldn't read, so none can be shown or unchecked:
    /// they will all be on. A module that served it when read always has
    /// its tools.
    pub fn tools_unread(&self, tag: &str) -> bool {
        let (Some(was), Some(now)) = (
            self.read.capabilities().find(|was| was.tag == tag),
            self.edited.capabilities().find(|now| now.tag == tag),
        ) else {
            return false;
        };
        match now.served_by.as_deref() {
            Some(module) => {
                was.served_by.as_deref() != Some(module)
                    && !was.candidate_tools.contains_key(module)
            }
            None => false,
        }
    }

    /// Checks or unchecks one tool of a capability.
    pub fn toggle_tool(&mut self, tag: &str, tool: &str) -> bool {
        let Some(found) = self.capability_mut(tag) else {
            return false;
        };
        if found.locked || found.need == Need::Mandatory {
            return false;
        }
        let Some(tool) = found.tools.iter_mut().find(|held| held.name == tool) else {
            return false;
        };
        tool.unticked = !tool.unticked;
        true
    }
}

/// Whether two reads differ only in the skill inventory or the tools every
/// Fonso gets. This names every member so a new one is weighed here too.
fn same_but_separate_lists(was: &Configuration, now: &Configuration) -> bool {
    let Configuration {
        persona,
        persona_in_effect,
        revision,
        autonomy,
        listed,
        always_on: _,
        options,
        other,
        skill_inventory: _,
    } = was;
    *persona == now.persona
        && *persona_in_effect == now.persona_in_effect
        && *revision == now.revision
        && *autonomy == now.autonomy
        && *listed == now.listed
        && *options == now.options
        && *other == now.other
}

fn capability_mut<'a>(config: &'a mut Configuration, tag: &str) -> Option<&'a mut Capability> {
    config
        .listed
        .capabilities
        .iter_mut()
        .chain(
            config
                .other
                .iter_mut()
                .flat_map(|other| &mut other.capabilities),
        )
        .find(|capability| capability.tag == tag)
}

fn flow_mut<'a>(config: &'a mut Configuration, package: &str) -> Option<&'a mut Flow> {
    config
        .listed
        .flows
        .iter_mut()
        .chain(config.other.iter_mut().flat_map(|other| &mut other.flows))
        .find(|flow| flow.package == package)
}

/// Whether `package` names exactly one flow of `config`. A blank package,
/// or one listed more than once across the persona's flows and this
/// computer's others, can't be told apart from another row, so no edit may
/// name it: a change by package would land on whichever row came first.
fn one_flow(config: &Configuration, package: &str) -> bool {
    !package.trim().is_empty()
        && config
            .flows()
            .filter(|flow| flow.package == package)
            .count()
            == 1
}

/// Whether the person's copy `edited` may give the flow `package` the check
/// `checked` over the read `read`. The package must name exactly one flow
/// in both. A check the read doesn't hold goes only to a flow this computer
/// serves, or will serve once its setup is done: one it can't serve is
/// shown but never newly checked, though a saved check may be taken off and
/// put back. The same rule holds for a press, for Save's batch and for a
/// newer read taking the person's changes.
fn flow_check_allowed(
    read: &Configuration,
    edited: &Configuration,
    package: &str,
    checked: bool,
) -> bool {
    if !one_flow(read, package) || !one_flow(edited, package) {
        return false;
    }
    read.flows()
        .find(|flow| flow.package == package)
        .is_some_and(|was| {
            // Returning to the saved value cancels an edit; it does not
            // require permission to send the opposite operation.
            if checked == was.checked {
                return true;
            }
            if was.locked || (checked && !flow_groups::servable(&was.state)) {
                return false;
            }
            match (was.can_turn_on, was.can_turn_off) {
                (None, None) => was.need != Need::Mandatory,
                (Some(true), Some(false)) => checked,
                (Some(false), Some(true)) => !checked && was.need != Need::Mandatory,
                _ => false,
            }
        })
}

/// Whether `id` names exactly one skill of `config`. The persona's skills
/// and this computer's others may both list one, with checks that disagree:
/// a change by id could then mean either row, so none is made.
fn one_skill(config: &Configuration, id: &str) -> bool {
    config.skills().filter(|skill| skill.id == id).count() == 1
}

fn skill_mut<'a>(config: &'a mut Configuration, id: &str) -> Option<&'a mut Skill> {
    if !one_skill(config, id) {
        return None;
    }
    config
        .listed
        .skills
        .iter_mut()
        .chain(config.other.iter_mut().flat_map(|other| &mut other.skills))
        .find(|skill| skill.id == id)
}

/// The tools `module` gives the capability read as `saved`, before the
/// person changes any under it: as saved where it serves the capability
/// now, else all on, as Prefrontal lists them for that module. None where
/// they can't be read.
fn first_tools(saved: &Capability, module: &str) -> Vec<Tool> {
    if saved.served_by.as_deref() == Some(module) {
        return saved.tools.clone();
    }
    saved
        .candidate_tools
        .get(module)
        .map(|tools| {
            tools
                .iter()
                .map(|tool| Tool {
                    name: tool.name.clone(),
                    unticked: false,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn unticked(capability: &Capability) -> Vec<String> {
    capability
        .tools
        .iter()
        .filter(|tool| tool.unticked)
        .map(|tool| tool.name.clone())
        .collect()
}

/// Each item of `edited` that differs from `read`, with only what differs.
pub fn diff(read: &Configuration, edited: &Configuration) -> Vec<Change> {
    let mut batch = Vec::new();
    for now in edited.capabilities() {
        let Some(was) = read.capabilities().find(|was| was.tag == now.tag) else {
            continue;
        };
        let mut change = Change::new(Kind::Capability, &now.tag);
        change.checked = (now.checked != was.checked).then_some(now.checked);
        change.delivery = (now.delivery != was.delivery).then(|| now.delivery.clone());
        change.served_by = (now.served_by != was.served_by)
            .then(|| now.served_by.clone())
            .flatten();
        let tools = unticked(now);
        change.unticked_tools = (tools != unticked(was)).then_some(tools);
        if !change.is_empty() {
            batch.push(change);
        }
    }
    for now in edited.flows() {
        let Some(was) = read.flows().find(|was| was.package == now.package) else {
            continue;
        };
        // A flow changes only by its check, and only where that check may be
        // given. A package listed twice would otherwise be paired with the
        // read's first row of that name and send a change nobody made.
        if now.checked == was.checked
            || !flow_check_allowed(read, edited, &now.package, now.checked)
        {
            continue;
        }
        let mut change = Change::new(Kind::Flow, &now.package);
        change.checked = Some(now.checked);
        batch.push(change);
    }
    for now in edited.skills() {
        if !one_skill(read, &now.id) || !one_skill(edited, &now.id) {
            continue;
        }
        let Some(was) = read.skills().find(|was| was.id == now.id) else {
            continue;
        };
        let mut change = Change::new(Kind::Skill, &now.id);
        change.checked = (now.checked != was.checked).then_some(now.checked);
        change.delivery = (now.delivery != was.delivery).then(|| now.delivery.clone());
        if !change.is_empty() {
            batch.push(change);
        }
    }
    batch
}

/// `config` with `changes` made to it. A change to an item it no longer
/// has is left out, as is one to a skill it lists twice, and a flow's check
/// it may not take: one of a package it lists twice, or a new check on a
/// flow this computer can't serve.
pub fn apply(config: &Configuration, changes: &[Change]) -> Configuration {
    let read = config;
    let mut config = config.clone();
    for change in changes {
        match change.kind {
            Kind::Capability => {
                let Some(found) = capability_mut(&mut config, &change.id) else {
                    continue;
                };
                if let Some(checked) = change.checked {
                    found.checked = checked;
                }
                if let Some(delivery) = &change.delivery {
                    found.delivery = delivery.clone();
                }
                if let Some(module) = &change.served_by
                    && found.served_by.as_ref() != Some(module)
                {
                    // The tools become the new module's. A change that
                    // names no unchecked tools leaves the saved names as
                    // they are, so those that module also has stay off.
                    let saved = unticked(found);
                    found.tools = first_tools(found, module);
                    for tool in &mut found.tools {
                        tool.unticked = saved.contains(&tool.name);
                    }
                    found.served_by = Some(module.clone());
                }
                if let Some(names) = &change.unticked_tools {
                    for tool in &mut found.tools {
                        tool.unticked = names.contains(&tool.name);
                    }
                }
            }
            Kind::Flow => {
                let Some(checked) = change.checked else {
                    continue;
                };
                if !flow_check_allowed(read, read, &change.id, checked) {
                    continue;
                }
                let Some(found) = flow_mut(&mut config, &change.id) else {
                    continue;
                };
                found.checked = checked;
            }
            Kind::Skill => {
                let Some(found) = skill_mut(&mut config, &change.id) else {
                    continue;
                };
                if let Some(checked) = change.checked {
                    found.checked = checked;
                }
                if let Some(delivery) = &change.delivery {
                    found.delivery = delivery.clone();
                }
            }
        }
    }
    config
}

/// A tool name two checked capabilities would both put in the tool list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clash {
    pub tool: String,
    /// The capabilities' tags, in the page's order.
    pub capabilities: Vec<String>,
}

/// Every tool name that checked capabilities served by more than one module
/// would put in the tool list, as far as the read says which tools each
/// serving module gives. Save waits until none is left.
///
/// One module may give the same tool to several capabilities (a shell tool
/// that both runs commands and waits on them), which puts it in the list
/// once: Prefrontal refuses only two modules serving one name
/// (`tool_name_clash`), and so does this. A capability no module is named
/// for counts as a module of its own.
pub fn clashes(config: &Configuration) -> Vec<Clash> {
    let mut by_name: BTreeMap<&str, Vec<(&str, String)>> = BTreeMap::new();
    for capability in config
        .capabilities()
        .filter(|capability| capability.checked)
    {
        let module = capability
            .served_by
            .as_deref()
            .unwrap_or(capability.tag.as_str());
        for tool in capability.tools.iter().filter(|tool| !tool.unticked) {
            let holders = by_name.entry(&tool.name).or_default();
            if !holders.iter().any(|(_, tag)| *tag == capability.tag) {
                holders.push((module, capability.tag.clone()));
            }
        }
    }
    by_name
        .into_iter()
        .filter(|(_, holders)| holders.iter().any(|(module, _)| *module != holders[0].0))
        .map(|(tool, holders)| Clash {
            tool: tool.to_owned(),
            capabilities: holders.into_iter().map(|(_, tag)| tag).collect(),
        })
        .collect()
}

/// A capability's module by its shared name: "Acme Code".
fn module_name<'a>(capability: &'a Capability, names: &'a ModuleNames) -> Option<&'a str> {
    capability.served_by.as_deref().map(|id| names.name(id))
}

/// What a row in a clash says: "Acme Code’s grep and Agent Foundational
/// Toolkit’s grep (Code search) can’t both be in the tool list. Uncheck
/// one."
pub fn clash_words(
    tool: &str,
    mine: &Capability,
    other: &Capability,
    names: &ModuleNames,
) -> String {
    let owner = |capability: &Capability| match module_name(capability, names) {
        Some(name) => format!("{name}\u{2019}s {tool}"),
        None => format!("the {tool} of {}", capability.title),
    };
    format!(
        "{} and {} ({}) can\u{2019}t both be in the tool list. Uncheck one.",
        owner(mine),
        owner(other),
        other.title
    )
}

/// What the clashing tool says inside the opened row: "Agent Foundational
/// Toolkit’s Code search has a grep too".
pub fn clash_tool_words(tool: &str, other: &Capability, names: &ModuleNames) -> String {
    match module_name(other, names) {
        Some(name) => format!("{name}\u{2019}s {} has a {tool} too", other.title),
        None => format!("{} has a {tool} too", other.title),
    }
}

/// The foot's note while a clash holds Save back: "Uncheck one grep first".
pub fn clash_foot(tool: &str) -> String {
    format!("Uncheck one {tool} first")
}

/// Prefrontal's refusal of a batch, or a failure to hear its answer, in
/// words for the person.
pub fn refusal_words(refused: &Refused) -> Cow<'static, str> {
    match refused {
        Refused::WritesUnavailable => WRITES_UNAVAILABLE.into(),
        Refused::Changed(_) => {
            "What it is made of changed while you were changing it. Check your changes and save again."
                .into()
        }
        Refused::SkillInventoryStale | Refused::SkillSourceUnavailable => {
            skills::SKILLS_CHANGED.into()
        }
        Refused::Move(refusal, words) => words.clone().unwrap_or_else(|| super::change_move::words("This Fonso", refusal, None)).into(),
        Refused::DeliveryNotAllowed => {
            "One of the ways you picked isn\u{2019}t allowed for its item. Nothing was saved.".into()
        }
        Refused::Locked => {
            "One of the items you changed can\u{2019}t be changed. Nothing was saved.".into()
        }
        Refused::ServedByUnknown => {
            "A module you picked doesn\u{2019}t serve that on this computer. Nothing was saved."
                .into()
        }
        Refused::ToolNameClash => {
            "Two tools would have the same name. Nothing was saved.".into()
        }
        Refused::OperatorOnly => {
            "Only you can change this, from this app or a paired phone. Nothing was saved.".into()
        }
        Refused::FlowUnconfirmed => {
            "Turning this automation on is still waiting for setup. Press Save again to check.".into()
        }
        Refused::FlowPending => "This automation is already waiting for setup.".into(),
        Refused::FlowAlone => "Save this automation separately from other changes.".into(),
        Refused::FlowNotInstalled => "Install this automation in the Catalog first.".into(),
        Refused::FlowUnavailable => "This automation isn’t available right now.".into(),
        Refused::FlowRefused => "Automations refused to turn on this automation.".into(),
        Refused::Busy => crate::wire::BUSY_WRITE.into(),
        Refused::Other => "This computer refused the change. Nothing was saved.".into(),
        Refused::Unreached(words) => format!("{words} Nothing was saved.").into(),
        Refused::Unknown(words) => {
            format!("{words} The change may have been saved. Save again to make sure.").into()
        }
    }
}

/// Which connection an Alfonso's configuration is read over and changed on,
/// as the app numbers them: the link to the computer the Alfonso is on
/// (`binding`), the app's own connection to this computer's services
/// (`transport`), and what a paired computer that holds the Alfonso last
/// said it shares with this app (`offers`), which it says again whenever it
/// connects anew: a paired computer can do that with `binding` still the
/// same. Each is none while there is no such connection, `offers` also for
/// an Alfonso on this computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Route {
    pub binding: Option<u64>,
    pub transport: Option<u64>,
    pub offers: Option<u64>,
}

/// Everything one press on Save sends Agent Coordination, and what it was
/// made against. Two that are equal are one request: Save sends the second
/// as a retry of the first ([`Save::request_batch`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Batch {
    changes: Vec<Change>,
    /// The revision of the configuration the changes were made against.
    revision: u64,
    /// The choices for skills, with the inventory they were made against.
    /// None while no skill changes: a batch without one says nothing of the
    /// inventory, so another inventory leaves it the same batch.
    skills: Option<skills::SkillBatch>,
}

impl Batch {
    fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.skills.is_none()
    }

    /// The call that sends it for `agent` under `key`.
    fn configure(&self, agent: &str, key: &str) -> Option<Request> {
        match &self.skills {
            Some(skills) => configure_with_skills(
                agent,
                &self.changes,
                &skills.changes,
                self.revision,
                &skills.inventory,
                key,
            ),
            None => configure(agent, &self.changes, self.revision, key),
        }
    }
}

/// One press on Save sends the batch once. Saving an equal batch again over
/// the same connection, after any failure, sends the same request under the
/// same key, so Agent Coordination can tell the retry from a new change.
/// Two refusals end that: when the skills changed under the batch, or the
/// source of one it changes can't be read, the choices for skills have to be
/// made again, so nothing is left to retry and Save forgets the request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Save {
    /// The connection the page reads and saves over now, which is the one
    /// `attempt` went out on: another one forgets the attempt.
    route: Route,
    attempt: Option<Attempt>,
    sending: bool,
    failure: Option<Refused>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Attempt {
    batch: Batch,
    request: Request,
}

impl Save {
    /// The connection last noted with [`Self::set_route`].
    pub fn route(&self) -> Route {
        self.route
    }

    /// Notes the connection the page reads and saves over now. The page
    /// says so whenever it may have changed, and always before it takes an
    /// answer or a press. A different one forgets what was sent over the
    /// last, its failure included: the next press is a new request, and an
    /// answer still to come for the old one changes nothing. Coming back to
    /// an earlier connection brings nothing back. Says whether it changed.
    pub fn set_route(&mut self, route: Route) -> bool {
        if self.route == route {
            return false;
        }
        *self = Self {
            route,
            ..Self::default()
        };
        true
    }

    /// What Save sends for `batch`, and the operation the input gate must
    /// let through. `None` while a batch is on its way.
    pub fn request_batch(
        &self,
        agent: &str,
        batch: &Batch,
        key: impl FnOnce() -> String,
    ) -> Option<(Operation, Request)> {
        if self.sending || batch.is_empty() {
            return None;
        }
        let request = match &self.attempt {
            Some(attempt) if attempt.batch == *batch => attempt.request.clone(),
            _ => batch.configure(agent, &key())?,
        };
        Some((request.operation(), request))
    }

    /// `batch` is on its way as `request`.
    pub fn start_batch(&mut self, batch: Batch, request: Request) {
        self.attempt = Some(Attempt { batch, request });
        self.sending = true;
        self.failure = None;
    }

    /// Takes the answer to `request` for the page whose changes are `draft`;
    /// `None`, with nothing changed, when it isn't the batch on its way over
    /// the page's connection. A refusal over the skills makes the draft
    /// forget the choices it refused and say that the skills changed; every
    /// other change goes on waiting.
    pub fn finish_batch(
        &mut self,
        draft: &mut Draft,
        request: &Request,
        result: Result<Configured, Refused>,
    ) -> Option<Result<Configured, Refused>> {
        let sending = self.sending;
        let attempt = self
            .attempt
            .take_if(|attempt| sending && attempt.request == *request)?;
        self.sending = false;
        if matches!(
            result,
            Err(Refused::SkillInventoryStale | Refused::SkillSourceUnavailable)
        ) {
            // Nothing of the attempt is left to retry or to show.
            draft.skills_refused(attempt.batch.skills.as_ref());
            return Some(result);
        }
        self.failure = result.as_ref().err().cloned();
        self.attempt = Some(attempt);
        Some(result)
    }

    pub fn sending(&self) -> bool {
        self.sending
    }

    /// The refusal of the last batch sent, while what `draft` would send is
    /// still that batch. Once a newer read moves a revision on, or the
    /// person changes something else, the refusal no longer answers what
    /// Save would send: a read that holds the batch leaves nothing to save,
    /// and one that doesn't makes the next press a new request.
    pub fn failure(&self, draft: &Draft) -> Option<&Refused> {
        let refused = self.failure.as_ref()?;
        let attempt = self.attempt.as_ref()?;
        (draft.batch().as_ref() == Some(&attempt.batch)).then_some(refused)
    }

    /// The capabilities whose module the last sent batch changed.
    fn served_by_changed(&self) -> BTreeSet<&str> {
        self.attempt
            .iter()
            .flat_map(|attempt| &attempt.batch.changes)
            .filter(|change| change.kind == Kind::Capability && change.served_by.is_some())
            .map(|change| change.id.as_str())
            .collect()
    }
}

/// Where the page was opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// From an Alfonso's details: Save sends the batch.
    Alfonso,
    /// From the hire form, before the Alfonso exists: Done takes the
    /// choices back to the form, which sends them with the hire.
    Hire,
    /// From the hire form's Made of row: what a hire on the persona would
    /// be made of, shown with nothing to change ([`read_only`]).
    Preview,
}

/// The foot's note, and whether it is a warning. `plugins` is what the
/// page's plugin switches add: each switched plugin counts as a change, as
/// does each choice for a skill.
pub fn foot_note(
    mode: Mode,
    draft: &Draft,
    save: &Save,
    plugins: PluginSave,
) -> Option<(Cow<'static, str>, bool)> {
    if save.sending() || plugins.sending {
        return Some((SAVING.into(), false));
    }
    if let Some(refused) = save.failure(draft) {
        let waiting = matches!(refused, Refused::FlowUnconfirmed | Refused::FlowPending);
        return Some((refusal_words(refused), !waiting));
    }
    if draft.skills_changed() {
        return Some((skills::SKILLS_CHANGED.into(), true));
    }
    if let Some(clash) = clashes(draft.edited()).first() {
        return Some((clash_foot(&clash.tool).into(), true));
    }
    match (mode, draft.change_count() + plugins.changes) {
        (Mode::Hire | Mode::Preview, 0) => Some((DEFAULTS.into(), false)),
        (_, 0) => None,
        (_, count) => Some((self::changes(count).into(), false)),
    }
}

/// Whether Save (Done in the hire form) takes a press. A plugin switch
/// alone is enough to save, and so is a choice for a skill. Any change but
/// a plugin switch needs the configuration's revision, which a read gives.
pub fn can_save(mode: Mode, draft: &Draft, save: &Save, plugins: PluginSave) -> bool {
    if !clashes(draft.edited()).is_empty() {
        return false;
    }
    match mode {
        Mode::Hire => true,
        Mode::Preview => false,
        Mode::Alfonso => {
            let batch = draft.dirty();
            !save.sending()
                && !plugins.sending
                && (batch || plugins.changes > 0)
                && (!batch || draft.read().revision.is_some())
        }
    }
}

/// A note under a row's summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub text: String,
    pub tone: Tone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Something the person must change before saving, or a refusal.
    Danger,
    /// Something this computer lacks.
    Warn,
}

/// The Direct, Pinned and Search choice of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryChoice {
    /// Which of [`DELIVERIES`] is picked; none for a word this app doesn't
    /// know.
    pub picked: Option<usize>,
    /// Which of [`DELIVERIES`] the item allows.
    pub allowed: [bool; 3],
}

/// The Served by picker of a capability two or more modules could serve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServedBy {
    /// The picked module's shared name.
    pub shown: String,
    /// Each candidate's id and shared name.
    pub choices: Vec<(String, String)>,
    pub picked: Option<usize>,
    pub enabled: bool,
}

/// One single tool inside an opened capability.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolRow {
    pub name: String,
    pub on: bool,
    pub enabled: bool,
    pub note: Option<String>,
}

/// One row of the page: a capability, flow or skill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub item: Item,
    pub title: String,
    pub tag: Option<Tag>,
    pub summary: Option<String>,
    /// The tools a capability puts in the tool list.
    pub tools: Option<String>,
    pub check: Check,
    /// Whether a press on the check changes it.
    pub checkable: bool,
    /// What stands where a changeable row offers its choices.
    pub fixed: Option<&'static str>,
    pub delivery: Option<DeliveryChoice>,
    pub served_by: Option<ServedBy>,
    /// Whether it opens to list its single tools.
    pub opens: bool,
    pub open: bool,
    pub note: Option<Note>,
    /// Differs from what was read.
    pub changed: bool,
    /// Prefrontal refused the batch because of it.
    pub refused: bool,
    /// Its single tools, while it is open.
    pub tool_rows: Vec<ToolRow>,
    /// While it is open, whether the module the person picked has tools
    /// that can't be read, so [`TOOLS_UNREAD`] stands where they would.
    pub tools_unread: bool,
    /// A module to install before it can be checked.
    pub install: Option<String>,
}

/// One section of a tab: a heading, its count and the line under it, over
/// a card of rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// Names the section among its tab's, for the page's keys.
    pub key: &'static str,
    pub title: String,
    pub count: Option<String>,
    pub about: Option<About>,
    pub rows: Vec<Row>,
}

/// What the rows are drawn with besides the configuration.
pub struct Context<'a> {
    /// The Alfonso's name, or the one the hire form gives it, which the
    /// lines under the headings name.
    pub name: &'a str,
    pub names: &'a ModuleNames,
    /// Whether this computer runs a module: `None` until Subconscious's
    /// roster has been read, which greys nothing.
    pub runs: &'a dyn Fn(&str) -> Option<bool>,
    /// Basal's flow templates, which give a flow the line saying what it
    /// does.
    pub templates: &'a [Template],
    pub opened: &'a BTreeSet<Item>,
    pub save: &'a Save,
}

/// The modules a flow needs that this computer doesn't run, by shared name.
fn missing<'a>(flow: &'a Flow, context: &Context<'a>) -> Vec<&'a str> {
    flow.requires
        .iter()
        .flat_map(|requires| &requires.modules)
        .filter(|module| (context.runs)(module) == Some(false))
        .map(|module| context.names.name(module))
        .collect()
}

/// Whether this computer can't serve a flow: a module it needs isn't
/// running here.
pub fn flow_greyed(flow: &Flow, runs: impl Fn(&str) -> Option<bool>) -> bool {
    flow.requires
        .iter()
        .flat_map(|requires| &requires.modules)
        .any(|module| runs(module) == Some(false))
}

fn check(locked: bool, need: &Need, checked: bool, greyed: bool) -> Check {
    if greyed {
        Check::Greyed
    } else if locked || *need == Need::Mandatory {
        if checked { Check::Locked } else { Check::Off }
    } else if checked {
        Check::On
    } else {
        Check::Off
    }
}

fn capability_row(
    capability: &Capability,
    listed: bool,
    draft: &Draft,
    context: &Context<'_>,
) -> Row {
    let item = Item::capability(&capability.tag);
    let mandatory = capability.need == Need::Mandatory;
    let open = context.opened.contains(&item) && !mandatory;
    let edited = draft.edited();
    let clash = clashes(edited)
        .into_iter()
        .find(|clash| clash.capabilities.contains(&capability.tag));
    let other_in_clash = clash.as_ref().and_then(|clash| {
        let tag = clash
            .capabilities
            .iter()
            .find(|tag| **tag != capability.tag)?;
        edited.capabilities().find(|other| other.tag == *tag)
    });
    let changed = draft.changed(&item);
    let refused = matches!(context.save.failure(draft), Some(Refused::ToolNameClash))
        && context
            .save
            .served_by_changed()
            .contains(capability.tag.as_str());
    // Of the rows in a clash, the one the person changed says so; where none
    // was changed, each does.
    let clash_changed = clash.as_ref().is_some_and(|clash| {
        clash
            .capabilities
            .iter()
            .any(|tag| draft.changed(&Item::capability(tag)))
    });
    let note = match (&clash, other_in_clash) {
        (Some(clash), Some(other)) if changed || !clash_changed => Some(Note {
            text: clash_words(&clash.tool, capability, other, context.names),
            tone: Tone::Danger,
        }),
        _ if refused => Some(Note {
            text: CLASH_REFUSED.into(),
            tone: Tone::Danger,
        }),
        _ if capability.state == State::ProviderDown => Some(Note {
            text: provider_down(module_name(capability, context.names)),
            tone: Tone::Warn,
        }),
        _ => None,
    };
    let changeable = !capability.locked && !mandatory;
    let delivery =
        delivery_changes(&capability.need, capability.locked, capability.checked).then(|| {
            DeliveryChoice {
                picked: DELIVERIES
                    .iter()
                    .position(|delivery| *delivery == capability.delivery),
                allowed: DELIVERIES
                    .clone()
                    .map(|delivery| capability.deliveries.contains(&delivery)),
            }
        });
    let served_by = (capability.candidates.len() > 1).then(|| {
        let choices: Vec<(String, String)> = capability
            .candidates
            .iter()
            .map(|id| (id.clone(), context.names.name(id).to_owned()))
            .collect();
        ServedBy {
            shown: module_name(capability, context.names)
                .unwrap_or_default()
                .to_owned(),
            picked: choices
                .iter()
                .position(|(id, _)| capability.served_by.as_deref() == Some(id)),
            choices,
            enabled: changeable,
        }
    });
    let tool_rows = if open {
        capability
            .tools
            .iter()
            .map(|tool| ToolRow {
                name: tool.name.clone(),
                on: !tool.unticked,
                enabled: changeable,
                note: match (&clash, other_in_clash) {
                    (Some(clash), Some(other)) if clash.tool == tool.name => {
                        Some(clash_tool_words(&tool.name, other, context.names))
                    }
                    _ if tool.unticked => Some(TOOL_OFF.into()),
                    _ => None,
                },
            })
            .collect()
    } else {
        Vec::new()
    };
    Row {
        title: capability.title.clone(),
        tag: Tag::of(&capability.need, listed),
        summary: capability.summary.clone(),
        tools: Some(tool_line(capability)).filter(|line| !line.is_empty()),
        check: check(
            capability.locked,
            &capability.need,
            capability.checked,
            false,
        ),
        checkable: checkable(&capability.need, capability.locked, false),
        fixed: mandatory.then_some(ALWAYS),
        delivery,
        served_by,
        opens: !mandatory,
        open,
        note,
        changed,
        refused,
        tool_rows,
        tools_unread: open && draft.tools_unread(&capability.tag),
        install: None,
        item,
    }
}

fn template<'a>(flow: &Flow, templates: &'a [Template]) -> Option<&'a Template> {
    templates
        .iter()
        .find(|template| template.name == flow.package)
}

/// The heading a flow stands under, by how Prefrontal marks it to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowGroup {
    Automatic,
    OnDemand,
    /// No mark, from a Prefrontal that marks none, or a mark this app
    /// doesn't know.
    Unmarked,
}

/// Which heading `flow` stands under. Prefrontal's mark alone decides: a
/// flow without one stands under the plain heading, whatever its need, its
/// inputs or its name, which say nothing about how it runs.
pub fn flow_group(flow: &Flow) -> FlowGroup {
    match flow.runs {
        Some(Runs::Automatic) => FlowGroup::Automatic,
        Some(Runs::OnDemand) => FlowGroup::OnDemand,
        Some(Runs::Other(_)) | None => FlowGroup::Unmarked,
    }
}

fn flow_check(flow: &Flow, greyed: bool, editable: bool) -> Check {
    if editable && flow.checked {
        Check::On
    } else {
        check(flow.locked, &flow.need, flow.checked, greyed)
    }
}

fn flow_row(flow: &Flow, listed: bool, draft: &Draft, context: &Context<'_>) -> Row {
    let item = Item::flow(&flow.package);
    let missing = missing(flow, context);
    let greyed = !missing.is_empty();
    let editable = !greyed && draft.flow_toggles(&flow.package);
    Row {
        title: flow.title.clone(),
        tag: Tag::of(&flow.need, listed),
        summary: template(flow, context.templates).and_then(|template| template.purpose.clone()),
        tools: None,
        check: flow_check(flow, greyed, editable),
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
        changed: draft.changed(&item),
        refused: false,
        tool_rows: Vec::new(),
        tools_unread: false,
        install: flow
            .requires
            .iter()
            .flat_map(|requires| &requires.modules)
            .find(|module| (context.runs)(module) == Some(false))
            .cloned(),
        item,
    }
}

/// A skill's row. One the persona doesn't list has no tag: it stands under
/// a heading that already says so.
fn skill_row(skill: &Skill, listed: bool, draft: &Draft) -> Row {
    let item = Item::skill(&skill.id);
    Row {
        title: skill.title.clone(),
        tag: listed.then(|| Tag::of(&skill.need, true)).flatten(),
        summary: skill.summary.clone(),
        tools: None,
        check: check(skill.locked, &skill.need, skill.checked, false),
        checkable: checkable(&skill.need, skill.locked, false),
        fixed: None,
        delivery: None,
        served_by: None,
        opens: false,
        open: false,
        note: None,
        changed: draft.changed(&item),
        refused: false,
        tool_rows: Vec::new(),
        tools_unread: false,
        install: None,
        item,
    }
}

/// The sections of `tab`, in order. Tools: the persona's capabilities, the
/// ones every Fonso gets, then this computer's others. Flows: those set up for the
/// Alfonso, those it starts when needed, then those Prefrontal doesn't mark
/// either way. Skills: the persona's, then this computer's others. A
/// section with no rows is left out, except the persona's tools. The other
/// tabs are drawn from reads of their own, and have none here.
pub fn sections(tab: Tab, draft: &Draft, context: &Context<'_>) -> Vec<Section> {
    match tab {
        Tab::Tools => tool_sections(draft, context),
        Tab::Flows => flow_sections(draft, context),
        Tab::Skills => skill_sections(draft),
        Tab::Workers | Tab::Abilities => Vec::new(),
    }
}

fn tool_sections(draft: &Draft, context: &Context<'_>) -> Vec<Section> {
    let edited = draft.edited();
    let mut sections = vec![Section {
        key: "tools",
        title: FROM_PERSONA.to_owned(),
        count: Some(capabilities(edited.listed.capabilities.len())),
        about: Some(tools_about(context.name)),
        rows: edited
            .listed
            .capabilities
            .iter()
            .map(|capability| capability_row(capability, true, draft, context))
            .collect(),
    }];
    if let Some(groups) = edited
        .always_on
        .as_deref()
        .filter(|groups| !groups.is_empty())
    {
        sections.push(Section {
            key: "always-on",
            title: "Always on".into(),
            count: Some(groups.len().to_string()),
            about: Some(About::plain(
                "Every Fonso has these. They can’t be switched off.",
            )),
            rows: groups.iter().map(always_on_row).collect(),
        });
    }
    let others: Vec<Row> = edited
        .other
        .iter()
        .flat_map(|other| &other.capabilities)
        .map(|capability| capability_row(capability, false, draft, context))
        .collect();
    if !others.is_empty() {
        sections.push(Section {
            key: "other-tools",
            title: OTHER_TOOLS.to_owned(),
            count: Some(others.len().to_string()),
            about: Some(About::plain(OTHER_ABOUT)),
            rows: others,
        });
    }
    sections
}

fn always_on_row(group: &AlwaysOn) -> Row {
    let missing: Vec<_> = group
        .tools
        .iter()
        .filter(|tool| tool.in_chat == Some(false))
        .map(|tool| tool.name.as_str())
        .collect();
    let note = (!missing.is_empty()).then(|| {
        let start = if missing.len() == group.tools.len() {
            "Missing".into()
        } else {
            let verb = if missing.len() == 1 { "is" } else { "are" };
            format!("{} {verb} missing", and_list(&missing))
        };
        Note {
            text: format!(
                "{start} in this chat for now. If it doesn’t come back by itself, update CortexKit."
            ),
            tone: Tone::Warn,
        }
    });
    Row {
        item: Item::capability(&group.tag),
        title: group.title.clone(),
        tag: None,
        summary: Some(group.summary.clone()),
        tools: None,
        check: Check::Absent,
        checkable: false,
        fixed: None,
        delivery: None,
        served_by: None,
        opens: false,
        open: false,
        note,
        changed: false,
        refused: false,
        tool_rows: Vec::new(),
        tools_unread: false,
        install: None,
    }
}

fn flow_sections(draft: &Draft, context: &Context<'_>) -> Vec<Section> {
    let edited = draft.edited();
    let flows = edited.listed.flows.iter().map(|flow| (flow, true)).chain(
        edited
            .other
            .iter()
            .flat_map(|other| &other.flows)
            .map(|flow| (flow, false)),
    );
    let (mut automatic, mut on_demand, mut unmarked) = (Vec::new(), Vec::new(), Vec::new());
    for (flow, listed) in flows {
        let row = flow_row(flow, listed, draft, context);
        match flow_group(flow) {
            FlowGroup::Automatic => automatic.push(row),
            FlowGroup::OnDemand => on_demand.push(row),
            FlowGroup::Unmarked => unmarked.push(row),
        }
    }
    let name = context.name;
    [
        (
            "flows-automatic",
            AUTOMATIC.to_owned(),
            Some(automatic_about(name)),
            automatic,
        ),
        (
            "flows-on-demand",
            on_demand_title(name),
            Some(on_demand_about(name)),
            on_demand,
        ),
        ("flows", FLOWS.to_owned(), None, unmarked),
    ]
    .into_iter()
    .filter(|(_, _, _, rows)| !rows.is_empty())
    .map(|(key, title, about, rows)| Section {
        key,
        title,
        count: Some(rows.len().to_string()),
        about: about.map(About::plain),
        rows,
    })
    .collect()
}

fn skill_sections(draft: &Draft) -> Vec<Section> {
    let edited = draft.edited();
    let listed: Vec<Row> = edited
        .listed
        .skills
        .iter()
        .map(|skill| skill_row(skill, true, draft))
        .collect();
    let others: Vec<Row> = edited
        .other
        .iter()
        .flat_map(|other| &other.skills)
        .map(|skill| skill_row(skill, false, draft))
        .collect();
    [
        ("skills", FROM_PERSONA, None, listed),
        (
            "other-skills",
            OTHER_SKILLS,
            Some(About::plain(OTHER_SKILLS_ABOUT)),
            others,
        ),
    ]
    .into_iter()
    .filter(|(_, _, _, rows)| !rows.is_empty())
    .map(|(key, title, about, rows)| Section {
        key,
        title: title.to_owned(),
        count: Some(rows.len().to_string()),
        about,
        rows,
    })
    .collect()
}

/// The sections as the hire form's preview shows them: every check,
/// choice, picker and single tool stays as read, and nothing offers an
/// install.
pub fn read_only(mut sections: Vec<Section>) -> Vec<Section> {
    for row in sections.iter_mut().flat_map(|section| &mut section.rows) {
        row.checkable = false;
        if let Some(delivery) = &mut row.delivery {
            delivery.allowed = [false; 3];
        }
        if let Some(served) = &mut row.served_by {
            served.enabled = false;
        }
        for tool in &mut row.tool_rows {
            tool.enabled = false;
        }
        row.install = None;
    }
    sections
}

/// The Made of row of the hire form: what a hire on the persona would have
/// checked, counted. "12 capabilities, 2 flows, 1 skill". Flows and skills are
/// named only when one counts.
pub fn made_of(config: &Configuration) -> String {
    let capabilities = config.capabilities().filter(|item| item.checked).count();
    let flows = config.flows().filter(|item| item.checked).count();
    let skills = config.skills().filter(|item| item.checked).count();
    let mut parts = vec![self::capabilities(capabilities)];
    if flows > 0 {
        parts.push(if flows == 1 {
            "1 automation".into()
        } else {
            format!("{flows} automations")
        });
    }
    if skills > 0 {
        parts.push(if skills == 1 {
            "1 skill".into()
        } else {
            format!("{skills} skills")
        });
    }
    parts.join(", ")
}

/// The Made of row's label.
pub const MADE_OF: &str = "Made of";

#[cfg(test)]
mod tests;

#[cfg(test)]
mod flow_edit_tests;

#[cfg(test)]
mod served_by_tests;
