//! Where a window is in Settings, as its Back and Forward keep it, and the
//! trail of parents over a setting's own page.
//!
//! A step in Settings is another page, another scope, a map entry opened or
//! closed on a setting's own page, or a search begun or ended. Typing more
//! of a search replaces the search the window holds rather than adding a
//! step per character. The row the window is at moves with the person and
//! comes back with the place, but moving it is no step; neither is an
//! edit, a pointer passing over a row, how far pages go or a redraw. On AI
//! Model Routing's own page another tab, and a task opened or closed, are
//! steps too.
//! Going back or forward only shows a place again: it never makes an edit,
//! opens a menu or a dialog, or repeats anything the person confirmed.

use crate::panes::settings::depth::Depth;
use crate::panes::settings::editing::personal;
use crate::panes::settings::routing_page::words;
use crate::panes::settings::{
    Page, about, depth, editing, form_sections, label_of, project_rows, rows,
};
use crate::wire::settings::{FieldKind, Level, Schema};

/// The row a window is at, by the module and the setting's pointer: the
/// row picked by the keyboard, or the setting whose control the person
/// last used to go deeper. A pointer, never a position among rows, so the
/// same setting comes back after the rows above it change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anchor {
    /// The module whose setting it is.
    pub module: String,
    /// The setting's pointer, escaped as a JSON pointer.
    pub path: String,
}

/// One of the tabs of AI Model Routing's own page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    /// Who does which task. The page opens here.
    #[default]
    Tasks,
    /// Which models a task may use.
    Models,
    /// The plans and their sign-ins.
    Plans,
    /// Who would get one job.
    Simulation,
    /// The module's whole list of settings, which has a draft of its own.
    Advanced,
}

impl Tab {
    /// Every tab, in the order they stand.
    pub const ALL: [Self; 5] = [
        Self::Tasks,
        Self::Models,
        Self::Plans,
        Self::Simulation,
        Self::Advanced,
    ];

    /// The words on the tab.
    pub fn title(self) -> &'static str {
        match self {
            Self::Tasks => words::TASKS_TAB,
            Self::Models => words::MODELS_TAB,
            Self::Plans => words::PLANS_TAB,
            Self::Simulation => words::SIMULATION_TAB,
            Self::Advanced => words::ADVANCED_TAB,
        }
    }

    /// The tab an arrow key goes to, round from one end to the other, or
    /// the first or the last one.
    pub fn moved(self, by: TabMove) -> Self {
        let last = Self::ALL.len() - 1;
        let at = Self::ALL.iter().position(|tab| *tab == self).unwrap_or(0);
        Self::ALL[match by {
            TabMove::Previous => at.checked_sub(1).unwrap_or(last),
            TabMove::Next => (at + 1) % Self::ALL.len(),
            TabMove::First => 0,
            TabMove::Last => last,
        }]
    }
}

/// Where a key on the row of tabs goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabMove {
    Previous,
    Next,
    First,
    Last,
}

/// Where a window is on AI Model Routing's own page. It is kept also while
/// routing doesn't serve the page, or only a workspace's or a project's
/// settings show, where the page has no tabs: the window is there again
/// once they stand.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoutingPlace {
    pub tab: Tab,
    /// The id of the task whose own page is open on the Tasks tab. A task
    /// that has gone shows every task instead.
    pub task: Option<String>,
}

impl RoutingPlace {
    /// `tab`, with no task open.
    pub fn on(tab: Tab) -> Self {
        Self { tab, task: None }
    }

    /// The page of the task with this id, which opens on the Tasks tab.
    pub fn task(id: impl Into<String>) -> Self {
        Self {
            tab: Tab::Tasks,
            task: Some(id.into()),
        }
    }
}

/// Where one window is in Settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The page shown, or the page under the search while one shows.
    pub page: Page,
    /// The scope the page reads and changes: Everywhere, a workspace or a
    /// project.
    pub level: Level,
    /// The words searched for, while the search box holds any.
    pub search: Option<String>,
    /// The map entries open on a setting's own page, by pointer, in order.
    pub open: Vec<String>,
    /// The row the window is at, put back with the place.
    pub anchor: Option<Anchor>,
    /// The search destination to show even at a simpler level. The row
    /// with the keyboard can move without hiding that destination.
    pub reveal: Option<Anchor>,
    /// The tab and the open task of AI Model Routing's own page. On every
    /// other page it is where that page opens.
    pub routing: RoutingPlace,
}

