//! Where the brain stands in its rectangle: the camera, the anchors of the parts
//! projected to the window for their labels, and the part under the pointer.

use alfonso_core::status_page::brain_motion::Angle;

use super::mesh::{Model, Part, V, add, cross, dot, f64s, normalize, scale, sub};

/// The camera: its height of view in degrees and its near and far planes.
const FOV_DEGREES: f64 = 26.;
const NEAR: f64 = 0.1;
const FAR: f64 = 60.;
/// The point the camera looks at, a little below the brain's middle so the
/// nerves and the cord fit under it.
const TARGET: V = [0., -0.27, 0.];
/// How far the camera looks down at the brain, in radians.
const ELEVATION: f64 = 0.1;
/// The point whose depth splits the brain into its near and far halves: the
/// far half's glass is drawn fainter.
const MIDDLE: V = [0., 0.1, 0.];

/// A 4×4 matrix, row by row.
pub(super) type M4 = [[f64; 4]; 4];

fn times(a: &M4, b: &M4) -> M4 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

fn apply(m: &M4, p: V) -> [f64; 4] {
    std::array::from_fn(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3])
}

/// How far in front of the camera `p` lies after `m`, as a negative depth.
pub(super) fn depth(m: &M4, p: V) -> f64 {
    apply(m, p)[2]
}

/// The matrix column by column, as a shader reads it.
pub(super) fn columns(m: &M4) -> [f32; 16] {
    std::array::from_fn(|i| m[i % 4][i / 4] as f32)
}

/// The camera on one rectangle, with the brain turned to one angle.
#[derive(Clone, Debug)]
pub(super) struct Camera {
    /// The rectangle's size in points.
    size: [f64; 2],
    /// The brain's turn, pitch then yaw, as three.js turns an object.
    turn: [[f64; 3]; 3],
    eye: V,
    /// From the window's frame to the camera's: its axes, row by row.
    axes: [V; 3],
    pub(super) view: M4,
    /// `view` after the brain's turn: from the brain's frame to the camera's.
    pub(super) view_brain: M4,
    pub(super) projection: M4,
    /// The camera's depth of the brain's middle (negative: in front).
    pub(super) middle_depth: f64,
    half_height: f64,
    /// How many points one unit of the brain's frame spans at its middle.
    pixels_per_unit: f64,
}

impl Camera {
    /// Fits the whole figure, nerves and their labels included, into a rectangle `size`
    /// points wide and high.
    pub(super) fn new(size: [f32; 2], angle: Angle) -> Camera {
        let (w, h) = (f64::from(size[0]).max(1.), f64::from(size[1]).max(1.));
        let margin = if w < 800. { 150. } else { 280. };
        let pixels_per_unit = 300f64.min((h - 60.) / 2.2).min((w - margin) / 2.1).max(1.);
        let half_height = (FOV_DEGREES.to_radians() / 2.).tan();
        let distance = h / (2. * half_height * pixels_per_unit);
        let eye = [
            TARGET[0],
            TARGET[1] + ELEVATION.sin() * distance,
            ELEVATION.cos() * distance,
        ];
        // Looking from `eye` at the target, with y up.
        let z = normalize(sub(eye, TARGET));
        let x = normalize(cross([0., 1., 0.], z));
        let y = cross(z, x);
        let axes = [x, y, z];
        let view: M4 = std::array::from_fn(|r| {
            if r == 3 {
                [0., 0., 0., 1.]
            } else {
                let a = axes[r];
                [a[0], a[1], a[2], -dot(a, eye)]
            }
        });
        let (a, b) = (f64::from(angle.pitch).cos(), f64::from(angle.pitch).sin());
        let (c, d) = (f64::from(angle.yaw).cos(), f64::from(angle.yaw).sin());
        let turn = [[c, 0., d], [b * d, a, -b * c], [-a * d, b, a * c]];
        let turn4: M4 = std::array::from_fn(|r| {
            if r == 3 {
                [0., 0., 0., 1.]
            } else {
                [turn[r][0], turn[r][1], turn[r][2], 0.]
            }
        });
        let view_brain = times(&view, &turn4);
        let f = 1. / half_height;
        let aspect = w / h;
        let projection = [
            [f / aspect, 0., 0., 0.],
            [0., f, 0., 0.],
            [0., 0., FAR / (NEAR - FAR), NEAR * FAR / (NEAR - FAR)],
            [0., 0., -1., 0.],
        ];
        let middle_depth = apply(&view_brain, MIDDLE)[2];
        Camera {
            size: [w, h],
            turn,
            eye,
            axes,
            view,
            view_brain,
            projection,
            middle_depth,
            half_height,
            pixels_per_unit,
        }
    }

