use serde::{Deserialize, Serialize};

use crate::chat_levels::{Detail, Level};

use self::Extent::{Fr, Px};
use super::templates::same_placement;
use super::{Component, Direction, Dragged, Landing, grid};

/// The direction of a split.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    /// Children side by side.
    Row,
    /// Children stacked.
    Column,
}

/// The size a split gives a child.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Extent {
    /// Keeps its size when the window resizes.
    Px(f32),
    /// A share of the space the fixed children leave.
    Fr(f32),
}

/// A split, a pane, or a group about one Alfonso.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Node {
    /// Panes or groups arranged along an axis.
    Split {
        /// The direction the children run.
        axis: Axis,
        /// The children in reading order, with their sizes.
        children: Vec<Child>,
    },
    /// The component shown: a single one, or with `tabs`, the tab picked,
    /// switched from the pane's header or with `t`.
    Pane {
        /// Keeps the pane's identity as the layout changes.
        id: u64,
        /// The component showing now.
        component: Component,
        /// A pane saved before tabs existed has none, and neither has a pane
        /// of one component.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tabs: Vec<Component>,
        /// Missing for non-chat panes and in files written before Chat had
        /// its own detail. Migration uses the old component in that case.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chat_detail: Option<Detail>,
    },
    /// A region of the view about one Alfonso: every pane in it shows that
    /// Alfonso, so the group holds the Alfonso and its panes do not. Groups do
    /// not nest. An empty `agent` takes the Alfonso in focus when the view is
    /// first shown.
    Group {
        /// Keeps the group's identity as the layout changes.
        id: u64,
        /// The Alfonso showing in every pane in the group.
        agent: String,
        /// The group's panes and splits.
        root: Box<Node>,
    },
}

/// A child of a split, with the size it takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Child {
    /// What the child shows.
    pub node: Node,
    /// How much of the split it takes.
    pub size: Extent,
}

impl Node {
    /// A pane of one component.
    pub fn pane(id: u64, component: Component) -> Node {
        Node::Pane {
            id,
            component,
            tabs: Vec::new(),
            chat_detail: None,
        }
    }

    /// The saved detail of pane `target`, even when another tab is showing.
    pub fn chat_detail(&self, target: u64) -> Option<Detail> {
        match self.find(target)? {
            Node::Pane { chat_detail, .. } => *chat_detail,
            _ => None,
        }
    }

    /// Changes the choices for a pane that holds Chat. Returns whether the
    /// saved detail changed, without changing the pane's arrangement.
    pub fn set_chat_detail(&mut self, target: u64, detail: Detail) -> bool {
        self.set_chat_detail_value(target, Some(detail))
    }

    /// Lets a Chat pane use the default settings instead of saved choices.
    pub fn clear_chat_detail(&mut self, target: u64) -> bool {
        self.set_chat_detail_value(target, None)
    }

    fn set_chat_detail_value(&mut self, target: u64, detail: Option<Detail>) -> bool {
        let mut changed = false;
        self.visit_mut(&mut |node| {
            if let Node::Pane {
                id,
                component,
                tabs,
                chat_detail,
            } = node
                && *id == target
                && (*component == Component::Chat || tabs.contains(&Component::Chat))
                && *chat_detail != detail
            {
                *chat_detail = detail;
                changed = true;
            }
        });
        changed
    }

    /// Updates old chat panes in a saved tree or in a shared template.
    /// Keep the same leaf and tab position so switching and focus still work.
    pub fn migrate_chats(&mut self) -> bool {
        self.combine_chats(true)
    }

    /// Templates combine the old tabs without making a level pick for a new page.
    pub(super) fn prepare_template(&mut self) {
        self.combine_chats(false);
    }

    fn combine_chats(&mut self, keep_legacy_level: bool) -> bool {
        let mut changed = false;
        self.visit_mut(&mut |node| {
            let Node::Pane {
                component,
                tabs,
                chat_detail,
                ..
            } = node
            else {
                return;
            };
            let has_chat = *component == Component::Chat || tabs.contains(&Component::Chat);
            let has_transcript =
                *component == Component::Transcript || tabs.contains(&Component::Transcript);
            if !has_transcript {
                return;
            }
            if keep_legacy_level && chat_detail.is_none() {
                let level = if *component == Component::Transcript || !has_chat {
                    Level::Everything
                } else {
                    Level::Conversation
                };
                *chat_detail = Some(Detail {
                    level: Some(level),
                    ..Detail::default()
                });
            }
            changed = true;
            if *component == Component::Transcript {
                *component = Component::Chat;
            }
            let mut kept_chat = false;
            tabs.retain_mut(|tab| {
                if !tab.is_chat() {
                    return true;
                }
                *tab = Component::Chat;
                !std::mem::replace(&mut kept_chat, true)
            });
            if tabs.len() == 1 {
                tabs.clear();
            }
        });
        changed
    }

    /// The tabs of pane `target`, or none for a pane of one component.
    pub fn tabs_of(&self, target: u64) -> Vec<Component> {
        match self {
            Node::Pane { id, tabs, .. } if *id == target => tabs.clone(),
            Node::Pane { .. } => Vec::new(),
            Node::Split { children, .. } => children
                .iter()
                .map(|c| c.node.tabs_of(target))
                .find(|tabs| !tabs.is_empty())
                .unwrap_or_default(),
            Node::Group { root, .. } => root.tabs_of(target),
        }
    }

    /// Makes tabbed pane `target` show `new`, one of its tabs. Returns
    /// whether that changed what it shows.
    pub fn show_tab(&mut self, target: u64, new: Component) -> bool {
        match self {
            Node::Pane {
                id,
                component,
                tabs,
                ..
            } if *id == target => {
                if !tabs.contains(&new) || *component == new {
                    return false;
                }
                *component = new;
                true
            }
            Node::Pane { .. } => false,
            Node::Split { children, .. } => {
                children.iter_mut().any(|c| c.node.show_tab(target, new))
            }
            Node::Group { root, .. } => root.show_tab(target, new),
        }
    }

