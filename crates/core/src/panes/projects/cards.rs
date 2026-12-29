//! The place's projects as cards under their workspaces' headings, with the
//! picked project in full beside them: what each card says, which projects
//! a search finds, and where the arrow keys move the pick.

use std::collections::HashSet;

use cortexkit_agent_identity::FleetAgentIdentity;

use super::{GroupRows, Pick, ProjectRow, folders, groups_by, tree, visible_rows};
use crate::{
    panes::folder::shown_path,
    references,
    wire::{
        fleet::Fleet,
        projects::{Listing, Project},
    },
};

/// The width of the picked project's side beside the cards.
pub const SIDE_WIDTH: f32 = 460.;
/// The narrowest a card may be: a row too narrow for one more card at this
/// width holds one card fewer.
pub const CARD_MIN_WIDTH: f32 = 240.;
pub const CARD_HEIGHT: f32 = 84.;
/// The space between two cards, across a row and down to the next.
pub const CARD_GAP: f32 = 12.;
/// The space around the place's cards and side.
pub const PAD: f32 = 24.;
/// The space between the cards and the side.
pub const SIDE_GAP: f32 = 20.;

/// Whether a pane `width` points wide is too narrow for one column of cards
/// beside the side. It then shows the cards alone, and the picked project
/// alone once it is opened.
pub fn narrow(width: f32) -> bool {
    width < PAD * 2. + CARD_MIN_WIDTH + SIDE_GAP + SIDE_WIDTH
}

/// The width the cards have in a pane `width` points wide.
pub fn cards_width(width: f32, narrow: bool) -> f32 {
    let side = if narrow { 0. } else { SIDE_WIDTH + SIDE_GAP };
    (width - PAD * 2. - side).max(0.)
}

/// How many cards stand in a row `width` points wide: as many as keep each
/// at least [`CARD_MIN_WIDTH`] wide, and always one.
pub fn columns(width: f32) -> usize {
    (((width + CARD_GAP) / (CARD_MIN_WIDTH + CARD_GAP)).floor() as usize).max(1)
}

/// What the fleet says about one project, which its card shows and its
/// search matches.
pub struct About<'a> {
    /// The project's Alfonsos, its head first and then its hires; `None`
    /// while the fleet hasn't been read, when nobody can say.
    pub alfonsos: Option<Vec<&'a FleetAgentIdentity>>,
    /// The project's repository on GitHub, as `owner/name`, when the fleet
    /// row of one of its Alfonsos names it.
    pub repository: Option<String>,
}

/// What the fleet says about `project`. `fact` gives what an Alfonso's
/// fleet row says about its project, by the Alfonso's id.
pub fn about<'a, 'b>(
    fleet: &'a Fleet,
    project: &Project,
    fact: impl Fn(&str) -> Option<&'b references::Project>,
) -> About<'a> {
    let alfonsos = tree(fleet, project)
        .map(|tree| tree.head.into_iter().chain(tree.hired).collect::<Vec<_>>());
    let repository = project.id().and_then(|id| {
        repository(
            id,
            alfonsos
                .iter()
                .flatten()
                .map(|alfonso| fact(&alfonso.agent_id)),
        )
    });
    About {
        alfonsos,
        repository,
    }
}

/// The repository of project `id`, as `owner/name`, from what its
/// Alfonsos' fleet rows say about the project: the first that names a
/// repository on GitHub. The app never works one out from a folder or a
/// remote of its own, so a project whose rows name none has none.
pub fn repository<'a>(
    id: &str,
    facts: impl IntoIterator<Item = Option<&'a references::Project>>,
) -> Option<String> {
    facts
        .into_iter()
        .flatten()
        .filter(|fact| fact.id == id)
        .filter_map(|fact| fact.repository.as_ref())
        .find(|repository| repository.host.eq_ignore_ascii_case("github.com"))
        .map(|repository| format!("{}/{}", repository.owner, repository.name))
}

/// Whether two names, each `owner/name`, are the same repository on GitHub,
/// which tells no upper from lower case. An address can end in `.git`, which
/// is no part of the name.
pub fn same_repository(one: &str, other: &str) -> bool {
    fn bare(name: &str) -> String {
        let name = name.to_ascii_lowercase();
        name.strip_suffix(".git").unwrap_or(&name).to_owned()
    }
    bare(one) == bare(other)
}

