use crate::clock::Zone;
use crate::dnd::Refused;
use crate::model::Agent;
use crate::views::{Node, Page, PageInfo, Pages, WindowChoices};

use super::{RailAction, Row, rail_group_label, rail_with_words};

/// A group edit bound when the menu opens, not recomputed on selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RailGroup {
    pub page: String,
    pub action: RailGroupAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailGroupAction {
    Add,
    Remove(u64),
}

impl RailGroup {
    /// Validates the original target after other windows may have edited it.
    /// A valid Add still needs the ordinary group-limit check before editing.
    pub fn target<'a>(&self, pages: &'a Pages) -> Option<&'a Page> {
        let page = pages.get(&self.page)?;
        let valid = match self.action {
            RailGroupAction::Add => !page.root.group_defaults().is_empty(),
            RailGroupAction::Remove(id) => {
                page.root.group_defaults().len() > 1
                    && matches!(page.root.find(id), Some(Node::Group { .. }))
            }
        };
        valid.then_some(page)
    }
}

/// Chooses the shown page if it has a group, or the first tab page that does.
/// Remove targets the first group that shows the named agent in the invoking window.
pub fn resolve_rail_group(
    pages: &Pages,
    shown: &str,
    choices: &WindowChoices,
    agent: &str,
    pick_visible: impl Fn(&str) -> bool,
) -> Option<RailGroup> {
    let has_group = |page: &&Page| !page.root.group_defaults().is_empty();
    let page = pages.get(shown).filter(has_group).or_else(|| {
        pages
            .views()
            .iter()
            .filter(|page| page.is_page())
            .find(has_group)
    })?;
    let picks = choices.get(&page.id);
    let action = page
        .root
        .group_defaults()
        .into_iter()
        .find(|(id, default)| {
            picks.map_or(*default, |choices| {
                choices.effective_agent(*id, default, &pick_visible)
            }) == agent
        })
        .map_or(RailGroupAction::Add, |(id, _)| RailGroupAction::Remove(id));
    Some(RailGroup {
        page: page.id.clone(),
        action,
    })
}

/// Entry in a rail menu that can open another window and bind a group edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowRailAction {
    Agent(RailAction),
    OpenInNewWindow,
    Group(RailGroup),
}

impl WindowRailAction {
    pub fn label(&self, name: &str) -> String {
        match self {
            Self::Agent(action) => action.label(name, false),
            Self::OpenInNewWindow => "Open in a new window".into(),
            Self::Group(group) => {
                rail_group_label(name, matches!(group.action, RailGroupAction::Remove(_)))
            }
        }
    }
}

/// A rail menu's rows in one window: those of [`rail`], with the window's own
/// group row. Passing no binding omits that row because no tab page has a
/// group to edit. "Open in a new window" follows Show where `opens_windows`
/// says the app can open one.
pub fn window_rail(
    agent: &Agent,
    group: Option<RailGroup>,
    can_open_stop: bool,
    opens_windows: bool,
    now_ms: i64,
    zone: Zone,
    (refusals, words): (
        impl IntoIterator<Item = Refused>,
        impl Fn(&Refused) -> String,
    ),
) -> Vec<Row<WindowRailAction>> {
    let mut group = group;
    let mut rows = Vec::new();
    for row in rail_with_words(agent, can_open_stop, now_ms, zone, refusals, words) {
        match row {
            Row::Command(RailAction::Show) => {
                rows.push(Row::Command(WindowRailAction::Agent(RailAction::Show)));
                if opens_windows {
                    rows.push(Row::Command(WindowRailAction::OpenInNewWindow));
                }
            }
            Row::Command(RailAction::ToggleGroup) => rows.extend(
                group
                    .take()
                    .map(|group| Row::Command(WindowRailAction::Group(group))),
            ),
            Row::Command(action) => rows.push(Row::Command(WindowRailAction::Agent(action))),
            Row::CommandWithEnd(action, end) => {
                rows.push(Row::CommandWithEnd(WindowRailAction::Agent(action), end))
            }
            Row::Text(text) => rows.push(Row::Text(text)),
            Row::Separator => rows.push(Row::Separator),
        }
    }
    rows
}

#[cfg(test)]
mod tests;