    /// Every pane, in reading order.
    pub fn panes(&self) -> Vec<(u64, Component)> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }

    fn collect(&self, out: &mut Vec<(u64, Component)>) {
        match self {
            Node::Pane { id, component, .. } => out.push((*id, *component)),
            Node::Split { children, .. } => children.iter().for_each(|c| c.node.collect(out)),
            Node::Group { root, .. } => root.collect(out),
        }
    }

    /// Every group, in reading order: its id and its Alfonso.
    pub fn groups(&self) -> Vec<(u64, String)> {
        let mut out = Vec::new();
        self.walk_groups(&mut |id, agent, _| out.push((id, agent.to_string())));
        out
    }

    pub(crate) fn group_defaults(&self) -> Vec<(u64, &str)> {
        let mut out = Vec::new();
        self.walk_groups(&mut |id, agent, _| out.push((id, agent)));
        out
    }

    /// Every node of the tree, each before the nodes inside it.
    fn visit_mut(&mut self, visit: &mut impl FnMut(&mut Node)) {
        visit(self);
        match self {
            Node::Pane { .. } => {}
            Node::Split { children, .. } => children
                .iter_mut()
                .for_each(|child| child.node.visit_mut(visit)),
            Node::Group { root, .. } => root.visit_mut(visit),
        }
    }

    /// The tree as undo compares it: without the Alfonso each group shows or
    /// the tab each pane with tabs shows, or a chat's detail, since none of
    /// those reshapes the view.
    pub fn shape(&self) -> Node {
        let mut shape = self.clone();
        shape.visit_mut(&mut |node| match node {
            Node::Group { agent, .. } => agent.clear(),
            Node::Pane {
                component,
                tabs,
                chat_detail,
                ..
            } => {
                if !tabs.is_empty() {
                    *component = tabs[0];
                }
                *chat_detail = None;
            }
            _ => {}
        });
        shape
    }

    /// The tree with each group showing the Alfonso, and each pane with tabs
    /// the tab, that the group or pane of the same id shows in `current`:
    /// undo puts the panes back without moving the person off what they
    /// look at.
    pub fn showing_as(mut self, current: &Node) -> Node {
        let mut agents = std::collections::HashMap::new();
        let mut picks = std::collections::HashMap::new();
        let mut chat_details = std::collections::HashMap::new();
        let mut current = current.clone();
        current.visit_mut(&mut |node| match node {
            Node::Group { id, agent, .. } => {
                agents.insert(*id, agent.clone());
            }
            Node::Pane {
                id,
                component,
                tabs,
                chat_detail,
            } => {
                picks.insert(*id, *component);
                if *component == Component::Chat || tabs.contains(&Component::Chat) {
                    // Clearing the detail on a surviving Chat is also a choice.
                    chat_details.insert(*id, *chat_detail);
                }
            }
            _ => {}
        });
        self.visit_mut(&mut |node| match node {
            Node::Group { id, agent, .. } => {
                if let Some(shown) = agents.get(id) {
                    *agent = shown.clone();
                }
            }
            Node::Pane {
                id,
                component,
                tabs,
                chat_detail,
            } => {
                if let Some(picked) = picks.get(id)
                    && tabs.contains(picked)
                {
                    *component = *picked;
                }
                if (*component == Component::Chat || tabs.contains(&Component::Chat))
                    && let Some(detail) = chat_details.get(id)
                {
                    *chat_detail = *detail;
                }
            }
            _ => {}
        });
        self
    }

    fn walk_groups<'a>(&'a self, visit: &mut impl FnMut(u64, &'a str, &'a Node)) {
        match self {
            Node::Pane { .. } => {}
            Node::Split { children, .. } => children.iter().for_each(|c| c.node.walk_groups(visit)),
            Node::Group { id, agent, root } => visit(*id, agent, root),
        }
    }

    /// The Alfonsos whose chat the tree draws: those of the groups with a
    /// pane showing the transcript, each once, in reading order. A zoomed
    /// pane, or a zoomed group, draws alone, so then only it counts.
    pub fn chats(&self, zoomed: Option<u64>, zoomed_group: Option<u64>) -> Vec<String> {
        let mut chats: Vec<String> = Vec::new();
        self.walk_groups(&mut |id, agent, root| {
            let drawn = zoomed_group.is_none_or(|group| group == id);
            let shows_chat = root.panes().iter().any(|(pane, component)| {
                component.is_chat() && zoomed.is_none_or(|only| only == *pane)
            });
            if drawn && shows_chat && !agent.is_empty() && !chats.iter().any(|chat| chat == agent) {
                chats.push(agent.to_string());
            }
        });
        chats
    }

    /// The group pane `pane` sits in, if any.
    pub fn group_of(&self, pane: u64) -> Option<u64> {
        let mut found = None;
        self.walk_groups(&mut |id, _, root| {
            if root.panes().iter().any(|(p, _)| *p == pane) {
                found = Some(id);
            }
        });
        found
    }

    /// The panes of group `group`, in reading order.
    pub fn group_panes(&self, group: u64) -> Vec<(u64, Component)> {
        let mut panes = Vec::new();
        self.walk_groups(&mut |id, _, root| {
            if id == group {
                panes = root.panes();
            }
        });
        panes
    }

    /// The groups themselves, in reading order.
    pub fn group_nodes(&self) -> Vec<Node> {
        match self {
            Node::Pane { .. } => Vec::new(),
            Node::Split { children, .. } => {
                children.iter().flat_map(|c| c.node.group_nodes()).collect()
            }
            Node::Group { .. } => vec![self.clone()],
        }
    }

    /// Whether the view still places its groups by count: every pane sits in
    /// a group, and the splits around the groups are the ones [`grid`] makes,
    /// each sharing its space equally. Dragging a gap between groups makes the
    /// shares unequal, and from then on the groups stay where the person put
    /// them.
    pub fn placed_by_count(&self) -> bool {
        let groups = self.group_nodes();
        !groups.is_empty() && same_placement(self, &grid(groups))
    }

    /// The id of a pane or a group; a split has none.
    pub fn id(&self) -> Option<u64> {
        match self {
            Node::Pane { id, .. } | Node::Group { id, .. } => Some(*id),
            Node::Split { .. } => None,
        }
    }

    /// The path of the node with `id`, as splits name their children: `v`,
    /// then `.i` for each child and `.g` into a group.
    pub fn path_to(&self, id: u64, path: &str) -> Option<String> {
        if self.id() == Some(id) {
            return Some(path.to_string());
        }
        match self {
            Node::Pane { .. } => None,
            Node::Group { root, .. } => root.path_to(id, &format!("{path}.g")),
            Node::Split { children, .. } => children
                .iter()
                .enumerate()
                .find_map(|(i, c)| c.node.path_to(id, &format!("{path}.{i}"))),
        }
    }

    /// The Alfonso and panes of group `group`, for editing.
    pub fn group_mut(&mut self, group: u64) -> Option<(&mut String, &mut Node)> {
        match self {
            Node::Pane { .. } => None,
            Node::Split { children, .. } => {
                children.iter_mut().find_map(|c| c.node.group_mut(group))
            }
            Node::Group { id, agent, root } if *id == group => Some((agent, &mut **root)),
            Node::Group { .. } => None,
        }
    }

    /// Makes group `group` show `agent`.
    pub fn set_agent(&mut self, group: u64, agent: &str) -> bool {
        match self.group_mut(group) {
            Some((own, _)) if own != agent => {
                *own = agent.to_string();
                true
            }
            _ => false,
        }
    }

    /// Gives every group whose Alfonso is not set yet the first of
    /// `candidates` no group shows, in reading order. Returns whether any
    /// group took one.
    pub fn fill_agents(&mut self, candidates: &[String]) -> bool {
        let mut shown: Vec<String> = self
            .groups()
            .into_iter()
            .map(|(_, agent)| agent)
            .filter(|a| !a.is_empty())
            .collect();
        let mut filled = false;
        self.fill_from(candidates, &mut shown, &mut filled);
        filled
    }

    fn fill_from(&mut self, candidates: &[String], shown: &mut Vec<String>, filled: &mut bool) {
        match self {
            Node::Pane { .. } => {}
            Node::Split { children, .. } => children
                .iter_mut()
                .for_each(|c| c.node.fill_from(candidates, shown, filled)),
            Node::Group { agent, .. } if agent.is_empty() => {
                if let Some(next) = candidates
                    .iter()
                    .find(|c| !c.is_empty() && !shown.contains(c))
                {
                    *agent = next.clone();
                    shown.push(next.clone());
                    *filled = true;
                }
            }
            Node::Group { .. } => {}
        }
    }

    /// Removes group `group` from the split that holds it. The split's other
    /// children take its space as when a pane closes ([`Node::close`]). The
    /// view's root is never removed.
    pub fn remove_group(&mut self, group: u64) -> bool {
        let Node::Split { children, .. } = self else {
            return false;
        };
        if let Some(at) = children
            .iter()
            .position(|c| matches!(c.node, Node::Group { id, .. } if id == group))
        {
            children.remove(at);
            if !children.iter().any(|c| matches!(c.size, Fr(_))) {
                let beside = at.saturating_sub(1).min(children.len() - 1);
                children[beside].size = Fr(1.);
            }
            if children.len() == 1 {
                let only = children.remove(0).node;
                *self = only;
            }
            return true;
        }
        children.iter_mut().any(|c| c.node.remove_group(group))
    }

    /// A copy whose panes and groups take fresh ids after `next`, which ends
    /// at the last id given.
    pub fn renumbered(&self, next: &mut u64) -> Node {
        match self {
            Node::Pane {
                component,
                tabs,
                chat_detail,
                ..
            } => {
                *next += 1;
                Node::Pane {
                    id: *next,
                    component: *component,
                    tabs: tabs.clone(),
                    chat_detail: *chat_detail,
                }
            }
            Node::Split { axis, children } => Node::Split {
                axis: *axis,
                children: children
                    .iter()
                    .map(|c| Child {
                        node: c.node.renumbered(next),
                        size: c.size,
                    })
                    .collect(),
            },
            Node::Group { agent, root, .. } => {
                let root = Box::new(root.renumbered(next));
                *next += 1;
                Node::Group {
                    id: *next,
                    agent: agent.clone(),
                    root,
                }
            }
        }
    }

    /// Puts `node` beside the pane or group `target`, along `axis`: in the
    /// split holding `target` when that split runs along `axis`, otherwise in
    /// a new split of the two in `target`'s place.
    pub fn insert_beside(&mut self, target: u64, node: Node, axis: Axis) -> bool {
        let mut node = Some(node);
        self.insert_beside_once(target, &mut node, axis, false)
    }

    /// Puts `node` beside `target` along `axis`, before it when `before`.
    fn insert_beside_once(
        &mut self,
        target: u64,
        node: &mut Option<Node>,
        axis: Axis,
        before: bool,
    ) -> bool {
        if self.id() == Some(target) {
            let own = std::mem::replace(self, Node::pane(0, Component::Empty));
            let new = node.take().expect("a node is inserted once");
            let (first, second) = if before { (new, own) } else { (own, new) };
            *self = Node::Split {
                axis,
                children: vec![
                    Child {
                        node: first,
                        size: Fr(1.),
                    },
                    Child {
                        node: second,
                        size: Fr(1.),
                    },
                ],
            };
            return true;
        }
        match self {
            Node::Pane { .. } => false,
            Node::Group { root, .. } => root.insert_beside_once(target, node, axis, before),
            Node::Split {
                axis: own,
                children,
            } => {
                if *own == axis
                    && let Some(at) = children.iter().position(|c| c.node.id() == Some(target))
                {
                    let half = match children[at].size {
                        Px(p) => Px(p / 2.),
                        Fr(f) => Fr(f / 2.),
                    };
                    children[at].size = half;
                    let new = node.take().expect("a node is inserted once");
                    children.insert(
                        if before { at } else { at + 1 },
                        Child {
                            node: new,
                            size: half,
                        },
                    );
                    return true;
                }
                children
                    .iter_mut()
                    .any(|c| c.node.insert_beside_once(target, node, axis, before))
            }
        }
    }

    /// Whether `other` has the same splits and the same components in the same
    /// places, whatever the sizes and pane ids.
    pub fn same_shape(&self, other: &Node) -> bool {
        match (self, other) {
            // A tabbed pane keeps its shape whichever tab it shows.
            (
                Node::Pane {
                    component: a,
                    tabs: x,
                    ..
                },
                Node::Pane {
                    component: b,
                    tabs: y,
                    ..
                },
            ) => x == y && (!x.is_empty() || a == b),
            (
                Node::Split {
                    axis: a,
                    children: x,
                },
                Node::Split {
                    axis: b,
                    children: y,
                },
            ) => {
                a == b
                    && x.len() == y.len()
                    && x.iter().zip(y).all(|(x, y)| x.node.same_shape(&y.node))
            }
            // Which Alfonso a group shows is not part of the view's shape.
            (Node::Group { root: a, .. }, Node::Group { root: b, .. }) => a.same_shape(b),
            _ => false,
        }
    }

    pub fn max_id(&self) -> u64 {
        let panes = self.panes().iter().map(|(id, _)| *id).max().unwrap_or(0);
        let groups = self.groups().iter().map(|(id, _)| *id).max().unwrap_or(0);
        panes.max(groups)
    }

    /// Splits pane `target` along `axis`, putting a new empty pane `new` after
    /// it. A split of the same axis just gains a sibling; otherwise the pane
    /// becomes a split of two. The two share what the pane had.
    pub fn split(&mut self, target: u64, axis: Axis, new: u64) -> bool {
        if let Node::Pane { id, .. } = self {
            if *id != target {
                return false;
            }
            let pane = std::mem::replace(self, Node::pane(0, Component::Empty));
            *self = Node::Split {
                axis,
                children: vec![
                    Child {
                        node: pane,
                        size: Fr(1.),
                    },
                    Child {
                        node: Node::pane(new, Component::Empty),
                        size: Fr(1.),
                    },
                ],
            };
            return true;
        }
        if let Node::Group { root, .. } = self {
            return root.split(target, axis, new);
        }
        let Node::Split {
            axis: own,
            children,
        } = self
        else {
            return false;
        };
        if *own == axis
            && let Some(at) = children
                .iter()
                .position(|c| matches!(c.node, Node::Pane { id, .. } if id == target))
        {
            let half = match children[at].size {
                Px(p) => Px(p / 2.),
                Fr(f) => Fr(f / 2.),
            };
            children[at].size = half;
            children.insert(
                at + 1,
                Child {
                    node: Node::pane(new, Component::Empty),
                    size: half,
                },
            );
            return true;
        }
        children.iter_mut().any(|c| c.node.split(target, axis, new))
    }

    /// Removes pane `target`. A split left with one child gives way to that
    /// child, which keeps the split's place and size. A split left with only
    /// fixed sizes lets the child that was beside the removed one grow into
    /// the space, as the removed one did. The last pane of a view is never
    /// removed; it becomes empty instead.
    pub fn close(&mut self, target: u64) -> bool {
        if let Node::Pane {
            id,
            component,
            tabs,
            chat_detail,
        } = self
        {
            if *id == target {
                *component = Component::Empty;
                tabs.clear();
                *chat_detail = None;
                return true;
            }
            return false;
        }
        if let Node::Group { root, .. } = self {
            return root.close(target);
        }
        let Node::Split { children, .. } = self else {
            return false;
        };
        if let Some(at) = children
            .iter()
            .position(|c| matches!(c.node, Node::Pane { id, .. } if id == target))
        {
            children.remove(at);
            if !children.iter().any(|c| matches!(c.size, Fr(_))) {
                let beside = at.saturating_sub(1).min(children.len() - 1);
                children[beside].size = Fr(1.);
            }
            if children.len() == 1 {
                let only = children.remove(0).node;
                *self = only;
            }
            return true;
        }
        children.iter_mut().any(|c| c.node.close(target))
    }

    /// What pane `target` holds: its tabs, or its one component, leaving out
    /// an empty pane's nothing.
    fn held_by(&self, target: u64) -> Vec<Component> {
        let tabs = self.tabs_of(target);
        if !tabs.is_empty() {
            return tabs;
        }
        self.panes()
            .into_iter()
            .filter(|(id, component)| *id == target && *component != Component::Empty)
            .map(|(_, component)| component)
            .collect()
    }

    /// Moves pane `from` into pane `into` as tabs: `into` keeps its own
    /// components and gains `from`'s, and shows the one `from` showed. `from`
    /// leaves the view as a closed pane does. Nothing moves when `into`
    /// already holds one of `from`'s components, as another Alfonso's group
    /// may: a pane shows a component once, so the moved copy would vanish.
    /// Returns whether anything moved.
    pub fn join(&mut self, from: u64, into: u64) -> bool {
        let moving = self.held_by(from);
        let held = self.held_by(into);
        if moving.iter().any(|component| held.contains(component)) {
            return false;
        }
        let Some(showing) = self
            .panes()
            .into_iter()
            .find(|(id, _)| *id == from)
            .map(|(_, component)| component)
            .filter(|component| *component != Component::Empty)
        else {
            return false;
        };
        if from == into || !self.panes().iter().any(|(id, _)| *id == into) {
            return false;
        }
        let mut gained = held;
        gained.extend(moving);
        let detail = self.chat_detail(from);
        if !self.close(from) {
            return false;
        }
        let moved = self.set_tabs(into, gained, showing);
        if moved && let Some(detail) = detail {
            self.set_chat_detail(into, detail);
        }
        moved
    }

    /// Takes `component`, one of tabbed pane `target`'s tabs, out into a new
    /// pane `new` of its own beside it along `axis`. The tabbed pane shows the
    /// tab after it, or before it when it was the last; a pane left with one
    /// component has no tabs. Returns whether anything moved.
    pub fn take_out(&mut self, target: u64, component: Component, axis: Axis, new: u64) -> bool {
        let detail = (component == Component::Chat)
            .then(|| self.chat_detail(target))
            .flatten();
        let moved = self.remove_tab(target, component)
            && self.split(target, axis, new)
            && self.set_component(new, component);
        if moved && let Some(detail) = detail {
            self.set_chat_detail(new, detail);
        }
        moved
    }

    /// Removes `component` from tabbed pane `target`'s tabs, which keeps at
    /// least one. A pane showing it shows the tab after it, or before it when
    /// it was the last.
    fn remove_tab(&mut self, target: u64, component: Component) -> bool {
        let Some(at) = self
            .tabs_of(target)
            .iter()
            .position(|tab| *tab == component)
        else {
            return false;
        };
        let showing = self
            .panes()
            .into_iter()
            .find(|(id, _)| *id == target)
            .map(|(_, shown)| shown);
        self.remove_tab_at(target, at, showing.is_none_or(|shown| shown == component))
    }

    /// Removes the tab at `at` from tabbed pane `target`'s tabs, which keeps
    /// at least one, as [`Node::remove_tab`] does. `showing` says whether the
    /// pane shows that tab, for when two of its tabs are alike: a saved file
    /// read as this build reads it can hold more than one empty tab. A pane
    /// showing it shows the tab after it, or before it when it was the last.
    pub(super) fn remove_tab_at(&mut self, target: u64, at: usize, showing: bool) -> bool {
        let mut tabs = self.tabs_of(target);
        if at >= tabs.len() || tabs.len() < 2 {
            return false;
        }
        tabs.remove(at);
        let shown = self
            .panes()
            .into_iter()
            .find(|(id, _)| *id == target)
            .map(|(_, shown)| shown);
        let next = match shown {
            Some(shown) if !showing => shown,
            _ => tabs[at.min(tabs.len() - 1)],
        };
        self.set_tabs(target, tabs, next)
    }

    /// Adds `component` to pane `target`'s tabs, unless it holds it already,
    /// and shows it there.
    fn add_tab(&mut self, target: u64, component: Component) -> bool {
        let mut tabs = self.held_by(target);
        if !tabs.contains(&component) {
            tabs.push(component);
        }
        self.set_tabs(target, tabs, component)
    }

    /// Moves what `dragged` names to where it was dropped on pane `target`:
    /// into its tabs, or into a new place beside it on one side. A whole pane
    /// keeps its id and its tabs; a tab taken off a pane becomes pane `new`.
    /// What leaves a split collapses it as closing a pane does. Returns
    /// whether anything moved.
    pub fn move_to(&mut self, dragged: Dragged, target: u64, landing: Landing, new: u64) -> bool {
        if !self.panes().iter().any(|(id, _)| *id == target) {
            return false;
        }
        let detail = (dragged.tab == Some(Component::Chat))
            .then(|| self.chat_detail(dragged.pane))
            .flatten();
        let moved = match (dragged.tab, landing) {
            (None, Landing::Tab) => self.join(dragged.pane, target),
            // A pane already holding the tab would show it once, and the
            // dragged copy would vanish.
            (Some(tab), Landing::Tab) => {
                dragged.pane != target
                    && !self.held_by(target).contains(&tab)
                    && self.remove_tab(dragged.pane, tab)
                    && self.add_tab(target, tab)
            }
            (None, Landing::Beside(side)) => {
                if dragged.pane == target {
                    return false;
                }
                let Some(node) = self.find_node(dragged.pane).cloned() else {
                    return false;
                };
                if !self.close(dragged.pane) {
                    return false;
                }
                // A pane that was its group's only one leaves an empty pane
                // behind under its id. That one takes `new`, so the moved pane
                // keeps its id alone; the caller removes the emptied group.
                self.rename_pane(dragged.pane, new);
                self.insert_at(target, node, side)
            }
            (Some(tab), Landing::Beside(side)) => {
                self.remove_tab(dragged.pane, tab)
                    && self.insert_at(target, Node::pane(new, tab), side)
            }
        };
        if moved && let Some(detail) = detail {
            let pane = if landing == Landing::Tab { target } else { new };
            self.set_chat_detail(pane, detail);
        }
        moved
    }

    /// Gives pane `from` the id `to`. Returns whether a pane had `from`.
    fn rename_pane(&mut self, from: u64, to: u64) -> bool {
        match self {
            Node::Pane { id, .. } if *id == from => {
                *id = to;
                true
            }
            Node::Pane { .. } => false,
            Node::Split { children, .. } => {
                children.iter_mut().any(|c| c.node.rename_pane(from, to))
            }
            Node::Group { root, .. } => root.rename_pane(from, to),
        }
    }

    /// The pane or group with `id`.
    fn find_node(&self, target: u64) -> Option<&Node> {
        if self.id() == Some(target) {
            return Some(self);
        }
        match self {
            Node::Pane { .. } => None,
            Node::Split { children, .. } => children.iter().find_map(|c| c.node.find_node(target)),
            Node::Group { root, .. } => root.find_node(target),
        }
    }

    /// Puts `node` beside pane `target` on `side`.
    fn insert_at(&mut self, target: u64, node: Node, side: Direction) -> bool {
        let (axis, before) = match side {
            Direction::Left => (Axis::Row, true),
            Direction::Right => (Axis::Row, false),
            Direction::Up => (Axis::Column, true),
            Direction::Down => (Axis::Column, false),
        };
        let mut node = Some(node);
        self.insert_beside_once(target, &mut node, axis, before)
    }

    /// Gives pane `target` the components `tabs`, showing `showing`; a single
    /// component is a pane without tabs.
    fn set_tabs(&mut self, target: u64, new: Vec<Component>, showing: Component) -> bool {
        match self {
            Node::Pane {
                id,
                component,
                tabs,
                chat_detail,
            } if *id == target => {
                if showing != Component::Chat && !new.contains(&Component::Chat) {
                    *chat_detail = None;
                }
                *component = showing;
                *tabs = if new.len() > 1 { new } else { Vec::new() };
                true
            }
            Node::Pane { .. } => false,
            Node::Split { children, .. } => children
                .iter_mut()
                .any(|c| c.node.set_tabs(target, new.clone(), showing)),
            Node::Group { root, .. } => root.set_tabs(target, new, showing),
        }
    }

    /// Pane `target`'s shown component and its tabs, to change in place
    /// while a saved file's earlier components are read as this build's.
    pub(super) fn pane_parts_mut(
        &mut self,
        target: u64,
    ) -> Option<(&mut Component, &mut Vec<Component>)> {
        match self {
            Node::Pane {
                id,
                component,
                tabs,
                ..
            } if *id == target => Some((component, tabs)),
            Node::Pane { .. } => None,
            Node::Split { children, .. } => children
                .iter_mut()
                .find_map(|c| c.node.pane_parts_mut(target)),
            Node::Group { root, .. } => root.pane_parts_mut(target),
        }
    }

    /// Makes pane `target` show `component`, as one pane of its own: a
    /// component picked for a tabbed pane replaces its tabs.
    pub fn set_component(&mut self, target: u64, new: Component) -> bool {
        match self {
            Node::Pane {
                id,
                component,
                tabs,
                chat_detail,
            } if *id == target => {
                if new != Component::Chat {
                    *chat_detail = None;
                }
                *component = new;
                tabs.clear();
                true
            }
            Node::Pane { .. } => false,
            Node::Split { children, .. } => children
                .iter_mut()
                .any(|c| c.node.set_component(target, new)),
            Node::Group { root, .. } => root.set_component(target, new),
        }
    }

    /// The nearest split along `axis` that holds pane `target`, at any depth,
    /// with the index of the child that contains it.
    pub fn ancestor_along(&self, target: u64, axis: Axis, path: &str) -> Option<(String, usize)> {
        if let Node::Group { root, .. } = self {
            return root.ancestor_along(target, axis, &format!("{path}.g"));
        }
        let Node::Split {
            axis: own,
            children,
        } = self
        else {
            return None;
        };
        for (i, c) in children.iter().enumerate() {
            if !c.node.panes().iter().any(|(id, _)| *id == target) {
                continue;
            }
            let deeper = c.node.ancestor_along(target, axis, &format!("{path}.{i}"));
            if deeper.is_some() {
                return deeper;
            }
            if *own == axis {
                return Some((path.to_string(), i));
            }
        }
        None
    }

    /// This view with every split given a pane that grows ([`Node::flex`]).
    pub fn flexed(mut self) -> Node {
        self.flex();
        self
    }

    /// Makes the last child of any split whose children all have fixed sizes
    /// take a share of the space instead. Otherwise the space those sizes leave
    /// stays empty, and no pane has an edge that reaches into it. A split
    /// loses its last growing child when that child is moved or closed.
    pub fn flex(&mut self) {
        match self {
            Node::Pane { .. } => {}
            Node::Group { root, .. } => root.flex(),
            Node::Split { children, .. } => {
                if !children.iter().any(|c| matches!(c.size, Fr(_)))
                    && let Some(last) = children.last_mut()
                {
                    last.size = Fr(1.);
                }
                for child in children {
                    child.node.flex();
                }
            }
        }
    }
}

