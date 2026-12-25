use super::pages::{UNDO_KEPT, reset_page};
use super::{Component, Node, Page, PageChoices, PageInfo};

/// A layout before an edit. Reset also saves what the acting window showed.
pub struct LayoutSnapshot {
    /// The tree before the change, including the shared defaults and settings.
    pub root: Node,
    customized: bool,
    effective: Option<PageChoices>,
}

impl LayoutSnapshot {
    /// Captures the tree before a layout edit.
    pub fn new(page: &Page) -> Self {
        Self {
            root: page.root.clone(),
            customized: page.customized,
            effective: None,
        }
    }

    fn with_choices(mut self, choices: &PageChoices, pick_visible: impl Fn(&str) -> bool) -> Self {
        let picks = self
            .root
            .groups()
            .into_iter()
            .filter_map(|(id, _)| {
                let shown = choices.shown_agent(&self.root, id, &pick_visible)?;
                (!shown.is_empty()).then(|| (id, shown.to_string()))
            })
            .collect();
        let tabs = self
            .root
            .panes()
            .into_iter()
            .filter_map(|(id, _)| {
                let Node::Pane { tabs, .. } = self.root.find(id)? else {
                    return None;
                };
                if tabs.is_empty() {
                    return None;
                }
                choices.shown_tab(&self.root, id).map(|tab| (id, tab))
            })
            .collect();
        self.effective = Some(PageChoices {
            picks,
            tabs,
            ..PageChoices::default()
        });
        self
    }
}

impl Page {
    /// Installs the template, filling its groups from what the acting window
    /// showed, in reading order, and then from its other candidates.
    pub fn reset(
        &mut self,
        choices: &PageChoices,
        pick_visible: impl Fn(&str) -> bool,
        group_candidates: &[String],
    ) -> Option<LayoutSnapshot> {
        if !self.is_page() {
            return None;
        }
        let snapshot = LayoutSnapshot::new(self).with_choices(choices, pick_visible);
        let effective = snapshot.effective.as_ref()?;
        let candidates = snapshot
            .root
            .groups()
            .iter()
            .filter_map(|(id, _)| effective.picks.get(id))
            .chain(group_candidates)
            .cloned()
            .collect::<Vec<_>>();
        self.install_root(reset_page(self.template_name(), &candidates)?, false);
        Some(snapshot)
    }
}

/// One window's undo and redo for a page. Only changes to the layout add steps.
#[derive(Default)]
pub struct LayoutHistory {
    undo: Vec<LayoutSnapshot>,
    redo: Vec<LayoutSnapshot>,
}

impl LayoutHistory {
    /// Keeps the old layout if the edit changed the shape, pane order or sizes.
    pub fn record(&mut self, before: LayoutSnapshot, page: &Page) {
        if before.root.shape() != page.root.shape() {
            self.undo.push(before);
            self.undo.drain(..self.undo.len().saturating_sub(UNDO_KEPT));
            self.redo.clear();
        }
    }

    /// Whether this window has an undo or redo step available.
    pub fn can_take(&self, redo: bool) -> bool {
        !(if redo { &self.redo } else { &self.undo }).is_empty()
    }

    /// Installs the next undo or redo root while keeping current settings on
    /// surviving nodes. Reset's saved preferences apply only to returning nodes.
    pub fn take(
        &mut self,
        redo: bool,
        page: &mut Page,
        choices: &mut PageChoices,
        pick_visible: impl Fn(&str) -> bool,
    ) -> bool {
        let Some(step) = (if redo { &mut self.redo } else { &mut self.undo }).pop() else {
            return false;
        };
        let current = LayoutSnapshot::new(page);
        let root = step.root.showing_as(&current.root);
        let current = if let Some(saved) = step.effective {
            let current = current.with_choices(choices, pick_visible);
            restore_reset_choices(choices, &current, &root, saved);
            current
        } else {
            choices.retain_nodes(&root);
            current
        };
        (if redo { &mut self.undo } else { &mut self.redo }).push(current);
        page.install_root(root, step.customized);
        true
    }

    pub(super) fn retain_picks(&mut self, listed: impl Fn(&str) -> bool) {
        for snapshot in self.undo.iter_mut().chain(&mut self.redo) {
            if let Some(choices) = &mut snapshot.effective {
                choices.retain_picks(&listed);
            }
        }
    }
}

fn restore_reset_choices(
    choices: &mut PageChoices,
    current: &LayoutSnapshot,
    root: &Node,
    saved: PageChoices,
) {
    choices.retain_nodes(root);
    for (id, shown) in saved.picks {
        if current.root.find(id).is_none()
            && let Some(Node::Group { agent, .. }) = root.find(id)
            && *agent != shown
        {
            choices.picks.insert(id, shown);
        }
    }
    for (id, _) in root.panes() {
        let tab = if current.root.find(id).is_some() {
            current
                .effective
                .as_ref()
                .and_then(|choices| choices.tabs.get(&id).copied())
                .or_else(|| PageChoices::default().shown_tab(&current.root, id))
        } else {
            saved.tabs.get(&id).copied()
        };
        if let Some(tab) = tab {
            keep_tab(choices, root, id, tab);
        }
    }
}

fn keep_tab(choices: &mut PageChoices, root: &Node, id: u64, tab: Component) {
    if let Some(Node::Pane {
        component, tabs, ..
    }) = root.find(id)
        && tabs.contains(&tab)
        && tab != *component
    {
        choices.tabs.insert(id, tab);
    }
}
