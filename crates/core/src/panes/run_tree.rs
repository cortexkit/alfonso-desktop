//! Where each step of a consult's or campaign's run sits in its chart: a
//! tree that starts at the top centre, each step under the steps it came
//! after, centred under them. A round, a slice or a slice's check is drawn
//! as a box holding the steps Prefrontal says ran within it: a round's steps
//! laid out by their own order inside it, a slice's or a check's execution
//! steps, each one attempt at its work, stacked one under the other.
//!
//! Places are in points at a zoom of 1, with the run's first step centred
//! on x = 0; the chart's view moves and scales them. Laying out needs no
//! window, so it is tested on its own.

use std::collections::HashMap;

use crate::wire::graph::Node;

/// A step card's width at full size.
pub const CARD_W: f32 = 210.;
/// Room for a card's four lines: label, state, model and why it stopped.
pub const CARD_H: f32 = 78.;
/// Between steps side by side.
const GAP_X: f32 = 22.;
/// Between a step and the steps that came after it.
const GAP_Y: f32 = 56.;
/// Inside a box, around its steps.
const PAD: f32 = 14.;
/// A box's head, which names the round or slice.
pub const HEAD: f32 = 32.;
/// Between a round's rows of steps.
const ROW_GAP: f32 = 30.;
/// Between a slice's stacked attempts.
const STACK_GAP: f32 = 10.;

/// A step's card, by its index in the run's steps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Card {
    /// The card's step in the run's list.
    pub node: usize,
    /// The card's left edge in the chart.
    pub x: f32,
    /// The card's top edge in the chart.
    pub y: f32,
}

/// A round's or slice's box, by the index of its own step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroupBox {
    /// The step named in the box's head.
    pub node: usize,
    /// The box's left edge in the chart.
    pub x: f32,
    /// The box's top edge in the chart.
    pub y: f32,
    /// The width including the cards and their padding.
    pub w: f32,
    /// The height including the head, cards and their padding.
    pub h: f32,
}

/// The chart: its boxes, its cards, and its lines, each from the foot of
/// what came first down, across and down to the head of what came after.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    /// The boxes behind the cards, drawn first.
    pub boxes: Vec<GroupBox>,
    /// The cards, including those drawn within boxes.
    pub cards: Vec<Card>,
    /// Four successive points for each connection between steps.
    pub lines: Vec<[(f32, f32); 4]>,
    /// The smallest and largest x and y anything reaches.
    pub bounds: (f32, f32, f32, f32),
}

impl Tree {
    /// Where step `node` is drawn, as its card or its box, with its size.
    pub fn rect(&self, node: usize) -> Option<(f32, f32, f32, f32)> {
        self.cards
            .iter()
            .find(|c| c.node == node)
            .map(|c| (c.x, c.y, CARD_W, CARD_H))
            .or_else(|| {
                self.boxes
                    .iter()
                    .find(|b| b.node == node)
                    .map(|b| (b.x, b.y, b.w, b.h))
            })
    }