impl Node {
    /// The pane or group with `id`.
    pub fn find(&self, id: u64) -> Option<&Node> {
        if self.id() == Some(id) {
            return Some(self);
        }
        match self {
            Node::Pane { .. } => None,
            Node::Group { root, .. } => root.find(id),
            Node::Split { children, .. } => children.iter().find_map(|c| c.node.find(id)),
        }
    }

    /// A group's own tree; nothing for a pane or a split.
    pub fn group_root(&self) -> Option<&Node> {
        match self {
            Node::Group { root, .. } => Some(root),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::templates::focus;

    #[test]
    fn the_focus_view_holds_every_component_once() {
        let view = focus();
        let panes = view.panes();
        assert_eq!(panes.len(), 9);
        // Each component once, whether a pane shows it or a pane's tab does.
        let mut found: Vec<Component> = Vec::new();
        for (id, component) in &panes {
            let tabs = view.tabs_of(*id);
            if tabs.is_empty() {
                found.push(*component)
            } else {
                found.extend(tabs)
            }
        }
        assert_eq!(found.len(), 13);
        assert!(found.contains(&Component::Notes));
        for component in &found {
            assert_eq!(
                found.iter().filter(|c| *c == component).count(),
                1,
                "{component:?}"
            );
        }
    }

    #[test]
    fn a_tab_switches_only_among_its_panes_tabs_and_picking_another_component_drops_them() {
        let mut view = focus();
        let (tabbed, _) = view
            .panes()
            .into_iter()
            .find(|(id, _)| !view.tabs_of(*id).is_empty())
            .unwrap();
        let before = view.clone();
        assert!(
            !view.show_tab(tabbed, Component::Board),
            "the board is not one of its tabs"
        );
        assert!(view.show_tab(tabbed, Component::Work));
        assert!(
            !view.show_tab(tabbed, Component::Work),
            "showing the tab showing changes nothing"
        );
        assert!(
            view.same_shape(&before),
            "which tab shows is not part of the view's shape"
        );
        assert!(view.set_component(tabbed, Component::Fleet));
        assert!(
            view.tabs_of(tabbed).is_empty(),
            "a component picked for the pane replaces its tabs"
        );
        assert!(!view.same_shape(&before));
    }

    /// `count` groups of one pane each, about Alfonsos `a`, `b` and so on.
    fn groups_of(count: usize) -> Vec<Node> {
        (0..count)
            .map(|i| Node::Group {
                id: 100 + i as u64,
                agent: ((b'a' + i as u8) as char).to_string(),
                root: Box::new(Node::pane(1 + i as u64, Component::Transcript)),
            })
            .collect()
    }

    /// How a placed view reads: each split's axis and its children, a group
    /// by its Alfonso.
    fn shape(node: &Node) -> String {
        match node {
            Node::Group { agent, .. } => agent.clone(),
            Node::Pane { .. } => "pane".into(),
            Node::Split { axis, children } => {
                let inner: Vec<String> = children.iter().map(|c| shape(&c.node)).collect();
                match axis {
                    Axis::Row => format!("[{}]", inner.join(" ")),
                    Axis::Column => format!("({})", inner.join(" / ")),
                }
            }
        }
    }

    #[test]
    fn groups_are_placed_by_count_up_to_three_in_a_row_then_in_two_rows() {
        let placed: Vec<String> = [1, 2, 3, 4, 5, 8]
            .into_iter()
            .map(|n| shape(&grid(groups_of(n))))
            .collect();
        assert_eq!(
            placed,
            [
                "a",
                "[a b]",
                "[a b c]",
                "([a b] / [c d])",
                "([a b c] / [d e])",
                "([a b c d] / [e f g h])"
            ]
        );
        assert!(grid(groups_of(5)).placed_by_count());
    }

    #[test]
    fn dragging_a_gap_between_groups_stops_placing_them_by_count() {
        let mut view = grid(groups_of(3));
        let Node::Split { children, .. } = &mut view else {
            panic!("three groups sit in a row")
        };
        // Saved sizes are as drawn, so equal shares differ by a pixel.
        for (child, size) in children.iter_mut().zip([400., 401., 400.]) {
            child.size = Fr(size);
        }
        assert!(view.placed_by_count(), "a pixel's rounding is no drag");
        let Node::Split { children, .. } = &mut view else {
            unreachable!()
        };
        children[0].size = Fr(600.);
        assert!(!view.placed_by_count(), "the person moved a gap");
        let mut with_pane = grid(groups_of(2));
        assert!(with_pane.insert_beside(100, Node::pane(50, Component::Fleet), Axis::Row));
        assert!(
            !with_pane.placed_by_count(),
            "a pane outside every group is the person's"
        );
    }

    #[test]
    fn a_group_copy_takes_fresh_ids_and_a_removed_group_leaves_its_neighbours() {
        let view = focus();
        let mut next = view.max_id();
        let copy = view.renumbered(&mut next);
        let ids = |node: &Node| {
            let mut ids: Vec<u64> = node.panes().iter().map(|(id, _)| *id).collect();
            ids.extend(node.groups().iter().map(|(id, _)| *id));
            ids
        };
        assert!(
            ids(&copy).iter().all(|id| !ids(&view).contains(id)),
            "the copy shares an id"
        );
        assert_eq!(
            copy.panes().iter().map(|(_, c)| *c).collect::<Vec<_>>(),
            view.panes().iter().map(|(_, c)| *c).collect::<Vec<_>>()
        );
        let mut row = grid(groups_of(3));
        assert!(row.remove_group(101));
        assert_eq!(shape(&row), "[a c]");
        assert!(row.remove_group(102));
        assert_eq!(
            shape(&row),
            "a",
            "a split left with one group gives way to it"
        );
        assert!(!row.remove_group(100), "the view's last group stays");
    }

    #[test]
    fn a_group_holds_its_alfonso_and_its_panes_say_whose_they_are() {
        let mut view = grid(groups_of(2));
        assert_eq!(view.group_of(2), Some(101));
        assert!(view.set_agent(101, "z"));
        assert!(!view.set_agent(101, "z"), "the same Fonso changes nothing");
        assert_eq!(
            view.groups(),
            [(100, "a".to_string()), (101, "z".to_string())]
        );
        let mut fresh = focus();
        assert!(fresh.fill_agents(&["clio".into(), "mc".into()]));
        assert_eq!(
            fresh.groups()[0].1,
            "clio",
            "a group made without a Fonso takes the one in focus"
        );
        assert!(
            !fresh.fill_agents(&["other".into()]),
            "a group keeps the Fonso it has"
        );
        let mut wall = crate::views::transcripts();
        let candidates: Vec<String> = ["mc", "mc", "", "alf", "subc", "cerebellum"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        wall.fill_agents(&candidates);
        let shown: Vec<String> = wall.groups().into_iter().map(|(_, agent)| agent).collect();
        assert_eq!(
            shown,
            ["mc", "alf", "subc", "cerebellum"],
            "each group takes the next Fonso no group shows"
        );
    }

    fn inside(view: &Node) -> &Node {
        match view {
            Node::Group { root, .. } => root,
            other => other,
        }
    }

    #[test]
    fn splitting_a_pane_adds_an_empty_one_after_it() {
        let mut view = focus();
        // The board is pane 2, under the Alfonso pane in a column: splitting
        // it downward adds a sibling in that column.
        assert!(view.split(2, Axis::Column, 99));
        let order: Vec<(u64, Component)> = view.panes();
        assert_eq!(order[1], (2, Component::Board));
        assert_eq!(order[2], (99, Component::Empty));
        // Splitting it to the right wraps it in a row instead.
        assert!(view.split(2, Axis::Row, 100));
        let Node::Split { children, .. } = inside(&view) else {
            panic!()
        };
        let Node::Split {
            children: column, ..
        } = &children[0].node
        else {
            panic!("the left column is gone")
        };
        assert!(matches!(
            column[1].node,
            Node::Split {
                axis: Axis::Row,
                ..
            }
        ));
        assert!(
            !view.split(12345, Axis::Row, 101),
            "a missing pane split something"
        );
    }

    #[test]
    fn a_drop_lands_beside_a_pane_near_its_edges_and_in_its_tabs_elsewhere() {
        use crate::views::{Direction::*, HEADER_BAND, Landing::*, landing};
        let (w, h) = (400., 600.);
        assert_eq!(landing(380., 300., w, h), Beside(Right));
        assert_eq!(landing(20., 300., w, h), Beside(Left));
        assert_eq!(landing(200., 580., w, h), Beside(Down));
        assert_eq!(landing(200., HEADER_BAND + 20., w, h), Beside(Up));
        assert_eq!(landing(200., 300., w, h), Tab);
        // Over the header, even near a side, it joins the tabs.
        assert_eq!(landing(390., HEADER_BAND - 4., w, h), Tab);
    }

    #[test]
    fn a_dropped_pane_or_tab_moves_beside_or_into_the_pane_it_lands_on() {
        use super::{Direction, Dragged, Landing};
        let pane = |pane| Dragged {
            pane,
            tab: None,
            title: "",
        };
        let view = || {
            crate::views::templates::row(vec![
                (Node::pane(1, Component::Board), Fr(1.)),
                (
                    Node::Pane {
                        id: 2,
                        component: Component::Transcript,
                        tabs: vec![Component::Transcript, Component::Artifacts],
                        chat_detail: None,
                    },
                    Fr(1.),
                ),
                (Node::pane(3, Component::Asks), Fr(1.)),
            ])
        };
        // A pane dropped on another's left side goes before it, keeping its id.
        let mut moved = view();
        assert!(moved.move_to(pane(3), 1, Landing::Beside(Direction::Left), 9));
        assert_eq!(
            moved.panes(),
            [
                (3, Component::Asks),
                (1, Component::Board),
                (2, Component::Transcript)
            ]
        );
        // Below another pane, the two share a column in its place.
        let mut moved = view();
        assert!(moved.move_to(pane(1), 3, Landing::Beside(Direction::Down), 9));
        assert_eq!(
            moved.panes(),
            [
                (2, Component::Transcript),
                (3, Component::Asks),
                (1, Component::Board)
            ]
        );
        assert!(matches!(&moved, Node::Split { children, .. } if children.len() == 2));
        // A tab dragged off its pane becomes a pane of its own beside the
        // target, and its old pane loses that tab.
        let mut moved = view();
        let tab = Dragged {
            pane: 2,
            tab: Some(Component::Artifacts),
            title: "",
        };
        assert!(moved.move_to(tab, 3, Landing::Beside(Direction::Right), 9));
        assert_eq!(moved.panes()[3], (9, Component::Artifacts));
        assert!(moved.tabs_of(2).is_empty());
        // Dropped into another pane's tabs, it joins them there.
        let mut moved = view();
        assert!(moved.move_to(tab, 1, Landing::Tab, 9));
        assert_eq!(moved.tabs_of(1), [Component::Board, Component::Artifacts]);
        // A pane dropped on itself, or a tab on its own pane's tabs, stays.
        let mut moved = view();
        assert!(!moved.move_to(pane(1), 1, Landing::Beside(Direction::Right), 9));
        assert!(!moved.move_to(tab, 2, Landing::Tab, 9));
        assert_eq!(moved, view());
    }

    /// Every component `view` holds, tabs included and empty panes left out,
    /// in a fixed order, so two views can be compared as collections.
    fn held(view: &Node) -> Vec<String> {
        fn walk(node: &Node, out: &mut Vec<String>) {
            match node {
                Node::Pane {
                    component, tabs, ..
                } => {
                    if tabs.is_empty() {
                        if *component != Component::Empty {
                            out.push(format!("{component:?}"));
                        }
                    } else {
                        out.extend(tabs.iter().map(|tab| format!("{tab:?}")));
                    }
                }
                Node::Split { children, .. } => children.iter().for_each(|c| walk(&c.node, out)),
                Node::Group { root, .. } => walk(root, out),
            }
        }
        let mut out = Vec::new();
        walk(view, &mut out);
        out.sort();
        out
    }

    /// Whether no two panes or groups in `view` share an id.
    fn ids_unique(view: &Node) -> bool {
        let mut ids: Vec<u64> = view
            .panes()
            .iter()
            .map(|(id, _)| *id)
            .chain(view.groups().iter().map(|(id, _)| *id))
            .collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        ids.len() == count
    }

    /// Whether every split in `view` has two children or more, and at least
    /// one of them takes a share of the space rather than a fixed size, so no
    /// space is left that no pane can grow into.
    fn every_split_flexes(view: &Node) -> bool {
        match view {
            Node::Split { children, .. } => {
                children.len() > 1
                    && children.iter().any(|c| matches!(c.size, Fr(_)))
                    && children.iter().all(|c| every_split_flexes(&c.node))
            }
            Node::Group { root, .. } => every_split_flexes(root),
            Node::Pane { .. } => true,
        }
    }

    #[test]
    fn no_drop_anywhere_loses_a_component_or_leaves_space_no_pane_takes() {
        use super::{Direction, Dragged, Landing};
        let landings = [
            Landing::Tab,
            Landing::Beside(Direction::Left),
            Landing::Beside(Direction::Right),
            Landing::Beside(Direction::Up),
            Landing::Beside(Direction::Down),
        ];
        let views = [
            ("Focus", focus()),
            ("Transcripts", crate::views::transcripts()),
            ("Fleet", crate::views::fleet()),
            ("Usage", crate::views::usage()),
            ("Artifacts", crate::views::artifacts()),
            ("Flows", crate::views::flows()),
            ("Rooms", crate::views::rooms()),
            ("Computers", crate::views::computers()),
        ];
        let mut checked = 0;
        for (name, view) in views {
            let new = view.max_id() + 1;
            let panes = view.panes();
            for &(from, _) in &panes {
                let mut drags = vec![Dragged {
                    pane: from,
                    tab: None,
                    title: "",
                }];
                drags.extend(view.tabs_of(from).into_iter().map(|tab| Dragged {
                    pane: from,
                    tab: Some(tab),
                    title: "",
                }));
                for dragged in drags {
                    for &(to, _) in &panes {
                        for landing in landings {
                            let mut moved = view.clone();
                            let did = moved.move_to(dragged, to, landing, new);
                            let case = format!(
                                "{name}: pane {} tab {:?} onto pane {to} {landing:?}",
                                dragged.pane, dragged.tab
                            );
                            if did {
                                assert_eq!(held(&moved), held(&view), "{case} lost a component");
                            } else {
                                assert_eq!(
                                    moved, view,
                                    "{case} moved nothing but changed the view"
                                );
                            }
                            assert!(ids_unique(&moved), "{case} gave two panes one id");
                            assert!(
                                every_split_flexes(&moved),
                                "{case} left a split no pane can grow in"
                            );
                            checked += 1;
                        }
                    }
                }
            }
        }
        assert!(checked > 1000, "only {checked} drops were tried");
    }

    #[test]
    fn no_run_of_drops_loses_a_component_or_leaves_space_no_pane_takes() {
        // One drop from a template can't reach a group left with one pane,
        // or a pane already moved twice; a run of drops can. The runs are
        // pseudo-random from a fixed seed, so a failure repeats.
        use super::{Direction, Dragged, Landing};
        let landings = [
            Landing::Tab,
            Landing::Beside(Direction::Left),
            Landing::Beside(Direction::Right),
            Landing::Beside(Direction::Up),
            Landing::Beside(Direction::Down),
        ];
        let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
        let mut pick = move |n: usize| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) as usize) % n
        };
        for (name, start) in [
            ("Focus", focus()),
            ("Transcripts", crate::views::transcripts()),
            ("Fleet", crate::views::fleet()),
            ("Computers", crate::views::computers()),
        ] {
            let components = held(&start);
            let mut view = start;
            for step in 0..600 {
                let panes = view.panes();
                let (from, _) = panes[pick(panes.len())];
                let tabs = view.tabs_of(from);
                let tab = match pick(tabs.len() + 1) {
                    0 => None,
                    i => Some(tabs[i - 1]),
                };
                let (to, _) = panes[pick(panes.len())];
                let landing = landings[pick(landings.len())];
                let dragged = Dragged {
                    pane: from,
                    tab,
                    title: "",
                };
                let before = view.clone();
                let new = view.max_id() + 1;
                let did = view.move_to(dragged, to, landing, new);
                let case = format!(
                    "{name} step {step}: pane {from} tab {tab:?} onto pane {to} {landing:?}"
                );
                assert_eq!(held(&view), components, "{case} lost a component");
                if !did {
                    assert_eq!(view, before, "{case} moved nothing but changed the view");
                }
                assert!(ids_unique(&view), "{case} gave two panes one id");
                assert!(
                    every_split_flexes(&view),
                    "{case} left a split no pane can grow in"
                );
            }
        }
    }