/// The line under a card's name: where the project's work lives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// Its repository on GitHub, as `owner/name`.
    Repository(String),
    /// Its first folder, with the home folder written `~`.
    Folder(String),
}

/// The line under `project`'s name: its repository when the fleet names
/// one, otherwise its first folder; nothing for a project with no folder.
pub fn place(project: &Project, repository: Option<String>, home: Option<&str>) -> Option<Place> {
    repository.map(Place::Repository).or_else(|| {
        folders(project)
            .first()
            .map(|folder| Place::Folder(shown_path(folder.path, home)))
    })
}

/// The Alfonso a card leads with, and how many more work in the project.
pub struct Lead<'a> {
    pub alfonso: &'a FleetAgentIdentity,
    pub more: usize,
}

/// The Alfonso a card leads with: the project's head when it has one,
/// otherwise its first hire.
pub fn lead<'a>(alfonsos: &[&'a FleetAgentIdentity]) -> Option<Lead<'a>> {
    let (&alfonso, rest) = alfonsos.split_first()?;
    Some(Lead {
        alfonso,
        more: rest.len(),
    })
}

/// The card's last line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who<'a> {
    MissingFolder(&'static str),
    /// Some of its folders wait for the person's approval, so no Alfonso
    /// can start there yet: this comes before who works in it.
    Waiting(usize),
    /// No Alfonso works in it, so the card offers to hire one.
    Nobody,
    /// The Alfonso it leads with, and how many more there are.
    Named {
        name: &'a str,
        more: usize,
    },
}

/// The card's last line for `row`; `None` while the fleet hasn't been read,
/// as nobody can say who works there.
pub fn who<'a>(
    row: ProjectRow<'_>,
    alfonsos: Option<&[&'a FleetAgentIdentity]>,
) -> Option<Who<'a>> {
    if let Some(words) = super::missing_folder_summary(row.project) {
        return Some(Who::MissingFolder(words));
    }
    let waiting = row.unapproved();
    if waiting != 0 {
        return Some(Who::Waiting(waiting));
    }
    let alfonsos = alfonsos?;
    Some(lead(alfonsos).map_or(Who::Nobody, |lead| Who::Named {
        name: &lead.alfonso.display_name,
        more: lead.more,
    }))
}

impl Who<'_> {
    /// The words of the line, but for the Alfonso's name, which the card
    /// writes in a stronger ink than the count after it.
    pub fn words(&self) -> Option<String> {
        match self {
            Who::MissingFolder(words) => Some((*words).into()),
            Who::Waiting(1) => Some("A folder waits for your approval".into()),
            Who::Waiting(n) => Some(format!("{n} folders wait for your approval")),
            Who::Nobody => Some("No Fonso".into()),
            Who::Named { more: 0, .. } => None,
            Who::Named { more, .. } => Some(format!("and {more} more")),
        }
    }
}

/// The count at a card's top right, for a project in more than one folder.
pub fn folder_count(project: &Project) -> Option<String> {
    let count = folders(project).len();
    (count > 1).then(|| format!("{count} folders"))
}

/// Whether `project`, with what the fleet says about it, matches `query`,
/// already lowercased: its name, one of its folders, its repository or the
/// name of one of its Alfonsos holds the query.
pub fn matches(query: &str, project: &Project, about: &About<'_>) -> bool {
    let holds = |text: &str| text.to_lowercase().contains(query);
    query.is_empty()
        || holds(&project.name)
        || folders(project).iter().any(|folder| holds(folder.path))
        || about.repository.as_deref().is_some_and(holds)
        || about
            .alfonsos
            .iter()
            .flatten()
            .any(|alfonso| holds(&alfonso.display_name))
}

/// The workspaces and the projects in them that `query` finds, searched in
/// every workspace at once; a workspace with no match is left out. With no
/// query, every workspace and project.
pub fn search<'a, 'b>(
    list: &'a Listing,
    query: &str,
    fleet: &Fleet,
    fact: impl Fn(&str) -> Option<&'b references::Project>,
) -> Vec<GroupRows<'a>> {
    let query = query.to_lowercase();
    groups_by(list, !query.is_empty(), |project| {
        matches(&query, project, &about(fleet, project, &fact))
    })
}

