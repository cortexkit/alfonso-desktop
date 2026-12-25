//! Layout actions independent of the window that draws the panes.

use std::collections::HashMap;

use super::{
    Axis, Child, Direction, Dragged, Edges, Extent, GROUP_MARGIN, Landing, Least, MAX_GROUPS, Node,
    UNMEASURED, edges, fitted, grid,
};

/// The height a framed group leaves above its panes for its header.
pub const GROUP_HEADER: f32 = 30.;
/// How far Shift and an arrow resize a pane before snapping to another gap.
pub const RESIZE_STEP: f32 = 32.;

/// A pane's place in its view, before its inset: left, top, width and
/// height in points, from the view's top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaneRect(pub [f32; 4]);

impl PaneRect {
    /// Its left edge.
    pub fn left(self) -> f32 {
        self.0[0]
    }
    /// Its top edge.
    pub fn top(self) -> f32 {
        self.0[1]
    }
    /// Its right edge.
    pub fn right(self) -> f32 {
        self.0[0] + self.0[2]
    }
    /// Its bottom edge.
    pub fn bottom(self) -> f32 {
        self.0[1] + self.0[3]
    }

    fn center(self) -> [f32; 2] {
        [self.left() + self.0[2] / 2., self.top() + self.0[3] / 2.]
    }

    fn union(self, other: Self) -> Self {
        let x = self.left().min(other.left());
        let y = self.top().min(other.top());
        Self([
            x,
            y,
            self.right().max(other.right()) - x,
            self.bottom().max(other.bottom()) - y,
        ])
    }
}

/// Pane locations and the child sizes used to work them out, by split path.
#[derive(Default)]
pub struct Places {
    /// Where each pane sits, by pane id.
    pub panes: HashMap<u64, PaneRect>,
    /// The length each child of a split was given along the split's axis,
    /// by the split's path in the tree.
    pub splits: HashMap<String, Vec<f32>>,
}

type Shown<'a> = dyn Fn(&Node, Option<&str>) -> bool + 'a;
type Held<'a> = dyn Fn(&str) -> Option<Vec<f32>> + 'a;

/// What a window knows about its tree while drawing it.
pub struct LayoutLook<'a> {
    /// The sizes a split at a path holds, if it has measured them.
    pub held: &'a Held<'a>,
    /// Whether a node shows for an Alfonso.
    pub shown: &'a Shown<'a>,
}

/// The tree drawn in the view and its original path. A zoomed group stays
/// framed and keeps its own split paths; a zoomed pane has no group frame.
pub fn shown_tree(root: &Node, pane: Option<u64>, group: Option<u64>) -> (&Node, String, bool) {
    if let Some((node, path)) = pane.and_then(|id| Some((root.find(id)?, root.path_to(id, "v")?))) {
        return (node, path, false);
    }
    if let Some((node, path)) = group.and_then(|id| Some((root.find(id)?, root.path_to(id, "v")?)))
    {
        return (node, path, true);
    }
    (root, "v".into(), root.groups().len() > 1)
}

/// Where panes sit, from the tree and each split's sizes, not painted bounds.
/// Arrow navigation uses the split tree even when a pane fills the view. A
/// split no view measured shares its length as the window draws it: by its
/// children's planned sizes, none below its least ([`fitted`]).
pub fn pane_places(root: &Node, room: [f32; 2], group: Option<u64>, look: &LayoutLook) -> Places {
    let (node, path, framed) = shown_tree(root, None, group);
    let least = Least::new(node, framed, look.shown, room);
    placed(node, &path, room, look, least)
}

/// Where a quick session's panes sit, as [`pane_places`] says it of a page's:
/// `root` is the panes the window draws, whose least sizes leave room for the
/// headers a quick session forces ([`Least::for_quick`]), among them that of
/// `identity_host`, the pane that names the session.
pub fn quick_pane_places(
    root: &Node,
    identity_host: u64,
    room: [f32; 2],
    look: &LayoutLook,
) -> Places {
    let least = Least::for_quick(root, identity_host, look.shown, room);
    placed(root, "v", room, look, least)
}