    #[test]
    fn a_split_left_with_only_fixed_panes_lets_its_last_pane_grow() {
        use super::Extent::Px;
        // A column of three fixed heights leaves the space below them empty,
        // with no edge to drag into it.
        let saved = crate::views::templates::column(vec![
            (Node::pane(14, Component::Alfonso), Px(114.)),
            (Node::pane(15, Component::Breakdown), Px(253.)),
            (Node::pane(19, Component::Work), Px(143.)),
        ]);
        let flexed = saved.flexed();
        assert!(every_split_flexes(&flexed));
        let Node::Split { children, .. } = &flexed else {
            panic!("still a split");
        };
        let sizes: Vec<_> = children.iter().map(|c| c.size).collect();
        assert_eq!(sizes, [Px(114.), Px(253.), Fr(1.)]);
        // A view that has a growing pane in every split is left as it is.
        assert_eq!(focus().flexed(), focus());
    }

    #[test]
    fn a_pane_moved_into_another_group_shows_that_group_s_alfonso() {
        use super::{Direction, Dragged, Landing};
        let group = |id, agent: &str, pane: Node| Node::Group {
            id,
            agent: agent.into(),
            root: Box::new(pane),
        };
        let mut view = crate::views::templates::row(vec![
            (
                group(
                    10,
                    "Alma",
                    crate::views::templates::column(vec![
                        (Node::pane(1, Component::Board), Fr(1.)),
                        (Node::pane(2, Component::Transcript), Fr(1.)),
                    ]),
                ),
                Fr(1.),
            ),
            (
                group(20, "Mae", Node::pane(3, Component::Transcript)),
                Fr(1.),
            ),
        ]);
        let board = Dragged {
            pane: 1,
            tab: None,
            title: "",
        };
        assert!(view.move_to(board, 3, Landing::Beside(Direction::Up), 9));
        assert_eq!(view.group_of(1), Some(20));
        assert_eq!(view.group_panes(10), [(2, Component::Transcript)]);
    }

