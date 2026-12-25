//! The brain's procedural three.js geometry with fixed parameters, so every part
//! keeps its shape, folds and place. Coordinates are the brain's own: x toward its
//! left side, y up, z toward the front. The parts are built with three.js's sphere,
//! tube and Catmull-Rom curve builders; the functions here follow those builders
//! step for step, because a tube's twist and a sphere's seam both show through the
//! glass.

use std::f64::consts::PI;
use std::sync::OnceLock;

pub(super) type V = [f64; 3];

pub(super) fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(super) fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(super) fn scale(a: V, k: f64) -> V {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub(super) fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(super) fn length(a: V) -> f64 {
    dot(a, a).sqrt()
}

/// A unit vector along `a`; as in three.js, a zero vector stays zero.
pub(super) fn normalize(a: V) -> V {
    let l = length(a);
    scale(a, 1. / if l == 0. { 1. } else { l })
}

fn f32s(v: V) -> [f32; 3] {
    v.map(|c| c as f32)
}

pub(super) fn f64s(v: [f32; 3]) -> V {
    v.map(f64::from)
}

/* ============================================================ the folds */

/// Ken Perlin's improved noise, with a fixed seed for its permutation table so the
/// folds fall in the same places on every run.
fn perm() -> &'static [u8; 512] {
    static PERM: OnceLock<[u8; 512]> = OnceLock::new();
    PERM.get_or_init(|| {
        let mut p: Vec<u8> = (0..=255).collect();
        let mut s: u64 = 7;
        for i in (1..256usize).rev() {
            s = s * 16807 % 2_147_483_647;
            let j = (s % (i as u64 + 1)) as usize;
            p.swap(i, j);
        }
        std::array::from_fn(|i| p[i & 255])
    })
}

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6. - 15.) + 10.)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn grad(h: u8, x: f64, y: f64, z: f64) -> f64 {
    let h = h & 15;
    let u = if h < 8 { x } else { y };
    let v = if h < 4 {
        y
    } else if h == 12 || h == 14 {
        x
    } else {
        z
    };
    (if h & 1 != 0 { -u } else { u }) + if h & 2 != 0 { -v } else { v }
}

pub(super) fn noise(x: f64, y: f64, z: f64) -> f64 {
    let p = perm();
    let cell = |v: f64| (v.floor() as i64 & 255) as usize;
    let (xi, yi, zi) = (cell(x), cell(y), cell(z));
    let (x, y, z) = (x - x.floor(), y - y.floor(), z - z.floor());
    let (u, v, w) = (fade(x), fade(y), fade(z));
    let at = |i: usize| usize::from(p[i]);
    let a = at(xi) + yi;
    let aa = at(a) + zi;
    let ab = at(a + 1) + zi;
    let b = at(xi + 1) + yi;
    let ba = at(b) + zi;
    let bb = at(b + 1) + zi;
    lerp(
        lerp(
            lerp(grad(p[aa], x, y, z), grad(p[ba], x - 1., y, z), u),
            lerp(grad(p[ab], x, y - 1., z), grad(p[bb], x - 1., y - 1., z), u),
            v,
        ),
        lerp(
            lerp(
                grad(p[aa + 1], x, y, z - 1.),
                grad(p[ba + 1], x - 1., y, z - 1.),
                u,
            ),
            lerp(
                grad(p[ab + 1], x, y - 1., z - 1.),
                grad(p[bb + 1], x - 1., y - 1., z - 1.),
                u,
            ),
            v,
        ),
        w,
    )
}

