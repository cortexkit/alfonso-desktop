//! The tab's small diagrams: one picture for each way to use several
//! sign-ins, and the stripes over the part of a sign-in that is kept free.
//! In a picture a circle is a chat or a run, a box is a sign-in, and a
//! dashed line is one that may go elsewhere next time. None of them says
//! anything that the words beside it don't.

use alfonso_core::wire::routing_page::Strategy;
use rune::{Color, El, LineCap, Shape, canvas_with};

use crate::palette::Palette;

/// The size the pictures are drawn for. They shrink with a narrow tile.
const WIDTH: f32 = 190.;
const HEIGHT: f32 = 46.;
/// How strong a sign-in's box is drawn beside the chats' own colour.
const PALE: f32 = 0.2;
/// The dashes of a line, and the gaps between them.
const DASH: f32 = 4.;
/// How wide a stripe and the gap after it are, along a side.
const STRIPE: f32 = 5.5;
const STRIPE_INK: f32 = 0.38;
const STRIPE_GROUND: f32 = 0.14;

/// The two rows a picture has: the middles of their circles and boxes.
const ROWS: [f32; 2] = [12., 34.];
const MIDDLE: f32 = 23.;
const CIRCLE_X: f32 = 22.;
const CIRCLE: f32 = 6.;
/// The ring of a chat that is only starting.
const RING: f32 = 2.;
const LINE: f32 = 2.;
/// Where a line leaves a circle and where it ends before a box.
const LINE_FROM: f32 = 34.;
const LINE_TO: f32 = 130.;
/// A box's left edge, its size and its rounding.
const BOX_X: f32 = 136.;
const BOX: [f32; 2] = [40., 16.];
const BOX_RADIUS: f32 = 4.;

#[derive(Clone, Copy)]
struct Inks {
    first: Color,
    second: Color,
    line: Color,
    ground: Color,
    unused: Color,
}

/// The picture for `way`, as wide as the tile it stands in.
pub(super) fn way(way: &Strategy, p: &Palette) -> El {
    let way = way.clone();
    let inks = Inks {
        first: p.hues.green.color(),
        second: p.hues.yellow.color(),
        line: p.ink_4,
        ground: p.raised,
        unused: p.sheet_3,
    };
    canvas_with(move |[w, h], _| {
        let scale = (w / WIDTH).min(h / HEIGHT).max(0.);
        let pen = Pen {
            shape: Shape::new(),
            scale,
            left: (w - WIDTH * scale) / 2.,
            top: (h - HEIGHT * scale) / 2.,
        };
        draw(pen, &way, inks).shape
    })
    .w_full()
    .h(HEIGHT)
    .a11y_hidden()
}

fn draw(pen: Pen, way: &Strategy, inks: Inks) -> Pen {
    let Inks {
        first,
        second,
        line,
        ground,
        unused,
    } = inks;
    let [above, below] = ROWS;
    let across = |y: f32| [[LINE_FROM, y], [LINE_TO, y]];
    let shared = |pen: Pen| {
        pen.sign_in(above, first.alpha(PALE))
            .sign_in(below, second.alpha(PALE))
    };
    match way {
        Strategy::Sticky => shared(
            pen.circle(above, first)
                .circle(below, second)
                .line(across(above), line)
                .line(across(below), line),
        ),
        Strategy::Hybrid => shared(
            pen.circle(above, first)
                .ring(below, first, ground)
                .line(across(above), line)
                .dashed(across(below), line),
        ),
        Strategy::RoundRobin => shared(
            pen.circle(MIDDLE, first)
                .dashed([[LINE_FROM, MIDDLE - LINE], [LINE_TO, above]], line)
                .dashed([[LINE_FROM, MIDDLE + LINE], [LINE_TO, below]], line),
        ),
        Strategy::Ordered => {
            // The second sign-in comes only after the first.
            let x = BOX_X + BOX[0] / 2.;
            let [from, to] = [above + BOX[1] / 2., below - BOX[1] / 2.];
            pen.circle(above, first)
                .line(across(above), line)
                .line([[x, from], [x, to]], line)
                .sign_in(above, first)
                .sign_in(below, unused)
        }
        Strategy::Unknown(_) => pen,
    }
}

/// Draws on the pictures' own scale.
struct Pen {
    shape: Shape,
    scale: f32,
    left: f32,
    top: f32,
}

impl Pen {
    fn at(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [self.left + x * self.scale, self.top + y * self.scale]
    }

    fn rounded(mut self, [x, y, w, h]: [f32; 4], radius: f32, ink: Color) -> Self {
        let ([x, y], scale) = (self.at([x, y]), self.scale);
        let rect = [x, y, w * scale, h * scale];
        self.shape = self.shape.rounded_rect(rect, radius * scale, ink);
        self
    }

    fn disc(self, y: f32, radius: f32, ink: Color) -> Self {
        let side = 2. * radius;
        self.rounded([CIRCLE_X - radius, y - radius, side, side], radius, ink)
    }

    fn circle(self, y: f32, ink: Color) -> Self {
        self.disc(y, CIRCLE, ink)
    }

    fn ring(self, y: f32, ink: Color, inside: Color) -> Self {
        self.disc(y, CIRCLE + RING / 2., ink)
            .disc(y, CIRCLE - RING / 2., inside)
    }

    fn sign_in(self, y: f32, ink: Color) -> Self {
        let [w, h] = BOX;
        self.rounded([BOX_X, y - h / 2., w, h], BOX_RADIUS, ink)
    }

    fn line(mut self, [from, to]: [[f32; 2]; 2], ink: Color) -> Self {
        let (from, to) = (self.at(from), self.at(to));
        let width = LINE * self.scale;
        self.shape = self.shape.line(from, to, width, LineCap::Butt, ink);
        self
    }

    fn dashed(mut self, [from, to]: [[f32; 2]; 2], ink: Color) -> Self {
        let [dx, dy] = [to[0] - from[0], to[1] - from[1]];
        let length = dx.hypot(dy);
        let point = |along: f32| {
            let part = (along / length).min(1.);
            [from[0] + dx * part, from[1] + dy * part]
        };
        let mut along = 0.;
        while along < length {
            self = self.line([point(along), point(along + DASH)], ink);
            along += 2. * DASH;
        }
        self
    }
}

/// Slanted stripes of `ink` over the whole box they are drawn in.
pub(super) fn stripes(ink: Color) -> El {
    canvas_with(move |[w, h], _| {
        let mut shape = Shape::new().rect([0., 0., w, h], ink.alpha(STRIPE_GROUND));
        let mut from = 0.;
        while from < w + h {
            shape = shape.fill(stripe(w, h, from, from + STRIPE), ink.alpha(STRIPE_INK));
            from += 2. * STRIPE;
        }
        shape
    })
}

/// The part of a `w` by `h` box between the slanted lines on which x and y
/// add up to `from` and to `to`: its corners, in order round it.
fn stripe(w: f32, h: f32, from: f32, to: f32) -> Vec<[f32; 2]> {
    let right = |sum: f32| [sum.min(w), (sum - w).clamp(0., h)];
    let left = |sum: f32| [(sum - h).clamp(0., w), sum.min(h)];
    let mut corners = vec![right(from)];
    if from < w && w < to {
        corners.push([w, 0.]);
    }
    corners.push(right(to));
    corners.push(left(to));
    if from < h && h < to {
        corners.push([0., h]);
    }
    corners.push(left(from));
    corners
}
