//! The least room a pane is drawn in, and how a split shares its length so
//! that no pane gets less than that, whatever sizes the page saved.
//!
//! Each component names the least size its pane is drawn at
//! ([`Component::least_size`](crate::views::Component::least_size)). A tabbed pane takes the largest of its tabs',
//! a split adds its children's up along its axis and takes the largest across
//! it, and a framed group adds its header and margin. A split laid out in less
//! than that gives every pane the same share of its least instead, which only
//! happens on a screen smaller than the page.

use super::interaction::drop_pane_with_id;
use super::{
    Axis, Child, Dragged, Extent, GROUP_HEADER, Landing, Node, PANE_HEADER, STRIP,
    group_emptied_by_drop, planned, remove_group, shown_tree,
};

/// The room kept round each pane's sheet on every side. Between two panes
/// the two insets make the gap a divider lies over, so a split needs no room
/// of its own for its dividers.
pub const PANE_INSET: f32 = 4.;

/// The margin round a framed group, on every side, which keeps neighbouring
/// groups apart.
pub const GROUP_MARGIN: f32 = 3.;

/// Whether a node shows for an Alfonso. One that doesn't is laid out at no
/// size, so it needs no room.
pub type ShownFn<'a> = dyn Fn(&Node, Option<&str>) -> bool + 'a;

/// Which of a width and height pair runs along `axis`.
fn along(axis: Axis) -> usize {
    match axis {
        Axis::Row => 0,
        Axis::Column => 1,
    }
}

/// The least width and height `node` is drawn in, in points: each pane's
/// least size with its inset round it, and a framed group's header and
/// margin round its panes. `agent` is the Alfonso of the group `node` sits
/// in, if any, which decides what shows.
fn unscaled(
    node: &Node,
    agent: Option<&str>,
    framed: bool,
    shown: &ShownFn,
    identity_host: Option<u64>,
) -> [f32; 2] {
    match node {
        Node::Pane {
            id,
            component,
            tabs,
            ..
        } => {
            let [w, mut h] = tabs
                .iter()
                .chain([component])
                .map(|tab| tab.least_size())
                .fold([0f32; 2], |[w, h], [x, y]| [w.max(x), h.max(y)]);
            if identity_host.is_some_and(|host| host == *id || !tabs.is_empty()) {
                // A forced header must leave room for a strip below it. Taller
                // components already allow for their headers in their least size.
                h = h.max(STRIP + PANE_HEADER);
            }
            [w + 2. * PANE_INSET, h + 2. * PANE_INSET]
        }
        Node::Group { agent, root, .. } => {
            let [w, h] = unscaled(root, Some(agent), framed, shown, identity_host);
            if framed {
                [w + 2. * GROUP_MARGIN, h + GROUP_HEADER + 2. * GROUP_MARGIN]
            } else {
                [w, h]
            }
        }
        Node::Split { axis, children } => {
            let along = along(*axis);
            children
                .iter()
                .filter(|child| shown(&child.node, agent))
                .map(|child| unscaled(&child.node, agent, framed, shown, identity_host))
                .fold([0f32; 2], |mut total, size| {
                    total[along] += size[along];
                    total[1 - along] = total[1 - along].max(size[1 - along]);
                    total
                })
        }
    }
}

/// The least width and height the tree `root` is drawn in, its groups in
/// frames if `framed`.
pub fn least_size(root: &Node, framed: bool, shown: &ShownFn) -> [f32; 2] {
    unscaled(root, None, framed, shown, None)
}

/// How a tree's least sizes are worked out where it is drawn.
#[derive(Clone, Copy)]
pub struct Least<'a> {
    /// Whether the tree's groups are drawn in frames, which take room.
    framed: bool,
    /// Whether a node shows for an Alfonso.
    shown: &'a ShownFn<'a>,
    /// The pane whose header names the quick session and its computer.
    /// None means ordinary page sizing.
    identity_host: Option<u64>,
    /// What every least width and height is multiplied by: 1, or less on an
    /// axis where the room is smaller than the whole tree's least size, so
    /// each pane gives up the same share of its least and the tree still
    /// fits.
    scale: [f32; 2],
}

impl<'a> Least<'a> {
    /// The least sizes of the tree `root` drawn in a view `room` big. A room
    /// not measured yet, as before the first frame, scales nothing.
    pub fn new(root: &Node, framed: bool, shown: &'a ShownFn<'a>, room: [f32; 2]) -> Self {
        Self::measure(root, framed, shown, room, None)
    }

    /// The least sizes of a projected quick session. Tabs and the pane naming
    /// the session and its computer require a header even on a strip.
    pub fn for_quick(
        root: &Node,
        identity_host: u64,
        shown: &'a ShownFn<'a>,
        room: [f32; 2],
    ) -> Self {
        Self::measure(root, false, shown, room, Some(identity_host))
    }