fn placed(node: &Node, path: &str, [w, h]: [f32; 2], look: &LayoutLook, least: Least) -> Places {
    let mut places = Places::default();
    let placing = Placing {
        framed: least.framed(),
        look,
        least,
    };
    place(node, path, [0., 0., w, h], None, &placing, &mut places);
    places
}

/// What every node of a tree is placed with.
struct Placing<'a> {
    /// Whether groups are drawn in frames, whose header and margin take room.
    framed: bool,
    look: &'a LayoutLook<'a>,
    least: Least<'a>,
}

fn place(
    node: &Node,
    path: &str,
    [x, y, w, h]: [f32; 4],
    agent: Option<&str>,
    placing: &Placing,
    places: &mut Places,
) {
    let look = placing.look;
    match node {
        Node::Pane { id, .. } => {
            places.panes.insert(*id, PaneRect([x, y, w, h]));
        }
        Node::Group { agent, root, .. } => {
            let (top, margin) = if placing.framed {
                (GROUP_HEADER, GROUP_MARGIN)
            } else {
                (0., 0.)
            };
            let area = [
                x + margin,
                y + margin + top,
                (w - 2. * margin).max(0.),
                (h - top - 2. * margin).max(0.),
            ];
            place(
                root,
                &format!("{path}.g"),
                area,
                Some(agent),
                placing,
                places,
            );
        }
        Node::Split { axis, children } => {
            let shown: Vec<bool> = children
                .iter()
                .map(|c| (look.shown)(&c.node, agent))
                .collect();
            let length = if *axis == Axis::Row { w } else { h };
            let sizes = (look.held)(path)
                .filter(|sizes| {
                    sizes.len() == children.len()
                        && sizes
                            .iter()
                            .zip(&shown)
                            .all(|(size, shown)| !*shown || *size != UNMEASURED)
                })
                .unwrap_or_else(|| {
                    let least = placing.least.lengths(children, *axis, agent);
                    fitted(children, &shown, &least, length)
                });
            let mut at = 0.;
            for (i, child) in children.iter().enumerate().filter(|(i, _)| shown[*i]) {
                let size = sizes[i];
                let area = match axis {
                    Axis::Row => [x + at, y, size, h],
                    Axis::Column => [x, y + at, w, size],
                };
                place(
                    &child.node,
                    &format!("{path}.{i}"),
                    area,
                    agent,
                    placing,
                    places,
                );
                at += size;
            }
            places.splits.insert(path.into(), sizes);
        }
    }
}

/// Of the panes wholly on that side, picks the one with the least distance
/// ahead plus twice the distance off to the side.
pub fn nearest_pane(
    places: &HashMap<u64, PaneRect>,
    from: u64,
    direction: Direction,
) -> Option<u64> {
    let from_place = *places.get(&from)?;
    let [x, y] = from_place.center();
    places
        .iter()
        .filter(|(id, b)| {
            **id != from
                && match direction {
                    Direction::Left => b.right() <= from_place.left() + 1.,
                    Direction::Right => b.left() >= from_place.right() - 1.,
                    Direction::Up => b.bottom() <= from_place.top() + 1.,
                    Direction::Down => b.top() >= from_place.bottom() - 1.,
                }
        })
        .min_by(|(_, a), (_, b)| {
            let distance = |r: &PaneRect| {
                let [cx, cy] = r.center();
                let dx = (cx - x).abs();
                let dy = (cy - y).abs();
                match direction {
                    Direction::Left | Direction::Right => dx + 2. * dy,
                    Direction::Up | Direction::Down => dy + 2. * dx,
                }
            };
            distance(a).total_cmp(&distance(b))
        })
        .map(|(id, _)| *id)
}

