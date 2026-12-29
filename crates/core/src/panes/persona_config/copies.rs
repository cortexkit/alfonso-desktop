//! The Flows tab's copies: every flow Basal's overview lists that acts for
//! this Alfonso, each given exactly one home, and the persona's
//! declarations that have no copy to stand for them.
//!
//! A copy is a flow Basal runs; a kind is a flow Prefrontal's configuration
//! lists (see [`super::flow_groups`]); a declaration is a row of
//! Prefrontal's persona flow list, which may name the copies it keeps for
//! this Alfonso by flow id. Telling which kind a copy belongs to is a join
//! of those reads, and it is made only while they agree on the Alfonso and
//! its persona: the list read for this Alfonso names the persona the
//! configuration names. Otherwise every copy still shows in its home, but
//! nothing is said of its kind, no count is split and no switch is offered.
//!
//! Only a copy at home in Active counts as active. The counts by kind and
//! the split of the active count show only when every active copy's kind is
//! known, so a count is never a possible undercount.
//!
//! Basal also lists a first install that waits for its keys, was refused or
//! can't be made out. It asks for no approval and nothing of it runs, so it
//! needs attention whatever its declaration says. A Catalog switch saves the
//! person's choice even while a copy waits for setup.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::flow_groups::{FlowGroups, FlowRow};
use crate::panes::flows::{first_attempt_words, reaches_agent, unsettled};
use crate::wire::agent_configuration::{Configuration, Need, Runs};
use crate::wire::flows::{FirstAttempt, Flow, Flows, Keeper, Overview, PersonaWrite};
use crate::wire::persona_flows::{Declaration, Kind as DeclarationKind, List, Override, State};

pub mod words;

/// The heading over the copies that are on.
pub fn active_title(name: &str) -> String {
    format!("Active for {name}")
}
/// The heading over the copies their owner paused.
pub const PAUSED: &str = "Paused";
/// The heading over the copies waiting for someone to approve them.
pub const APPROVAL: &str = "Waiting for approval";
/// The heading over the copies Prefrontal holds for now.
pub const ON_HOLD: &str = "On hold";
/// The heading over the copies and declarations the persona turned off.
pub const OFF: &str = "Off";
/// The heading over the copies and declarations that need a look.
pub const ATTENTION: &str = "Needs attention";
pub const HISTORY: &str = "History";
pub const ENDED: &str = "Ended";
pub const TIME_PASSED: &str = "Scheduled time passed";
pub const STATE_UNKNOWN: &str = "State unknown";
pub const RETURNING: &str = "Waiting for the automation to return";

/// The packages whose copy of a template is a reminder, when the copy has
/// one instant to run at: the plain package, and the Catalog's, whose
/// template id the configuration or the persona list maps.
const REMINDER_PACKAGES: [&str; 2] = ["remind-at", "@cortexkit/flow-remind-at"];

/// The states Basal names that this app knows.
const KNOWN_STATES: [&str; 4] = ["enabled", "disabled", "pending_approval", "needs_reconcile"];

/// Where a copy stands: each is a section of the tab, in the order the
/// sections show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Home {
    /// On, with nothing holding it: the only home that counts as active.
    Active,
    /// Its owner paused it.
    Paused,
    /// It waits for someone to approve it.
    Approval,
    /// Prefrontal holds its version for now; it isn't disabled.
    OnHold,
    /// The persona turned it off for this Alfonso.
    Off,
    /// Something about it needs a look; [`Attention`] says what.
    Attention,
    /// An ended one-time reminder that Automations still lists.
    History,
}

/// Why a copy needs attention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Attention {
    /// Its first install waits for keys, was refused, lost its version or
    /// can't be made out: how it stands.
    FirstInstall(FirstAttempt),
    Failed,
    SafetyStop,
    /// Its expiry is at or before now.
    Expired,
    /// Its one instant to run at is at or before now. Nothing Basal lists
    /// says it can still run; whether it ran is its last run's to say.
    TimePassed,
    /// Basal says it needs reconciling.
    Reconcile,
    /// Basal names a state this app doesn't know.
    StateUnknown,
    /// The persona list says the persona has it on again, but Basal still
    /// has the copy disabled by the persona.
    Returning,
    /// Disabled by someone other than its owner or the persona: by whom, as
    /// Basal names them, when it does.
    Disabled(Option<String>),
}

impl Attention {
    /// The words the tab says the reason with, where they are settled.
    /// Reconciling and another's disabling are said in the words the Flows
    /// page uses for them.
    pub fn words(&self) -> Option<&'static str> {
        match self {
            Self::FirstInstall(attempt) => Some(first_attempt_words(*attempt)),
            Self::Failed => Some("Run failed"),
            Self::SafetyStop => Some("Stopped automatically"),
            Self::Expired => Some(ENDED),
            Self::TimePassed => Some(TIME_PASSED),
            Self::StateUnknown => Some(STATE_UNKNOWN),
            Self::Returning => Some(RETURNING),
            Self::Reconcile | Self::Disabled(_) => None,
        }
    }
}

/// What tells a copy's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// The current persona list names the copy among the declaration's
    /// copies: the only link that may carry the declaration's switch.
    List,
    /// Only the configuration names it, while the persona list says nothing
    /// of the declaration's copies. It tells the kind and nothing more.
    Configuration,
    /// The copy's template is the kind's template, by the template id the
    /// configuration or the persona list maps the kind's package to.
    Template,
}

/// Which of the configuration's kinds a copy is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// The kind, or the declaration, of this package.
    Kind { package: String, by: By },
    /// Known to be of none of them: added separately. Only a copy with no
    /// template, no persona and no persona keeper, which no read claims.
    Separate,
    /// It can't be told: the reads don't agree on the persona, or nothing
    /// links a copy that has a template or a persona.
    Unknown,
    /// The reads claim it in ways that can't all hold. It shows once, by
    /// its own state, and says nothing of where it comes from.
    Conflict,
}

/// How a copy last ran, as Basal recorded it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome<'a> {
    Succeeded,
    Failed,
    /// Words this app doesn't know, as Basal wrote them.
    Other(&'a str),
}