    fn measure(
        root: &Node,
        framed: bool,
        shown: &'a ShownFn<'a>,
        room: [f32; 2],
        identity_host: Option<u64>,
    ) -> Self {
        let whole = unscaled(root, None, framed, shown, identity_host);
        let scale = [0, 1].map(|i| {
            if room[i] > 0. && whole[i] > room[i] {
                room[i] / whole[i]
            } else {
                1.
            }
        });
        Self {
            framed,
            shown,
            identity_host,
            scale,
        }
    }

    /// Whether the tree's groups are drawn in frames.
    pub fn framed(&self) -> bool {
        self.framed
    }

    /// The least width and height of `node`, which sits in the group about
    /// `agent` if any.
    pub fn of(&self, node: &Node, agent: Option<&str>) -> [f32; 2] {
        let [w, h] = unscaled(node, agent, self.framed, self.shown, self.identity_host);
        [w * self.scale[0], h * self.scale[1]]
    }

    /// The least length along `axis` of each of a split's `children`: none
    /// for a child that doesn't show.
    pub fn lengths(&self, children: &[Child], axis: Axis, agent: Option<&str>) -> Vec<f32> {
        children
            .iter()
            .map(|child| {
                if (self.shown)(&child.node, agent) {
                    self.of(&child.node, agent)[along(axis)]
                } else {
                    0.
                }
            })
            .collect()
    }
}

/// The length each child of a split `length` long is drawn at: its planned
/// size ([`planned`]), except that no shown child gets less than its least
/// length in `least`.
///
/// A child below its least gets its least, and the room comes from the
/// children with shares, in proportion to their shares, none of them going
/// below its own least. A fixed child keeps its size unless the shares alone
/// can't give the room; then the fixed children give it up in proportion to
/// their sizes, down to their least. This is how the window's flex layout
/// shares a split whose children have these least sizes, so the sizes here
/// are the ones drawn. When the children's least lengths add up to more than
/// `length`, as only on a screen smaller than the page, each gets the same
/// share of its least.
pub fn fitted(children: &[Child], shown: &[bool], least: &[f32], length: f32) -> Vec<f32> {
    let mut sizes = planned(children, shown, length);
    if least.len() != children.len() || shown.len() != children.len() {
        return sizes;
    }
    let showing: Vec<usize> = (0..children.len()).filter(|&i| shown[i]).collect();
    let total: f32 = showing.iter().map(|&i| least[i]).sum();
    if total > length {
        let share = if total > 0. { length / total } else { 0. };
        for &i in &showing {
            sizes[i] = least[i] * share;
        }
        return sizes;
    }
    // Every fixed child as it would be drawn alone: its size, or its least
    // if that is more.
    let fixed = |i: usize| match children[i].size {
        Extent::Px(points) => Some(points.max(least[i])),
        Extent::Fr(_) => None,
    };
    let wanted: f32 = showing.iter().map(|&i| fixed(i).unwrap_or(least[i])).sum();
    if wanted <= length {
        // The fixed children keep their sizes; those with shares split the
        // rest.
        let mut open = Vec::new();
        let mut taken = 0.;
        for &i in &showing {
            match fixed(i) {
                Some(size) => {
                    sizes[i] = size;
                    taken += size;
                }
                None => open.push(i),
            }
        }
        let share = |i: usize| match children[i].size {
            Extent::Fr(f) => f.max(0.),
            Extent::Px(_) => 0.,
        };
        share_out(&mut sizes, &mut open, least, length - taken, share);
    } else {
        // The children with shares take their least; the fixed ones give up
        // what is still over, in proportion to their sizes.
        let mut open = Vec::new();
        let mut taken = 0.;
        for &i in &showing {
            match (children[i].size, fixed(i)) {
                (Extent::Px(points), Some(_)) if points > least[i] => open.push(i),
                (_, size) => {
                    sizes[i] = size.unwrap_or(least[i]);
                    taken += sizes[i];
                }
            }
        }
        let weight = |i: usize| match children[i].size {
            Extent::Px(points) => points,
            Extent::Fr(_) => 0.,
        };
        shrink_to(&mut sizes, &mut open, least, length - taken, weight);
    }
    sizes
}