    /// How many points one unit of the brain's frame spans at its middle at the scale
    /// that fits the figure.
    pub(super) fn pixels_per_unit(&self) -> f64 {
        self.pixels_per_unit
    }

    /// Where a point in the brain's frame shows, in points from the
    /// rectangle's top left.
    pub(super) fn project(&self, p: V) -> [f32; 2] {
        let clip = apply(&times(&self.projection, &self.view_brain), p);
        let (x, y) = (clip[0] / clip[3], clip[1] / clip[3]);
        [
            ((x + 1.) / 2. * self.size[0]) as f32,
            ((1. - y) / 2. * self.size[1]) as f32,
        ]
    }

    /// The ray under a point of the rectangle, in the brain's frame: where
    /// it starts and its unit direction.
    fn ray(&self, at: [f32; 2]) -> (V, V) {
        let x = f64::from(at[0]) / self.size[0] * 2. - 1.;
        let y = 1. - f64::from(at[1]) / self.size[1] * 2.;
        let aspect = self.size[0] / self.size[1];
        let [ax, ay, az] = self.axes;
        let direction = normalize(add(
            add(
                scale(ax, x * self.half_height * aspect),
                scale(ay, y * self.half_height),
            ),
            scale(az, -1.),
        ));
        // The turn is a rotation, so its transpose turns back.
        let back =
            |v: V| -> V { std::array::from_fn(|i| (0..3).map(|k| self.turn[k][i] * v[k]).sum()) };
        (back(self.eye), back(direction))
    }
}

/// How far along the ray from `origin` in `direction` it meets the triangle
/// `a b c`, as three.js's `Ray.intersectTriangle` finds it; with
/// `front_only`, a triangle seen from behind is missed.
fn meet(origin: V, direction: V, [a, b, c]: [V; 3], front_only: bool) -> Option<f64> {
    let edge1 = sub(b, a);
    let edge2 = sub(c, a);
    let normal = cross(edge1, edge2);
    let mut along = dot(direction, normal);
    let sign = if along > 0. {
        if front_only {
            return None;
        }
        1.
    } else if along < 0. {
        along = -along;
        -1.
    } else {
        return None;
    };
    let diff = sub(origin, a);
    let across = sign * dot(direction, cross(diff, edge2));
    if across < 0. {
        return None;
    }
    let up = sign * dot(direction, cross(edge1, diff));
    if up < 0. || across + up > along {
        return None;
    }
    let depth = -sign * dot(diff, normal);
    (depth >= 0.).then(|| depth / along)
}

/// Whether the ray passes within `radius` of `centre`.
fn passes(origin: V, direction: V, (centre, radius): ([f32; 3], f32)) -> bool {
    let to = sub(f64s(centre), origin);
    let along = dot(to, direction).max(0.);
    let closest = sub(add(origin, scale(direction, along)), f64s(centre));
    dot(closest, closest) <= f64::from(radius) * f64::from(radius)
}

/// The nearest part under `at` (points from the rectangle's top left) that
/// `can_pick` allows.
pub(super) fn pick(
    model: &Model,
    camera: &Camera,
    at: [f32; 2],
    can_pick: impl Fn(&str) -> bool,
) -> Option<&'static str> {
    let (origin, direction) = camera.ray(at);
    let mut nearest: Option<(f64, &'static str)> = None;
    for pick in model.picks.iter().filter(|p| can_pick(p.part)) {
        if !passes(origin, direction, pick.bounds) {
            continue;
        }
        let mesh = if pick.reach {
            &model.reach
        } else {
            &model.glass
        };
        let range = pick.first as usize..(pick.first + pick.count) as usize;
        for tri in mesh.indices[range].chunks(3) {
            let corners = [tri[0], tri[1], tri[2]].map(|i| f64s(mesh.positions[i as usize]));
            if let Some(distance) = meet(origin, direction, corners, pick.front_only)
                && nearest.is_none_or(|(best, _)| distance < best)
            {
                nearest = Some((distance, pick.part));
            }
        }
    }
    nearest.map(|(_, part)| part)
}

/// Each part's label anchor in points from the rectangle's top left, for
/// every part a module or the daemon stands for.
pub(super) fn anchors<'a>(
    model: &'a Model,
    camera: &'a Camera,
) -> impl Iterator<Item = (&'static str, [f32; 2])> + 'a {
    model
        .parts
        .iter()
        .filter(|p: &&Part| p.id != "cortex")
        .map(|p| (p.id, camera.project(f64s(p.anchor))))
}
