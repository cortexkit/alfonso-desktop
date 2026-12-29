//! The tool groups, skills and flows a persona draft lists, as the editor's
//! Tools, Skills and Flows tabs show and change them, by rules that hold
//! without a window.
//!
//! Each entry is one declaration of the persona's body as `persona.save`
//! takes it: a tool group (a capability, by its tag), a skill or a flow (by
//! its Catalog package), with its requirement and, for a tool group or a
//! skill, its delivery. A change here changes the draft only; nothing is
//! saved until the person saves the persona.
//!
//! What may change depends on how the editor opened ([`Start`]):
//!
//! - A new persona starts with no tool groups, skills or flows, and may add
//!   any.
//! - A copy is saved as its source plus a new title and name, so its lists
//!   are the source's and never change here. The app doesn't hold them, so
//!   they show as not known.
//! - An edit's lists come from the read of the version it edits
//!   ([`Lists::load`]); until then they show as not known and can't change.
//!
//! The names the person reads ("Read files"), and what Add tools… offers,
//! come from the service as [`Served`] entries ([`Inputs`]). Without a name
//! a row shows the tag or package as the persona declares it.

use std::collections::BTreeSet;

use super::{Start, Tab};
use crate::panes::persona_template::options::BaseOption;
use crate::wire::persona_authoring::{
    Body, Capability, Delivery, Flow, GithubSkill, Need, PackageName, Skill, SkillDelivery,
    SkillSource, Want,
};

// --- Words ----------------------------------------------------------------------

pub const MANDATORY: &str = "Mandatory";
pub const RECOMMENDED: &str = "Recommended";
pub const OPTIONAL: &str = "Optional";
pub const DIRECT: &str = "Direct";
pub const PINNED: &str = "Pinned";
pub const SEARCH: &str = "Search";
/// The notes under each list.
pub const TOOLS_NOTE: &str =
    "Direct tools appear in the tool list. Pinned tools appear in the instructions.";
pub const TOOLS_SEARCH_NOTE: &str = "Search makes a tool available to find when needed.";
pub const SKILLS_NOTE: &str =
    "Pinned skills appear in the instructions. Other skills are available through search.";
pub const FLOWS_NOTE: &str = "Adding an automation does not approve it for a Fonso.";
/// The Add picker's buttons: Back closes it and changes nothing.
pub const BACK: &str = "Back";
pub const ADD_SELECTED: &str = "Add selected";
/// The Add picker's button that reads what may be added once more, after
/// that read failed.
pub const TRY_AGAIN: &str = "Try again";
/// What the Add picker says until what may be added is read.
pub const READING: &str = "Reading\u{2026}";
/// What a control is about, as a screen reader says it before its value.
pub const REQUIREMENT: &str = "Requirement";
pub const DELIVERY: &str = "Delivery";
pub const REMOVE: &str = "Remove";

// --- The three lists ------------------------------------------------------------

/// Which list: tool groups, skills or flows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Tools,
    Skills,
    Flows,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Tools, Kind::Skills, Kind::Flows];

    /// The list a tab of the editor shows, if it shows one.
    pub fn of(tab: Tab) -> Option<Kind> {
        match tab {
            Tab::Tools => Some(Kind::Tools),
            Tab::Skills => Some(Kind::Skills),
            Tab::Flows => Some(Kind::Flows),
            Tab::Persona | Tab::Advanced => None,
        }
    }

    /// The heading over the list.
    pub fn heading(self) -> &'static str {
        match self {
            Kind::Tools => "Tools",
            Kind::Skills => "Skills",
            Kind::Flows => "Automations",
        }
    }

    /// The button beside the heading that opens the Add picker.
    pub fn add(self) -> &'static str {
        match self {
            Kind::Tools => "Add tools\u{2026}",
            Kind::Skills => "Add skills\u{2026}",
            Kind::Flows => "Add automation\u{2026}",
        }
    }

    /// The Add picker's title.
    pub fn picker_title(self) -> &'static str {
        match self {
            Kind::Tools => "Add tools",
            Kind::Skills => "Add a skill",
            Kind::Flows => "Add automations",
        }
    }

    /// The words in the Add picker's empty search field.
    pub fn search(self) -> &'static str {
        match self {
            Kind::Tools => "Search tools",
            Kind::Skills => "Search skills",
            Kind::Flows => "Search automations",
        }
    }

    /// What the Add picker says in place of its entries when what may be
    /// added couldn't be read.
    pub fn unread(self) -> &'static str {
        match self {
            Kind::Tools => "The tool list couldn\u{2019}t be read.",
            Kind::Skills => "The skill list couldn\u{2019}t be read.",
            Kind::Flows => "The automation list couldn\u{2019}t be read.",
        }
    }

    /// What the Add picker says once the persona lists all there is.
    pub fn none_left(self) -> &'static str {
        match self {
            Kind::Tools => "There are no more tools to add.",
            Kind::Skills => "There are no more skills to add.",
            Kind::Flows => "There are no more automations to add.",
        }
    }

    /// What the Add picker says when the search finds nothing.
    pub fn no_match(self) -> &'static str {
        match self {
            Kind::Tools => "No tools match.",
            Kind::Skills => "No skill matches.",
            Kind::Flows => "No automations match.",
        }
    }

    /// The sentences under the list, one line each.
    pub fn notes(self) -> &'static [&'static str] {
        match self {
            Kind::Tools => &[TOOLS_NOTE, TOOLS_SEARCH_NOTE],
            Kind::Skills => &[SKILLS_NOTE],
            Kind::Flows => &[FLOWS_NOTE],
        }
    }

    /// The deliveries an entry of this list may take, in the picker's
    /// order: a tool group's tools may be in the tool list (Direct), a skill
    /// never is, and a flow names no delivery.
    pub fn deliveries(self) -> &'static [Delivery] {
        match self {
            Kind::Tools => &[Delivery::Direct, Delivery::Pinned, Delivery::Search],
            Kind::Skills => &[Delivery::Pinned, Delivery::Search],
            Kind::Flows => &[],
        }
    }
}

