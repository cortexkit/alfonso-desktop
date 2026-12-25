use super::{
    Child, Component,
    Extent::{Fr, Px},
};

/// How near, in points, a gap between panes must come to a gap in the
/// neighbouring column or row to snap into line with it.
pub const SNAP: f32 = 8.;

/// Where a split's gaps and the gaps beside it fall along its length, from
/// its start. They come from the splits' own sizes, not from where panes were
/// painted, so they hold in any frame.
#[derive(Debug, PartialEq)]
pub struct Edges {
    /// The gap after each child, by child index: none after a hidden child
    /// or the last shown one.
    pub gaps: Vec<Option<f32>>,
    /// The gaps of the splits beside it, not within [`MIN_PANE`] of either
    /// end of its length.
    targets: Vec<f32>,
}

/// The end of each shown child but the last, by child index, from a split's
/// child `sizes`. `None` when a shown child has never been measured, since its
/// size then says nothing about where the next gap is.
pub fn gaps_of(sizes: &[f32], shown: &[bool]) -> Option<Vec<Option<f32>>> {
    if sizes.len() != shown.len() {
        return None;
    }
    let last = shown.iter().rposition(|shown| *shown)?;
    let mut at = 0.;
    let mut gaps = Vec::with_capacity(sizes.len());
    for (i, (size, shown)) in sizes.iter().zip(shown).enumerate() {
        if !*shown {
            gaps.push(None);
            continue;
        }
        if *size == UNMEASURED {
            return None;
        }
        at += size;
        gaps.push((i != last).then_some(at));
    }
    Some(gaps)
}

/// The [`Edges`] of a split whose children have the sizes and shown flags in
/// `own`, beside splits given the same way.
pub fn edges(own: (&[f32], &[bool]), beside: &[(Vec<f32>, Vec<bool>)]) -> Option<Edges> {
    let gaps = gaps_of(own.0, own.1)?;
    let length: f32 = own
        .0
        .iter()
        .zip(own.1)
        .filter(|(_, shown)| **shown)
        .map(|(size, _)| size)
        .sum();
    let targets = beside
        .iter()
        .filter_map(|(sizes, shown)| gaps_of(sizes, shown))
        .flatten()
        .flatten()
        .filter(|at| *at > MIN_PANE && *at < length - MIN_PANE)
        .collect();
    Some(Edges { gaps, targets })
}

impl Edges {
    /// How far gap `ix` moves to line up with the nearest gap beside it
    /// within [`SNAP`], if one is that near and the gap is not already in
    /// line.
    pub fn snap(&self, ix: usize) -> Option<f32> {
        let gap = (*self.gaps.get(ix)?)?;
        nearest(
            self.targets
                .iter()
                .map(|t| t - gap)
                .filter(|d| d.abs() <= SNAP),
        )
        .filter(|d| d.abs() > 0.5)
    }

    /// How far gap `ix` moves for a keyboard step of `by` points, signed: the
    /// step, or less when it would pass a gap beside it, so it stops in line,
    /// or a little more or less when it would end within [`SNAP`] of one.
    pub fn step(&self, ix: usize, by: f32) -> f32 {
        let Some(Some(gap)) = self.gaps.get(ix).copied() else {
            return by;
        };
        let passed = nearest(
            self.targets
                .iter()
                .map(|t| t - gap)
                .filter(|d| d.abs() > 0.5 && d.signum() == by.signum() && d.abs() < by.abs()),
        );
        if let Some(d) = passed {
            return d;
        }
        let landing = gap + by;
        nearest(
            self.targets
                .iter()
                .map(|t| t - landing)
                .filter(|d| d.abs() <= SNAP),
        )
        .map_or(by, |d| by + d)
    }
}

/// The distance of least size among `distances`.
pub fn nearest(distances: impl Iterator<Item = f32>) -> Option<f32> {
    distances.min_by(|a, b| a.abs().total_cmp(&b.abs()))
}

/// The size each child of a split `length` long is planned to take: its
/// fixed points, or its share of what the fixed children leave, counting only
/// the children `shown`. A split draws its children at these sizes until the
/// person drags a gap.
pub fn planned(children: &[Child], shown: &[bool], length: f32) -> Vec<f32> {
    let showing = || children.iter().zip(shown).filter(|(_, shown)| **shown);
    let fixed: f32 = showing()
        .map(|(c, _)| if let Px(p) = c.size { p } else { 0. })
        .sum();
    let shares: f32 = showing()
        .map(|(c, _)| if let Fr(f) = c.size { f } else { 0. })
        .sum();
    let flexible = (length - fixed).max(0.);
    children
        .iter()
        .map(|c| match c.size {
            Px(p) => p,
            Fr(f) if shares > 0. => flexible * f / shares,
            Fr(_) => flexible,
        })
        .collect()
}