/// 0 below `a`, 1 above `b`, eased between; `b` may lie below `a`.
fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Distance from (u, v) to the segment from `a` to `b`.
fn to_segment(u: f64, v: f64, a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let t = (((u - a[0]) * dx + (v - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
    (u - a[0] - t * dx).hypot(v - a[1] - t * dy)
}

/// The cerebrum's centre.
pub(super) const C0: V = [0., 0.12, 0.02];

/// The cerebrum's surface in the direction `d` from its centre: an
/// ellipsoid, flatter underneath, split down the middle, with the lateral
/// fissure on each side and folds all over. The second value is 1 deep in a
/// fold and 0 on a ridge.
pub(super) fn cortex(d: V) -> (V, f64) {
    let [dx, dy, dz] = d;
    let (mut x, mut y, z) = (dx * 0.71, dy * 0.68, dz * 0.93);
    if y < 0. {
        y *= 0.76;
    }
    // The back of the underside rises, to leave room for the cerebellum.
    if dz < -0.2 && dy < 0. {
        y += -dy * smooth(-0.2, -0.8, dz) * 0.2;
    }
    // The front is a little narrower than the back.
    x *= 1. - 0.1 * smooth(0.3, 1., dz);
    let side = dx.abs();
    let fissure = (-(dx / 0.07).powi(2)).exp() * smooth(-0.4, 0.2, dy);
    let n = noise(x * 4.4 + 11., y * 4.4, z * 4.4) + 0.5 * noise(x * 9. + 3., y * 9. + 5., z * 9.);
    let fold = 1. - smooth(0., 0.17, n.abs());
    let lateral = smooth(0.3, 0.55, side)
        * (-(to_segment(z, y, [0.46, -0.2], [-0.3, 0.06]) / 0.035).powi(2)).exp();
    let inward = 0.032 * fold + 0.15 * fissure + 0.07 * lateral;
    let len = (x * x + y * y + z * z).sqrt();
    let k = (len - inward) / len;
    (
        [C0[0] + x * k, C0[1] + y * k, C0[2] + z * k],
        (fold * 0.8).max(fissure).max(lateral),
    )
}

/// Which module's part of the cortex a surface point belongs to; the
/// boundaries wander a little so the parts look grown, not cut.
pub(super) fn cortex_part(p: V) -> &'static str {
    let j = 0.07 * noise(p[0] * 3. + 40., p[1] * 3., p[2] * 3.);
    let (x, y, z) = (p[0] + j, p[1] + j, p[2] - j);
    if x > 0.3 && z > 0.22 && z < 0.6 && y > -0.16 && y < 0.14 {
        "broca"
    } else if x > 0.34 && z < -0.12 && z > -0.55 && y > -0.12 && y < 0.2 {
        "wernicke"
    } else if z > 0.6 && y > -0.12 {
        "prefrontal"
    } else if z < -0.68 && y > -0.18 {
        "occipital"
    } else if y < -0.16 && z < 0.05 && z > -0.66 && x.abs() > 0.16 && x.abs() < 0.62 {
        "fusiform"
    } else {
        "cortex"
    }
}

/// The cerebellum: a flattened ball under the back of the brain, with fine
/// folds running across it.
fn cerebellum_surface(d: V) -> (V, f64) {
    const CENTRE: V = [0., -0.36, -0.6];
    const RADII: V = [0.46, 0.22, 0.28];
    let (x, y, z) = (d[0] * RADII[0], d[1] * RADII[1], d[2] * RADII[2]);
    let vermis = (-(d[0] / 0.09).powi(2)).exp() * smooth(-0.2, 0.5, d[1]) * 0.5;
    let w = (y * 52. + z * 18. + 2. * noise(x * 6., y * 6., z * 6.))
        .sin()
        .abs();
    let fold = 1. - smooth(0., 0.35, w);
    let len = (x * x + y * y + z * z).sqrt();
    let k = (len - 0.012 * fold - 0.05 * vermis) / len;
    (
        [CENTRE[0] + x * k, CENTRE[1] + y * k, CENTRE[2] + z * k],
        (fold * 0.7).max(vermis),
    )
}

/* =========================================================== the meshes */

/// Triangles with a normal and a fold depth at each vertex, stored in single
/// precision as three.js stores them.
#[derive(Clone, Debug, Default)]
pub(super) struct Mesh {
    pub(super) positions: Vec<[f32; 3]>,
    pub(super) normals: Vec<[f32; 3]>,
    pub(super) groove: Vec<f32>,
    pub(super) indices: Vec<u32>,
}

impl Mesh {
    fn push(&mut self, position: V, normal: V) {
        self.positions.push(f32s(position));
        self.normals.push(f32s(normal));
        self.groove.push(0.);
    }

    /// Scales the mesh, turning its normals as three.js does: by the inverse
    /// scale, then back to unit length.
    fn scaled(mut self, by: V) -> Mesh {
        for p in &mut self.positions {
            *p = f32s(std::array::from_fn(|i| f64::from(p[i]) * by[i]));
        }
        for n in &mut self.normals {
            *n = f32s(normalize(std::array::from_fn(|i| f64::from(n[i]) / by[i])));
        }
        self
    }

    fn moved(mut self, by: V) -> Mesh {
        for p in &mut self.positions {
            *p = f32s(add(f64s(*p), by));
        }
        self
    }

    /// Each vertex's normal from the triangles that use it, each weighted by
    /// its area, as three.js's `computeVertexNormals`.
    fn compute_normals(&mut self) {
        let mut normals = vec![[0f32; 3]; self.positions.len()];
        for tri in self.indices.chunks(3) {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| i as usize);
            let [pa, pb, pc] = [a, b, c].map(|i| f64s(self.positions[i]));
            let face = cross(sub(pc, pb), sub(pa, pb));
            for v in [a, b, c] {
                normals[v] = f32s(add(f64s(normals[v]), face));
            }
        }
        for n in &mut normals {
            *n = f32s(normalize(f64s(*n)));
        }
        self.normals = normals;
    }

    /// The middle of the box around every vertex, where three.js measured a
    /// shape's depth when sorting see-through shapes.
    pub(super) fn centre(positions: &[[f32; 3]]) -> [f32; 3] {
        if positions.is_empty() {
            return [0.; 3];
        }
        let mut low = [f32::INFINITY; 3];
        let mut high = [f32::NEG_INFINITY; 3];
        for p in positions {
            low = std::array::from_fn(|i| low[i].min(p[i]));
            high = std::array::from_fn(|i| high[i].max(p[i]));
        }
        std::array::from_fn(|i| (low[i] + high[i]) / 2.)
    }
}

/// three.js's unit sphere: rows from the top pole down, each with a seam
/// vertex at both ends.
fn sphere(width: usize, height: usize) -> Mesh {
    let mut m = Mesh::default();
    for iy in 0..=height {
        let v = iy as f64 / height as f64;
        for ix in 0..=width {
            let u = ix as f64 / width as f64;
            let around = u * (PI * 2.);
            let down = v * PI;
            let p = [
                -around.cos() * down.sin(),
                down.cos(),
                around.sin() * down.sin(),
            ];
            m.push(p, normalize(p));
        }
    }
    let at = |iy: usize, ix: usize| (iy * (width + 1) + ix) as u32;
    for iy in 0..height {
        for ix in 0..width {
            let (a, b, c, d) = (
                at(iy, ix + 1),
                at(iy, ix),
                at(iy + 1, ix),
                at(iy + 1, ix + 1),
            );
            if iy != 0 {
                m.indices.extend([a, b, d]);
            }
            if iy != height - 1 {
                m.indices.extend([b, c, d]);
            }
        }
    }
    m
}

/// A sphere pushed out to `surface`, with its folds.
fn shaped(surface: fn(V) -> (V, f64), width: usize, height: usize) -> Mesh {
    let mut m = sphere(width, height);
    for (p, g) in m.positions.iter_mut().zip(&mut m.groove) {
        let (q, groove) = surface(normalize(f64s(*p)));
        *p = f32s(q);
        *g = groove as f32;
    }
    m.compute_normals();
    m
}

/// JavaScript's `Math.round`, which rounds halves up.
fn round(x: f64) -> usize {
    (x + 0.5).floor() as usize
}

fn ellipsoid(centre: V, radii: V, seg: usize) -> Mesh {
    sphere(seg, round(seg as f64 * 0.7))
        .scaled(radii)
        .moved(centre)
}

fn merge(list: Vec<Mesh>) -> Mesh {
    let mut out = Mesh::default();
    for m in list {
        let base = out.positions.len() as u32;
        out.indices.extend(m.indices.iter().map(|i| i + base));
        out.positions.extend(m.positions);
        out.normals.extend(m.normals);
        out.groove.extend(m.groove);
    }
    out
}

/// Both halves of the brain, as one shape.
fn both(make: impl Fn(f64) -> Mesh) -> Mesh {
    merge(vec![make(1.), make(-1.)])
}

fn mirror(s: f64, points: &[V]) -> Vec<V> {
    points.iter().map(|&[x, y, z]| [x * s, y, z]).collect()
}

/* ============================================================ the curves */

/// three.js's centripetal Catmull-Rom curve, open at both ends, with its
/// table of lengths for moving along it evenly.
pub(super) struct Curve {
    points: Vec<V>,
    lengths: Vec<f64>,
}

/// One coordinate of a centripetal Catmull-Rom segment from `x[1]` to `x[2]`,
/// `dt` being the knot spacings, at `t` along it.
fn catmull(x: [f64; 4], dt: [f64; 3], t: f64) -> f64 {
    let t1 =
        ((x[1] - x[0]) / dt[0] - (x[2] - x[0]) / (dt[0] + dt[1]) + (x[2] - x[1]) / dt[1]) * dt[1];
    let t2 =
        ((x[2] - x[1]) / dt[1] - (x[3] - x[1]) / (dt[1] + dt[2]) + (x[3] - x[2]) / dt[2]) * dt[1];
    let c2 = -3. * x[1] + 3. * x[2] - 2. * t1 - t2;
    let c3 = 2. * x[1] - 2. * x[2] + t1 + t2;
    let tt = t * t;
    x[1] + t1 * t + c2 * tt + c3 * (tt * t)
}

impl Curve {
    /// How many steps three.js measures a curve's length in.
    const DIVISIONS: usize = 200;

    pub(super) fn new(points: Vec<V>) -> Curve {
        let mut curve = Curve {
            points,
            lengths: Vec::new(),
        };
        let mut lengths = vec![0.];
        let mut last = curve.point(0.);
        let mut sum = 0.;
        for p in 1..=Self::DIVISIONS {
            let here = curve.point(p as f64 / Self::DIVISIONS as f64);
            sum += length(sub(here, last));
            lengths.push(sum);
            last = here;
        }
        curve.lengths = lengths;
        curve
    }

    /// The point `t` of the way through the curve's points.
    pub(super) fn point(&self, t: f64) -> V {
        let pts = &self.points;
        let l = pts.len();
        let p = (l - 1) as f64 * t;
        let mut at = p.floor() as usize;
        let mut weight = p - at as f64;
        if weight == 0. && at == l - 1 {
            at = l - 2;
            weight = 1.;
        }
        // The ends are extended by mirroring their neighbour.
        let p0 = if at > 0 {
            pts[at - 1]
        } else {
            add(sub(pts[0], pts[1]), pts[0])
        };
        let (p1, p2) = (pts[at], pts[at + 1]);
        let p3 = if at + 2 < l {
            pts[at + 2]
        } else {
            add(sub(pts[l - 1], pts[l - 2]), pts[l - 1])
        };
        let spacing = |a: V, b: V| dot(sub(a, b), sub(a, b)).powf(0.25);
        let mut dt1 = spacing(p1, p2);
        if dt1 < 1e-4 {
            dt1 = 1.;
        }
        let dt0 = Some(spacing(p0, p1)).filter(|&d| d >= 1e-4).unwrap_or(dt1);
        let dt2 = Some(spacing(p2, p3)).filter(|&d| d >= 1e-4).unwrap_or(dt1);
        std::array::from_fn(|i| catmull([p0[i], p1[i], p2[i], p3[i]], [dt0, dt1, dt2], weight))
    }

    /// The point a share `u` of the curve's length along it.
    fn point_at(&self, u: f64) -> V {
        self.point(self.u_to_t(u))
    }

    fn u_to_t(&self, u: f64) -> f64 {
        let lengths = &self.lengths;
        let last = lengths.len() - 1;
        let target = u * lengths[last];
        let (mut low, mut high) = (0i64, last as i64);
        while low <= high {
            let i = low + (high - low) / 2;
            let cmp = lengths[i as usize] - target;
            if cmp < 0. {
                low = i + 1;
            } else if cmp > 0. {
                high = i - 1;
            } else {
                high = i;
                break;
            }
        }
        let i = high.max(0) as usize;
        if lengths[i] == target {
            return i as f64 / last as f64;
        }
        let (before, after) = (lengths[i], lengths[i + 1]);
        (i as f64 + (target - before) / (after - before)) / last as f64
    }

    fn tangent(&self, t: f64) -> V {
        let (t1, t2) = ((t - 0.0001).max(0.), (t + 0.0001).min(1.));
        normalize(sub(self.point(t2), self.point(t1)))
    }

    /// three.js's Frenet frames: a normal and binormal at each step, turned
    /// only as much as the curve turns, so a tube along it doesn't twist.
    fn frames(&self, segments: usize) -> (Vec<V>, Vec<V>) {
        let tangents: Vec<V> = (0..=segments)
            .map(|i| self.tangent(self.u_to_t(i as f64 / segments as f64)))
            .collect();
        let t0 = tangents[0];
        let mut least = f64::MAX;
        let mut normal = [0.; 3];
        let (tx, ty, tz) = (t0[0].abs(), t0[1].abs(), t0[2].abs());
        if tx <= least {
            least = tx;
            normal = [1., 0., 0.];
        }
        if ty <= least {
            least = ty;
            normal = [0., 1., 0.];
        }
        if tz <= least {
            normal = [0., 0., 1.];
        }
        let side = normalize(cross(t0, normal));
        let mut normals = vec![cross(t0, side)];
        let mut binormals = vec![cross(t0, normals[0])];
        for i in 1..=segments {
            let mut n = normals[i - 1];
            let axis = cross(tangents[i - 1], tangents[i]);
            if length(axis) > f64::EPSILON {
                let theta = dot(tangents[i - 1], tangents[i]).clamp(-1., 1.).acos();
                n = rotate(n, normalize(axis), theta);
            }
            normals.push(n);
            binormals.push(cross(tangents[i], n));
        }
        (normals, binormals)
    }
}

/// `v` turned by `angle` about the unit `axis`, as three.js's
/// `makeRotationAxis`.
fn rotate(v: V, axis: V, angle: f64) -> V {
    let (c, s) = (angle.cos(), angle.sin());
    let t = 1. - c;
    let [x, y, z] = axis;
    let (tx, ty) = (t * x, t * y);
    [
        dot([tx * x + c, tx * y - s * z, tx * z + s * y], v),
        dot([tx * y + s * z, ty * y + c, ty * z - s * x], v),
        dot([tx * z - s * y, ty * z + s * x, t * z * z + c], v),
    ]
}

/// three.js's open tube around `curve`.
fn tube_on(curve: &Curve, segments: usize, radius: f64, radial: usize) -> Mesh {
    let (normals, binormals) = curve.frames(segments);
    let mut m = Mesh::default();
    for i in 0..=segments {
        let p = curve.point_at(i as f64 / segments as f64);
        let (n, b) = (normals[i], binormals[i]);
        for j in 0..=radial {
            let v = j as f64 / radial as f64 * PI * 2.;
            let (sin, cos) = (v.sin(), -v.cos());
            let normal = normalize(add(scale(n, cos), scale(b, sin)));
            m.push(add(p, scale(normal, radius)), normal);
        }
    }
    let row = radial as u32 + 1;
    for j in 1..=segments as u32 {
        for i in 1..=radial as u32 {
            let a = row * (j - 1) + (i - 1);
            let b = row * j + (i - 1);
            let c = row * j + i;
            let d = row * (j - 1) + i;
            m.indices.extend([a, b, d, b, c, d]);
        }
    }
    m
}

fn tube(points: &[V], radius: f64, segments: usize, radial: usize) -> Mesh {
    tube_on(&Curve::new(points.to_vec()), segments, radius, radial)
}

/* ======================================================= the parts inside */

/// Builds one part's shape.
type Make = fn() -> Mesh;

/// The parts inside the brain, each its own shape.
const DEEP: &[(&str, Make)] = &[
    ("thalamus-harness", || {
        both(|s| ellipsoid([0.1 * s, -0.02, -0.08], [0.085, 0.08, 0.15], 36))
    }),
    ("striatum", || {
        both(|s| {
            merge(vec![
                tube(
                    &mirror(
                        s,
                        &[
                            [0.15, 0.08, 0.34],
                            [0.17, 0.17, 0.14],
                            [0.16, 0.16, -0.1],
                            [0.18, 0.06, -0.3],
                            [0.23, -0.08, -0.36],
                        ],
                    ),
                    0.042,
                    64,
                    14,
                ),
                ellipsoid([0.15 * s, 0.07, 0.3], [0.06, 0.08, 0.1], 36),
                ellipsoid([0.27 * s, 0.0, 0.07], [0.06, 0.12, 0.17], 36),
            ])
        })
    }),
    ("basal", || {
        both(|s| ellipsoid([0.2 * s, -0.03, 0.03], [0.045, 0.08, 0.1], 36))
    }),
    ("claustrum", || {
        both(|s| ellipsoid([0.35 * s, 0.01, 0.08], [0.014, 0.11, 0.18], 36))
    }),
    ("insula", || {
        both(|s| ellipsoid([0.45 * s, 0.0, 0.08], [0.045, 0.13, 0.19], 36))
    }),
    ("cingulate", || {
        both(|s| {
            tube(
                &mirror(
                    s,
                    &[
                        [0.055, 0.04, 0.44],
                        [0.055, 0.3, 0.38],
                        [0.055, 0.45, 0.14],
                        [0.055, 0.43, -0.16],
                        [0.055, 0.29, -0.4],
                        [0.055, 0.08, -0.48],
                    ],
                ),
                0.034,
                64,
                14,
            )
        })
    }),
    ("callosum", || {
        tube(
            &[
                [0., 0.14, 0.34],
                [0., 0.26, 0.2],
                [0., 0.3, -0.05],
                [0., 0.26, -0.28],
                [0., 0.14, -0.38],
            ],
            0.038,
            64,
            14,
        )
        .scaled([4.2, 1., 1.])
    }),
    ("entorhinal", || {
        both(|s| ellipsoid([0.3 * s, -0.33, 0.15], [0.055, 0.04, 0.08], 36))
    }),
    ("engram", || {
        both(|s| {
            tube(
                &mirror(
                    s,
                    &[
                        [0.28, -0.32, 0.08],
                        [0.3, -0.28, -0.08],
                        [0.26, -0.18, -0.24],
                        [0.18, -0.06, -0.32],
                    ],
                ),
                0.038,
                64,
                14,
            )
        })
    }),
    ("colliculus", || {
        merge(
            [
                [1., -0.2, -0.3],
                [-1., -0.2, -0.3],
                [1., -0.25, -0.35],
                [-1., -0.25, -0.35],
            ]
            .into_iter()
            .map(|[s, y, z]| ellipsoid([0.045 * s, y, z], [0.032, 0.03, 0.032], 18))
            .collect(),
        )
    }),
    ("plexus", || {
        both(|s| {
            let points: Vec<V> = (0..=40)
                .map(|i| {
                    let t = f64::from(i) / 40.;
                    let a = PI * (0.15 + 1.05 * t);
                    [
                        s * (0.13 + 0.09 * t + 0.012 * (t * 40.).sin()),
                        0.02 + 0.17 * a.sin() + 0.012 * (t * 37.).cos(),
                        0.2 * a.cos() - 0.06,
                    ]
                })
                .collect();
            tube(&points, 0.011, 160, 6)
        })
    }),
];

/// The brainstem, which stands for the daemon, and the cord below it.
fn stem() -> Mesh {
    merge(vec![
        tube(
            &[
                [0., -0.08, -0.1],
                [0., -0.3, -0.18],
                [0., -0.5, -0.26],
                [0., -0.64, -0.32],
            ],
            0.1,
            40,
            18,
        ),
        ellipsoid([0., -0.36, -0.19], [0.15, 0.13, 0.13], 36),
    ])
}

/// The spinal cord's segments, top down: their points and radius.
const CORD: &[(&str, [V; 3], f64)] = &[
    (
        "ckbus",
        [[0., -0.62, -0.31], [0., -0.74, -0.35], [0., -0.86, -0.38]],
        0.052,
    ),
    (
        "nats-hub",
        [[0., -0.87, -0.38], [0., -0.97, -0.4], [0., -1.06, -0.42]],
        0.045,
    ),
    (
        "nats-server",
        [[0., -1.07, -0.42], [0., -1.17, -0.44], [0., -1.26, -0.47]],
        0.038,
    ),
];

/// Nerves: where each leaves the brainstem, a bend, and where it ends.
const NERVES: &[(&str, [V; 3])] = &[
    (
        "aft",
        [[0.08, -0.42, -0.14], [0.28, -0.6, 0.3], [0.32, -0.74, 0.96]],
    ),
    (
        "motor",
        [[0.08, -0.5, -0.2], [0.26, -0.76, 0.22], [0.3, -1.0, 0.72]],
    ),
    (
        "subc-mcp",
        [[0.07, -0.58, -0.25], [0.18, -0.92, 0.0], [0.2, -1.2, 0.36]],
    ),
    (
        "magic-context",
        [[0.08, -0.5, -0.3], [0.26, -0.7, -0.66], [0.3, -0.86, -1.02]],
    ),
    (
        "inspect",
        [
            [0.07, -0.62, -0.33],
            [0.2, -0.96, -0.56],
            [0.25, -1.12, -0.82],
        ],
    ),
];

/// Seeded random numbers, from -0.5 to 0.5.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self) -> f64 {
        self.0 = self.0 * 16807 % 2_147_483_647;
        self.0 as f64 / 2_147_483_647. - 0.5
    }

    fn direction(&mut self) -> V {
        let (x, y, z) = (self.next(), self.next(), self.next());
        normalize([x, y, z])
    }
}

