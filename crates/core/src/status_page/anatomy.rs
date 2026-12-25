/// The anatomical groups, in the order they appear in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    OuterBrain,
    DeepInside,
    Cells,
    Nerves,
    SpinalCord,
}

impl Group {
    pub fn heading(self) -> &'static str {
        match self {
            Self::OuterBrain => "Outer brain",
            Self::DeepInside => "Deep inside",
            Self::Cells => "Cells",
            Self::Nerves => "Nerves",
            Self::SpinalCord => "Spinal cord",
        }
    }
}

/// How the brain locates a part's label in its own coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    /// Mean of the vertices used by the part on the visible half (x ≥ −0.01).
    LeftMeshCentre,
    /// The folded cortex surface in the direction from the cortex's centre
    /// to the part's left mesh centre, so the label sits on the shell.
    CortexSurfaceAlongLeftCentre,
    /// A fixed point: x to the left, y up, z to the front.
    Point([f32; 3]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anatomy {
    pub module_id: &'static str,
    pub group: Group,
    pub anchor: Anchor,
    /// The words after “In the brain:” in a row's spoken label.
    pub in_the_brain: &'static str,
}

impl Anatomy {
    /// The mesh key is the module id for every named part.
    pub fn part(self) -> &'static str {
        self.module_id
    }
}

const fn part(
    module_id: &'static str,
    group: Group,
    anchor: Anchor,
    in_the_brain: &'static str,
) -> Anatomy {
    Anatomy {
        module_id,
        group,
        anchor,
        in_the_brain,
    }
}

use Anchor::{CortexSurfaceAlongLeftCentre, LeftMeshCentre, Point};
use Group::{Cells, DeepInside, Nerves, OuterBrain, SpinalCord};

const NERVE: &str = "A nerve leaving the brainstem: not a brain part";

/// The anatomy orders modules by their anatomical groups. Fixed anchors
/// use cell centres, cord midpoints and nerve ends on the brain model.
pub const ANATOMY: &[Anatomy] = &[
    part(
        "prefrontal",
        OuterBrain,
        CortexSurfaceAlongLeftCentre,
        "The front of the brain, which plans",
    ),
    part(
        "fusiform",
        OuterBrain,
        CortexSurfaceAlongLeftCentre,
        "Underneath, toward the back: recognising",
    ),
    part(
        "broca",
        OuterBrain,
        CortexSurfaceAlongLeftCentre,
        "Left side, low at the front: speaking",
    ),
    part(
        "occipital",
        OuterBrain,
        CortexSurfaceAlongLeftCentre,
        "The back of the brain: seeing",
    ),
    part(
        "wernicke",
        OuterBrain,
        CortexSurfaceAlongLeftCentre,
        "Left side, toward the back: understanding",
    ),
    part(
        "cerebellum",
        OuterBrain,
        LeftMeshCentre,
        "Low at the back: skilled movement",
    ),
    part(
        "entorhinal",
        DeepInside,
        LeftMeshCentre,
        "Inner side, low: finding the way",
    ),
    part(
        "thalamus-harness",
        DeepInside,
        LeftMeshCentre,
        "The centre, which relays the senses",
    ),
    part(
        "basal",
        DeepInside,
        LeftMeshCentre,
        "Deep inside: habits and routines",
    ),
    part(
        "striatum",
        DeepInside,
        LeftMeshCentre,
        "Deep inside: choosing what to do",
    ),
    part(
        "insula",
        DeepInside,
        LeftMeshCentre,
        "Folded inside the side: sensing the body",
    ),
    part(
        "colliculus",
        DeepInside,
        LeftMeshCentre,
        "Top of the brainstem: turning toward sounds",
    ),
    part(
        "claustrum",
        DeepInside,
        LeftMeshCentre,
        "A thin sheet deep under the side",
    ),
    part(
        "cingulate",
        DeepInside,
        LeftMeshCentre,
        "Along the middle: weighing choices",
    ),
    part(
        "engram",
        DeepInside,
        LeftMeshCentre,
        "The hippocampus, where memories are kept",
    ),
    part(
        "plexus",
        DeepInside,
        LeftMeshCentre,
        "Inside the hollows: the wiring between",
    ),
    part(
        "callosum",
        DeepInside,
        LeftMeshCentre,
        "The bridge between the two halves",
    ),
    part(
        "synapse",
        Cells,
        Point([0.2, 0.2, 0.42]),
        "Where signals pass between cells",
    ),
    part(
        "astrocyte",
        Cells,
        Point([0.28, 0.3, -0.28]),
        "The support cells that feed the others",
    ),
    part("magic-context", Nerves, Point([0.3, -0.86, -1.02]), NERVE),
    part("aft", Nerves, Point([0.32, -0.74, 0.96]), NERVE),
    part("motor", Nerves, Point([0.3, -1.0, 0.72]), NERVE),
    part("inspect", Nerves, Point([0.25, -1.12, -0.82]), NERVE),
    part("subc-mcp", Nerves, Point([0.2, -1.2, 0.36]), NERVE),
    part(
        "ckbus",
        SpinalCord,
        Point([0.0, -0.74, -0.35]),
        "The top of the spinal cord",
    ),
    part(
        "nats-hub",
        SpinalCord,
        Point([0.0, -0.97, -0.4]),
        "The spinal cord, middle (internal)",
    ),
    part(
        "nats-server",
        SpinalCord,
        Point([0.0, -1.17, -0.44]),
        "The spinal cord, bottom (internal)",
    ),
];