impl Place {
    /// Whether moving from `self` to `other` is a step.
    pub fn stepped_to(&self, other: &Place) -> bool {
        self.page != other.page
            || self.level != other.level
            || self.open != other.open
            || self.routing != other.routing
            || self.search.is_some() != other.search.is_some()
    }

    /// Whether `other` differs from `self` only by the search having ended:
    /// the same page, scope and open entries with the search box emptied,
    /// and no match gone to. Going to one of the search's matches on the
    /// page it began on leaves the window at that match: a step of its own.
    pub fn search_ended(&self, other: &Place) -> bool {
        self.search.is_some()
            && other.search.is_none()
            && other.anchor.is_none()
            && self.page == other.page
            && self.level == other.level
            && self.open == other.open
            && self.routing == other.routing
    }
}

/// One parent in the trail over a setting's own page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crumb {
    /// What the link says: the module's title, a setting's label or a map
    /// entry's name.
    pub title: String,
    /// The page the link opens.
    pub page: Page,
    /// The map entry the link opens on that page, by pointer, when the
    /// parent is one entry of a map rather than a page of its own.
    pub entry: Option<String>,
}

/// The pointer of a module's one setting, when it has no other and that
/// setting's values have a page of their own. That page stands for the whole
/// module: it carries the module's name and has no parent, since the page
/// above it could hold nothing but the one row that leads to it.
pub fn only_page(schema: &Schema) -> Option<&str> {
    let [only] = schema.fields.as_slice() else {
        return None;
    };
    (rows::opens_page(only) && !personal::marked(only)).then_some(only.pointer.as_str())
}

/// The setting whose own page opens in place of its module's page
/// ([`only_page`]), at `level` and as far as pages go at `at`. None while
/// the module's page has something of its own to say: how many settings
/// another depth adds, or that only another scope can change this one.
pub fn opens_on<'a>(schema: &'a Schema, level: &Level, at: Depth) -> Option<&'a str> {
    let path = only_page(schema)?;
    let shows = form_sections(&schema.fields)
        .iter()
        .any(|section| !depth::shown_rows(section, at, None).is_empty());
    (shows
        && !rows::only_everywhere(schema, level, path)
        && !rows::outside_project(schema, level, path))
    .then_some(path)
}

/// The parents of `page`, from the module down, as the links over its
/// title: for a setting's own page, its module's page, then each setting
/// along its pointer whose values have a page of their own, and each map
/// entry the pointer passes through, which opens on its map's page. A map
/// entry is named as its row names it, by its key. A module's only page
/// ([`only_page`]) has no parents, and stands as the module in the trail of
/// the pages inside it. Check a task has its
/// provider's page as its one parent, and a project's licenses have the
/// Licenses page. Other pages have no parents.
/// Without the module's schema only the module's page is known.
///
/// A map keyed by project ids (see [`personal`]) is never a parent, nor is
/// a project's entry in it: the map has no row or page, and the entry's key
/// is a project id. The settings above the map stay parents; the review
/// names the project where it says whose settings change.
pub fn trail(schema: Option<&Schema>, module_title: &str, page: &Page) -> Vec<Crumb> {
    crumbs(schema, module_title, page, None, schema.and_then(only_page))
}

/// [`trail`] with every setting on the way named, for a review, which says
/// where a change stands and has no title above it.
pub fn full_trail(schema: Option<&Schema>, module_title: &str, page: &Page) -> Vec<Crumb> {
    crumbs(schema, module_title, page, None, None)
}

/// As [`trail`], for the links over a setting's own page on a project's
/// page, where a member of `project`'s entry in a map keyed by project ids
/// has one parent in place of the map and the entry: the project, by
/// `project`, its own name. That parent opens the module's page, which
/// the window shows at its own scope, the project's, and which holds the
/// project's rows.
pub fn named_trail(
    schema: Option<&Schema>,
    module_title: &str,
    page: &Page,
    project: &str,
) -> Vec<Crumb> {
    let only = schema.and_then(only_page);
    crumbs(schema, module_title, page, Some(project), only)
}

/// A project license's only parent is the page that lists the projects.
pub fn licenses_trail() -> Vec<Crumb> {
    vec![Crumb {
        title: about::TITLE.to_owned(),
        page: Page::Licenses,
        entry: None,
    }]
}