/// Fine fibres beside a nerve that fray apart toward its end, like the
/// trailing lines of a nerve drawing: line segments, two points each.
fn fibres(id: &str, curve: &Curve) -> Vec<[f32; 3]> {
    let mut rand = Seeded(97 + id.len() as u64);
    let mut out = Vec::new();
    for f in 0..5 {
        let off = rand.direction();
        let mut prev: Option<V> = None;
        for i in 0..=40 {
            let t = f64::from(i) / 40.;
            let mut p = curve.point((t * 1.06).min(1.));
            p = add(p, scale(off, 0.008 + 0.09 * t.powf(2.2)));
            p[1] += 0.02 * (t * 9. + f64::from(f)).sin() * t;
            if let Some(prev) = prev {
                out.extend([f32s(prev), f32s(p)]);
            }
            prev = Some(p);
        }
    }
    out
}

/// Points spread evenly over a surface, for the net drawn over the brain.
fn sample(surface: fn(V) -> (V, f64), count: usize) -> Vec<V> {
    let golden = PI * (3. - 5f64.sqrt());
    (0..count)
        .map(|i| {
            let y = 1. - (i as f64 / (count - 1) as f64) * 2.;
            let r = (1. - y * y).sqrt();
            let a = golden * i as f64 + 0.37 * noise(i as f64 * 0.1, 0., 0.);
            surface([a.cos() * r, y, a.sin() * r]).0
        })
        .collect()
}