    #[test]
    fn a_chat_counts_only_while_its_transcript_is_drawn() {
        let group = |id, agent: &str, pane: Node| Node::Group {
            id,
            agent: agent.into(),
            root: Box::new(pane),
        };
        let tabbed = |id, shown| Node::Pane {
            id,
            component: shown,
            tabs: vec![Component::Transcript, Component::Artifacts],
            chat_detail: None,
        };
        let view = crate::views::templates::row(vec![
            (
                group(
                    10,
                    "Alma",
                    crate::views::templates::column(vec![
                        (Node::pane(1, Component::Board), Fr(1.)),
                        (tabbed(2, Component::Transcript), Fr(1.)),
                    ]),
                ),
                Fr(1.),
            ),
            (group(20, "Mae", tabbed(3, Component::Artifacts)), Fr(1.)),
            (
                group(30, "Stella", Node::pane(4, Component::Transcript)),
                Fr(1.),
            ),
        ]);
        assert_eq!(
            view.chats(None, None),
            ["Alma", "Stella"],
            "Mae shows its artifacts"
        );
        assert_eq!(
            view.chats(None, Some(30)),
            ["Stella"],
            "a zoomed group draws alone"
        );
        assert_eq!(
            view.chats(Some(1), None),
            Vec::<String>::new(),
            "the zoomed board"
        );
        assert_eq!(view.chats(Some(4), None), ["Stella"]);
    }