/// Where a declaration's Turn on or Turn off stands.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Host {
    /// On the copy with this flow id.
    Copy(String),
    /// On the declaration's own row of this package: its Off row, or its
    /// row waiting for the flow to return.
    Declaration(String),
}

/// How the last press of a declaration's switch stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchState {
    /// Nothing pressed, or the last press confirmed.
    Ready,
    /// Its write is on its way: busy.
    Sending,
    /// Its write answered, and no list read after that answer has come yet;
    /// `failed` while the newest read of the list failed. It can't be
    /// pressed again until such a list comes.
    Awaiting { failed: bool },
    /// Prefrontal refused the last press itself. It may be pressed again.
    Refused,
}

/// A declaration's one Turn on or Turn off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switch {
    pub host: Host,
    /// What a press sends: turning the declaration back on (`clear`) while
    /// it is off, else turning it off.
    pub request: Override,
    pub state: SwitchState,
    /// A press sends it now: the list it stands on is current and no
    /// earlier press of its declaration waits.
    pub pressable: bool,
}

/// One copy, where it stands and what is known of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyRow<'a> {
    pub flow: &'a Flow,
    pub home: Home,
    /// Why it needs attention, at home in [`Home::Attention`].
    pub attention: Option<Attention>,
    pub link: Link,
    /// Of a reminder kind, with one instant to run at.
    pub reminder: bool,
    /// When it last ran and how, as Basal recorded it.
    pub last_run: Option<(i64, Outcome<'a>)>,
    /// Its declaration's switch, when this copy carries it.
    pub switch: Option<Switch>,
    pub catalog_words: Option<&'static str>,
    /// How its declaration's switch stands, when another row carries it:
    /// every copy of a declaration shows the one outcome.
    pub outcome: Option<SwitchState>,
}

impl CopyRow<'_> {
    pub fn status_words(&self) -> Option<&'static str> {
        if self.home == Home::History {
            return Some(match self.last_run {
                Some((_, Outcome::Succeeded)) => "Completed",
                _ => "Cancelled",
            });
        }
        self.attention.as_ref().and_then(Attention::words)
    }
}

/// A declaration of the persona list with a row of its own: one turned off
/// with no copy present that the configuration doesn't list, or one turned
/// on here whose copy hasn't returned yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declared<'a> {
    pub declaration: &'a Declaration,
    /// The template id its package maps to, when one is known.
    pub template_id: Option<String>,
}

/// How the overview for this Alfonso stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read<'a> {
    /// Not read yet.
    Reading,
    /// Never read: why.
    Failed(&'a str),
    /// Read. `partial` while Basal couldn't read which workspaces the
    /// Alfonsos belong to, so copies for a workspace may be missing.
    Read { partial: bool },
}

/// The active copies of one kind, or of a group of kinds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub active: usize,
    /// The first of them in the tab, which a press on the count brings into
    /// view.
    pub first: Option<String>,
    /// There are some, and every one is a reminder.
    pub reminders: bool,
}

/// The active count split by kind: `from_kinds` of the `kinds` counted in
/// Available, and `separate` added separately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Split {
    pub from_kinds: usize,
    pub kinds: usize,
    pub separate: usize,
}

/// Copies that can still run for a Fonso and will be removed on retirement.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RetirementFlows {
    pub reminders: Vec<i64>,
    pub automations: usize,
}

/// The tab's copies and the declaration rows that stand for missing ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copies<'a> {
    pub overview: Read<'a>,
    /// Every copy, in the order of [`Home`] and within one home in Basal's
    /// order.
    pub rows: Vec<CopyRow<'a>>,
    /// Off declarations with no copy present that the configuration doesn't
    /// list. A kind the configuration lists stands in Off as its own row
    /// ([`FlowGroups::off`]).
    pub off_declarations: Vec<Declared<'a>>,
    /// Declarations turned on here whose copy hasn't returned: one row each
    /// in Needs attention, which is no copy and never counts.
    pub returning: Vec<Declared<'a>>,
    /// Switches on rows that stand for declarations without a copy's switch,
    /// including the configuration row of a Catalog instance.
    pub declared: BTreeMap<String, Switch>,
    catalog: BTreeMap<&'a str, &'a Declaration>,
    catalog_copies: BTreeSet<&'a str>,
    /// How many copies are active; unknown until the overview is read in
    /// full.
    pub count: Option<usize>,
    /// Active copies by the kind's package; none while a count can't be
    /// known.
    tallies: Option<BTreeMap<String, Tally>>,
    pub split: Option<Split>,
}

impl<'a> Copies<'a> {
    pub fn apply_catalog(&self, groups: &mut FlowGroups) {
        groups.reconcile_catalog(
            |package| self.catalog_copies.contains(package),
            |package| self.catalog.contains_key(package),
        );
    }

    pub fn catalog_declares(&self, package: &str) -> bool {
        self.catalog.contains_key(package)
    }

    pub fn catalog_words(&self, package: &str) -> Option<&'static str> {
        catalog_words(self.catalog.get(package)?)
    }

    /// The copies at home in `home`.
    pub fn section(&self, home: Home) -> impl Iterator<Item = &CopyRow<'a>> {
        self.rows.iter().filter(move |row| row.home == home)
    }

    /// The active copies of the kind of `package`; none while counts can't
    /// be known, and an empty tally for a kind with none.
    pub fn tally(&self, package: &str) -> Option<Tally> {
        let tallies = self.tallies.as_ref()?;
        Some(tallies.get(package).cloned().unwrap_or_default())
    }

    /// The active copies of every kind in `kinds`, such as Available's
    /// Automatic group, for its heading while it is closed.
    pub fn group_tally(&self, kinds: &[FlowRow]) -> Option<Tally> {
        // Counts show only while every active copy's kind is known.
        self.tallies.as_ref()?;
        let packages: BTreeSet<&str> = kinds.iter().map(|kind| kind.row.item.id.as_str()).collect();
        let counted: Vec<&CopyRow> = self
            .section(Home::Active)
            .filter(|row| matches!(&row.link, Link::Kind { package, .. } if packages.contains(package.as_str())))
            .collect();
        Some(Tally {
            active: counted.len(),
            first: counted.first().map(|row| row.flow.id.clone()),
            reminders: !counted.is_empty() && counted.iter().all(|row| row.reminder),
        })
    }

    /// The switch carried at `host`, to check a press against before it is
    /// sent: a press counts only while the same switch stands there.
    pub fn switch_at(&self, host: &Host) -> Option<&Switch> {
        match host {
            Host::Copy(id) => self
                .rows
                .iter()
                .find(|row| row.flow.id == *id)
                .and_then(|row| row.switch.as_ref()),
            Host::Declaration(package) => self.declared.get(package),
        }
    }
}

