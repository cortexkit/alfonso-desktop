//! Components and a place earlier builds had and this one has retired. A
//! saved file that names a retired component is read without it: its panes
//! and tabs go as if the person had closed them, so a page keeps everything
//! else they arranged, and nothing this build writes names a retired
//! component again. The Runs place's panes are not closed but moved: a pane
//! or tab that showed one shows Analytics, whose Runs tab lists the same
//! runs, and a window saved on that place opens Analytics.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use super::{Component, Node, PageChoices, group_emptied_by, remove_group};

/// The saved names of the retired components: the prompt cache of every
/// session on the computer, and the one session picked in it.
const RETIRED: [&str; 2] = ["stack_cache", "session_cache"];

/// The saved names of the components of the Runs place earlier builds had:
/// its list of runs, the picked run's details and that run's transcript.
/// Analytics' Runs tab shows all three now.
const RUNS_PANES: [&str; 3] = ["runs", "run_detail", "run_transcript"];

/// The id earlier builds saved the Runs place under.
const RUNS_PLACE: &str = "Runs";

/// The place that shows what the Runs place did, on its Runs tab.
const RUNS_NOW: &str = "Analytics";

fn is_retired(name: &Value) -> bool {
    name.as_str().is_some_and(|name| RETIRED.contains(&name))
}

fn is_runs_pane(name: &Value) -> bool {
    name.as_str().is_some_and(|name| RUNS_PANES.contains(&name))
}

/// Moves a window saved on the Runs place earlier builds had to Analytics,
/// which shows that place's runs on its Runs tab. Returns whether `page`
/// named the Runs place, so the caller can open Analytics on that tab.
/// Any other page, including one whose title is "Runs", is left alone:
/// a window names its page by id, and only a place's id is its name.
pub fn move_off_runs_place(page: &mut String) -> bool {
    if page != RUNS_PLACE {
        return false;
    }
    RUNS_NOW.clone_into(page);
    true
}

/// What reading a saved file's earlier names changed.
pub(super) struct Pruned {
    /// Whether anything changed, so the file can be written without them.
    pub(super) changed: bool,
    /// Each pane whose shown tab, once the file is read, was one of the Runs
    /// place's components and is Analytics now, with the place of its view
    /// among the file's views.
    pub(super) runs_shown: Vec<(usize, u64)>,
}

/// Prune the decoded trees in file order. Only the original JSON distinguishes
/// retired tabs from other unknown components, which all decode as Empty.
/// Panes and tabs of the Runs place's components show Analytics instead.
pub(super) fn prune<'a>(
    text: &str,
    roots: impl Iterator<Item = &'a mut Node>,
) -> serde_json::Result<Pruned> {
    let file: Value = serde_json::from_str(text)?;
    let mut pruned = Pruned {
        changed: false,
        runs_shown: Vec::new(),
    };
    let Some(views) = file.get("views").and_then(Value::as_array) else {
        return Ok(pruned);
    };
    for (at, (view, tree)) in views.iter().zip(roots).enumerate() {
        // The Runs panes take Analytics in their own places first, so the
        // places the retired panes were found at still hold; repeated
        // Analytics tabs are merged once those panes are gone.
        let mut moved = Vec::new();
        runs_panes(&view["root"], &mut moved);
        let mut found = Vec::new();
        retired_panes(&view["root"], &mut found);
        for pane in &moved {
            pane.show_analytics(tree);
            pruned.changed = true;
            let retired = found.iter().find(|retired| retired.id == pane.id);
            if pane.shows_runs_after(retired) {
                pruned.runs_shown.push((at, pane.id));
            }
        }
        for pane in &found {
            pane.remove_from(tree);
            pruned.changed = true;
        }
        for pane in &moved {
            merge_analytics(tree, pane.id);
        }
    }
    Ok(pruned)
}

/// A pane whose saved tree names some of `named`'s components, at positions
/// in the original tab list, before any neighbours disappear.
struct RetiredPane {
    id: u64,
    /// For each of the pane's tabs, in order, whether it is one of them.
    tabs: Vec<bool>,
    /// The place among its tabs of the tab the pane shows.
    shown: Option<usize>,
    shows_retired: bool,
}

/// The retired panes of the saved tree `node`, as [`panes_naming`] finds them.
fn retired_panes(node: &Value, found: &mut Vec<RetiredPane>) {
    panes_naming(node, is_retired, found);
}

/// The Runs place's panes of the saved tree `node`, wherever they were put.
fn runs_panes(node: &Value, found: &mut Vec<RetiredPane>) {
    panes_naming(node, is_runs_pane, found);
}

/// Only inspect component names in the tree. A page title or an Alfonso's
/// id can be the same word as a retired component.
fn panes_naming(node: &Value, named: fn(&Value) -> bool, found: &mut Vec<RetiredPane>) {
    match node.get("type").and_then(Value::as_str) {
        Some("pane") => {
            let component = node.get("component");
            let tabs = node.get("tabs").and_then(Value::as_array);
            let tabs = tabs.map_or(&[][..], Vec::as_slice);
            let retired: Vec<bool> = tabs.iter().map(named).collect();
            let shows_retired = component.is_some_and(named);
            if let Some(id) = node.get("id").and_then(Value::as_u64)
                && (shows_retired || retired.contains(&true))
            {
                found.push(RetiredPane {
                    id,
                    shown: component.and_then(|shown| tabs.iter().position(|tab| tab == shown)),
                    tabs: retired,
                    shows_retired,
                });
            }
        }
        Some("split") => {
            let children = node.get("children").and_then(Value::as_array);
            for child in children.into_iter().flatten() {
                if let Some(node) = child.get("node") {
                    panes_naming(node, named, found);
                }
            }
        }
        Some("group") => {
            if let Some(root) = node.get("root") {
                panes_naming(root, named, found);
            }
        }
        _ => {}
    }
}