    #[test]
    fn a_pane_joins_another_as_tabs_and_comes_out_again() {
        let mut view = crate::views::templates::row(vec![
            (Node::pane(1, Component::Board), Fr(1.)),
            (
                Node::Pane {
                    id: 2,
                    component: Component::Transcript,
                    tabs: vec![Component::Transcript, Component::Artifacts],
                    chat_detail: None,
                },
                Fr(1.),
            ),
        ]);
        assert!(view.join(1, 2));
        // The board left its place, and the tabbed pane gained it, showing it.
        assert_eq!(view.panes(), [(2, Component::Board)]);
        assert_eq!(
            view.tabs_of(2),
            [
                Component::Transcript,
                Component::Artifacts,
                Component::Board
            ]
        );
        // Taking it out puts it beside the pane, which shows the tab before.
        assert!(view.take_out(2, Component::Board, Axis::Row, 3));
        assert_eq!(
            view.panes(),
            [(2, Component::Artifacts), (3, Component::Board)]
        );
        assert_eq!(
            view.tabs_of(2),
            [Component::Transcript, Component::Artifacts]
        );
        // A pane left with one component has no tabs.
        assert!(view.take_out(2, Component::Artifacts, Axis::Row, 4));
        assert!(view.tabs_of(2).is_empty());
        assert_eq!(view.panes()[0], (2, Component::Transcript));
        // A pane holding the component already refuses it, so the moved copy
        // doesn't vanish, and an empty pane has nothing to give.
        let mut view = crate::views::templates::row(vec![
            (Node::pane(1, Component::Board), Fr(1.)),
            (Node::pane(2, Component::Board), Fr(1.)),
            (Node::pane(3, Component::Empty), Fr(1.)),
        ]);
        assert!(!view.join(1, 2));
        assert_eq!(view.panes().len(), 3);
        assert!(view.tabs_of(2).is_empty());
        assert!(!view.join(3, 2));
    }