/// Moves focus toward another pane, or starts at the first pane if focus
/// was outside the placed panes.
pub fn focus_toward(
    root: &Node,
    placed: &Places,
    from: Option<u64>,
    direction: Direction,
) -> Option<u64> {
    match from.filter(|id| placed.panes.contains_key(id)) {
        Some(from) => nearest_pane(&placed.panes, from, direction),
        None => root.panes().first().map(|(id, _)| *id),
    }
}

/// Records the lengths a split measured without changing fixed sizes into
/// shares or saving placeholders the split never measured.
pub fn take_sizes(node: &mut Node, path: &str, held: &Held<'_>) {
    match node {
        Node::Pane { .. } => {}
        Node::Group { root, .. } => take_sizes(root, &format!("{path}.g"), held),
        Node::Split { children, .. } => {
            if let Some(sizes) = held(path).filter(|sizes| sizes.len() == children.len()) {
                for (child, size) in children.iter_mut().zip(sizes) {
                    if size >= 1. && size != UNMEASURED {
                        child.size = match child.size {
                            Extent::Px(_) => Extent::Px(size),
                            Extent::Fr(_) => Extent::Fr(size),
                        };
                    }
                }
            }
            for (i, child) in children.iter_mut().enumerate() {
                take_sizes(&mut child.node, &format!("{path}.{i}"), held);
            }
        }
    }
}

/// The split and child to resize in this direction.
pub fn resize_target(root: &Node, pane: u64, direction: Direction) -> Option<(String, usize)> {
    let axis = match direction {
        Direction::Left | Direction::Right => Axis::Row,
        Direction::Up | Direction::Down => Axis::Column,
    };
    root.ancestor_along(pane, axis, "v")
}

/// The new size for the focused child and the gap whose position will change.
/// The size may be below the child's least, or take more than its neighbour
/// can give: the move of the gap ([`super::drag_gap`]) stops it there.
pub fn resize_step(
    sizes: &[f32],
    index: usize,
    direction: Direction,
    by: f32,
    edges: Option<&Edges>,
) -> Option<(usize, f32)> {
    let size = *sizes.get(index)?;
    let grow = matches!(direction, Direction::Right | Direction::Down);
    // The last child grows by moving the gap before it in the other direction.
    let last = index > 0 && index + 1 == sizes.len();
    let gap = if last { index - 1 } else { index };
    let towards = if grow != last { by } else { -by };
    let moved = edges.map_or(towards, |edges| edges.step(gap, towards));
    let next = if last { size - moved } else { size + moved };
    Some((gap, next.max(0.)))
}

/// The divider on the side of pane `pane` that `direction` points to: the
/// path of the split it is in, and the child it comes after. That split is
/// the nearest one, going out from the pane, that runs along the direction
/// and has another child on that side; a pane at that edge of the view has
/// none. Every pane of `root` is taken to be in sight.
///
/// [`resize_target`] and [`resize_step`] pick another divider for a pane that
/// ends its split: they move the one on its other side.
pub fn edge_toward(root: &Node, pane: u64, direction: Direction) -> Option<(String, usize)> {
    edge_within(root, pane, direction, "v")?
}

/// [`edge_toward`] among the splits of `node`, which is at `path`. None where
/// it doesn't hold the pane, and an inner none where it does but any divider
/// on that side is further out.
fn edge_within(
    node: &Node,
    pane: u64,
    direction: Direction,
    path: &str,
) -> Option<Option<(String, usize)>> {
    match node {
        Node::Pane { id, .. } => (*id == pane).then_some(None),
        Node::Group { root, .. } => edge_within(root, pane, direction, &format!("{path}.g")),
        Node::Split { axis, children } => children.iter().enumerate().find_map(|(at, child)| {
            let inner = edge_within(&child.node, pane, direction, &format!("{path}.{at}"))?;
            let own = || {
                let (along, gap) = match direction {
                    Direction::Left => (Axis::Row, at.checked_sub(1)),
                    Direction::Right => (Axis::Row, Some(at)),
                    Direction::Up => (Axis::Column, at.checked_sub(1)),
                    Direction::Down => (Axis::Column, Some(at)),
                };
                gap.filter(|gap| *axis == along && gap + 1 < children.len())
                    .map(|gap| (path.to_owned(), gap))
            };
            Some(inner.or_else(own))
        }),
    }
}