/// The requirements an entry may take, in the picker's order.
pub const NEEDS: [Need; 3] = [Need::Mandatory, Need::Recommended, Need::Optional];

pub fn need_words(need: Need) -> &'static str {
    match need {
        Need::Mandatory => MANDATORY,
        Need::Recommended => RECOMMENDED,
        Need::Optional => OPTIONAL,
    }
}

pub fn delivery_words(delivery: Delivery) -> &'static str {
    match delivery {
        Delivery::Direct => DIRECT,
        Delivery::Pinned => PINNED,
        Delivery::Search => SEARCH,
    }
}

/// Whether an entry is on for a Fonso built on the persona before the
/// person changes anything: an optional one starts off.
pub fn starts_on(need: Need) -> bool {
    need != Need::Optional
}

/// Whether the person may turn the entry off for a Fonso: a mandatory one
/// can't be.
pub fn can_turn_off(need: Need) -> bool {
    need != Need::Mandatory
}

/// What a screen reader says of a requirement in list `kind`. For a flow
/// it also says what the requirement means for a Fonso, which the list
/// doesn't show.
pub fn need_spoken(kind: Kind, need: Need) -> String {
    let words = need_words(need);
    if kind != Kind::Flows {
        return words.into();
    }
    if !can_turn_off(need) {
        format!("{words}, a Fonso can\u{2019}t turn it off")
    } else if starts_on(need) {
        format!("{words}, starts on for a Fonso")
    } else {
        format!("{words}, starts off for a Fonso")
    }
}

// --- What the service names -----------------------------------------------------

/// One tool group, skill or flow this computer serves, as the service names
/// it. `id` is the tool group's tag, or the skill's or flow's package: what
/// the persona declares it by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Served {
    pub id: String,
    pub title: String,
    /// What it does, in a sentence; none when the service gives none.
    pub summary: Option<String>,
    /// For a skill from GitHub, what the persona declares it by: its name,
    /// its commit and the digest of its content. None for anything else.
    pub github: Option<GithubSkill>,
    /// The ID is the folder's declared name, not the service's row key.
    pub local: bool,
}

/// Served entries of each kind. The members are named as
/// `agent.configuration` names its lists, so one of its replies can fill
/// them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServedLists {
    pub capabilities: Vec<Served>,
    pub flows: Vec<Served>,
    pub skills: Vec<Served>,
}

impl ServedLists {
    pub fn of(&self, kind: Kind) -> &[Served] {
        match kind {
            Kind::Tools => &self.capabilities,
            Kind::Skills => &self.skills,
            Kind::Flows => &self.flows,
        }
    }
}

/// What the editor knows of this computer's tool groups, skills and flows:
/// the names of everything it serves (`names`, the persona's own entries
/// and the rest), and what may be added (`offered`, those the persona
/// doesn't list). All are empty until the service is read
/// ([`super::served`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inputs {
    pub names: ServedLists,
    pub offered: ServedLists,
    pub inherited: ServedLists,
    /// The options the base the read was for gives the persona.
    pub base_options: Vec<BaseOption>,
}

