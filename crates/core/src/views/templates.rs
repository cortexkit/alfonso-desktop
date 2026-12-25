use super::{Axis, Child, Component, Extent, Node};
use Extent::{Fr, Px};

/// Children laid out side by side.
pub fn row(children: Vec<(Node, Extent)>) -> Node {
    Node::Split {
        axis: Axis::Row,
        children: children
            .into_iter()
            .map(|(node, size)| Child { node, size })
            .collect(),
    }
}

/// Children laid out from top to bottom.
pub fn column(children: Vec<(Node, Extent)>) -> Node {
    Node::Split {
        axis: Axis::Column,
        children: children
            .into_iter()
            .map(|(node, size)| Child { node, size })
            .collect(),
    }
}

/// Builds a default view, numbering its panes from 1 in reading order.
struct Ids(u64);

impl Ids {
    fn pane(&mut self, component: Component) -> Node {
        self.0 += 1;
        Node::pane(self.0, component)
    }

    /// A pane that switches between `tabs`, showing the first.
    fn tabbed(&mut self, tabs: &[Component]) -> Node {
        self.0 += 1;
        Node::Pane {
            id: self.0,
            component: tabs[0],
            tabs: tabs.to_vec(),
            chat_detail: None,
        }
    }

    /// A group about the Alfonso in focus, holding `root`.
    fn group(&mut self, root: Node) -> Node {
        self.0 += 1;
        Node::Group {
            id: self.0,
            agent: String::new(),
            root: Box::new(root),
        }
    }
}

/// The most groups a view holds.
pub const MAX_GROUPS: usize = 8;

/// Groups placed by count, as a view places them until the person arranges
/// them: up to three side by side, then two rows, the first taking the extra
/// one.
pub fn grid(groups: Vec<Node>) -> Node {
    fn line(mut nodes: Vec<Node>) -> Node {
        if nodes.len() == 1 {
            return nodes.remove(0);
        }
        row(nodes.into_iter().map(|node| (node, Fr(1.))).collect())
    }
    debug_assert!(!groups.is_empty(), "a view keeps at least one group");
    if groups.len() <= 3 {
        return line(groups);
    }
    let mut top = groups;
    let bottom = top.split_off(top.len().div_ceil(2));
    column(vec![(line(top), Fr(1.)), (line(bottom), Fr(1.))])
}

/// Whether `a` places the same groups as `b`, in the same order, along the
/// same splits, each split sharing its space equally.
pub(super) fn same_placement(a: &Node, b: &Node) -> bool {
    match (a, b) {
        (Node::Group { id: x, .. }, Node::Group { id: y, .. }) => x == y,
        (
            Node::Split {
                axis: p,
                children: x,
            },
            Node::Split {
                axis: q,
                children: y,
            },
        ) => {
            p == q
                && x.len() == y.len()
                && equal_shares(x)
                && x.iter()
                    .zip(y)
                    .all(|(x, y)| same_placement(&x.node, &y.node))
        }
        _ => false,
    }
}

/// Whether `children` share their split equally. A saved tree holds each
/// child's size as drawn, so equal shares differ by a pixel or so.
fn equal_shares(children: &[Child]) -> bool {
    let shares: Option<Vec<f32>> = children
        .iter()
        .map(|c| if let Fr(f) = c.size { Some(f) } else { None })
        .collect();
    let Some(shares) = shares else { return false };
    let (low, high) = shares
        .iter()
        .fold((f32::INFINITY, 0f32), |(low, high), &f| {
            (low.min(f), high.max(f))
        });
    high - low <= low * 0.02 + 1.
}

/// `root` in a group of its own, unless it already holds one: a view saved
/// before groups existed, whose panes all followed the Alfonso in focus.
pub fn grouped(root: Node) -> Node {
    if !root.groups().is_empty() {
        return root;
    }
    let id = root.max_id() + 1;
    Node::Group {
        id,
        agent: String::new(),
        root: Box::new(root),
    }
}

/// The Focus view: one group about the Alfonso in focus, with the Alfonso
/// above its board on the left; the cache strip in the middle above a pane
/// with tabs for the transcript, the artifacts and the delegated work;
/// notes above context, the context breakdown, asks and the timeline on the right.
pub fn focus() -> Node {
    let mut ids = Ids(0);
    let root = row(vec![
        (
            column(vec![
                // Tall enough for a line of the Alfonso's status under its
                // name and state when the column is narrow and the state
                // takes a line of its own.
                (ids.pane(Component::Alfonso), Px(132.)),
                (ids.pane(Component::Board), Fr(1.)),
            ]),
            Fr(23.),
        ),
        (
            column(vec![
                // The same height as the context strip beside it, so the
                // two strips' captions line up.
                (ids.pane(Component::Cache), Px(48.)),
                (
                    ids.tabbed(&[
                        Component::Chat,
                        Component::Transcript,
                        Component::Artifacts,
                        Component::Work,
                        Component::ContextMap,
                    ]),
                    Fr(1.),
                ),
            ]),
            Fr(50.),
        ),
        (
            {
                let below = column(vec![
                    (ids.pane(Component::Context), Px(48.)),
                    // Tall enough for Magic Context's ten kinds in two columns.
                    (ids.pane(Component::Breakdown), Px(172.)),
                    (ids.pane(Component::Asks), Fr(1.05)),
                    (ids.pane(Component::Timeline), Fr(0.9)),
                ]);
                column(vec![
                    (ids.pane(Component::Notes), Fr(40.)),
                    (below, Fr(60.)),
                ])
            },
            Fr(27.),
        ),
    ]);
    ids.group(root)
}