/// Joins each point to its `k` nearest neighbours closer than `reach`,
/// once per pair.
fn net(points: &[V], k: usize, reach: f64) -> Vec<(usize, usize)> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for i in 0..points.len() {
        let mut near: Vec<(f64, usize)> = points
            .iter()
            .enumerate()
            .filter(|&(j, _)| j != i)
            .map(|(j, q)| {
                let d = sub(points[i], *q);
                (dot(d, d), j)
            })
            .filter(|&(d, _)| d < reach * reach)
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        for &(_, j) in near.iter().take(k) {
            if seen.insert((i.min(j), i.max(j))) {
                out.push((i, j));
            }
        }
    }
    out
}

/// A small cluster of points around `centre`.
fn cluster(centre: V, radius: f64, count: usize, seed: u64) -> Vec<V> {
    let mut rand = Seeded(seed);
    (0..count)
        .map(|_| {
            let d = rand.direction();
            let r = radius * (rand.next().abs() * 2.).cbrt();
            add(scale(d, r), centre)
        })
        .collect()
}

/* ============================================================ the model */

/// How a glass shape looks: the outer brain's glass with its folds, or the
/// fainter glass of what lies inside, and the alpha range some parts set
/// for themselves (faint where the glass faces the viewer, dense at its
/// edges).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Glass {
    pub(super) deep: bool,
    pub(super) alpha: Option<[f32; 2]>,
}