// --- The draft's lists ------------------------------------------------------------

/// One entry of a list as the tab draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The tag or package the persona declares it by.
    pub id: String,
    /// The service's name for it, or `id` when the service names none.
    pub title: String,
    pub summary: Option<String>,
    pub need: Need,
    /// The delivery shown; none for a flow.
    pub delivery: Option<Delivery>,
    /// Whether the delivery is fixed by the requirement: a mandatory tool
    /// group is always in the tool list, and a mandatory skill always in
    /// the instructions.
    pub delivery_fixed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Held {
    capabilities: Vec<Capability>,
    skills: Vec<Skill>,
    flows: Vec<Flow>,
}

/// The tool groups, skills and flows of one opening's draft. They are
/// `None` when not known: an edit's or a copy's before the read of what it
/// starts from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lists {
    held: Option<Held>,
    /// The count of changes made since the editor opened.
    revision: u64,
}

impl Lists {
    /// An inherited declaration is already shown if this persona lists it
    /// explicitly. Compare identifiers, not titles that may happen to match.
    pub fn from_base<'a>(&self, kind: Kind, inputs: &'a Inputs) -> Vec<&'a Served> {
        let Some(own) = self.rows(kind, &inputs.names) else {
            return Vec::new();
        };
        let mut seen: BTreeSet<&str> = own.iter().map(|row| row.id.as_str()).collect();
        inputs
            .inherited
            .of(kind)
            .iter()
            .filter(|row| seen.insert(&row.id))
            .collect()
    }

    /// The lists an opening on `start` begins with.
    pub fn new(start: &Start) -> Self {
        Self {
            held: (*start == Start::New).then(Held::default),
            revision: 0,
        }
    }

    /// Takes the lists from the body read of the version edited, or of a
    /// copy's source. Only lists that aren't known yet are taken; returns
    /// whether they were.
    pub fn load(&mut self, body: &Body) -> bool {
        if self.held.is_some() {
            return false;
        }
        self.held = Some(Held {
            capabilities: body.capabilities.clone(),
            skills: body.skills.clone(),
            flows: body.flows.clone(),
        });
        true
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether the lists are known.
    pub fn known(&self) -> bool {
        self.held.is_some()
    }

    /// Whether the person may change them now.
    pub fn editable(&self) -> bool {
        self.known()
    }

    /// The tool groups as `persona.save` takes them, when known.
    pub fn capabilities(&self) -> Option<&[Capability]> {
        self.held.as_ref().map(|held| held.capabilities.as_slice())
    }

    pub fn skills(&self) -> Option<&[Skill]> {
        self.held.as_ref().map(|held| held.skills.as_slice())
    }

    pub fn flows(&self) -> Option<&[Flow]> {
        self.held.as_ref().map(|held| held.flows.as_slice())
    }

    /// The tags or packages of list `kind`, in its order.
    pub fn ids(&self, kind: Kind) -> Vec<String> {
        let Some(held) = &self.held else {
            return Vec::new();
        };
        match kind {
            Kind::Tools => held
                .capabilities
                .iter()
                .map(|entry| entry.capability().to_owned())
                .collect(),
            Kind::Skills => held
                .skills
                .iter()
                .map(|entry| entry.name().to_owned())
                .collect(),
            Kind::Flows => held
                .flows
                .iter()
                .map(|entry| entry.flow.as_str().to_owned())
                .collect(),
        }
    }

    /// List `kind`'s rows, named from `names`; `None` when not known.
    pub fn rows(&self, kind: Kind, names: &ServedLists) -> Option<Vec<Row>> {
        let held = self.held.as_ref()?;
        let named = |id: &str| {
            names
                .of(kind)
                .iter()
                .find(|served| served.id == id)
                .map(|served| (served.title.clone(), served.summary.clone()))
                .unwrap_or_else(|| (id.to_owned(), None))
        };
        let row = |id: &str, need: Need, delivery: Option<Delivery>| {
            let (title, summary) = named(id);
            Row {
                id: id.to_owned(),
                title,
                summary,
                need,
                delivery,
                delivery_fixed: delivery.is_some() && need == Need::Mandatory,
            }
        };
        Some(match kind {
            Kind::Tools => held
                .capabilities
                .iter()
                .map(|entry| {
                    row(
                        entry.capability(),
                        entry.want().need(),
                        Some(entry.shown_delivery()),
                    )
                })
                .collect(),
            Kind::Skills => held
                .skills
                .iter()
                .map(|entry| {
                    row(
                        entry.name(),
                        entry.want().need(),
                        Some(widen(entry.shown_delivery())),
                    )
                })
                .collect(),
            Kind::Flows => held
                .flows
                .iter()
                .map(|entry| row(entry.flow.as_str(), entry.need, None))
                .collect(),
        })
    }

    fn held_mut(&mut self) -> Option<&mut Held> {
        self.held.as_mut()
    }

    fn changed(&mut self) -> bool {
        self.revision += 1;
        true
    }

    /// Sets the requirement of entry `id` of list `kind`. A tool group or a
    /// skill made mandatory names no delivery; one made recommended or
    /// optional keeps the delivery it showed. Returns whether the draft
    /// changed.
    pub fn set_need(&mut self, kind: Kind, id: &str, need: Need) -> bool {
        let Some(held) = self.held_mut() else {
            return false;
        };
        let changed = match kind {
            Kind::Tools => held
                .capabilities
                .iter_mut()
                .find(|entry| entry.capability() == id)
                .filter(|entry| entry.want().need() != need)
                .and_then(|entry| {
                    let want = want(need, entry.shown_delivery());
                    *entry = Capability::new(id, want).ok()?;
                    Some(())
                })
                .is_some(),
            Kind::Skills => held
                .skills
                .iter_mut()
                .find(|entry| entry.name() == id)
                .filter(|entry| entry.want().need() != need)
                .map(|entry| {
                    let want = want(need, entry.shown_delivery());
                    *entry = Skill::new(entry.source().clone(), want);
                })
                .is_some(),
            Kind::Flows => held
                .flows
                .iter_mut()
                .find(|entry| entry.flow.as_str() == id)
                .filter(|entry| entry.need != need)
                .map(|entry| entry.need = need)
                .is_some(),
        };
        changed && self.changed()
    }

    /// Sets the delivery of entry `id` of list `kind`, when list `kind`
    /// offers it and the entry isn't mandatory. Returns whether the draft
    /// changed.
    pub fn set_delivery(&mut self, kind: Kind, id: &str, delivery: Delivery) -> bool {
        if !kind.deliveries().contains(&delivery) {
            return false;
        }
        let Some(held) = self.held_mut() else {
            return false;
        };
        let changed = match kind {
            Kind::Tools => held
                .capabilities
                .iter_mut()
                .find(|entry| entry.capability() == id)
                .and_then(|entry| {
                    let want = with_delivery(entry.want(), delivery)?;
                    *entry = Capability::new(id, want).ok()?;
                    Some(())
                })
                .is_some(),
            Kind::Skills => held
                .skills
                .iter_mut()
                .find(|entry| entry.name() == id)
                .and_then(|entry| {
                    let want = with_delivery(entry.want(), narrow(delivery)?)?;
                    *entry = Skill::new(entry.source().clone(), want);
                    Some(())
                })
                .is_some(),
            Kind::Flows => false,
        };
        changed && self.changed()
    }

    /// Takes entry `id` out of list `kind`. Returns whether the draft
    /// changed.
    pub fn remove(&mut self, kind: Kind, id: &str) -> bool {
        let Some(held) = self.held_mut() else {
            return false;
        };
        let before = held.count(kind);
        match kind {
            Kind::Tools => held.capabilities.retain(|entry| entry.capability() != id),
            Kind::Skills => held.skills.retain(|entry| entry.name() != id),
            Kind::Flows => held.flows.retain(|entry| entry.flow.as_str() != id),
        }
        held.count(kind) != before && self.changed()
    }

    /// What the Add picker of list `kind` offers: the entries of `offered`
    /// the draft doesn't list yet and could declare, in the service's
    /// order. Nothing when the lists can't change.
    pub fn offered<'a>(&self, kind: Kind, offered: &'a ServedLists) -> Vec<&'a Served> {
        if !self.editable() {
            return Vec::new();
        }
        let held = self.ids(kind);
        let mut seen: BTreeSet<&str> = held.iter().map(String::as_str).collect();
        offered
            .of(kind)
            .iter()
            .filter(|served| declarable(kind, served) && seen.insert(&served.id))
            .collect()
    }

    /// Adds the entries of list `kind` named in `chosen` that the Add
    /// picker offers now. Each starts optional, so a Fonso built on the
    /// persona has it off until it is turned on; a tool group is then in
    /// the tool list, a skill in the instructions. Returns whether the
    /// draft changed.
    pub fn add(&mut self, kind: Kind, chosen: &[String], offered: &ServedLists) -> bool {
        let adding: Vec<Served> = self
            .offered(kind, offered)
            .into_iter()
            .filter(|served| chosen.contains(&served.id))
            .cloned()
            .collect();
        let Some(held) = self.held_mut() else {
            return false;
        };
        let before = held.count(kind);
        for served in &adding {
            let id = &served.id;
            match kind {
                Kind::Tools => held
                    .capabilities
                    .extend(Capability::new(id, Want::Optional(Delivery::Direct)).ok()),
                Kind::Skills => held.skills.extend(
                    skill_source(served)
                        .map(|source| Skill::new(source, Want::Optional(SkillDelivery::Pinned))),
                ),
                Kind::Flows => held.flows.extend(PackageName::parse(id).map(|flow| Flow {
                    flow,
                    need: Need::Optional,
                })),
            }
        }
        held.count(kind) != before && self.changed()
    }
}