/// What the copies are told from.
pub struct Sources<'a, 'view> {
    /// The Alfonso, by its registry id.
    pub agent: &'a str,
    /// The configuration as last read ([`super::Draft::read`]).
    pub configuration: &'a Configuration,
    /// The configuration's flows in their groups, drawn with the packages
    /// [`persona_off`] gives.
    pub groups: &'view FlowGroups,
    /// The flow reads: the overview for this Alfonso, its persona flow list
    /// and the switches' writes.
    pub held: &'a Flows,
    /// The declarations turned on from this opening of the page whose copy
    /// hasn't returned.
    pub kept: &'view Kept,
    /// Now, in milliseconds since the Unix epoch, on the model's clock.
    pub now: i64,
}

/// The persona flow list held for `agent`, when it names the persona the
/// configuration names: the only list a join is made with.
fn aligned<'h>(agent: &str, configuration: &Configuration, held: &'h Flows) -> Option<&'h List> {
    let read = held.persona_held(agent);
    read.list.filter(|list| {
        list.agent_id == agent
            && match &list.persona {
                Some(persona) => persona.id == configuration.persona.id,
                // Before the first plan, the list has no active persona. It
                // can still speak for the configuration that the read used.
                None => {
                    read.current
                        && !list.flows.is_empty()
                        && list.flows.iter().all(Declaration::is_catalog)
                        && held.persona_configured_at(agent).is_some_and(|at| {
                            at.persona == configuration.persona.id
                                && at.version == configuration.persona.version
                                && at.revision == configuration.revision
                        })
                }
            }
    })
}

/// The packages whose declaration the persona list says is off for
/// `agent`, for [`super::flow_groups::flow_groups`]: none while the list
/// names another persona, or none.
pub fn persona_off(agent: &str, configuration: &Configuration, held: &Flows) -> BTreeSet<String> {
    let Some(list) = aligned(agent, configuration, held) else {
        return BTreeSet::new();
    };
    let declarations = Declarations::of(list);
    declarations
        .unique
        .values()
        .filter(|declaration| declaration.off)
        .map(|declaration| declaration.package.clone())
        .collect()
}

/// A list's instance declarations, by package, leaving out any package the
/// list declares twice, which can't be told apart.
struct Declarations<'l> {
    unique: BTreeMap<&'l str, &'l Declaration>,
    twice: BTreeSet<&'l str>,
}

impl<'l> Declarations<'l> {
    fn of(list: &'l List) -> Self {
        let mut unique = BTreeMap::new();
        let mut twice = BTreeSet::new();
        for declaration in &list.flows {
            if declaration.kind != DeclarationKind::Instance {
                continue;
            }
            if unique
                .insert(declaration.package.as_str(), declaration)
                .is_some()
            {
                twice.insert(declaration.package.as_str());
            }
        }
        for package in &twice {
            unique.remove(package);
        }
        Self { unique, twice }
    }
}

/// The declarations turned on from this opening of the page whose copy
/// hasn't returned yet, each with the persona it was turned on for. A mark
/// stays while the page is open and the persona list names that persona,
/// until the copy appears, the declaration disappears or is off again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    marks: BTreeMap<String, String>,
}

impl Kept {
    /// Marks `package`, turned on for `persona` from its own row.
    pub fn keep(&mut self, package: &str, persona: &str) {
        self.marks.insert(package.to_owned(), persona.to_owned());
    }

    pub fn holds(&self, package: &str) -> bool {
        self.marks.contains_key(package)
    }

    /// Whether `package` is marked for the persona named `persona`.
    fn holds_for(&self, package: &str, persona: &str) -> bool {
        self.marks
            .get(package)
            .is_some_and(|marked| marked == persona)
    }

    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    /// Forgets every mark, as when the Alfonso is read through another
    /// binding: nothing kept for one binding stands in another.
    pub fn clear(&mut self) {
        self.marks.clear();
    }

    /// Drops the marks the reads now settle: the list names another persona,
    /// or none; or a list read after the press answered no longer declares
    /// the package, has it off again, or names a copy of it that the
    /// overview lists for this Alfonso. Once dropped, a mark never comes
    /// back. Says whether any was dropped.
    pub fn settle(&mut self, agent: &str, held: &Flows) -> bool {
        let listed = held.persona_held(agent);
        let Some(list) = listed.list else {
            return false;
        };
        let overview = overview_of(held, agent).and_then(|read| read.as_ref().ok());
        let declarations = Declarations::of(list);
        let before = self.marks.len();
        self.marks.retain(|package, persona| {
            if list.persona.as_ref().map(|ours| &ours.id) != Some(persona) {
                return false;
            }
            // Only a list begun after the press answered says how it went.
            if !listed.current || !held.persona_switch_open(agent, package) {
                return true;
            }
            match declarations.unique.get(package.as_str()) {
                Some(declaration) => {
                    !declaration.off && !carries_copy(declaration, overview, agent)
                }
                None => false,
            }
        });
        self.marks.len() != before
    }
}

fn overview_of<'h>(held: &'h Flows, agent: &str) -> Option<&'h Result<Overview, String>> {
    held.lists.get(&Some(agent.to_owned()))
}