/// Which of the brain's net colours a stroke takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Tint {
    Dot,
    Strand,
}

/// A set of dots or lines: its colour, its alpha, and the dots' size in pixels at a
/// fixed distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Stroke {
    pub(super) tint: Tint,
    pub(super) alpha: f32,
    pub(super) size: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Shape {
    /// Triangles `first..first + count` of the glass index list.
    Glass {
        glass: Glass,
        first: u32,
        count: u32,
    },
    /// Line vertices `first..first + count`, two per segment.
    Lines {
        stroke: Stroke,
        first: u32,
        count: u32,
    },
    /// Dots `first..first + count`.
    Dots {
        stroke: Stroke,
        first: u32,
        count: u32,
    },
}

/// One shape the brain draws, with its place in the draw order.
#[derive(Clone, Copy, Debug)]
pub(super) struct Draw {
    pub(super) part: &'static str,
    pub(super) shape: Shape,
    /// The drawing order: shadow and glows 0, the parts inside 1, the outer glass 3,
    /// dots and lines 4. A lit part draws 10 later.
    pub(super) order: u32,
    /// Where the shape's depth is measured when sorting see-through shapes back to
    /// front: the middle of its bounds.
    pub(super) centre: [f32; 3],
}

/// A part of the brain: the module it stands for (or "cortex", the outer
/// brain no module owns, and "subc", the brainstem), where its label
/// points, and the size of the glow behind it while lit (0 for none).
#[derive(Clone, Copy, Debug)]
pub(super) struct Part {
    pub(super) id: &'static str,
    pub(super) anchor: [f32; 3],
    pub(super) glow: f32,
}

