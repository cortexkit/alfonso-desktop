//! Geometry shared by content that pans and zooms inside a fixed frame.

/// The origin in frame points and the scale, where 1 is full size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub x: f32,
    pub y: f32,
    pub k: f32,
}

pub type Size = (f32, f32);

/// The scale at which the whole content fits in the frame.
pub fn fit_scale(content: Size, frame: Size) -> f32 {
    (frame.0 / content.0).min(frame.1 / content.1)
}

impl View {
    pub fn at(self, (x, y): Size) -> Size {
        (x * self.k + self.x, y * self.k + self.y)
    }

    pub fn dragged(self, from: Size, to: Size) -> Self {
        Self {
            x: self.x + to.0 - from.0,
            y: self.y + to.1 - from.1,
            ..self
        }
    }

    pub fn zoom_label(self) -> String {
        format!("{}%", (self.k * 100.).round())
    }
}

#[derive(Clone, Copy)]
pub struct Limits(pub f32, pub f32);

/// The scale change for one step of the zoom controls.
pub const STEP: f32 = 1.2;

impl Limits {
    /// Zoom about a frame point, keeping the content beneath it still.
    pub fn zoomed(self, view: View, factor: f32, about: Size) -> View {
        self.zoomed_to(view, view.k * factor, about)
    }

    pub fn zoomed_to(self, view: View, scale: f32, about: Size) -> View {
        let k = scale.clamp(self.0, self.1);
        let by = k / view.k;
        View {
            x: about.0 - (about.0 - view.x) * by,
            y: about.1 - (about.1 - view.y) * by,
            k,
        }
    }

    pub fn zoomed_at_centre(self, view: View, factor: f32, frame: Size) -> View {
        self.zoomed(view, factor, (frame.0 / 2., frame.1 / 2.))
    }

    pub fn scrolled(self, view: View, (dx, dy): Size, zoom: bool, about: Size) -> View {
        if zoom {
            self.zoomed(view, (dy * 0.01).exp(), about)
        } else {
            view.dragged((0., 0.), (dx, dy))
        }
    }

    pub fn pinched(self, view: View, delta: f32, about: Size) -> View {
        self.zoomed(view, 1. + delta, about)
    }
}

/// A picture's dimensions in points at 100%, and the room it can move in.
#[derive(Clone, Copy, PartialEq)]
pub struct Picture {
    pub size: Size,
    pub frame: Size,
}

impl Picture {
    pub fn new((w, h): (u32, u32), scale: f32, frame: Size) -> Self {
        Self {
            size: (w as f32 / scale, h as f32 / scale),
            frame,
        }
    }

    pub fn fit(self) -> View {
        self.clamp(View {
            x: 0.,
            y: 0.,
            k: fit_scale(self.size, self.frame).min(1.),
        })
    }

    pub fn limits(self) -> Limits {
        Limits(self.fit().k.min(0.1), 8.)
    }

    pub fn exceeds_frame(self, view: View) -> bool {
        let (w, h) = self.scaled_size(view);
        w > self.frame.0 + 0.001 || h > self.frame.1 + 0.001
    }

    pub fn scaled_size(self, view: View) -> Size {
        (self.size.0 * view.k, self.size.1 * view.k)
    }

    /// Keep the picture covering every point it can on each axis. If it
    /// cannot cover the whole axis, keep the empty space equal on either side.
    pub fn clamp(self, view: View) -> View {
        let (w, h) = self.scaled_size(view);
        let offset = |at: f32, spare: f32| {
            if spare >= 0. {
                spare / 2.
            } else {
                at.clamp(spare, 0.)
            }
        };
        View {
            x: offset(view.x, self.frame.0 - w),
            y: offset(view.y, self.frame.1 - h),
            ..view
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_the_pointer_on_the_same_content() {
        let view = View {
            x: 12.,
            y: 20.,
            k: 1.,
        };
        let at = (110., 95.);
        let target = (98., 75.);
        for zoomed in [
            Limits(0.1, 8.).zoomed(view, 2., at),
            Limits(0.1, 8.).scrolled(view, (0., 20.), true, at),
            Limits(0.1, 8.).pinched(view, 0.2, at),
        ] {
            let (x, y) = zoomed.at(target);
            assert!((x - at.0).abs() < 0.001 && (y - at.1).abs() < 0.001);
        }
    }

    #[test]
    fn picture_limits_allow_zooming_out_as_far_as_fit_or_ten_percent() {
        for (size, floor) in [((1000, 500), 0.1), ((6000, 3000), 0.05)] {
            let picture = Picture::new(size, 1., (300., 200.));
            let fit = picture.fit();
            assert_eq!(picture.limits().zoomed(fit, 0.001, (0., 0.)).k, floor);
            assert_eq!(picture.limits().zoomed(fit, 1000., (0., 0.)).k, 8.);
        }
    }

    #[test]
    fn picture_pan_stops_at_each_edge_and_centres_a_short_axis() {
        let picture = Picture::new((380, 240), 1., (300., 200.));
        for (x, edge_x) in [(-999., -80.), (999., 0.)] {
            for (y, edge_y) in [(-999., -40.), (999., 0.)] {
                let clamped = picture.clamp(View { x, y, k: 1. });
                assert_eq!((clamped.x, clamped.y), (edge_x, edge_y));
            }
        }
        let wide = Picture::new((600, 100), 1., (300., 200.));
        let clamped = wide.clamp(View {
            x: -90.,
            y: -90.,
            k: 1.,
        });
        assert_eq!((clamped.x, clamped.y), (-90., 50.));
    }

    #[test]
    fn picture_fit_centres_wide_tall_and_small_pictures_without_enlarging() {
        let frame = (300., 200.);
        for (pixels, size, origin) in [
            ((600, 200), (300., 100.), (0., 50.)),
            ((200, 400), (100., 200.), (100., 0.)),
            ((100, 80), (100., 80.), (100., 60.)),
        ] {
            let picture = Picture::new(pixels, 1., frame);
            let fit = picture.fit();
            assert_eq!(picture.scaled_size(fit), size);
            assert_eq!((fit.x, fit.y), origin);
        }
    }

    #[test]
    fn full_size_converts_pixels_to_points_at_each_display_scale() {
        for (scale, size) in [
            (1., (2816., 2016.)),
            (1.5, (1877.3334, 1344.)),
            (2., (1408., 1008.)),
        ] {
            let picture = Picture::new((2816, 2016), scale, (1000., 800.));
            assert_eq!(
                picture.scaled_size(View {
                    x: 0.,
                    y: 0.,
                    k: 1.
                }),
                size
            );
        }
    }
}