/// Whether `declaration` names a copy the overview lists once, as acting
/// for, and owned by, `agent`. An id the overview lists more than once
/// names no copy surely enough to stand for the declaration.
fn carries_copy(declaration: &Declaration, overview: Option<&Overview>, agent: &str) -> bool {
    let Some(overview) = overview else {
        return false;
    };
    declaration.flow_ids.iter().flatten().any(|id| {
        let mut listed = overview.flows.iter().filter(|flow| flow.id == *id);
        match (listed.next(), listed.next()) {
            (Some(flow), None) => targets(flow, agent) && flow.owner.as_deref() == Some(agent),
            _ => false,
        }
    })
}

/// How often the overview lists a flow id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Listed {
    Once,
    /// More than once, the same row each time.
    Repeated,
    /// More than once, with rows that differ: none of them says the
    /// copy's state surely.
    Differing,
}

/// The overview's copies of `agent`'s, one per flow id, where the id first
/// appears: an id listed more than once shows once, as the first of its
/// rows that is `agent`'s, and says how it was listed.
fn distinct<'o>(overview: &'o Overview, agent: &str) -> Vec<(&'o Flow, Listed)> {
    let mut by_id: HashMap<&str, Vec<&Flow>> = HashMap::new();
    for flow in &overview.flows {
        by_id.entry(flow.id.as_str()).or_default().push(flow);
    }
    let mut seen = BTreeSet::new();
    let mut shown = Vec::new();
    for flow in &overview.flows {
        if !seen.insert(flow.id.as_str()) {
            continue;
        }
        let rows = &by_id[flow.id.as_str()];
        let listed = match rows.as_slice() {
            [_] => Listed::Once,
            _ if rows.iter().all(|row| *row == flow) => Listed::Repeated,
            _ => Listed::Differing,
        };
        if let Some(ours) = rows.iter().copied().find(|row| targets(row, agent)) {
            shown.push((ours, listed));
        }
    }
    shown
}

/// Whether `flow` is one of `agent`'s copies: not removed, and aimed at it,
/// or owned by it when it names no one.
fn targets(flow: &Flow, agent: &str) -> bool {
    flow.state != "removed" && reaches_agent(flow) == Some(agent)
}

/* ------------------------------------------------------------ the kinds */

/// One kind of flow the configuration lists under a package no other row
/// of it shares.
struct KindOf<'a> {
    runs: Option<&'a Runs>,
}

/// The configuration's kinds, by package and by template id.
#[derive(Default)]
struct Kinds<'a> {
    by_package: BTreeMap<&'a str, KindOf<'a>>,
    /// Each template id with the one kind that maps to it; none where two
    /// kinds map to the same id, which then joins nothing.
    by_template: HashMap<String, Option<&'a str>>,
}

impl<'a> Kinds<'a> {
    fn of(configuration: &'a Configuration, list: Option<&'a List>) -> Self {
        let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
        for flow in configuration.flows() {
            *seen.entry(flow.package.as_str()).or_default() += 1;
        }
        let mut by_package = BTreeMap::new();
        let mut by_template: HashMap<String, Option<&str>> = HashMap::new();
        for flow in configuration.flows() {
            if flow.package.trim().is_empty() || seen[flow.package.as_str()] > 1 {
                continue;
            }
            let listed = list
                .into_iter()
                .flat_map(|list| &list.flows)
                .filter(|row| row.package == flow.package)
                .map(|row| &row.template_id);
            let template_id =
                template_id(&flow.package, [&flow.template_id].into_iter().chain(listed));
            if let Some(id) = template_id {
                by_template
                    .entry(id)
                    .and_modify(|kind| *kind = None)
                    .or_insert(Some(flow.package.as_str()));
            }
            by_package.insert(
                flow.package.as_str(),
                KindOf {
                    runs: flow.runs.as_ref(),
                },
            );
        }
        Self {
            by_package,
            by_template,
        }
    }

    /// The one kind whose template id is exactly `template`.
    fn by_template(&self, template: &str) -> Option<(&'a str, &KindOf<'a>)> {
        let package = self.by_template.get(template).copied().flatten()?;
        Some((package, &self.by_package[package]))
    }
}

/// The template id `package` maps to, by the ids the rows that list it
/// carry: the one they carry, or the plain package itself when none
/// carries one. None when a row carries a blank one or two rows carry
/// different ones: missing or conflicting ids join nothing.
fn template_id<'x>(
    package: &str,
    carried: impl IntoIterator<Item = &'x Option<String>>,
) -> Option<String> {
    let mut ids = BTreeSet::new();
    for id in carried.into_iter().flatten() {
        if id.trim().is_empty() {
            return None;
        }
        ids.insert(id.as_str());
    }
    let mut ids = ids.into_iter();
    match (ids.next(), ids.next()) {
        (Some(id), None) => Some(id.to_owned()),
        (None, _) if !package.trim().is_empty() => Some(package.to_owned()),
        _ => None,
    }
}

/* ----------------------------------------------------------- the claims */

/// Who claims a copy by its flow id.
#[derive(Clone, Copy)]
enum Claim<'a> {
    One {
        package: &'a str,
        by: By,
    },
    /// Two packages claim it, a read names it twice, or the package that
    /// claims it is declared or listed twice.
    Conflict,
}

/// The flow ids the persona list and the configuration name, each with who
/// claims it, and the packages whose claims conflict, which offer no switch.
#[derive(Default)]
struct Claims<'a> {
    ids: HashMap<&'a str, Claim<'a>>,
    conflicted: BTreeSet<&'a str>,
}

impl<'a> Claims<'a> {
    /// The claims of `list`, which names the persona the configuration
    /// names, and of `configuration`. The list's ids for a package, even
    /// none, stand over the configuration's, which is read separately and
    /// may be older; the configuration's name a kind only where the list
    /// gives no ids for it, and never bring back an id the list dropped.
    fn of(
        configuration: &'a Configuration,
        kinds: &Kinds<'a>,
        list: &'a List,
        declarations: &Declarations<'a>,
    ) -> Self {
        let mut claims = Self::default();
        for declaration in &list.flows {
            let package = declaration.package.as_str();
            let twice = declarations.twice.contains(package);
            for id in declaration.flow_ids.iter().flatten() {
                claims.claim(id, package, By::List, twice);
            }
        }
        let mut named: BTreeSet<&str> = BTreeSet::new();
        for flow in configuration.flows() {
            let package = flow.package.as_str();
            let listed = list.flows.iter().any(|declaration| {
                declaration.package == package && declaration.flow_ids.is_some()
            });
            for id in flow.flow_ids.iter().flatten() {
                let repeated = !named.insert(id.as_str());
                if listed && !repeated {
                    continue;
                }
                let unclear = repeated || !kinds.by_package.contains_key(package);
                claims.claim(id, package, By::Configuration, unclear);
            }
        }
        claims
    }