/// Triangles the pointer can find a part by.
#[derive(Clone, Copy, Debug)]
pub(super) struct Pick {
    pub(super) part: &'static str,
    /// True for the nerves' wider, unseen strands, held in `Model::reach`;
    /// otherwise the triangles are glass.
    pub(super) reach: bool,
    pub(super) first: u32,
    pub(super) count: u32,
    /// Only the outer faces count, as three.js finds a one-sided mesh.
    pub(super) front_only: bool,
    /// A sphere around the triangles, to skip them quickly.
    pub(super) bounds: ([f32; 3], f32),
}

/// Every shape of the brain, built once.
pub(crate) struct Model {
    /// Every glass shape's vertices and triangles; indices count from the
    /// start of the list.
    pub(super) glass: Mesh,
    pub(super) lines: Vec<[f32; 3]>,
    pub(super) dots: Vec<[f32; 3]>,
    pub(super) draws: Vec<Draw>,
    pub(super) parts: Vec<Part>,
    pub(super) picks: Vec<Pick>,
    /// The nerves' wider strands, never drawn, which make them easy to
    /// point at.
    pub(super) reach: Mesh,
}

pub(super) fn model() -> &'static Model {
    static MODEL: OnceLock<Model> = OnceLock::new();
    MODEL.get_or_init(build)
}

/// The parts whose glow is wider, as they are large.
const WIDE_GLOW: &[&str] = &[
    "prefrontal",
    "occipital",
    "cerebellum",
    "callosum",
    "cingulate",
    "striatum",
    "fusiform",
];

/// The mean of the vertices a part's triangles use on the brain's left half,
/// the side shown at rest.
fn left_centre(positions: &[[f32; 3]], indices: &[u32]) -> V {
    let mut used = vec![false; positions.len()];
    for &i in indices {
        used[i as usize] = true;
    }
    let mut sum = [0.; 3];
    let mut n = 0;
    for (p, _) in positions
        .iter()
        .zip(&used)
        .filter(|(p, used)| **used && p[0] >= -0.01)
    {
        sum = add(sum, f64s(*p));
        n += 1;
    }
    if n > 0 {
        scale(sum, 1. / f64::from(n))
    } else {
        sum
    }
}

fn bounds(positions: &[[f32; 3]], indices: &[u32]) -> ([f32; 3], f32) {
    let used: Vec<[f32; 3]> = indices.iter().map(|&i| positions[i as usize]).collect();
    let centre = Mesh::centre(&used);
    let radius = used
        .iter()
        .map(|p| length(sub(f64s(*p), f64s(centre))))
        .fold(0., f64::max);
    (centre, radius as f32)
}

struct Builder {
    model: Model,
}

impl Builder {
    fn part(&mut self, id: &'static str) -> &mut Part {
        let at = match self.model.parts.iter().position(|p| p.id == id) {
            Some(at) => at,
            None => {
                self.model.parts.push(Part {
                    id,
                    anchor: [0.; 3],
                    glow: 0.,
                });
                self.model.parts.len() - 1
            }
        };
        &mut self.model.parts[at]
    }

    fn anchor(&mut self, id: &'static str, at: V) {
        self.part(id).anchor = f32s(at);
    }