/// Shares `left` points among the children `open` in proportion to their
/// `weight`, equally if every weight is nought. A child whose share would
/// fall below its least takes its least, and the rest is shared again among
/// the others.
fn share_out(
    sizes: &mut [f32],
    open: &mut Vec<usize>,
    least: &[f32],
    mut left: f32,
    weight: impl Fn(usize) -> f32,
) {
    while !open.is_empty() {
        let total: f32 = open.iter().map(|&i| weight(i)).sum();
        let part = |i: usize| {
            if total > 0. {
                left * weight(i) / total
            } else {
                left / open.len() as f32
            }
        };
        let under: Vec<usize> = open
            .iter()
            .copied()
            .filter(|&i| part(i) < least[i])
            .collect();
        if under.is_empty() {
            for &i in open.iter() {
                sizes[i] = part(i);
            }
            return;
        }
        for i in under {
            sizes[i] = least[i];
            left -= least[i];
            open.retain(|&o| o != i);
        }
    }
}

/// Fits the children `open` into `room` points, each giving up the room
/// still over in proportion to its `weight` from the size it would take
/// alone, none going below its least.
fn shrink_to(
    sizes: &mut [f32],
    open: &mut Vec<usize>,
    least: &[f32],
    mut room: f32,
    weight: impl Fn(usize) -> f32,
) {
    while !open.is_empty() {
        let over: f32 = open.iter().map(|&i| weight(i)).sum::<f32>() - room;
        let total: f32 = open.iter().map(|&i| weight(i)).sum();
        let part = |i: usize| {
            if total > 0. {
                weight(i) - over * weight(i) / total
            } else {
                least[i]
            }
        };
        let under: Vec<usize> = open
            .iter()
            .copied()
            .filter(|&i| part(i) < least[i])
            .collect();
        if under.is_empty() {
            for &i in open.iter() {
                sizes[i] = part(i);
            }
            return;
        }
        for i in under {
            sizes[i] = least[i];
            room -= least[i];
            open.retain(|&o| o != i);
        }
    }
}

/// Moves the gap after child `at` of a split by `by` points, giving the room
/// to one neighbour and taking it from the other. The gap stops where either
/// neighbour would go below its least length in `least`; one already below
/// it, as on a screen smaller than the page, only grows. `sizes` are the
/// children's lengths when the drag began. Every child's size is then kept
/// as the points it draws at.
pub fn drag_gap(children: &mut [Child], sizes: &[f32], least: &[f32], at: usize, by: f32) {
    let (Some(&before), Some(&after)) = (sizes.get(at), sizes.get(at + 1)) else {
        return;
    };
    let floor = |i: usize, size: f32| least.get(i).copied().unwrap_or(0.).min(size);
    let low = floor(at, before) - before;
    let high = after - floor(at + 1, after);
    let by = by.clamp(low, high.max(low));
    for (index, (child, &size)) in children.iter_mut().zip(sizes).enumerate() {
        let size = match index {
            i if i == at => size + by,
            i if i == at + 1 => size - by,
            _ => size,
        };
        child.size = match child.size {
            Extent::Px(_) => Extent::Px(size),
            Extent::Fr(_) => Extent::Fr(size),
        };
    }
}

/// Whether dropping `dragged` on pane `target` leaves every pane of the tree
/// shown (the whole page, or the group `group` alone) at least its least
/// size in a view `room` big. A drop that would need more room than the view
/// has on an axis is refused, unless the page already needed that much
/// before it, as on a screen smaller than the page; a room not measured yet
/// refuses nothing. A drop the tree can't make passes here: it is refused
/// where it is made.
pub fn drop_fits(
    root: &Node,
    dragged: Dragged,
    target: u64,
    landing: Landing,
    group: Option<u64>,
    room: [f32; 2],
) -> bool {
    let mut after = root.clone();
    let emptied = group_emptied_by_drop(root, dragged, target);
    if drop_pane_with_id(&mut after, dragged, target, landing, root.max_id() + 1).is_none() {
        return true;
    }
    if let Some(emptied) = emptied {
        remove_group(&mut after, emptied);
    }
    let all = |_: &Node, _: Option<&str>| true;
    let least = |root: &Node| {
        let (tree, _, framed) = shown_tree(root, None, group);
        least_size(tree, framed, &all)
    };
    let (was, will) = (least(root), least(&after));
    (0..2).all(|i| room[i] <= 0. || will[i] <= room[i] + 0.5 || will[i] <= was[i])
}

/// The least content size of a window showing the tree `root`: its least
/// size and the window's own frame round it (`frame`, the room the title
/// bar, the rail and the rest take), never below `floor`, and never above
/// `screen`, the room the window's display leaves for windows.
pub fn window_least(
    root: &Node,
    framed: bool,
    frame: [f32; 2],
    floor: [f32; 2],
    screen: [f32; 2],
) -> [f32; 2] {
    let all = |_: &Node, _: Option<&str>| true;
    let tree = least_size(root, framed, &all);
    [0, 1].map(|i| (tree[i] + frame[i]).max(floor[i]).min(screen[i]))
}

#[cfg(test)]
#[path = "minimum_tests.rs"]
mod tests;