/// How far one keyboard step moves the divider after child `gap` the way
/// `direction` points, signed: [`RESIZE_STEP`], or a little more or less to
/// line up with a divider beside it ([`Edges::step`]), and no further than
/// the child it moves into can give before its least length in `least`. None
/// where it can't move that way at all.
pub fn edge_step(
    sizes: &[f32],
    least: &[f32],
    gap: usize,
    direction: Direction,
    edges: Option<&Edges>,
) -> Option<f32> {
    let (by, giving) = match direction {
        Direction::Left | Direction::Up => (-RESIZE_STEP, gap),
        Direction::Right | Direction::Down => (RESIZE_STEP, gap + 1),
    };
    let by = edges.map_or(by, |edges| edges.step(gap, by));
    let room = sizes.get(giving)? - least.get(giving)?;
    // Less than half a point is what rounding leaves at a stop.
    (room > 0.5).then(|| by.abs().min(room) * by.signum())
}

/// Indices of the neighbouring splits in the same parent, aligned with this split.
pub fn beside_indices(
    children: &[Child],
    index: usize,
    along: Axis,
) -> impl Iterator<Item = usize> + '_ {
    [index.checked_sub(1), Some(index + 1)].into_iter().flatten().filter(move |&i| {
        matches!(children.get(i).map(|child| &child.node), Some(Node::Split { axis, .. }) if *axis == along)
    })
}

/// Gap positions for a keyboard resize, from the sizes of this split and
/// its neighbours. A group header separates the splits on either side of it.
pub fn resize_edges(root: &Node, path: &str, look: &LayoutLook) -> Option<Edges> {
    let (mut node, mut at, mut agent) = (root, String::from("v"), None);
    let mut parent = None;
    for step in path.split('.').skip(1) {
        match (node, step) {
            (
                Node::Group {
                    agent: owner, root, ..
                },
                "g",
            ) => {
                agent = Some(owner.as_str());
                parent = None;
                node = root;
            }
            (Node::Split { axis, children }, index) => {
                let index = index.parse::<usize>().ok()?;
                parent = Some((*axis, children, at.clone(), index));
                node = &children.get(index)?.node;
            }
            _ => return None,
        }
        at = format!("{at}.{step}");
    }
    let Node::Split { axis, children } = node else {
        return None;
    };
    let shown = |children: &[Child]| {
        children
            .iter()
            .map(|c| (look.shown)(&c.node, agent))
            .collect::<Vec<_>>()
    };
    let beside = match parent {
        Some((outer, siblings, outer_path, index)) if outer != *axis => {
            beside_indices(siblings, index, *axis)
                .filter_map(|i| {
                    let sibling = &siblings[i].node;
                    let Node::Split { children, .. } = sibling else {
                        return None;
                    };
                    (look.shown)(sibling, agent).then_some(())?;
                    Some(((look.held)(&format!("{outer_path}.{i}"))?, shown(children)))
                })
                .collect()
        }
        _ => Vec::new(),
    };
    edges((&(look.held)(path)?, &shown(children)), &beside)
}

/// A group's last pane takes the group with it if another group remains.
pub fn group_emptied_by(root: &Node, pane: u64) -> Option<u64> {
    root.group_of(pane)
        .filter(|group| root.group_panes(*group).len() == 1 && root.groups().len() > 1)
}

/// Closes a pane within its group, focusing the pane that takes its place in
/// reading order, or the last pane if it was last.
pub fn close_pane(root: &mut Node, pane: u64) -> Option<u64> {
    let at = root.panes().iter().position(|(id, _)| *id == pane)?;
    root.close(pane).then_some(())?;
    let panes = root.panes();
    panes
        .get(at.min(panes.len().saturating_sub(1)))
        .map(|(id, _)| *id)
}

