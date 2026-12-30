//! The rail's rows for a window's [`RailList`]: workspace and project
//! headings, the Alfonsos in order, how each stands to the Alfonso it
//! reports to, and which Alfonsos the rail's keys reach.
//!
//! Workspaces come in name order, then by id, and the Alfonsos with no
//! workspace last. Most asks sorts heads by their own badges, highest
//! first, then by name and id. It sorts each head's reports the same way
//! under that head. Name is a flat list. Project groups by project name
//! and id, with no project last, and nests reports in name order within
//! each project. No state, activity, time, fleet
//! order or hash order decides a place, so a row moves only when a badge,
//! a name or a placement changes.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use crate::model::{Agent, Model};

use super::{NO_WORKSPACE, RailList, Sort, least_name, placement};

#[cfg(test)]
mod tests;

/// How many levels reports nest under the Alfonsos they report to. A report
/// one level deeper starts again at the rail's left edge, still right after
/// its supervisor, and names its supervisor instead, so the rail's names
/// keep their room.
pub const DEEPEST: usize = 2;

/// How a row of the rail stands to the Alfonso it reports to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Nest<'a> {
    /// One entry for each level the row is indented under the Alfonsos it
    /// reports to, outermost first: whether the line drawn at that level runs
    /// on below this row, to a later report of the same supervisor. Empty for
    /// a row at the top level.
    pub lines: Vec<bool>,
    /// The name of the Alfonso it reports to, when the app can name it (see
    /// [`Model::supervisor_name`]).
    pub reports_to: Option<&'a str>,
}

impl<'a> Nest<'a> {
    pub fn depth(&self) -> usize {
        self.lines.len()
    }

    /// The name of the Alfonso it reports to, for a row that isn't drawn
    /// under it and so names it instead.
    pub fn elsewhere(&self) -> Option<&'a str> {
        self.reports_to.filter(|_| self.lines.is_empty())
    }
}

/// One row of the rail's list.
#[derive(Clone, Debug, PartialEq)]
pub enum Row<'a> {
    Heading(Heading),
    /// A little room after a project's Alfonsos.
    Gap,
    Alfonso(&'a Agent, Nest<'a>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heading {
    Workspace(String),
    Project(String),
    /// Alfonsos the view shows that the rail's filter leaves out.
    Outside,
}

/// The rail of one window, laid out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rail<'a> {
    /// What the rail draws, top to bottom.
    pub rows: Vec<Row<'a>>,
    /// Active Fonsos left out by the filter, not counting those still drawn
    /// under "Also in this view".
    pub hidden: usize,
    /// Hidden Fonsos whose rows would have a waiting badge, counted once each.
    pub hidden_waiting: usize,
    /// The Alfonsos the rail's keys reach, in the order drawn, each with how
    /// it stands to the Alfonso it reports to: next and previous step through
    /// them, and the number keys pick from them. Alfonsos the filter leaves
    /// out, archived ones and those under "Also in this view" are not here.
    /// Empty when nothing the filter chose matches anyone.
    pub stops: Vec<(&'a Agent, Nest<'a>)>,
}

impl<'a> Rail<'a> {
    fn add(&mut self, agent: &'a Agent, nest: Nest<'a>) {
        self.stops.push((agent, nest.clone()));
        self.rows.push(Row::Alfonso(agent, nest));
    }

    fn add_tree(&mut self, fleet: &Fleet<'a>, listed: &[Entry<'a>], members: &[usize]) {
        for (member, lines) in nested(listed, members) {
            let agent = listed[member].agent;
            let reports_to = fleet.reports_to(agent);
            self.add(agent, Nest { lines, reports_to });
        }
    }
}

/// The Alfonsos the rail's keys reach for `list`, in the order drawn.
pub fn order<'a>(model: &'a Model, list: &RailList) -> Vec<&'a Agent> {
    lay_out(model, list, &[])
        .stops
        .into_iter()
        .map(|(agent, _)| agent)
        .collect()
}