    #[test]
    fn closing_a_pane_collapses_a_split_left_with_one() {
        let mut view = focus();
        // Pane 3 is the cache strip above the chat; closing it leaves the
        // chat in the strip's column's place.
        assert!(view.close(3));
        let Node::Split { children, .. } = inside(&view) else {
            panic!()
        };
        assert!(matches!(
            children[1].node,
            Node::Pane {
                id: 4,
                component: Component::Chat,
                ..
            }
        ));
        assert_eq!(
            children[1].size,
            Extent::Fr(50.),
            "the survivor lost the split's size"
        );
    }

    #[test]
    fn the_last_pane_empties_rather_than_vanishes() {
        let mut view = Node::pane(1, Component::Board);
        assert!(view.close(1));
        assert_eq!(view, Node::pane(1, Component::Empty));
    }

    #[test]
    fn a_view_saves_and_loads_unchanged() {
        let view = focus();
        let text = serde_json::to_string(&view).unwrap();
        assert_eq!(serde_json::from_str::<Node>(&text).unwrap(), view);
    }

    #[test]
    fn a_component_this_build_does_not_know_loads_as_an_empty_pane() {
        let text = r#"{"type":"pane","id":4,"component":"something_newer"}"#;
        assert_eq!(
            serde_json::from_str::<Node>(text).unwrap(),
            Node::pane(4, Component::Empty)
        );
    }
}