fn crumbs(
    schema: Option<&Schema>,
    module_title: &str,
    page: &Page,
    project: Option<&str>,
    only: Option<&str>,
) -> Vec<Crumb> {
    let (id, path) = match page {
        Page::License { .. } => return licenses_trail(),
        Page::Values(id, path) => (id, path),
        Page::Check(id) => {
            return vec![Crumb {
                title: module_title.to_owned(),
                page: Page::Module(id.clone()),
                entry: None,
            }];
        }
        _ => return Vec::new(),
    };
    if only == Some(path.as_str()) {
        return Vec::new();
    }
    let mut crumbs = vec![Crumb {
        title: module_title.to_owned(),
        page: Page::Module(id.clone()),
        entry: None,
    }];
    let Some(schema) = schema else {
        return crumbs;
    };
    let mut parent: Option<&str> = None;
    for (at, _) in path.match_indices('/').skip(1) {
        let prefix = &path[..at];
        let Some(field) = editing::known_field(schema, prefix) else {
            break;
        };
        if personal::map_or_entry(schema, prefix) {
            if let Some(project) = project
                && !personal::marked(field)
            {
                crumbs.push(Crumb {
                    title: project.to_owned(),
                    page: Page::Module(id.clone()),
                    entry: None,
                });
            }
        } else if !field.pointer.is_empty() {
            if rows::opens_page(field) && only != Some(prefix) {
                crumbs.push(Crumb {
                    title: label_of(field),
                    page: Page::Values(id.clone(), prefix.to_owned()),
                    entry: None,
                });
            }
        } else if parent
            .and_then(|parent| editing::known_field(schema, parent))
            .is_some_and(|map| map.kind != FieldKind::Array)
        {
            // A map's entry has no page: it opens in place on the page of
            // the setting around it.
            let name = prefix.rsplit('/').next().unwrap_or_default();
            crumbs.push(Crumb {
                title: name.replace("~1", "/").replace("~0", "~"),
                page: rows::owner_page(schema, prefix).map_or_else(
                    || Page::Module(id.clone()),
                    |owner| Page::Values(id.clone(), owner.to_owned()),
                ),
                entry: Some(prefix.to_owned()),
            });
        }
        parent = Some(prefix);
    }
    crumbs
}

/// What a window shows for `page`: `page` itself, except a setting's own
/// page at or under a map keyed by project ids (see [`personal`]), marked
/// whether it qualifies or not. Such a page shows only for a member of
/// `project`'s entry that has a row on that project's page at `at`
/// ([`project_rows::shows`]). Any other page there shows its module's page
/// instead: the map itself, an entry, another project's member, a member
/// that doesn't qualify or that `at` leaves out. `project` is the id of
/// the project the window shows, given only while the project registry
/// proves it current and no draft of its personal settings is stranded;
/// None at Everywhere or a workspace. Without the module's schema nothing
/// is known of its maps, and the page is kept: it shows no setting until
/// the schema is read.
pub fn shown_page(schema: Option<&Schema>, page: &Page, project: Option<&str>, at: Depth) -> Page {
    let (Page::Values(id, path), Some(schema)) = (page, schema) else {
        return page.clone();
    };
    if !personal::under_marked(schema, path)
        || project.is_some_and(|project| project_rows::shows(schema, project, path, at))
    {
        return page.clone();
    }
    Page::Module(id.clone())
}

/// `page`, held while its module's schema was `before`, once the schema is
/// `after`: a setting's own page at or under a map that `before` marked as
/// keyed by project ids is its module's page when `after` no longer marks
/// it, so a page held for a project's personal setting never turns into
/// the map's ordinary editor. Every other page is kept, and shows as
/// [`shown_page`] says. A page first opened under `after` has no earlier
/// schema, so an unmarked map's pages keep their ordinary handling.
pub fn kept_page(before: &Schema, after: &Schema, page: &Page) -> Page {
    match page {
        Page::Values(id, path) if retired_path(before, after, id, path) => Page::Module(id.clone()),
        _ => page.clone(),
    }
}

/// A pointer is local to its module. Two modules can declare the same map.
pub fn retired_path(before: &Schema, after: &Schema, module: &str, path: &str) -> bool {
    module == before.module_id
        && module == after.module_id
        && personal::under_marked(before, path)
        && !personal::under_marked(after, path)
}

#[cfg(test)]
mod tests;