/// The rail's rows and stops for `list`, when the window's view shows the
/// Alfonsos `shown`. Shown Alfonsos the filter leaves out are listed apart,
/// under their own heading, after everything else.
pub fn lay_out<'a>(model: &'a Model, list: &RailList, shown: &[&str]) -> Rail<'a> {
    let fleet = Fleet::new(model);
    let mut rail = Rail::default();
    let listed: Vec<Entry> = model
        .agents
        .iter()
        .filter(|agent| active(agent))
        .filter_map(|agent| {
            if list.admits(agent) {
                Some(fleet.entry(agent))
            } else {
                rail.hidden += 1;
                rail.hidden_waiting += usize::from(fleet.badge(agent) > 0);
                None
            }
        })
        .collect();
    let blocks = groups(&listed, 0..listed.len(), Entry::workspace);
    // Named workspaces take headings even when only one is listed; the
    // Alfonsos with no workspace take one only beside a named workspace.
    let headed = blocks.iter().any(|block| block.id.is_some());
    // Whether the rows just listed are a project's, which a gap closes.
    let mut open = false;
    for block in &blocks {
        if headed {
            if std::mem::take(&mut open) {
                rail.rows.push(Row::Gap);
            }
            let name = block.id.map_or(NO_WORKSPACE, |_| block.shown());
            rail.rows
                .push(Row::Heading(Heading::Workspace(name.to_string())));
        }
        let mut members = block.members.clone();
        members.sort_by(|a, b| listed[*a].key(list.sort).cmp(&listed[*b].key(list.sort)));
        if list.sort == Sort::Asks {
            rail.add_tree(&fleet, &listed, &members);
            continue;
        }
        if list.sort == Sort::Name {
            for member in members {
                let agent = listed[member].agent;
                let reports_to = fleet.reports_to(agent);
                rail.add(
                    agent,
                    Nest {
                        lines: Vec::new(),
                        reports_to,
                    },
                );
            }
            continue;
        }
        for group in groups(&listed, members, Entry::project) {
            if std::mem::take(&mut open) {
                rail.rows.push(Row::Gap);
            }
            if group.id.is_some() {
                // A project named like its workspace would repeat the heading
                // above it; the gap after its Alfonsos still sets them apart.
                let repeats = headed
                    && block.id.is_some()
                    && block.shown().eq_ignore_ascii_case(group.shown());
                if !repeats {
                    rail.rows
                        .push(Row::Heading(Heading::Project(group.shown().to_string())));
                }
                open = true;
            }
            rail.add_tree(&fleet, &listed, &group.members);
        }
    }
    let outside = outside(&fleet, &rail, list.sort, shown);
    rail.hidden -= outside.len();
    if !outside.is_empty() {
        if open {
            rail.rows.push(Row::Gap);
        }
        rail.rows.push(Row::Heading(Heading::Outside));
        // Outside the filter, a report never sits under another: each names
        // the Alfonso it reports to.
        for entry in outside {
            rail.hidden_waiting -= usize::from(entry.badge > 0);
            let reports_to = fleet.reports_to(entry.agent);
            rail.rows.push(Row::Alfonso(
                entry.agent,
                Nest {
                    lines: Vec::new(),
                    reports_to,
                },
            ));
        }
    }
    rail
}

pub struct HiddenSummary {
    pub visible: String,
    pub spoken: String,
}

/// Words below the last Fonso. The visible line leaves room for Show all;
/// the spoken line still explains what the filter left out.
pub fn hidden_words(list: &RailList, hidden: usize, waiting: usize) -> Option<HiddenSummary> {
    if list.is_all() || hidden == 0 {
        return None;
    }
    let whole = list.choices.iter().all(super::Choice::is_whole);
    let words = if whole {
        if hidden == 1 {
            "1 more in another workspace".to_owned()
        } else {
            format!("{hidden} more in other workspaces")
        }
    } else {
        format!("{hidden} more hidden by the filter")
    };
    let ending = match waiting {
        0 => {
            return Some(HiddenSummary {
                visible: format!(
                    "{hidden} more {}",
                    if whole { "elsewhere" } else { "hidden" }
                ),
                spoken: words,
            });
        }
        1 => "1 waits for you".to_owned(),
        n => format!("{n} wait for you"),
    };
    Some(HiddenSummary {
        visible: format!("{hidden} more, {ending}"),
        spoken: format!("{words}, {ending}"),
    })
}