    /// The step the arrow keys reach from `from` going `dx`, `dy` (each -1, 0
    /// or 1): left and right along steps at the same height, up and down to
    /// the nearest step above or below, closest across first. A box counts
    /// by its head, so up from its first step reaches it.
    pub fn towards(&self, from: usize, dx: i32, dy: i32) -> Option<usize> {
        let spot = |node: usize| {
            let (x, y, w, h) = self.rect(node)?;
            let head = self.boxes.iter().any(|b| b.node == node);
            Some((x + w / 2., if head { y + HEAD / 2. } else { y + h / 2. }))
        };
        let (fx, fy) = spot(from)?;
        let all = self
            .cards
            .iter()
            .map(|c| c.node)
            .chain(self.boxes.iter().map(|b| b.node));
        all.filter(|&n| n != from)
            .filter_map(|n| spot(n).map(|(x, y)| (n, x - fx, y - fy)))
            .filter(|&(_, ex, ey)| match (dx, dy) {
                (0, d) => ey * d as f32 > 1.,
                (d, _) => ey.abs() <= 1. && ex * d as f32 > 1.,
            })
            .min_by(|a, b| {
                let key = |&(_, ex, ey): &(usize, f32, f32)| {
                    if dx == 0 {
                        (ey.abs(), ex.abs())
                    } else {
                        (ex.abs(), ey.abs())
                    }
                };
                key(a)
                    .partial_cmp(&key(b))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(n, _, _)| n)
    }
}

/// Whether a step of `kind` holds the steps that ran within it.
fn holds(kind: &str) -> bool {
    matches!(kind, "round" | "slice" | "verify")
}

/// Whether a step of `kind` holds attempts at one piece of work, stacked,
/// rather than steps that follow one another.
fn stacks(kind: &str) -> bool {
    matches!(kind, "slice" | "verify")
}

/// The round, slice or check each step ran within, by step index: the one
/// Prefrontal names, and only when the reply holds it. The app never works out
/// membership itself, so a step whose group the reply left out is drawn on
/// its own.
fn groups(nodes: &[Node], index: &HashMap<&str, usize>) -> Vec<Option<usize>> {
    nodes
        .iter()
        .enumerate()
        .map(|(at, node)| {
            if holds(&node.kind) {
                return None;
            }
            node.group
                .as_deref()
                .and_then(|g| index.get(g).copied())
                .filter(|&g| holds(&nodes[g].kind) && g != at)
        })
        .collect()
}

/// One thing a layer places: a step of its own, or a box with its steps.
struct Unit {
    /// The step drawn, or the box's own step.
    node: usize,
    members: Vec<usize>,
    boxed: bool,
    /// Members' places inside the box, from its corner.
    inside: Vec<(usize, f32, f32)>,
    w: f32,
    h: f32,
    x: f32,
    y: f32,
}

/// Lays out `nodes`, in the order Prefrontal sent them.
pub fn lay_out(nodes: &[Node]) -> Tree {
    let index: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let group_of = groups(nodes, &index);
    // Units: one per box, then one per step outside any box, in step order.
    let mut units: Vec<Unit> = Vec::new();
    let mut unit_of = vec![usize::MAX; nodes.len()];
    for (at, node) in nodes.iter().enumerate() {
        if group_of[at].is_some() {
            continue;
        }
        // A slice or check is a box even before an execution step runs in
        // it; a round is one only when Prefrontal names steps as its own, else
        // it stays a step.
        let boxed = stacks(&node.kind) || (node.kind == "round" && group_of.contains(&Some(at)));
        unit_of[at] = units.len();
        units.push(Unit {
            node: at,
            members: Vec::new(),
            boxed,
            inside: Vec::new(),
            w: CARD_W,
            h: CARD_H,
            x: 0.,
            y: 0.,
        });
    }
    for (at, group) in group_of.iter().enumerate() {
        if let Some(group) = *group {
            let unit = unit_of[group];
            units[unit].members.push(at);
            unit_of[at] = unit;
        }
    }
    let parents_in = |at: usize| {
        nodes[at]
            .parents
            .iter()
            .filter_map(|p| index.get(p.as_str()).copied())
            .collect::<Vec<_>>()
    };
    // Each box's size and its steps' places inside it.
    for unit in &mut units {
        if !unit.boxed {
            continue;
        }
        if stacks(&nodes[unit.node].kind) {
            for (i, &m) in unit.members.iter().enumerate() {
                unit.inside
                    .push((m, PAD, HEAD + i as f32 * (CARD_H + STACK_GAP)));
            }
            let n = unit.members.len() as f32;
            unit.w = CARD_W + 2. * PAD;
            unit.h = if unit.members.is_empty() {
                HEAD + PAD / 2.
            } else {
                HEAD + n * (CARD_H + STACK_GAP) - STACK_GAP + PAD
            };
            continue;
        }
        // A round: its steps in rows by how many of its own steps came
        // before each.
        let mut depth: HashMap<usize, usize> = HashMap::new();
        fn deep(
            m: usize,
            members: &[usize],
            parents_in: &dyn Fn(usize) -> Vec<usize>,
            depth: &mut HashMap<usize, usize>,
        ) -> usize {
            if let Some(&d) = depth.get(&m) {
                return d;
            }
            depth.insert(m, 0);
            let d = parents_in(m)
                .into_iter()
                .filter(|p| members.contains(p))
                .map(|p| deep(p, members, parents_in, depth) + 1)
                .max()
                .unwrap_or(0);
            depth.insert(m, d);
            d
        }
        for &m in &unit.members {
            deep(m, &unit.members, &parents_in, &mut depth);
        }
        let rows = unit
            .members
            .iter()
            .map(|m| depth[m])
            .max()
            .map_or(0, |d| d + 1);
        let row_of = |r: usize| {
            unit.members
                .iter()
                .copied()
                .filter(|m| depth[m] == r)
                .collect::<Vec<_>>()
        };
        let row_w = |n: usize| n as f32 * CARD_W + n.saturating_sub(1) as f32 * GAP_X;
        let widest = (0..rows)
            .map(|r| row_w(row_of(r).len()))
            .fold(CARD_W, f32::max);
        unit.w = widest + 2. * PAD;
        for r in 0..rows {
            let row = row_of(r);
            let left = (unit.w - row_w(row.len())) / 2.;
            for (i, m) in row.into_iter().enumerate() {
                unit.inside.push((
                    m,
                    left + i as f32 * (CARD_W + GAP_X),
                    HEAD + r as f32 * (CARD_H + ROW_GAP),
                ));
            }
        }
        unit.h = if rows == 0 {
            HEAD + PAD / 2.
        } else {
            HEAD + rows as f32 * (CARD_H + ROW_GAP) - ROW_GAP + PAD
        };
    }
    // The units each unit came after.
    let mut ups: Vec<Vec<usize>> = vec![Vec::new(); units.len()];
    for at in 0..nodes.len() {
        let to = unit_of[at];
        for p in parents_in(at) {
            let from = unit_of[p];
            if from != to && !ups[to].contains(&from) {
                ups[to].push(from);
            }
        }
    }
    // Each unit's layer: one past the deepest unit it came after. A loop,
    // which a run should never have, is cut where it closes.
    fn layer(u: usize, ups: &[Vec<usize>], memo: &mut [Option<usize>], seen: &mut [bool]) -> usize {
        if let Some(d) = memo[u] {
            return d;
        }
        if seen[u] {
            return 0;
        }
        seen[u] = true;
        let d = ups[u]
            .iter()
            .map(|&p| layer(p, ups, memo, seen) + 1)
            .max()
            .unwrap_or(0);
        memo[u] = Some(d);
        d
    }
    let mut memo = vec![None; units.len()];
    let mut seen = vec![false; units.len()];
    let layers_of: Vec<usize> = (0..units.len())
        .map(|u| layer(u, &ups, &mut memo, &mut seen))
        .collect();
    let deepest = layers_of.iter().copied().max().unwrap_or(0);
    // Layer by layer, each unit as near the middle of what it came after as
    // its neighbours allow, the layer centred on the middle of them all.
    let mut y = 0.;
    for d in 0..=deepest {
        let mut layer: Vec<usize> = (0..units.len()).filter(|&u| layers_of[u] == d).collect();
        if layer.is_empty() {
            continue;
        }
        let want = |u: usize, units: &[Unit]| {
            if ups[u].is_empty() {
                0.
            } else {
                ups[u]
                    .iter()
                    .map(|&p| units[p].x + units[p].w / 2.)
                    .sum::<f32>()
                    / ups[u].len() as f32
            }
        };
        let wants: HashMap<usize, f32> = layer.iter().map(|&u| (u, want(u, &units))).collect();
        layer.sort_by(|a, b| {
            wants[a]
                .partial_cmp(&wants[b])
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let total =
            layer.iter().map(|&u| units[u].w).sum::<f32>() + GAP_X * (layer.len() - 1) as f32;
        let centre = layer.iter().map(|u| wants[u]).sum::<f32>() / layer.len() as f32;
        let mut x = centre - total / 2.;
        let mut tallest: f32 = 0.;
        for &u in &layer {
            units[u].x = x;
            units[u].y = y;
            x += units[u].w + GAP_X;
            tallest = tallest.max(units[u].h);
        }
        y += tallest + GAP_Y;
    }
    // What gets drawn.
    let mut tree = Tree::default();
    for unit in &units {
        if unit.boxed {
            tree.boxes.push(GroupBox {
                node: unit.node,
                x: unit.x,
                y: unit.y,
                w: unit.w,
                h: unit.h,
            });
            for &(m, ix, iy) in &unit.inside {
                tree.cards.push(Card {
                    node: m,
                    x: unit.x + ix,
                    y: unit.y + iy,
                });
            }
        } else {
            tree.cards.push(Card {
                node: unit.node,
                x: unit.x,
                y: unit.y,
            });
        }
    }
    for (to, from_all) in ups.iter().enumerate() {
        for &from in from_all {
            let (a, b) = (&units[from], &units[to]);
            let (x1, y1) = (a.x + a.w / 2., a.y + a.h);
            let (x2, y2) = (b.x + b.w / 2., b.y);
            let mid = y2 - GAP_Y / 2.;
            tree.lines.push([(x1, y1), (x1, mid), (x2, mid), (x2, y2)]);
        }
    }
    // Lines between a round's own steps.
    for unit in units
        .iter()
        .filter(|u| u.boxed && nodes[u.node].kind == "round")
    {
        let place = |m: usize| {
            unit.inside
                .iter()
                .find(|(n, _, _)| *n == m)
                .map(|&(_, x, y)| (unit.x + x, unit.y + y))
        };
        for &m in &unit.members {
            let Some((cx, cy)) = place(m) else { continue };
            for p in parents_in(m)
                .into_iter()
                .filter(|p| unit.members.contains(p))
            {
                let Some((px, py)) = place(p) else { continue };
                let (x1, y1) = (px + CARD_W / 2., py + CARD_H);
                let (x2, y2) = (cx + CARD_W / 2., cy);
                let mid = y2 - ROW_GAP / 2.;
                tree.lines.push([(x1, y1), (x1, mid), (x2, mid), (x2, y2)]);
            }
        }
    }
    let rects = tree
        .cards
        .iter()
        .map(|c| (c.x, c.y, CARD_W, CARD_H))
        .chain(tree.boxes.iter().map(|b| (b.x, b.y, b.w, b.h)));
    tree.bounds = rects.fold(
        (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
        |(x0, y0, x1, y1), (x, y, w, h)| (x0.min(x), y0.min(y), x1.max(x + w), y1.max(y + h)),
    );
    if tree.cards.is_empty() && tree.boxes.is_empty() {
        tree.bounds = (0., 0., 0., 0.);
    }
    tree
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(id: &str, kind: &str, parents: &[&str], group: Option<&str>) -> Node {
        Node {
            id: id.into(),
            kind: kind.into(),
            label: id.into(),
            state: "done".into(),
            started: None,
            ended: None,
            model: None,
            variant: None,
            session: None,
            parents: parents.iter().map(|p| p.to_string()).collect(),
            detail: None,
            failure: None,
            group: group.map(str::to_string),
            paused: None,
            run_state: None,
            paused_total_ms: None,
        }
    }

    fn at(tree: &Tree, node: usize) -> (f32, f32, f32, f32) {
        tree.rect(node).expect("drawn")
    }

    fn within(inner: (f32, f32, f32, f32), outer: (f32, f32, f32, f32)) -> bool {
        inner.0 >= outer.0
            && inner.1 >= outer.1
            && inner.0 + inner.2 <= outer.0 + outer.2
            && inner.1 + inner.3 <= outer.1 + outer.3
    }

    /// A round Prefrontal names for its steps is a box holding them, its seats
    /// in one row between the step before them and the aggregate after.
    #[test]
    fn a_round_holds_the_steps_core_names_as_its_own() {
        let nodes = [
            step("gather", "gather", &[], None),
            step("round", "round", &["gather"], None),
            step("ruling", "aggregate", &["round"], Some("round")),
            step("s1", "seat", &["ruling"], Some("round")),
            step("s2", "seat", &["ruling"], Some("round")),
            step("merge", "aggregate", &["s1", "s2"], Some("round")),
            step("next", "decision", &["merge"], None),
        ];
        let tree = lay_out(&nodes);
        let round = at(&tree, 1);
        for member in 2..=5 {
            assert!(
                within(at(&tree, member), round),
                "step {member} is outside its round"
            );
        }
        let (s1, s2) = (at(&tree, 3), at(&tree, 4));
        assert_eq!(s1.1, s2.1, "the seats share a row");
        assert!(at(&tree, 2).1 < s1.1 && s1.1 < at(&tree, 5).1);
        assert!(
            at(&tree, 0).1 + CARD_H < round.1,
            "the gather sits above the round"
        );
        assert!(
            round.1 + round.3 < at(&tree, 6).1,
            "the decision sits below it"
        );
    }

    /// Without Prefrontal's word, a round stays a step of its own: the app
    /// never guesses which steps ran within it.
    #[test]
    fn a_round_core_names_no_steps_for_is_a_step_of_its_own() {
        let nodes = [
            step("round", "round", &[], None),
            step("ruling", "aggregate", &["round"], None),
        ];
        let tree = lay_out(&nodes);
        assert!(
            tree.boxes.is_empty(),
            "a round with no steps of its own is a box"
        );
        assert!(
            tree.cards.iter().any(|c| c.node == 0),
            "the round isn't a card"
        );
        assert!(
            at(&tree, 0).1 + CARD_H < at(&tree, 1).1,
            "the ruling isn't under it"
        );
    }

    /// A slice holds its execution attempts stacked in the order they ran.
    #[test]
    fn a_slice_stacks_its_mason_attempts_inside_it() {
        let nodes = [
            step("mint", "mint", &[], None),
            step("s1", "slice", &["mint"], None),
            step("first", "execution", &["s1"], Some("s1")),
            step("again", "execution", &["s1"], Some("s1")),
            step("s2", "slice", &["s1"], None),
        ];
        let tree = lay_out(&nodes);
        let slice = at(&tree, 1);
        let (first, again) = (at(&tree, 2), at(&tree, 3));
        assert!(within(first, slice) && within(again, slice));
        assert_eq!(first.0, again.0, "attempts stack in one column");
        assert!(first.1 < again.1, "the first attempt sits above the retry");
        assert!(
            slice.1 + slice.3 < at(&tree, 4).1,
            "the next slice sits below"
        );
    }

    /// The run starts at the top centre, and a step that two came after sits
    /// centred under them.
    #[test]
    fn the_tree_starts_at_the_top_centre_and_centres_a_join_under_its_parents() {
        let nodes = [
            step("start", "gather", &[], None),
            step("a", "seat", &["start"], None),
            step("b", "seat", &["start"], None),
            step("join", "aggregate", &["a", "b"], None),
        ];
        let tree = lay_out(&nodes);
        let centre = |r: (f32, f32, f32, f32)| r.0 + r.2 / 2.;
        assert_eq!(
            centre(at(&tree, 0)),
            0.,
            "the first step is centred on the axis"
        );
        assert_eq!(at(&tree, 0).1, 0., "and starts at the top");
        let middle = (centre(at(&tree, 1)) + centre(at(&tree, 2))) / 2.;
        assert!((centre(at(&tree, 3)) - middle).abs() < 0.01);
    }

    /// Prefrontal's two-round campaign: each round is a box holding its seats,
    /// the failed panel member's retry, its aggregate and, for the first round,
    /// the convergence decision Prefrontal filed with it; the slice holds its
    /// two execution attempts, stacked.
    #[test]
    fn core_s_rounds_and_slice_hold_the_steps_it_names() {
        let graph = crate::wire::graph::tests::sample("grouped-rounds-and-retries");
        let tree = lay_out(&graph.nodes);
        let find = |label: &str, nth: usize| {
            graph
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.label == label)
                .nth(nth)
                .map(|(i, _)| i)
                .unwrap_or_else(|| panic!("no step {label}"))
        };
        let boxed: Vec<&str> = tree
            .boxes
            .iter()
            .map(|b| graph.nodes[b.node].label.as_str())
            .collect();
        assert_eq!(boxed.len(), 3, "{boxed:?}");
        let round_1 = at(&tree, find("Round 1", 0));
        for (label, nth) in [
            ("Seat 1", 0),
            ("Seat 1 \u{b7} attempt 2", 0),
            ("Aggregate", 0),
            ("Convergence decision", 0),
        ] {
            assert!(
                within(at(&tree, find(label, nth)), round_1),
                "{label} is outside round 1"
            );
        }
        let round_2 = at(&tree, find("Round 2", 0));
        assert!(within(at(&tree, find("Seat 1", 1)), round_2));
        assert!(within(at(&tree, find("Aggregate", 1)), round_2));
        assert!(round_1.1 + round_1.3 < round_2.1, "round 2 follows round 1");
        let slice = at(&tree, find("Slice 1: Draw the delegation tree", 0));
        let (first, again) = (
            at(&tree, find("Mason", 0)),
            at(&tree, find("Mason \u{b7} attempt 2", 0)),
        );
        assert!(within(first, slice) && within(again, slice));
        assert!(first.0 == again.0 && first.1 < again.1);
    }

    /// A step whose round the reply left out is drawn on its own rather
    /// than in a box guessed for it.
    #[test]
    fn a_step_whose_round_the_reply_left_out_stands_alone() {
        let graph = crate::wire::graph::tests::sample("truncated-round-group");
        let seat = graph
            .nodes
            .iter()
            .position(|n| n.kind == "seat")
            .expect("the kept seat");
        assert!(
            graph.nodes[seat].group.is_some(),
            "Prefrontal names its round"
        );
        let tree = lay_out(&graph.nodes);
        assert!(tree.cards.iter().any(|c| c.node == seat));
        assert!(
            tree.boxes.is_empty(),
            "a box was drawn for a round the reply doesn't hold"
        );
    }

    /// The arrows move along a row and to the nearest step above or below.
    #[test]
    fn the_arrows_move_along_a_row_and_up_and_down() {
        let nodes = [
            step("start", "gather", &[], None),
            step("a", "seat", &["start"], None),
            step("b", "seat", &["start"], None),
            step("join", "aggregate", &["a", "b"], None),
        ];
        let tree = lay_out(&nodes);
        assert!(matches!(tree.towards(0, 0, 1), Some(1 | 2)));
        assert_eq!(tree.towards(1, 1, 0), Some(2));
        assert_eq!(tree.towards(2, -1, 0), Some(1));
        assert_eq!(tree.towards(1, 0, 1), Some(3));
        assert_eq!(tree.towards(3, 0, -1).map(|n| n == 1 || n == 2), Some(true));
        assert_eq!(tree.towards(0, 0, -1), None);
    }
}