    /// Records that the copy `id` can't be told apart from another the
    /// overview lists under the same id: whatever claims it offers no
    /// switch.
    fn withhold(&mut self, id: &str) {
        if let Some(claim) = self.ids.get_mut(id) {
            if let Claim::One { package, .. } = *claim {
                self.conflicted.insert(package);
            }
            *claim = Claim::Conflict;
        }
    }

    /// Records `package` claiming `id`. The same package claiming it from
    /// both reads is one claim; another package's claim, or an `unclear`
    /// one, makes it a conflict.
    fn claim(&mut self, id: &'a str, package: &'a str, by: By, unclear: bool) {
        use std::collections::hash_map::Entry;
        let conflict = match self.ids.entry(id) {
            Entry::Vacant(entry) if !unclear => {
                entry.insert(Claim::One { package, by });
                false
            }
            Entry::Vacant(entry) => {
                entry.insert(Claim::Conflict);
                true
            }
            Entry::Occupied(mut entry) => match *entry.get() {
                Claim::One { package: held, .. } if held == package && !unclear => {
                    // A list claim already stands for the same package.
                    if by == By::List {
                        entry.insert(Claim::Conflict);
                        self.conflicted.insert(held);
                        true
                    } else {
                        false
                    }
                }
                Claim::One { package: held, .. } => {
                    entry.insert(Claim::Conflict);
                    self.conflicted.insert(held);
                    true
                }
                Claim::Conflict => true,
            },
        };
        if conflict {
            self.conflicted.insert(package);
        }
    }
}

/* ------------------------------------------------------------ the copies */

/// Whether a copy says it belongs elsewhere than to `package` of the
/// persona named `persona`: its persona binding names another persona or
/// package, or a persona keeps it that isn't this one.
fn bound_elsewhere(flow: &Flow, persona: &str, package: &str) -> bool {
    flow.display
        .persona
        .as_ref()
        .is_some_and(|bound| bound.id != persona || bound.package != package)
        || matches!(
            &flow.display.managed_by,
            Some(Keeper::Persona { persona_id, .. }) if persona_id != persona
        )
}

/// Which kind `flow` is of, by the reads of `list`, which names `persona`
/// as the configuration does. A claimed copy whose own owner, persona or
/// keeper says otherwise is a conflict, and its claimer offers no switch:
/// a persona keeps the copies it is declared to make, so a module keeping
/// a claimed copy contradicts the claim. A copy joined by its template
/// claims no declaration, and a module may keep it.
fn link<'a>(
    flow: &Flow,
    agent: &str,
    persona: &str,
    kinds: &Kinds<'a>,
    claims: &mut Claims<'a>,
) -> Link {
    match claims.ids.get(flow.id.as_str()).copied() {
        Some(Claim::Conflict) => return Link::Conflict,
        Some(Claim::One { package, by }) => {
            if flow.owner.as_deref().is_some_and(|owner| owner != agent)
                || bound_elsewhere(flow, persona, package)
                || matches!(flow.display.managed_by, Some(Keeper::Module { .. }))
            {
                claims.conflicted.insert(package);
                return Link::Conflict;
            }
            return Link::Kind {
                package: package.to_owned(),
                by,
            };
        }
        None => {}
    }
    match flow.display.template.as_deref() {
        // A kind the persona sets up automatically is linked to its copies
        // by their ids alone: an Alfonso's own copy of the same template
        // isn't one of them.
        Some(template) => match kinds.by_template(template) {
            Some((package, kind))
                if kind.runs != Some(&Runs::Automatic)
                    && !bound_elsewhere(flow, persona, package) =>
            {
                Link::Kind {
                    package: package.to_owned(),
                    by: By::Template,
                }
            }
            _ => Link::Unknown,
        },
        // A persona's copy no read links is of an unknown kind; a copy with
        // no template and no persona was made on its own.
        None if flow.display.persona.is_some()
            || matches!(
                flow.display.managed_by,
                Some(Keeper::Persona { .. } | Keeper::Unknown)
            ) =>
        {
            Link::Unknown
        }
        None => Link::Separate,
    }
}

/// The one instant `flow` runs at, when Basal says it runs once.
fn one_time_at(flow: &Flow) -> Option<i64> {
    let when = flow.display.when.as_ref()?;
    if when.repeats != Some(false) {
        return None;
    }
    when.schedule.as_ref()?.at_ms()
}

/// A reminder's schedule can be known before its declaration is read.
fn reminder_schedule(flow: &Flow, linked: bool) -> bool {
    linked
        || (matches!(
            flow.display.template.as_deref(),
            Some("remind-at" | "cortexkit--flow-remind-at")
        ) && one_time_at(flow).is_some())
}