/// The emptied group, if a whole pane leaves it by pointer.
pub fn group_emptied_by_drop(root: &Node, dragged: Dragged, target: u64) -> Option<u64> {
    (dragged.tab.is_none()).then_some(())?;
    group_emptied_by(root, dragged.pane).filter(|group| root.group_of(target) != Some(*group))
}

pub(super) fn drop_pane_with_id(
    root: &mut Node,
    dragged: Dragged,
    target: u64,
    landing: Landing,
    new: u64,
) -> Option<u64> {
    root.move_to(dragged, target, landing, new).then_some(())?;
    Some(match (dragged.tab, landing) {
        (_, Landing::Tab) => target,
        (None, Landing::Beside(_)) => dragged.pane,
        (Some(_), Landing::Beside(_)) => new,
    })
}

/// The group that holds focus, had it last, shows the current Alfonso, or is first.
pub fn focused_group(
    root: &Node,
    pane: Option<u64>,
    last: Option<u64>,
    agent: Option<&str>,
) -> Option<u64> {
    let groups = root.groups();
    pane.and_then(|pane| root.group_of(pane))
        .or_else(|| last.filter(|last| groups.iter().any(|(id, _)| id == last)))
        .or_else(|| {
            groups
                .iter()
                .find(|(_, name)| Some(name.as_str()) == agent)
                .map(|(id, _)| *id)
        })
        .or_else(|| groups.first().map(|(id, _)| *id))
}

/// Focus a group's transcript if it has one, or its first pane otherwise.
pub fn group_focus(root: &Node, group: u64) -> Option<u64> {
    let panes = root.group_panes(group);
    panes
        .iter()
        .find(|(_, c)| c.is_chat())
        .or(panes.first())
        .map(|(id, _)| *id)
}

/// The axis along which a group has more room for a new neighbour.
pub fn longer_side(root: &Node, group: u64, places: &Places) -> Axis {
    let area = root
        .group_panes(group)
        .iter()
        .filter_map(|(pane, _)| places.panes.get(pane).copied())
        .reduce(PaneRect::union);
    match area {
        Some(PaneRect([_, _, w, h])) if h > w => Axis::Column,
        _ => Axis::Row,
    }
}

pub(super) fn add_group_with_id(
    root: &mut Node,
    from: u64,
    agent: &str,
    axis: Axis,
    first: u64,
) -> Option<u64> {
    if root.groups().len() >= MAX_GROUPS {
        return None;
    }
    let copy = root.find(from).and_then(Node::group_root)?;
    // The copy's nodes and its containing group must fit in the reserved range.
    first
        .checked_add((copy.panes().len() + copy.groups().len()) as u64)?
        .checked_add(1)?;
    let mut next = first - 1;
    let copy = copy.renumbered(&mut next);
    next += 1;
    let group = Node::Group {
        id: next,
        agent: agent.into(),
        root: Box::new(copy),
    };
    if root.placed_by_count() {
        let mut groups = root.group_nodes();
        let at = groups
            .iter()
            .position(|g| g.id() == Some(from))
            .map_or(groups.len(), |i| i + 1);
        groups.insert(at, group);
        *root = grid(groups);
    } else if !root.insert_beside(from, group, axis) {
        return None;
    }
    Some(next)
}

/// Removes a group, rebuilding the grid if the view still arranges its
/// groups automatically instead of giving them manually chosen sizes.
pub fn remove_group(root: &mut Node, group: u64) -> bool {
    if root.groups().len() <= 1 {
        return false;
    }
    if root.placed_by_count() {
        *root = grid(
            root.group_nodes()
                .into_iter()
                .filter(|g| g.id() != Some(group))
                .collect(),
        );
        true
    } else {
        root.remove_group(group)
    }
}

/// Focus returns to the last group if it remains, or the first one left.
pub fn group_after_removal(root: &Node, group: u64, last: Option<u64>) -> Option<u64> {
    focused_group(root, None, last.filter(|last| *last != group), None)
}