impl Held {
    fn count(&self, kind: Kind) -> usize {
        match kind {
            Kind::Tools => self.capabilities.len(),
            Kind::Skills => self.skills.len(),
            Kind::Flows => self.flows.len(),
        }
    }
}

/// Whether a persona can declare `served` in list `kind`: any tag as a tool
/// group, a Catalog package as a flow, and as a skill either a Catalog
/// package, a pinned GitHub skill or a folder on this computer.
fn declarable(kind: Kind, served: &Served) -> bool {
    match kind {
        Kind::Tools => !served.id.is_empty(),
        Kind::Skills => skill_source(served).is_some(),
        Kind::Flows => PackageName::parse(&served.id).is_some(),
    }
}

/// Where a persona that adds the skill `served` takes it from.
fn skill_source(served: &Served) -> Option<SkillSource> {
    if served.local {
        return crate::wire::persona_authoring::FolderSkill::parse(&served.id)
            .map(SkillSource::Folder);
    }
    match &served.github {
        Some(github) => Some(SkillSource::Github(github.clone())),
        None => PackageName::parse(&served.id).map(SkillSource::Package),
    }
}

/// Requirement `need` with delivery `delivery`, which a mandatory entry
/// doesn't name.
fn want<D>(need: Need, delivery: D) -> Want<D> {
    match need {
        Need::Mandatory => Want::Mandatory,
        Need::Recommended => Want::Recommended(delivery),
        Need::Optional => Want::Optional(delivery),
    }
}