/// One line of the place: a workspace's heading, or a row of its cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// The heading of `groups[group]`.
    Heading { group: usize },
    /// The cards of `groups[group].projects[from..to]`.
    Cards {
        group: usize,
        from: usize,
        to: usize,
    },
}

/// The place's lines from top to bottom: each workspace's heading, then
/// its cards `columns` to a row unless it is closed. A search shows the
/// cards of every workspace it finds them in, closed or not.
pub fn lines(
    groups: &[GroupRows<'_>],
    closed: &HashSet<Pick>,
    searching: bool,
    columns: usize,
) -> Vec<Line> {
    let columns = columns.max(1);
    let mut lines = Vec::new();
    for (group, rows) in groups.iter().enumerate() {
        lines.push(Line::Heading { group });
        if searching || !closed.contains(&rows.group.key()) {
            let count = rows.projects.len();
            lines.extend((0..count).step_by(columns).map(|from| Line::Cards {
                group,
                from,
                to: (from + columns).min(count),
            }));
        }
    }
    lines
}

/// The picks on `line`, left to right.
pub fn picks(groups: &[GroupRows<'_>], line: Line) -> Vec<Pick> {
    match line {
        Line::Heading { group } => vec![groups[group].group.key()],
        Line::Cards { group, from, to } => groups[group].projects[from..to]
            .iter()
            .map(|row| row.key())
            .collect(),
    }
}

/// Whether `pick` is a workspace's heading rather than a project's card.
pub fn heading(pick: &Pick) -> bool {
    matches!(
        pick,
        Pick::Workspace(_) | Pick::WorkspaceWithoutId(_) | Pick::Unplaced
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Up,
    Down,
    Left,
    Right,
}

/// What an arrow key does in the place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The pick moves here.
    To(Pick),
    /// The picked workspace opens (`true`) or closes.
    Fold(bool),
    /// Nothing: the pick is at the edge the key points past.
    Stay,
}

/// Where `arrow` moves the pick from `current` through `lines` of
/// `groups`, laid out `columns` to a row.
///
/// Up and down move by line and keep the card's column, or take the last
/// card of a shorter row; a heading between two workspaces is a line of its
/// own, so they stop on it. On a card, left and right step through the
/// cards and headings in reading order, past a row's end. On a heading
/// they close and open its workspace, as they always have. With nothing
/// picked, down and right pick the first line's first, up and left the
/// last line's last.
pub fn step(
    groups: &[GroupRows<'_>],
    lines: &[Line],
    closed: &HashSet<Pick>,
    searching: bool,
    current: Option<&Pick>,
    arrow: Arrow,
) -> Step {
    let found = current.and_then(|current| {
        lines.iter().enumerate().find_map(|(at, &line)| {
            picks(groups, line)
                .iter()
                .position(|pick| pick == current)
                .map(|column| (at, column))
        })
    });
    let Some((at, column)) = found else {
        let edge = match arrow {
            Arrow::Down | Arrow::Right => lines
                .first()
                .and_then(|&line| picks(groups, line).into_iter().next()),
            Arrow::Up | Arrow::Left => lines
                .last()
                .and_then(|&line| picks(groups, line).into_iter().last()),
        };
        return edge.map_or(Step::Stay, Step::To);
    };
    let on_heading = matches!(lines[at], Line::Heading { .. });
    match arrow {
        Arrow::Left | Arrow::Right if on_heading => Step::Fold(arrow == Arrow::Right),
        Arrow::Left | Arrow::Right => {
            let stops = visible_rows(groups, closed, searching);
            let current = current.expect("a found pick is current");
            match super::step(&stops, Some(current), arrow == Arrow::Right) {
                Some(next) if next != current => Step::To(next.clone()),
                _ => Step::Stay,
            }
        }
        Arrow::Up | Arrow::Down => {
            let next = if arrow == Arrow::Down {
                at.checked_add(1).filter(|&next| next < lines.len())
            } else {
                at.checked_sub(1)
            };
            let Some(next) = next else {
                return Step::Stay;
            };
            let row = picks(groups, lines[next]);
            // From a heading the pick lands on a row's first card.
            let column = if on_heading { 0 } else { column };
            row.get(column.min(row.len().saturating_sub(1)))
                .cloned()
                .map_or(Step::Stay, Step::To)
        }
    }
}

#[cfg(test)]
mod tests;