    /// Appends a mesh's vertices to the glass list, returning their base.
    fn vertices(&mut self, mesh: &Mesh) -> u32 {
        let glass = &mut self.model.glass;
        let base = glass.positions.len() as u32;
        glass.positions.extend(&mesh.positions);
        glass.normals.extend(&mesh.normals);
        glass.groove.extend(&mesh.groove);
        base
    }

    /// Adds glass triangles over vertices already added at `base`; `centre`
    /// is the middle of the whole vertex list they read from.
    fn glass_over(
        &mut self,
        id: &'static str,
        base: u32,
        indices: &[u32],
        centre: [f32; 3],
        look: (Glass, u32, bool),
    ) {
        let (glass, order, pickable) = look;
        self.part(id);
        let first = self.model.glass.indices.len() as u32;
        self.model
            .glass
            .indices
            .extend(indices.iter().map(|i| i + base));
        let count = indices.len() as u32;
        self.model.draws.push(Draw {
            part: id,
            shape: Shape::Glass {
                glass,
                first,
                count,
            },
            order,
            centre,
        });
        if pickable {
            let range = &self.model.glass.indices[first as usize..];
            self.model.picks.push(Pick {
                part: id,
                reach: false,
                first,
                count,
                front_only: false,
                bounds: bounds(&self.model.glass.positions, range),
            });
        }
    }

    fn glass(&mut self, id: &'static str, mesh: &Mesh, glass: Glass, order: u32, pickable: bool) {
        let base = self.vertices(mesh);
        self.glass_over(
            id,
            base,
            &mesh.indices,
            Mesh::centre(&mesh.positions),
            (glass, order, pickable),
        );
    }

    fn lines(&mut self, id: &'static str, segments: Vec<[f32; 3]>, stroke: Stroke) {
        self.part(id);
        let first = self.model.lines.len() as u32;
        let centre = Mesh::centre(&segments);
        let count = segments.len() as u32;
        self.model.lines.extend(segments);
        self.model.draws.push(Draw {
            part: id,
            shape: Shape::Lines {
                stroke,
                first,
                count,
            },
            order: 4,
            centre,
        });
    }

    fn dots(&mut self, id: &'static str, dots: Vec<[f32; 3]>, stroke: Stroke) {
        self.part(id);
        let first = self.model.dots.len() as u32;
        let centre = Mesh::centre(&dots);
        let count = dots.len() as u32;
        self.model.dots.extend(dots);
        self.model.draws.push(Draw {
            part: id,
            shape: Shape::Dots {
                stroke,
                first,
                count,
            },
            order: 4,
            centre,
        });
    }