/// Window-local zoom choices. They never change the saved tree.
#[derive(Clone, Copy, Default)]
pub struct Zoom {
    /// The pane shown alone, filling the view with no group frame.
    pub pane: Option<u64>,
    /// The group shown alone, still in its frame.
    pub group: Option<u64>,
}

impl Zoom {
    /// Shows the focused pane alone, or everything again when a pane was
    /// alone. A place whose layout is fixed has no pane zoom. Either way a
    /// group shown alone is let go: only one zoom holds at a time.
    pub fn toggle_pane(&mut self, focused: Option<u64>, fixed: bool) {
        self.group = None;
        self.pane = if self.pane.is_none() && !fixed {
            focused
        } else {
            None
        };
    }

    /// Shows the focused group alone, or every group again when one was
    /// alone. A view with one group has nothing to set apart.
    pub fn toggle_group(&mut self, root: &Node, focused: Option<u64>) {
        self.pane = None;
        self.group = if self.group.is_none() {
            focused.filter(|_| root.groups().len() > 1)
        } else {
            None
        };
    }

    /// Lets go of a zoom whose pane or group is no longer in the tree, as
    /// after a close, an undo or a reset.
    pub fn retain(&mut self, root: &Node) {
        self.pane = self
            .pane
            .filter(|&id| matches!(root.find(id), Some(Node::Pane { .. })));
        self.group = self
            .group
            .filter(|&id| matches!(root.find(id), Some(Node::Group { .. })));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::{Component, focus};

    /// Where the Focus view's panes sit in a 1440 x 868 view, with the
    /// middle column's split holding `middle`, if anything.
    fn focus_places(middle: Option<Vec<f32>>) -> (Node, HashMap<u64, PaneRect>) {
        let root = focus();
        let held = |path: &str| (path == "v.g.1").then(|| middle.clone()).flatten();
        let look = LayoutLook {
            held: &held,
            shown: &|_, _| true,
        };
        let places = pane_places(&root, [1440., 868.], None, &look).panes;
        (root, places)
    }

    fn pane_of(root: &Node, component: Component) -> u64 {
        root.panes()
            .into_iter()
            .find(|(_, c)| *c == component)
            .unwrap()
            .0
    }

    #[test]
    fn arrows_reach_the_pane_beside_or_below_in_the_focus_view() {
        let (root, places) = focus_places(None);
        let id = |component| pane_of(&root, component);
        assert_eq!(
            places[&id(Component::Cache)].bottom(),
            places[&id(Component::Chat)].top(),
            "the cache strip sits right above the chat"
        );
        let go = |from, direction| nearest_pane(&places, id(from), direction);
        assert_eq!(
            go(Component::Cache, Direction::Down),
            Some(id(Component::Chat))
        );
        assert_eq!(
            go(Component::Alfonso, Direction::Right),
            Some(id(Component::Cache))
        );
        assert_eq!(
            go(Component::Alfonso, Direction::Down),
            Some(id(Component::Board))
        );
        assert_eq!(
            go(Component::Chat, Direction::Left),
            Some(id(Component::Board))
        );
        assert_eq!(go(Component::Cache, Direction::Up), None);
        assert_eq!(
            go(Component::Cache, Direction::Right),
            Some(id(Component::Notes))
        );
        assert_eq!(
            go(Component::Notes, Direction::Down),
            Some(id(Component::Context))
        );
    }

    /// Two pairs of panes along `axis`, 1 and 2 then 3 and 4, in a split that
    /// runs the same way.
    fn two_pairs(axis: Axis) -> Node {
        let split = |children: Vec<Node>| Node::Split {
            axis,
            children: children
                .into_iter()
                .map(|node| Child {
                    node,
                    size: Extent::Fr(1.),
                })
                .collect(),
        };
        let pane = |id| Node::pane(id, Component::Context);
        split(vec![
            split(vec![pane(1), pane(2)]),
            split(vec![pane(3), pane(4)]),
        ])
    }

    #[test]
    fn a_panes_edge_is_the_nearest_divider_on_the_side_pointed_to() {
        for (axis, back, on, across) in [
            (
                Axis::Row,
                Direction::Left,
                Direction::Right,
                [Direction::Up, Direction::Down],
            ),
            (
                Axis::Column,
                Direction::Up,
                Direction::Down,
                [Direction::Left, Direction::Right],
            ),
        ] {
            let root = two_pairs(axis);
            let edge = |pane, direction| edge_toward(&root, pane, direction);
            let at = |path: &str| Some((path.to_owned(), 0));
            assert_eq!(edge(1, back), None);
            assert_eq!(edge(1, on), at("v.0"));
            assert_eq!(edge(2, back), at("v.0"));
            assert_eq!(edge(2, on), at("v"));
            assert_eq!(edge(3, back), at("v"));
            assert_eq!(edge(3, on), at("v.1"));
            assert_eq!(edge(4, back), at("v.1"));
            assert_eq!(edge(4, on), None);
            for direction in across {
                assert_eq!(edge(2, direction), None);
            }
            assert_eq!(edge(9, on), None, "no such pane");
            // Panes shown alone, as a zoom draws one, have no divider.
            assert_eq!(edge_toward(root.find(2).unwrap(), 2, on), None);
        }
    }

    #[test]
    fn a_panes_edge_in_a_page_is_named_by_the_pages_own_paths() {
        let root = focus();
        let chat = pane_of(&root, Component::Chat);
        assert_eq!(
            edge_toward(&root, chat, Direction::Up),
            Some(("v.g.1".to_owned(), 0))
        );
        assert_eq!(
            edge_toward(&root, chat, Direction::Right),
            Some(("v.g".to_owned(), 1))
        );
        assert_eq!(edge_toward(&root, chat, Direction::Down), None);
    }

    #[test]
    fn an_edge_moves_one_step_as_far_as_the_pane_it_moves_into_can_give() {
        let step =
            |sizes: &[f32], direction| edge_step(sizes, &[200., 200., 200.], 1, direction, None);
        assert_eq!(step(&[300., 300., 300.], Direction::Right), Some(32.));
        assert_eq!(step(&[300., 300., 300.], Direction::Up), Some(-32.));
        // What is left of the room, and then nothing, though the child at the
        // other end of the split has room to spare.
        assert_eq!(step(&[900., 300., 210.], Direction::Down), Some(10.));
        assert_eq!(step(&[900., 210., 300.], Direction::Left), Some(-10.));
        assert_eq!(step(&[900., 300., 200.], Direction::Right), None);
        assert_eq!(step(&[900., 200.3, 300.], Direction::Left), None);
        // One already below its least gives nothing either.
        assert_eq!(step(&[900., 300., 120.], Direction::Right), None);
        assert_eq!(edge_step(&[300.], &[200.], 0, Direction::Right, None), None);
    }

    #[test]
    fn an_edge_stops_in_line_with_one_beside_it() {
        let own = [300., 300.];
        let edges = |beside: f32| {
            edges(
                (&own, &[true, true]),
                &[(vec![beside, 600. - beside], vec![true, true])],
            )
            .unwrap()
        };
        let step =
            |beside, direction| edge_step(&own, &[40., 40.], 0, direction, Some(&edges(beside)));
        assert_eq!(step(312., Direction::Right), Some(12.), "passing it");
        assert_eq!(step(338., Direction::Right), Some(38.), "near it");
        assert_eq!(step(338., Direction::Left), Some(-32.), "going away");
    }

    #[test]
    fn a_split_s_measured_sizes_place_its_panes() {
        let (root, places) = focus_places(Some(vec![120., 748.]));
        assert_eq!(places[&pane_of(&root, Component::Cache)].bottom(), 120.);
        // A child the split never measured leaves the planned sizes in force.
        let (root, places) = focus_places(Some(vec![UNMEASURED, 768.]));
        assert_eq!(places[&pane_of(&root, Component::Cache)].bottom(), 48.);
    }
}