/// Where `flow` stands at `now`, with its declaration when the current
/// persona list links it. The first rule that holds places it.
fn home(
    flow: &Flow,
    declaration: Option<&Declaration>,
    reminder: bool,
    now: i64,
) -> (Home, Option<Attention>) {
    let attention = |why| (Home::Attention, Some(why));
    if let Some(attempt) = unsettled(flow) {
        return attention(Attention::FirstInstall(attempt));
    }
    let state = flow.state.as_str();
    if !KNOWN_STATES.contains(&state) {
        return attention(Attention::StateUnknown);
    }
    if state == "needs_reconcile" {
        return attention(Attention::Reconcile);
    }
    let disabled = state == "disabled" || (state == "pending_approval" && flow.move_stopped());
    let by = flow.disabled.as_ref().and_then(|(by, _)| by.as_deref());
    // A reminder can still run after its scheduled time. Only a recorded
    // outcome, an explicit cancellation or expiry ends an active reminder.
    if reminder {
        if disabled && by == Some("auto") {
            return attention(Attention::SafetyStop);
        }
        match flow.last_run.as_ref().map(|run| run.outcome.as_str()) {
            Some("failed") => return attention(Attention::Failed),
            Some("succeeded" | "cancelled") => return (Home::History, None),
            Some(_) => return attention(Attention::StateUnknown),
            None if disabled && matches!(by, Some("owner" | "operator")) => {
                return (Home::History, None);
            }
            None => {}
        }
    }
    if flow.display.expires_at_ms.is_some_and(|at| at <= now) {
        return attention(Attention::Expired);
    }
    if !reminder && one_time_at(flow).is_some_and(|at| at <= now) {
        return attention(Attention::TimePassed);
    }
    if disabled && by == Some("owner") {
        return (Home::Paused, None);
    }
    if disabled && by == Some("persona") {
        return match declaration {
            Some(declaration) if !declaration.off => attention(Attention::Returning),
            _ => (Home::Off, None),
        };
    }
    // The list is the newer word on whether the persona has it off: it
    // changes as soon as Prefrontal accepts a Turn off, before Basal does.
    let off = declaration.map_or_else(
        || {
            flow.display
                .persona
                .as_ref()
                .is_some_and(|persona| persona.off)
        },
        |declaration| declaration.off,
    );
    if off {
        return (Home::Off, None);
    }
    if disabled {
        return attention(Attention::Disabled(by.map(str::to_owned)));
    }
    if state == "pending_approval" {
        // A copy that lost its version asks for no approval that can be
        // answered.
        return match flow.first_attempt() {
            Some(attempt @ FirstAttempt::NoVersion) => attention(Attention::FirstInstall(attempt)),
            _ => (Home::Approval, None),
        };
    }
    if flow.hold.is_some() {
        return (Home::OnHold, None);
    }
    (Home::Active, None)
}

fn last_run(flow: &Flow) -> Option<(i64, Outcome<'_>)> {
    flow.last_run.as_ref().map(|run| {
        let outcome = match run.outcome.as_str() {
            "succeeded" | "success" | "ok" => Outcome::Succeeded,
            "failed" => Outcome::Failed,
            other => Outcome::Other(other),
        };
        (run.at, outcome)
    })
}

fn switch_state(held: &Flows, agent: &str, package: &str, failed: bool) -> SwitchState {
    match held
        .persona_writes
        .get(&(agent.to_owned(), package.to_owned()))
    {
        Some(PersonaWrite::Sending) => SwitchState::Sending,
        Some(PersonaWrite::Rereading) => SwitchState::Awaiting { failed },
        Some(PersonaWrite::Refused) => SwitchState::Refused,
        None => SwitchState::Ready,
    }
}

/// The reads joined: the persona list held for the Alfonso, naming the
/// persona its configuration names, with its declarations and the claims.
struct Joined<'a> {
    list: &'a List,
    persona: &'a str,
    declarations: Declarations<'a>,
    claims: Claims<'a>,
}

impl<'a> Joined<'a> {
    fn new(configuration: &'a Configuration, list: &'a List, kinds: &Kinds<'a>) -> Self {
        let declarations = Declarations::of(list);
        let claims = Claims::of(configuration, kinds, list, &declarations);
        Self {
            list,
            persona: list
                .persona
                .as_ref()
                .map_or("", |persona| persona.id.as_str()),
            declarations,
            claims,
        }
    }
}

/// As on Automations, classify only distinct copies aimed at this Fonso.
/// The overview is enough to place its copies before the persona list is available.
pub fn retirement_flows(
    held: &Flows,
    agent: &str,
    configuration: Option<&Configuration>,
    now: i64,
) -> Option<RetirementFlows> {
    let overview = overview_of(held, agent)?.as_ref().ok()?;
    if overview.membership_unknown {
        return None;
    }
    let list = configuration.and_then(|config| aligned(agent, config, held));
    let kinds = configuration.map_or_else(Kinds::default, |config| Kinds::of(config, list));
    let mut joined = configuration
        .zip(list)
        .map(|(config, list)| Joined::new(config, list, &kinds));
    let mut flows = RetirementFlows::default();
    for (flow, listed) in distinct(overview, agent) {
        let row = copy_row(flow, listed, agent, &kinds, joined.as_mut(), now);
        if !matches!(
            row.home,
            Home::Active | Home::Paused | Home::Approval | Home::OnHold
        ) {
            continue;
        }
        let at = one_time_at(flow);
        if at.is_some() && row.last_run.is_some() {
            continue;
        }
        if let Some(at) = at.filter(|_| reminder_schedule(flow, row.reminder)) {
            flows.reminders.push(at);
        } else {
            flows.automations += 1;
        }
    }
    flows.reminders.sort_unstable();
    Some(flows)
}