/// `held` with its delivery changed to `delivery`; nothing for a mandatory
/// entry, whose delivery is fixed, or for no change.
fn with_delivery<D: Copy + PartialEq>(held: Want<D>, delivery: D) -> Option<Want<D>> {
    match held {
        Want::Mandatory => None,
        Want::Recommended(now) | Want::Optional(now) if now == delivery => None,
        Want::Recommended(_) => Some(Want::Recommended(delivery)),
        Want::Optional(_) => Some(Want::Optional(delivery)),
    }
}

pub(super) fn widen(delivery: SkillDelivery) -> Delivery {
    match delivery {
        SkillDelivery::Pinned => Delivery::Pinned,
        SkillDelivery::Search => Delivery::Search,
    }
}

fn narrow(delivery: Delivery) -> Option<SkillDelivery> {
    match delivery {
        Delivery::Direct => None,
        Delivery::Pinned => Some(SkillDelivery::Pinned),
        Delivery::Search => Some(SkillDelivery::Search),
    }
}

// --- The Add picker -----------------------------------------------------------------

/// The entries of `offered` whose title, summary or id holds every word of
/// `query`, ignoring case. An empty query matches all.
pub fn matching<'a>(offered: &[&'a Served], query: &str) -> Vec<&'a Served> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    offered
        .iter()
        .copied()
        .filter(|served| {
            let haystack = format!(
                "{} {} {}",
                served.title,
                served.summary.as_deref().unwrap_or_default(),
                served.id
            )
            .to_lowercase();
            words.iter().all(|word| haystack.contains(word))
        })
        .collect()
}

/// What the person has ticked in an Add picker, by id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picking {
    chosen: BTreeSet<String>,
}

impl Picking {
    /// Ticks `id`, or unticks it when ticked.
    pub fn toggle(&mut self, id: &str) {
        if !self.chosen.remove(id) {
            self.chosen.insert(id.to_owned());
        }
    }

    pub fn is_chosen(&self, id: &str) -> bool {
        self.chosen.contains(id)
    }

    /// The ticked ids, in any order.
    pub fn chosen(&self) -> Vec<String> {
        self.chosen.iter().cloned().collect()
    }
}