/// The Alfonsos of `shown` that are still at work but not listed above, each
/// once, flat in the order of the window's sort: by badge then name for Most
/// asks, by name otherwise.
fn outside<'a>(fleet: &Fleet<'a>, rail: &Rail<'a>, sort: Sort, shown: &[&str]) -> Vec<Entry<'a>> {
    let listed: HashSet<&str> = rail.stops.iter().map(|(a, _)| a.id.as_str()).collect();
    let mut seen = HashSet::new();
    let mut outside: Vec<Entry> = shown
        .iter()
        .filter_map(|id| fleet.by_id.get(*id).copied())
        .filter(|agent| {
            active(agent) && !listed.contains(agent.id.as_str()) && seen.insert(agent.id.as_str())
        })
        .map(|agent| fleet.entry(agent))
        .collect();
    outside.sort_by(|a, b| a.key(sort).cmp(&b.key(sort)));
    outside
}

/// Whether `agent` is still at work: an archived Alfonso is not listed.
fn active(agent: &Agent) -> bool {
    !agent
        .place
        .as_ref()
        .is_some_and(|place| place.is_archived())
}

/// The fleet looked up by id once, with every badge counted in one pass, so
/// that no row reads the whole fleet again to find its supervisor.
struct Fleet<'a> {
    /// The first Alfonso of each id, as [`Model::agent`] finds it.
    by_id: HashMap<&'a str, &'a Agent>,
    /// The badge each Alfonso's row shows ([`Model::need_counts`]).
    counts: HashMap<&'a str, usize>,
}

impl<'a> Fleet<'a> {
    fn new(model: &'a Model) -> Self {
        let mut by_id = HashMap::with_capacity(model.agents.len());
        for agent in &model.agents {
            by_id.entry(agent.id.as_str()).or_insert(agent);
        }
        Self {
            by_id,
            counts: model.need_counts(),
        }
    }

    fn badge(&self, agent: &Agent) -> usize {
        self.counts.get(agent.id.as_str()).copied().unwrap_or(0)
    }

    fn entry(&self, agent: &'a Agent) -> Entry<'a> {
        let (workspace, project) = placement(agent);
        Entry {
            agent,
            workspace,
            project,
            badge: self.badge(agent),
            name: agent.name.to_lowercase(),
        }
    }

    /// The name of the Alfonso `agent` reports to, the same as
    /// [`Model::supervisor_name`] gives, found through the lookup.
    fn reports_to(&self, agent: &'a Agent) -> Option<&'a str> {
        let id = agent.supervisor()?;
        let name = match self.by_id.get(id) {
            Some(supervisor) => supervisor.name.as_str(),
            None => agent
                .reporting
                .reports_to
                .as_ref()
                .filter(|link| link.agent_id == id)?
                .name
                .as_str(),
        };
        (!name.trim().is_empty()).then_some(name)
    }
}

/// One Alfonso the rail lists, with what orders it worked out once rather
/// than on every comparison.
struct Entry<'a> {
    agent: &'a Agent,
    workspace: Option<&'a str>,
    project: Option<&'a str>,
    /// The badge its row shows: the asks and approvals waiting on the person.
    badge: usize,
    /// Its name in lowercase, the app's order of names.
    name: String,
}

impl<'a> Entry<'a> {
    /// Its place in a flat list ordered by `sort`. The id settles equal
    /// names, so no two Alfonsos are ever left to their order in the fleet.
    fn key(&self, sort: Sort) -> (Reverse<usize>, &str, &str) {
        let badge = if sort == Sort::Asks { self.badge } else { 0 };
        (Reverse(badge), self.name.as_str(), self.agent.id.as_str())
    }

    /// Its workspace's id and the name its row gives it.
    fn workspace(&self) -> Option<(&'a str, &'a str)> {
        let agent = self.agent;
        let name = agent.workspace.as_ref().map_or("", |w| w.name.as_str());
        self.workspace.map(|id| (id, name))
    }

    /// Its project's id and the name its row gives it.
    fn project(&self) -> Option<(&'a str, &'a str)> {
        let agent = self.agent;
        self.project.map(|id| (id, agent.project.as_str()))
    }
}

/// The Alfonsos of one workspace or one project, or those with none.
struct Group<'a> {
    id: Option<&'a str>,
    /// The lowercase name it sorts by and the name its heading shows.
    name: Option<(String, &'a str)>,
    /// Places in the rail's list, in the order they were given.
    members: Vec<usize>,
}

impl<'a> Group<'a> {
    fn shown(&self) -> &'a str {
        self.name.as_ref().map_or("", |(_, shown)| shown)
    }