/// Pane `pane` of `root` holding Analytics once, in the place of the first
/// of its Analytics tabs: the Runs place's list, details and transcript, and
/// an Analytics tab it held already, are one tab now. The pane shows it if
/// it showed any of them; a pane left with one tab is a pane of one
/// component.
fn merge_analytics(root: &mut Node, pane: u64) {
    let Some((_, tabs)) = root.pane_parts_mut(pane) else {
        return;
    };
    let mut kept = false;
    tabs.retain(|tab| *tab != Component::Analytics || !std::mem::replace(&mut kept, true));
    if tabs.len() == 1 {
        tabs.clear();
    }
}

impl RetiredPane {
    /// Shows Analytics in place of each of the pane's Runs tabs, and in
    /// place of what it shows when that was one of them. Tabs keep their
    /// places, so [`Self::remove_from`] still finds the retired ones where
    /// the file put them.
    fn show_analytics(&self, root: &mut Node) {
        let Some((component, tabs)) = root.pane_parts_mut(self.id) else {
            return;
        };
        if self.shows_retired {
            *component = Component::Analytics;
        }
        for (tab, runs) in tabs.iter_mut().zip(&self.tabs) {
            if *runs {
                *tab = Component::Analytics;
            }
        }
    }

    /// Removes the pane's retired tabs from `root`, or the whole pane when
    /// nothing else is left in it, as the person closing them would.
    fn remove_from(&self, root: &mut Node) {
        let kept = if self.tabs.is_empty() {
            usize::from(!self.shows_retired)
        } else {
            self.tabs.iter().filter(|retired| !**retired).count()
        };
        if kept == 0 {
            // A group's last pane takes the group with it while another
            // group remains; otherwise the pane closes, and the last pane of
            // a page is left empty.
            match group_emptied_by(root, self.id) {
                Some(group) => {
                    remove_group(root, group);
                }
                None => {
                    root.close(self.id);
                }
            }
            return;
        }
        let (steps, _) = self.removals();
        for (at, showing) in steps {
            root.remove_tab_at(self.id, at, showing);
        }
    }

    /// The retired tabs to remove, from the last back so the places of
    /// those still to go hold, each with whether the pane shows it then;
    /// and the place, among the tabs left, of the tab the pane shows once
    /// they are gone. Only for a pane that keeps a tab.
    fn removals(&self) -> (Vec<(usize, bool)>, Option<usize>) {
        let mut shown = self.shown;
        let mut left = self.tabs.len();
        let mut steps = Vec::new();
        for at in (0..self.tabs.len()).rev().filter(|at| self.tabs[*at]) {
            let showing = shown == Some(at);
            steps.push((at, showing));
            left -= 1;
            shown = match shown {
                Some(_) if showing => Some(at.min(left - 1)),
                Some(place) if place > at => Some(place - 1),
                other => other,
            };
        }
        (steps, shown)
    }

    /// For a pane holding the Runs place's components, whether the tab it
    /// shows once `retired`'s tabs have gone is one of them: the window
    /// then shows what Analytics' Runs tab shows now. A tab of Analytics the
    /// file named itself, or another tab, is not.
    fn shows_runs_after(&self, retired: Option<&RetiredPane>) -> bool {
        if self.tabs.is_empty() {
            return self.shows_retired;
        }
        let Some(retired) = retired else {
            return self.shown.map_or(self.shows_retired, |at| self.tabs[at]);
        };
        let (_, Some(kept)) = retired.removals() else {
            return self.shows_retired;
        };
        (0..retired.tabs.len())
            .filter(|at| !retired.tabs[*at])
            .nth(kept)
            .is_some_and(|at| self.tabs[at])
    }
}

/// A window's choices on one page as its window file holds them, with each
/// tab still under the name the file gives it.
#[derive(Deserialize)]
pub(super) struct SavedChoices {
    #[serde(default)]
    picks: BTreeMap<u64, String>,
    #[serde(default)]
    tabs: BTreeMap<u64, Value>,
}

/// Reads a window's tab choices by pane id, leaving out a choice of a
/// retired component's tab, which the saved pages no longer hold. A choice
/// of one of the Runs place's tabs is a choice of Analytics, which the
/// saved pages hold in its place, and the pane is noted as one whose chosen
/// tab showed what Analytics' Runs tab shows now.
impl TryFrom<SavedChoices> for PageChoices {
    type Error = serde_json::Error;

    fn try_from(saved: SavedChoices) -> serde_json::Result<Self> {
        let mut choices = PageChoices {
            picks: saved.picks,
            ..PageChoices::default()
        };
        for (pane, tab) in saved.tabs {
            if is_retired(&tab) {
                continue;
            }
            let component = if is_runs_pane(&tab) {
                choices.runs_chosen.insert(pane);
                Component::Analytics
            } else {
                Component::deserialize(tab)?
            };
            choices.tabs.insert(pane, component);
        }
        Ok(choices)
    }
}

#[cfg(test)]
mod tests;