pub fn anatomy(module_id: &str) -> Option<&'static Anatomy> {
    ANATOMY.iter().find(|part| part.module_id == module_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anatomy_matches_the_groups_and_order() {
        let groups: [(_, _, &[_]); 5] = [
            (
                OuterBrain,
                "Outer brain",
                &[
                    "prefrontal",
                    "fusiform",
                    "broca",
                    "occipital",
                    "wernicke",
                    "cerebellum",
                ],
            ),
            (
                DeepInside,
                "Deep inside",
                &[
                    "entorhinal",
                    "thalamus-harness",
                    "basal",
                    "striatum",
                    "insula",
                    "colliculus",
                    "claustrum",
                    "cingulate",
                    "engram",
                    "plexus",
                    "callosum",
                ],
            ),
            (Cells, "Cells", &["synapse", "astrocyte"]),
            (
                Nerves,
                "Nerves",
                &["magic-context", "aft", "motor", "inspect", "subc-mcp"],
            ),
            (
                SpinalCord,
                "Spinal cord",
                &["ckbus", "nats-hub", "nats-server"],
            ),
        ];
        let expected = groups.into_iter().flat_map(|(group, heading, ids)| {
            assert_eq!(group.heading(), heading);
            ids.iter().map(move |&id| (group, id))
        });
        assert_eq!(
            ANATOMY
                .iter()
                .map(|part| (part.group, part.part()))
                .collect::<Vec<_>>(),
            expected.collect::<Vec<_>>()
        );
        assert_eq!(
            anatomy("claustrum").unwrap().in_the_brain,
            "A thin sheet deep under the side"
        );
        assert!(anatomy("not-in-the-design").is_none());
    }

    #[test]
    fn every_part_uses_its_anchor_rule() {
        let constants = [
            ("synapse", [0.2, 0.2, 0.42]),
            ("astrocyte", [0.28, 0.3, -0.28]),
            ("magic-context", [0.3, -0.86, -1.02]),
            ("aft", [0.32, -0.74, 0.96]),
            ("motor", [0.3, -1.0, 0.72]),
            ("inspect", [0.25, -1.12, -0.82]),
            ("subc-mcp", [0.2, -1.2, 0.36]),
            ("ckbus", [0.0, -0.74, -0.35]),
            ("nats-hub", [0.0, -0.97, -0.4]),
            ("nats-server", [0.0, -1.17, -0.44]),
        ];
        for part in ANATOMY {
            let expected = match part.group {
                OuterBrain if part.part() != "cerebellum" => CortexSurfaceAlongLeftCentre,
                OuterBrain | DeepInside => LeftMeshCentre,
                Cells | Nerves | SpinalCord => Point(
                    constants
                        .iter()
                        .find(|(id, _)| *id == part.part())
                        .unwrap()
                        .1,
                ),
            };
            assert_eq!(part.anchor, expected, "{}", part.part());
        }
        assert_eq!(
            ANATOMY
                .iter()
                .filter(|part| matches!(part.anchor, Point(_)))
                .count(),
            constants.len()
        );
    }
}