    /// Named groups by name, then by id; the one with none last.
    fn order(&self) -> (bool, &str, Option<&str>) {
        let lower = self.name.as_ref().map_or("", |(lower, _)| lower.as_str());
        (self.id.is_none(), lower, self.id)
    }
}

/// `members` of `listed` grouped by the id `of` gives each, with the name
/// its rows give it, in [`Group::order`]. Each group keeps its members in
/// the order given.
fn groups<'a>(
    listed: &[Entry<'a>],
    members: impl IntoIterator<Item = usize>,
    of: impl Fn(&Entry<'a>) -> Option<(&'a str, &'a str)>,
) -> Vec<Group<'a>> {
    let mut groups: Vec<Group> = Vec::new();
    let mut at: HashMap<Option<&str>, usize> = HashMap::new();
    for member in members {
        let named = of(&listed[member]);
        let id = named.map(|(id, _)| id);
        let group = *at.entry(id).or_insert_with(|| {
            groups.push(Group {
                id,
                name: None,
                members: Vec::new(),
            });
            groups.len() - 1
        });
        if let Some((_, name)) = named {
            least_name(&mut groups[group].name, name);
        }
        groups[group].members.push(member);
    }
    groups.sort_by(|a, b| a.order().cmp(&b.order()));
    groups
}

/// Nest the sorted members of a workspace (Most asks) or project (Project).
/// Roots and siblings each retain their incoming order: a report's badge
/// never changes its head's rank. Loops and missing supervisors leave rows
/// at the top level. Beyond [`DEEPEST`] only the indentation resets.
fn nested(listed: &[Entry], members: &[usize]) -> Vec<(usize, Vec<bool>)> {
    let mut at: HashMap<&str, usize> = HashMap::with_capacity(members.len());
    for (place, member) in members.iter().enumerate() {
        at.entry(listed[*member].agent.id.as_str()).or_insert(place);
    }
    let mut above: Vec<Option<usize>> = members
        .iter()
        .map(|member| {
            let supervisor = listed[*member].agent.supervisor()?;
            at.get(supervisor).copied()
        })
        .collect();
    for place in looped(&above) {
        above[place] = None;
    }
    let mut reports: Vec<Vec<usize>> = vec![Vec::new(); members.len()];
    for (place, supervisor) in above.iter().enumerate() {
        if let Some(supervisor) = supervisor {
            reports[*supervisor].push(place);
        }
    }
    let mut placed = Vec::with_capacity(members.len());
    let mut next: Vec<(usize, Vec<bool>)> = Vec::new();
    for top in (0..members.len()).filter(|place| above[*place].is_none()) {
        // Depth first, so each report comes right after its supervisor, or
        // after the last report of the supervisor's report just before it.
        next.push((top, Vec::new()));
        while let Some((place, lines)) = next.pop() {
            let under = &reports[place];
            for (i, report) in under.iter().enumerate().rev() {
                let below = if lines.len() < DEEPEST {
                    let mut below = lines.clone();
                    below.push(i + 1 < under.len());
                    below
                } else {
                    Vec::new()
                };
                next.push((*report, below));
            }
            placed.push((members[place], lines));
        }
    }
    placed
}

/// The places in `above` that stand in a loop of reports, which Prefrontal
/// refuses but a fleet read in the middle of a change can still show.
/// Following each supervisor link once, so a long chain costs no more than
/// its length.
fn looped(above: &[Option<usize>]) -> Vec<usize> {
    // Not reached yet, on the chain being followed now, or done with.
    #[derive(Clone, Copy, PartialEq)]
    enum Seen {
        No,
        Following,
        Done,
    }
    let mut seen = vec![Seen::No; above.len()];
    let mut looped = Vec::new();
    for start in 0..above.len() {
        let mut chain = Vec::new();
        let mut at = Some(start);
        while let Some(here) = at.filter(|here| seen[*here] == Seen::No) {
            seen[here] = Seen::Following;
            chain.push(here);
            at = above[here];
        }
        // Reaching a place on the chain being followed closes a loop there.
        if let Some(here) = at.filter(|here| seen[*here] == Seen::Following)
            && let Some(from) = chain.iter().position(|place| *place == here)
        {
            looped.extend_from_slice(&chain[from..]);
        }
        for place in chain {
            seen[place] = Seen::Done;
        }
    }
    looped
}