    /// The net of dots and lines over a surface, cut into parts the same way
    /// as the surface: each part's dots, then its lines.
    fn overlay(
        &mut self,
        points: &[V],
        pairs: &[(usize, usize)],
        part_of: impl Fn(V) -> &'static str,
    ) {
        type Net = Vec<(&'static str, Vec<[f32; 3]>, Vec<[f32; 3]>)>;
        fn slot(by_part: &mut Net, id: &'static str) -> usize {
            match by_part.iter().position(|(p, ..)| *p == id) {
                Some(at) => at,
                None => {
                    by_part.push((id, Vec::new(), Vec::new()));
                    by_part.len() - 1
                }
            }
        }
        let mut by_part = Net::new();
        let parts: Vec<&'static str> = points.iter().map(|&p| part_of(p)).collect();
        for (p, &id) in points.iter().zip(&parts) {
            let at = slot(&mut by_part, id);
            by_part[at].1.push(f32s(*p));
        }
        for &(i, j) in pairs {
            let at = slot(&mut by_part, parts[i]);
            by_part[at].2.extend([f32s(points[i]), f32s(points[j])]);
        }
        for (id, dots, segments) in by_part {
            self.dots(
                id,
                dots,
                Stroke {
                    tint: Tint::Dot,
                    alpha: 0.36,
                    size: 2.4,
                },
            );
            self.lines(
                id,
                segments,
                Stroke {
                    tint: Tint::Strand,
                    alpha: 0.15,
                    size: 0.,
                },
            );
        }
    }
}

const OUTER: Glass = Glass {
    deep: false,
    alpha: None,
};
const INSIDE: Glass = Glass {
    deep: true,
    alpha: None,
};

fn inside(alpha: [f32; 2]) -> Glass {
    Glass {
        deep: true,
        alpha: Some(alpha),
    }
}

/// The base line alpha, which the strokes below scale.
const LINE_ALPHA: f32 = 0.15;
/// The base nerve alpha, which the nerve strands scale.
const NERVE_ALPHA: f32 = 0.55;

fn build() -> Model {
    let mut b = Builder {
        model: Model {
            glass: Mesh::default(),
            lines: Vec::new(),
            dots: Vec::new(),
            draws: Vec::new(),
            parts: Vec::new(),
            picks: Vec::new(),
            reach: Mesh::default(),
        },
    };

    // The cerebrum, cut into its parts: each triangle goes to the part its
    // middle lies in, and every part reads the one vertex list.
    let cerebrum = shaped(cortex, 220, 150);
    let mut cut: Vec<(&'static str, Vec<u32>)> = Vec::new();
    for tri in cerebrum.indices.chunks(3) {
        let middle = tri
            .iter()
            .map(|&i| f64s(cerebrum.positions[i as usize]))
            .fold([0.; 3], add);
        let id = cortex_part(scale(middle, 1. / 3.));
        match cut.iter_mut().find(|(p, _)| *p == id) {
            Some((_, list)) => list.extend(tri),
            None => cut.push((id, tri.to_vec())),
        }
    }
    let base = b.vertices(&cerebrum);
    let centre = Mesh::centre(&cerebrum.positions);
    for (id, indices) in &cut {
        let id = *id;
        b.glass_over(id, base, indices, centre, (OUTER, 3, id != "cortex"));
        if id != "cortex" {
            // The label points at the part's surface, not at the middle of
            // its cap.
            let towards = normalize(sub(left_centre(&cerebrum.positions, indices), C0));
            b.anchor(id, cortex(towards).0);
        }
    }
    let cerebellum = shaped(cerebellum_surface, 140, 90);
    b.glass("cerebellum", &cerebellum, OUTER, 3, true);
    b.anchor(
        "cerebellum",
        left_centre(&cerebellum.positions, &cerebellum.indices),
    );

    // The net of dots and lines over the surface, cut the same way.
    let points = sample(cortex, 1500);
    b.overlay(&points, &net(&points, 2, 0.15), cortex_part);
    let points = sample(cerebellum_surface, 260);
    b.overlay(&points, &net(&points, 2, 0.1), |_| "cerebellum");

    // The parts inside.
    for &(id, make) in DEEP {
        let mesh = make();
        b.glass(id, &mesh, INSIDE, 1, true);
        b.anchor(id, left_centre(&mesh.positions, &mesh.indices));
    }
    b.glass("subc", &stem(), INSIDE, 1, true);
    b.anchor("subc", [0.06, -0.36, -0.19]);
    for &(id, points, radius) in CORD {
        b.glass(
            id,
            &tube(&points, radius, 20, 16),
            inside([0.08, 0.42]),
            1,
            true,
        );
        b.anchor(id, [0., points[1][1], points[1][2]]);
    }
    // The cord frays into fine lines below its last segment.
    let mut frayed = Vec::new();
    for f in 0..7 {
        let f = f64::from(f);
        let mut prev = [0., -1.26, -0.47];
        for i in 1..=14 {
            let t = f64::from(i) / 14.;
            let p = [
                (f * 1.7).sin() * 0.06 * t * 2.,
                -1.26 - 0.2 * t,
                -0.47 - 0.04 * t + (f * 2.1).cos() * 0.05 * t,
            ];
            frayed.extend([f32s(prev), f32s(p)]);
            prev = p;
        }
    }
    b.lines(
        "nats-server",
        frayed,
        Stroke {
            tint: Tint::Strand,
            alpha: LINE_ALPHA * 0.8,
            size: 0.,
        },
    );

    // Nerves: a strand, fraying fibres and the ending, with a wider strand
    // nobody sees so they are easy to point at.
    for &(id, points) in NERVES {
        let curve = Curve::new(points.to_vec());
        b.glass(
            id,
            &tube_on(&curve, 48, 0.0075, 8),
            inside([NERVE_ALPHA * 0.6, NERVE_ALPHA]),
            1,
            true,
        );
        b.lines(
            id,
            fibres(id, &curve),
            Stroke {
                tint: Tint::Strand,
                alpha: LINE_ALPHA * 1.3,
                size: 0.,
            },
        );
        b.glass(
            id,
            &ellipsoid(points[2], [0.028; 3], 20),
            inside([0.3, 0.75]),
            1,
            true,
        );
        let wide = tube_on(&curve, 48, 0.05, 8);
        let reach = &mut b.model.reach;
        let base = reach.positions.len() as u32;
        let first = reach.indices.len() as u32;
        reach.positions.extend(&wide.positions);
        reach.indices.extend(wide.indices.iter().map(|i| i + base));
        let pick = Pick {
            part: id,
            reach: true,
            first,
            count: wide.indices.len() as u32,
            front_only: true,
            bounds: bounds(&reach.positions, &reach.indices[first as usize..]),
        };
        b.model.picks.push(pick);
        b.anchor(id, points[2]);
    }

    // Cells: synapses as a small joined cluster, astrocytes as star cells.
    let synapses = cluster([0.2, 0.2, 0.42], 0.13, 28, 5);
    let balls = merge(
        synapses
            .iter()
            .map(|&v| ellipsoid(v, [0.013; 3], 10))
            .collect(),
    );
    b.glass("synapse", &balls, inside([0.3, 0.7]), 1, true);
    let joins = net(&synapses, 3, 0.14)
        .into_iter()
        .flat_map(|(i, j)| [f32s(synapses[i]), f32s(synapses[j])])
        .collect();
    b.lines(
        "synapse",
        joins,
        Stroke {
            tint: Tint::Dot,
            alpha: LINE_ALPHA * 1.4,
            size: 0.,
        },
    );
    b.anchor("synapse", [0.2, 0.2, 0.42]);

    let cells = cluster([0.28, 0.3, -0.28], 0.14, 9, 11);
    let bodies = merge(
        cells
            .iter()
            .map(|&v| ellipsoid(v, [0.017; 3], 10))
            .collect(),
    );
    b.glass("astrocyte", &bodies, inside([0.3, 0.7]), 1, true);
    let mut rand = Seeded(3);
    let mut rays = Vec::new();
    for &c in &cells {
        for _ in 0..7 {
            let d = rand.direction();
            let d = scale(d, 0.035 + 0.03 * rand.next().abs());
            rays.extend([f32s(c), f32s(add(c, d))]);
        }
    }
    b.lines(
        "astrocyte",
        rays,
        Stroke {
            tint: Tint::Dot,
            alpha: LINE_ALPHA * 1.6,
            size: 0.,
        },
    );
    b.anchor("astrocyte", [0.28, 0.3, -0.28]);

    for part in &mut b.model.parts {
        if part.id != "cortex" {
            part.glow = if WIDE_GLOW.contains(&part.id) {
                0.75
            } else {
                0.5
            };
        }
    }
    b.model
}