/// The tab's copies for `sources.agent`.
pub fn copies<'a>(sources: &Sources<'a, '_>) -> Copies<'a> {
    let Sources {
        agent,
        configuration,
        groups,
        held,
        now,
        ..
    } = *sources;
    let listed = held.persona_held(agent);
    let list = aligned(agent, configuration, held);
    // Counts and switches come only from a list read since the persona and
    // the configuration last changed, never from one kept beside a failure.
    let current = listed.current && list.is_some();
    let kinds = Kinds::of(configuration, list);
    let mut joined = list.map(|list| Joined::new(configuration, list, &kinds));
    let (overview, read) = match overview_of(held, agent) {
        None => (None, Read::Reading),
        Some(Err(reason)) => (None, Read::Failed(reason)),
        Some(Ok(overview)) => (
            Some(overview),
            Read::Read {
                partial: overview.membership_unknown,
            },
        ),
    };
    let mut rows: Vec<CopyRow<'a>> = overview
        .map(|overview| distinct(overview, agent))
        .unwrap_or_default()
        .into_iter()
        .map(|(flow, listed)| copy_row(flow, listed, agent, &kinds, joined.as_mut(), now))
        .collect();
    // Stable: each home keeps Basal's order.
    rows.sort_by_key(|row| row.home);
    let mut copies = Copies {
        overview: read,
        rows,
        off_declarations: Vec::new(),
        returning: Vec::new(),
        declared: BTreeMap::new(),
        catalog: BTreeMap::new(),
        catalog_copies: BTreeSet::new(),
        count: None,
        tallies: None,
        split: None,
    };
    if let Some(joined) = &joined {
        for (&package, &declaration) in &joined.declarations.unique {
            if declaration.is_catalog() && kinds.by_package.contains_key(package) {
                copies.catalog.insert(package, declaration);
                if copies
                    .rows
                    .iter()
                    .any(|row| catalog_copy(row, agent, package))
                {
                    copies.catalog_copies.insert(package);
                }
            }
        }
        declaration_rows(&mut copies, joined, sources, overview);
        let failed = listed.failed.is_some();
        switches(&mut copies, joined, sources, overview, current, failed);
    }
    let complete = read == Read::Read { partial: false };
    count(&mut copies, groups, complete, current);
    copies
}

/// The row of one copy of the Alfonso's. A copy whose id the overview
/// lists more than once is of no kind, and whatever claims it offers no
/// switch; when its rows differ, its state isn't known either.
fn copy_row<'a>(
    flow: &'a Flow,
    listed: Listed,
    agent: &str,
    kinds: &Kinds<'a>,
    joined: Option<&mut Joined<'a>>,
    now: i64,
) -> CopyRow<'a> {
    let (link, declaration) = match joined {
        _ if listed != Listed::Once => {
            if let Some(joined) = joined {
                joined.claims.withhold(&flow.id);
            }
            (Link::Conflict, None)
        }
        Some(joined) => {
            let link = link(flow, agent, joined.persona, kinds, &mut joined.claims);
            let declaration = match &link {
                Link::Kind {
                    package,
                    by: By::List,
                } => joined.declarations.unique.get(package.as_str()).copied(),
                _ => None,
            };
            (link, declaration)
        }
        None => (Link::Unknown, None),
    };
    let reminder = matches!(&link, Link::Kind { package, .. } if REMINDER_PACKAGES.contains(&package.as_str()))
        && one_time_at(flow).is_some();
    // The overview can arrive before the persona list. The template ID
    // establishes the schedule, not a link to a particular persona's switch.
    let reminder_schedule = reminder_schedule(flow, reminder);
    let (home, attention) = match listed {
        Listed::Differing => (Home::Attention, Some(Attention::StateUnknown)),
        Listed::Once | Listed::Repeated => home(flow, declaration, reminder_schedule, now),
    };
    CopyRow {
        flow,
        home,
        attention,
        link,
        reminder,
        last_run: last_run(flow),
        switch: None,
        catalog_words: declaration
            .filter(|row| row.is_catalog())
            .and_then(catalog_words),
        outcome: None,
    }
}

/* ------------------------------------------------ declarations and counts */

/// The rows declarations of `joined.list` have of their own: an Off one the
/// configuration doesn't list, with no copy the overview lists, and one
/// turned on here whose copy no list has named yet. While the overview
/// isn't read, an Off declaration shows, but nothing says it has no copy.
fn declaration_rows<'a>(
    copies: &mut Copies<'a>,
    joined: &Joined<'a>,
    sources: &Sources<'a, '_>,
    overview: Option<&Overview>,
) {
    for declaration in &joined.list.flows {
        let package = declaration.package.as_str();
        if copies.catalog_declares(package) {
            // The configuration already gives this automation a row until its copy appears.
            continue;
        }
        if !joined
            .declarations
            .unique
            .get(package)
            .is_some_and(|unique| std::ptr::eq(*unique, declaration))
        {
            continue;
        }
        let row = Declared {
            declaration,
            template_id: template_id(package, [&declaration.template_id]),
        };
        if declaration.off {
            let configured = sources
                .configuration
                .flows()
                .any(|flow| flow.package == package);
            let present = overview.is_some_and(|overview| {
                declaration.flow_ids.iter().flatten().any(|id| {
                    overview
                        .flows
                        .iter()
                        .any(|flow| flow.id == *id && flow.state != "removed")
                })
            });
            if !configured && !present {
                copies.off_declarations.push(row);
            }
        } else if sources.kept.holds_for(package, joined.persona)
            && !carries_copy(declaration, overview, sources.agent)
        {
            copies.returning.push(row);
        }
    }
}

/// Whether `row` never carries its declaration's switch, however the
/// declaration stands: its owner paused it, or it is a first install that
/// waits for its keys, was refused or can't be made out.
fn never_carries(row: &CopyRow) -> bool {
    row.home == Home::Paused || unsettled(row.flow).is_some()
}

fn catalog_words(declaration: &Declaration) -> Option<&'static str> {
    match (&declaration.state, declaration.reason.as_deref()) {
        (State::Pending, Some("pending")) => Some(APPROVAL),
        (State::Pending, _) => Some("This automation is already waiting for setup."),
        (State::Error, Some("not_installed")) => Some("Not installed"),
        (State::Error, Some("param_required")) => {
            Some("This automation needs some settings before it can run.")
        }
        (State::Error, _) => Some("Automations refused to turn on this automation."),
        _ if declaration.need == Some(Need::Mandatory) => Some(super::Tag::Mandatory.words()),
        _ => None,
    }
}

fn catalog_copy(row: &CopyRow<'_>, agent: &str, package: &str) -> bool {
    matches!(&row.link, Link::Kind { package: of, by: By::List } if of == package)
        && row.home != Home::History
        && row.flow.owner.as_deref() == Some(agent)
        && !matches!(row.flow.display.managed_by, Some(Keeper::Unknown))
}