/// A blank page: one group about the Alfonso in focus, holding one empty
/// pane, for the person to split and fill.
pub fn blank() -> Node {
    let mut ids = Ids(0);
    let root = ids.pane(Component::Empty);
    ids.group(root)
}

/// The Fleet view: what needs the person above the Alfonsos' cards, which
/// take the rest of the page.
pub fn fleet() -> Node {
    let mut ids = Ids(0);
    column(vec![
        (ids.pane(Component::Needs), Px(150.)),
        (ids.pane(Component::Fleet), Fr(1.)),
    ])
}

/// The Transcripts view: four groups, each an Alfonso's cache strip above
/// its transcript. They take the Alfonso in focus, then the next three on the
/// rail that no group shows; a group with none to take stays empty until the
/// fleet brings one.
pub fn transcripts() -> Node {
    let mut ids = Ids(0);
    let groups = (0..4)
        .map(|_| {
            let root = column(vec![
                (ids.pane(Component::Cache), Px(48.)),
                (ids.pane(Component::Transcript), Fr(1.)),
            ]);
            ids.group(root)
        })
        .collect();
    grid(groups)
}

/// The Usage place: every provider account's limits and credit, live from
/// insula, across the whole place.
pub fn usage() -> Node {
    let mut ids = Ids(0);
    ids.pane(Component::Quotas)
}

/// The Analytics place: what the fleet's model work cost and the quota it
/// used over a span of days, across the whole place.
pub fn analytics() -> Node {
    let mut ids = Ids(0);
    ids.pane(Component::Analytics)
}

/// The Settings place: the app's settings and each module's, one pane with
/// its pages listed down its left side.
pub fn settings() -> Node {
    let mut ids = Ids(0);
    ids.pane(Component::Settings)
}

/// The Artifacts place: the artifacts and reviews of the Alfonsos in the
/// rail's scope, narrowed by the project or Alfonso the place's filter picks,
/// beside a reader for the one picked. Its panes sit in no group, so they
/// list the scope rather than one Alfonso's.
pub fn artifacts() -> Node {
    let mut ids = Ids(0);
    row(vec![
        (ids.pane(Component::Artifacts), Fr(38.)),
        (ids.pane(Component::Reader), Fr(62.)),
    ])
}

/// The Flows view: the flows installed on this computer, and the one picked
/// in full.
pub fn flows() -> Node {
    let mut ids = Ids(0);
    row(vec![
        (ids.pane(Component::Flows), Fr(42.)),
        (ids.pane(Component::FlowDetails), Fr(58.)),
    ])
}

/// The Catalog view: the catalog's packages, and the one picked in full.
pub fn catalog() -> Node {
    let mut ids = Ids(0);
    row(vec![
        (ids.pane(Component::Catalog), Fr(42.)),
        (ids.pane(Component::Package), Fr(58.)),
    ])
}

/// The Rooms view: every room, the one picked, and its members.
pub fn rooms() -> Node {
    let mut ids = Ids(0);
    row(vec![
        (ids.pane(Component::RoomList), Fr(24.)),
        (ids.pane(Component::Room), Fr(54.)),
        (ids.pane(Component::RoomMembers), Fr(22.)),
    ])
}

/// The Computers view: the account's computers with the devices waiting for
/// approval on the account below them, and beside them the standing
/// permissions given on this computer.
pub fn computers() -> Node {
    let mut ids = Ids(0);
    // Devices wait for approval rarely, so they share a column with the
    // computers, whose few cards leave most of it empty. The permissions are
    // a long list of long lines and take a column of their own.
    let left = column(vec![
        (ids.pane(Component::Computers), Fr(60.)),
        (ids.pane(Component::DeviceApprovals), Fr(40.)),
    ]);
    row(vec![
        (left, Fr(50.)),
        (ids.pane(Component::Permissions), Fr(50.)),
    ])
}

/// The list and detail share a pane so a narrow window can show one at a time.
pub fn projects() -> Node {
    Ids(0).pane(Component::Projects)
}

pub fn magic_context() -> Node {
    Ids(0).pane(Component::MagicContext)
}

/// The Backup & Restore place: one pane, which lays out its own head, list
/// and side column.
pub fn backup() -> Node {
    Ids(0).pane(Component::Backup)
}

/// The Needs you view: the asks and approval cards the app holds, grouped by
/// Alfonso where one is known.
pub fn needs() -> Node {
    Ids(0).pane(Component::Needs)
}