/// How near, in points, a gap beside a split may come to either end of it
/// and still be a gap the split's own gaps snap into line with. Each pane's
/// own least size is its component's ([`super::Component::least_size`]).
pub const MIN_PANE: f32 = 40.;

/// The placeholder size for a child whose split has not measured it.
pub const UNMEASURED: f32 = 100.;

/// A pane, or one tab of a tabbed pane, being dragged by its header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dragged {
    /// The stable id of the pane being dragged.
    pub pane: u64,
    /// The tab dragged off a tabbed pane's header; none when the whole pane
    /// moves.
    pub tab: Option<Component>,
    /// What the dragged chip under the pointer says.
    pub title: &'static str,
}

/// Where a pane or tab dropped on a pane lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing {
    /// Into the pane's tabs.
    Tab,
    /// In a new place beside the pane, on this side.
    Beside(Direction),
}

/// How far into a pane, as a share of its width or height, a drop counts as
/// near an edge and lands beside it. Nearer the middle, it joins the tabs.
const EDGE_SHARE: f32 = 0.25;

/// How tall the band at the top of a pane is that its header sits in: a drop
/// there joins the pane's tabs, and pressing there drags the pane.
pub const HEADER_BAND: f32 = 34.;

/// Where a drop at `(x, y)` in a pane `w` by `h` lands: over its header or
/// its middle, into its tabs; near an edge, beside it on that side.
pub fn landing(x: f32, y: f32, w: f32, h: f32) -> Landing {
    if y < HEADER_BAND {
        return Landing::Tab;
    }
    let sides = [
        (x / w, Direction::Left),
        (1. - x / w, Direction::Right),
        (y / h, Direction::Up),
        (1. - y / h, Direction::Down),
    ];
    let (share, side) = sides
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .expect("four sides");
    if share < EDGE_SHARE {
        Landing::Beside(side)
    } else {
        Landing::Tab
    }
}

/// A direction to move focus or resize in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Toward the left.
    Left,
    /// Toward the right.
    Right,
    /// Toward the top.
    Up,
    /// Toward the bottom.
    Down,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_gap_snaps_to_a_gap_beside_it_only_when_near() {
        let both = [true, true];
        // A 48 pt strip over a tall pane, beside a column whose strip is 54.
        let found = edges((&[48., 452.], &both), &[(vec![54., 446.], both.to_vec())]).unwrap();
        assert_eq!(found.gaps, [Some(48.), None]);
        assert_eq!(found.snap(0), Some(6.));
        // Twelve points away is too far.
        let far = edges((&[48., 452.], &both), &[(vec![60., 440.], both.to_vec())]).unwrap();
        assert_eq!(far.snap(0), None);
        // A hidden strip beside it is no gap.
        let hidden = edges(
            (&[48., 452.], &both),
            &[(vec![54., 446.], vec![false, true])],
        )
        .unwrap();
        assert_eq!(hidden.snap(0), None);
        // Nor is one the split beside it has never measured, though the
        // placeholder size would put a gap 4 points away.
        let unmeasured = edges(
            (&[96., 404.], &both),
            &[(vec![UNMEASURED, 400.], both.to_vec())],
        )
        .unwrap();
        assert_eq!(unmeasured.snap(0), None);
        // A hidden child of its own has no gap after it.
        let own = edges((&[48., 300., 152.], &[true, false, true]), &[]).unwrap();
        assert_eq!(own.gaps, [Some(48.), None, None]);
    }

    #[test]
    fn a_keyboard_step_stops_in_line_with_a_gap_it_would_pass() {
        let both = [true, true];
        let found = edges(
            (&[48., 452.], &both),
            &[
                (vec![60., 440.], both.to_vec()),
                (vec![85., 415.], both.to_vec()),
            ],
        )
        .unwrap();
        // Down 32 would pass the gap at 60, so the step stops there.
        assert_eq!(found.step(0, 32.), 12.);
        // Up 32 passes nothing and lands near nothing.
        assert_eq!(found.step(0, -32.), -32.);
        // Down 32 lands 5 points short of the gap at 85, so it snaps on to it.
        let near = edges((&[48., 452.], &both), &[(vec![85., 415.], both.to_vec())]).unwrap();
        assert_eq!(near.step(0, 32.), 37.);
    }
}