/// Whether nothing stops the row of the declaration of `package` carrying
/// its switch: the overview, read in full, lists none of the copies `ids`
/// names, or only copies that never carry it ([`never_carries`]). While
/// the overview is unread, failed or partial, nothing says the declaration
/// has no copy, so its row carries no switch, even with no ids.
fn resolved(
    ids: &[String],
    package: &str,
    agent: &str,
    rows: &[CopyRow],
    overview: Option<&Overview>,
) -> bool {
    let Some(overview) = overview.filter(|overview| !overview.membership_unknown) else {
        return false;
    };
    ids.iter().all(|id| {
        if !overview
            .flows
            .iter()
            .any(|flow| flow.id == *id && flow.state != "removed")
        {
            return true;
        }
        rows.iter().any(|row| {
            row.flow.id == *id
                && never_carries(row)
                && row.flow.owner.as_deref() == Some(agent)
                && matches!(&row.link, Link::Kind { package: of, by: By::List } if of == package)
        })
    })
}

/// Places each declaration's one switch on the first eligible copy that the
/// list links to it, in tab order. An instance from the Catalog saves the
/// configuration's choice, so it falls back to the configuration row if no
/// copy can carry it. Other instances fall back only to an Off or returning
/// row and only once the overview confirms no copy can carry the switch.
/// A switch from a stale list does not take a press.
fn switches<'a>(
    copies: &mut Copies<'a>,
    joined: &Joined<'a>,
    sources: &Sources<'a, '_>,
    overview: Option<&Overview>,
    current: bool,
    failed: bool,
) {
    let agent = sources.agent;
    let in_off: BTreeSet<&str> = sources
        .groups
        .off
        .iter()
        .map(|kind| kind.row.item.id.as_str())
        .collect();
    for declaration in joined.declarations.unique.values() {
        let package = declaration.package.as_str();
        let catalog = copies.catalog_declares(package);
        if joined.claims.conflicted.contains(package) {
            continue;
        }
        let clear = if catalog {
            // An instance can be wanted but not installed, and allow only
            // Turn on even though its saved choice is not Off.
            match (declaration.can_turn_on, declaration.can_turn_off) {
                (Some(true), Some(true)) => declaration.off,
                (Some(true), _) => true,
                (_, Some(true)) => false,
                _ => continue,
            }
        } else if declaration.can_turn_off.is_some() && crate::panes::flows::switchable(declaration)
        {
            declaration.off
        } else {
            continue;
        };
        let Some(ids) = &declaration.flow_ids else {
            continue;
        };
        let state = switch_state(sources.held, agent, package, failed);
        if !current && matches!(state, SwitchState::Ready | SwitchState::Refused) {
            continue;
        }
        let switch = |host| Switch {
            host,
            request: Override {
                agent: agent.to_owned(),
                package: package.to_owned(),
                clear,
            },
            state,
            pressable: current && matches!(state, SwitchState::Ready | SwitchState::Refused),
        };
        let linked: Vec<usize> = (0..copies.rows.len())
            .filter(|&at| {
                matches!(&copies.rows[at].link, Link::Kind { package: of, by: By::List } if of == package)
            })
            .collect();
        let host = linked.iter().copied().find(|&at| {
            let row = &copies.rows[at];
            if catalog {
                return catalog_copy(row, agent, package);
            }
            // A keeper this app can't read might not be the persona: such
            // a copy can't carry the persona's switch.
            !never_carries(row)
                && row.home != Home::History
                && row.flow.owner.as_deref() == Some(agent)
                && !matches!(row.flow.display.managed_by, Some(Keeper::Unknown))
        });
        if let Some(at) = host {
            let id = copies.rows[at].flow.id.clone();
            copies.rows[at].switch = Some(switch(Host::Copy(id)));
        } else {
            let has_row = if catalog {
                true
            } else if declaration.off {
                in_off.contains(package)
                    || copies
                        .off_declarations
                        .iter()
                        .any(|row| row.declaration.package == package)
            } else {
                copies
                    .returning
                    .iter()
                    .any(|row| row.declaration.package == package)
            };
            if !has_row || (!catalog && !resolved(ids, package, agent, &copies.rows, overview)) {
                continue;
            }
            let host = Host::Declaration(package.to_owned());
            copies.declared.insert(package.to_owned(), switch(host));
        }
        for at in linked {
            if Some(at) != host {
                copies.rows[at].outcome = Some(state);
            }
        }
    }
}

/// The active count, once the overview is read in full; and while the
/// persona list is current and every active copy's kind is known, the
/// count of each kind's copies and, when each is of a kind Available
/// counts or added separately, the split.
fn count(copies: &mut Copies, groups: &FlowGroups, complete: bool, current: bool) {
    if !complete {
        return;
    }
    let mut tallies: BTreeMap<String, Tally> = BTreeMap::new();
    let mut known = current;
    let mut active = 0;
    let available = &groups.available;
    let counted: BTreeSet<&str> = available
        .automatic
        .iter()
        .chain(&available.on_demand)
        .chain(&available.other)
        .map(|kind| kind.row.item.id.as_str())
        .collect();
    let mut split = available.count.map(|kinds| Split {
        from_kinds: 0,
        kinds,
        separate: 0,
    });
    for row in copies.section(Home::Active) {
        active += 1;
        match &row.link {
            Link::Kind { package, .. } => {
                let tally = tallies.entry(package.clone()).or_insert(Tally {
                    active: 0,
                    first: None,
                    reminders: true,
                });
                tally.active += 1;
                tally.first.get_or_insert_with(|| row.flow.id.clone());
                tally.reminders &= row.reminder;
                match &mut split {
                    _ if copies.catalog_copies.contains(package.as_str()) => split = None,
                    Some(split) if counted.contains(package.as_str()) => split.from_kinds += 1,
                    _ => split = None,
                }
            }
            Link::Separate => {
                if let Some(split) = &mut split {
                    split.separate += 1;
                }
            }
            Link::Unknown | Link::Conflict => known = false,
        }
    }
    copies.count = Some(active);
    if known {
        copies.tallies = Some(tallies);
        copies.split = split;
    }
}

#[cfg(test)]
mod catalog_tests;
#[cfg(test)]
mod switch_tests;
#[cfg(test)]
mod tests;
