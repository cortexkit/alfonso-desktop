//! The status page's see-through brain, drawn by the app on its own graphics device
//! through a Rune compositor: its procedural meshes (`mesh`), painted and laid into
//! the page's effect slot (`draw`), and its camera, which finds the part under the
//! pointer and places each part's label (`pick`).
//!
//! The page puts [`slot`] where the brain goes and the window carries a
//! [`BrainCompositor`], which asks the page's state for a [`BrainView`] each
//! frame. The brain asks for frames only while a turn or a fade runs, and
//! once when a graphics device comes back after a loss; at rest it asks for
//! none. While no device can draw it, [`BrainDevice::drawable`] tells the
//! page to lay out without it.

mod draw;
mod mesh;
mod pick;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use alfonso_core::status_page::HealthWord;
use alfonso_core::status_page::brain_motion::{Angle, BrainSample, PartLight, PartStyle};
use rune::El;
use rune::compose::{Compositor, Frame};

use crate::palette::{BrainTints, Palette};

/// The tag of the brain's effect slot, the one slot the app's compositor
/// paints.
pub(crate) const MARK: u32 = 7_001;

/// The brain's place on the page: an effect slot the compositor paints. The
/// page sizes and places it; it carries no role, so screen readers pass it
/// by and read the list beside it. `data` comes back to the page's
/// [`ViewOf`] each frame, for example to say which window's brain it is.
pub(crate) fn slot(data: [f32; 4]) -> El {
    rune::effect(MARK).effect_data(data)
}

/// The light a part takes for its module's health: the palette's green,
/// amber and red for healthy, degraded and failing, and its ink tones for a
/// module that has no health result or is turned off.
pub(crate) fn part_style(palette: &Palette, health: HealthWord) -> PartStyle {
    let colour = match health {
        HealthWord::Healthy => palette.ok,
        HealthWord::Degraded => palette.warn,
        HealthWord::Failing => palette.danger,
        HealthWord::LastSeenRunning
        | HealthWord::Checking
        | HealthWord::NotBackYet
        | HealthWord::NotReported => palette.ink_3,
        HealthWord::TurnedOff => palette.ink_4,
    };
    PartStyle {
        health,
        colour: [colour.r, colour.g, colour.b],
    }
}

/// Everything one frame of the brain shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BrainView {
    pub(crate) angle: Angle,
    /// The light of each part whose module is installed. A part missing
    /// here is drawn as unlit shell that the pointer passes through.
    lights: Vec<(&'static str, PartLight)>,
    tints: BrainTints,
    /// Whether a turn or a fade is still running.
    pub(crate) animating: bool,
}

impl BrainView {
    /// The brain as the page's motion has it at one moment, in the
    /// palette's colours. Lights for modules the brain has no part for are
    /// left out.
    pub(crate) fn new(sample: &BrainSample<'_>, palette: &Palette) -> BrainView {
        let parts = &mesh::model().parts;
        let lights = sample
            .lights()
            .filter_map(|(id, light)| {
                parts
                    .iter()
                    .find(|part| part.id == id && part.id != "cortex")
                    .map(|part| (part.id, light))
            })
            .collect();
        BrainView {
            angle: sample.angle,
            lights,
            tints: palette.brain(),
            animating: sample.animating,
        }
    }

    fn light(&self, part: &str) -> Option<PartLight> {
        self.lights
            .iter()
            .find(|(id, _)| *id == part)
            .map(|(_, light)| *light)
    }
}

/// The page's answer to "what does the brain show now?": given the app's
/// state, the slot's `data` and Rune's frame clock, the brain to draw, or
/// none to leave the slot empty.
pub(crate) type ViewOf<S> = fn(&S, [f32; 4], Duration) -> Option<BrainView>;

/// No frame has said yet whether a device can draw.
const UNKNOWN: u8 = 0;
/// A device drew the last frame.
const WORKING: u8 = 1;
/// The device was lost and no device has drawn a frame since.
const LOST: u8 = 2;
/// A scene or a test stands in for a computer where no device could be
/// made: frames drawn on the device it does have leave the loss in place.
const HELD: u8 = 3;

/// Whether a graphics device can draw the brain. The page keeps one in its
/// state and lays out without the brain while it is false; the list beside
/// the brain stays as it is. Clones share one state, which starts as
/// `UNKNOWN`.
///
/// It also keeps which windows' brain slots a compositor reached, so a
/// window whose frames never reach one (Rune gives a window's frames only
/// to the compositor it was built with) is noticed instead of showing an
/// empty slot with nothing said.
#[derive(Clone, Debug)]
pub(crate) struct BrainDevice {
    state: Arc<AtomicU8>,
    reach: Arc<Mutex<Reach>>,
}

/// For each window, by its number: the frame clock of the last frame in
/// which a compositor reached its brain slot, and whether a frame drawn
/// without that was already reported.
#[derive(Debug, Default)]
struct Reach {
    reached: HashMap<u64, f64>,
    reported: HashSet<u64>,
}

impl Default for BrainDevice {
    fn default() -> Self {
        BrainDevice {
            state: Arc::new(AtomicU8::new(UNKNOWN)),
            reach: Arc::default(),
        }
    }
}

impl BrainDevice {
    /// False once the device was lost until a device draws a frame again:
    /// when Rune can't make a new one, the window goes on without the GPU and
    /// the brain can't be drawn.
    pub(crate) fn drawable(&self) -> bool {
        !matches!(self.state.load(Ordering::Acquire), LOST | HELD)
    }

    fn lost(&self) {
        self.state.store(LOST, Ordering::Release);
    }

    /// Stands in, for a test of a page, for Rune letting the device go
    /// with no new one to draw on.
    #[cfg(test)]
    pub(crate) fn lose(&self) {
        self.lost();
    }

    /// Stands in, for a scene or a test of the page, for a computer where
    /// Rune could make no device to draw the brain on. A picture is drawn on
    /// a working device, whose first frame would end an ordinary loss, so
    /// this one lasts. It exists for scenes and tests; the live draw never
    /// calls it.
    pub(crate) fn hold_lost(&self) {
        self.state.store(HELD, Ordering::Release);
    }

    /// Notes that a device draws this frame; true when that ends a loss.
    /// A loss held for a scene or a test stays.
    fn working(&self) -> bool {
        self.state
            .try_update(Ordering::AcqRel, Ordering::Acquire, |was| {
                (was != HELD).then_some(WORKING)
            })
            == Ok(LOST)
    }

    /// Notes that a compositor reached window `window`'s brain slot in the
    /// frame at `clock`.
    fn reached(&self, window: u64, clock: f64) {
        if let Ok(mut reach) = self.reach.lock() {
            reach.reached.insert(window, clock);
        }
    }

    /// After a frame at `clock` that drew window `window`'s brain slot:
    /// true, once for each window, when no compositor reached the slot in
    /// that frame, so the brain is missing there.
    pub(crate) fn missed(&self, window: u64, clock: f64) -> bool {
        let Ok(mut reach) = self.reach.lock() else {
            return false;
        };
        reach.reached.get(&window) != Some(&clock) && reach.reported.insert(window)
    }
}

/// Where the page keeps its [`BrainDevice`] in the app's state.
pub(crate) type DeviceOf<S> = fn(&S) -> &BrainDevice;

/// Draws the brain into its slot, and every other frame as Rune would.
pub(crate) struct BrainCompositor<S> {
    view_of: ViewOf<S>,
    device_of: DeviceOf<S>,
    /// The page's device state as the last frame found it, kept to be marked
    /// when the device is lost, which happens outside any frame.
    device: Option<BrainDevice>,
    gpu: Option<draw::Gpu>,
    animating: bool,
    drew: bool,
}

impl<S> BrainCompositor<S> {
    pub(crate) fn new(view_of: ViewOf<S>, device_of: DeviceOf<S>) -> Self {
        BrainCompositor {
            view_of,
            device_of,
            device: None,
            gpu: None,
            animating: false,
            drew: false,
        }
    }
}

impl<S: 'static> Compositor<S> for BrainCompositor<S> {
    fn render(&mut self, f: &mut Frame<'_, S>) {
        let device = (self.device_of)(&f.rt.state).clone();
        // The page laid out without the brain while the device was lost:
        // one more frame lets it put the brain back.
        if device.working() {
            f.request_redraw();
        }
        let clock = Duration::from_secs_f64(f.rt.clock.max(0.));
        let found = f.rt.effect_slot(MARK).and_then(|slot| {
            device.reached(slot.data[0] as u64, f.rt.clock);
            let view = (self.view_of)(&f.rt.state, slot.data, clock)?;
            Some(((slot.rect, slot.scale), view))
        });
        self.device = Some(device);
        let key = f.device_key();
        if self.gpu.as_ref().is_some_and(|gpu| gpu.key != key) {
            self.gpu = None;
        }
        self.animating = found.as_ref().is_some_and(|(_, view)| view.animating);
        self.drew = found.is_some();
        let Some((place, view)) = found else {
            f.draw_ui();
            return;
        };
        let gpu = self
            .gpu
            .get_or_insert_with(|| draw::Gpu::new(f.device, f.adapter(), key));
        if !gpu.paint(f.device, f.queue, f.encoder, place, &view) {
            f.effects_unchanged();
        }
        let clear = f.rt.clear_color();
        let stops = f.fade_stops();
        f.ui.set_fade_stops(stops);
        f.ui.prepare(
            f.device,
            f.queue,
            &mut f.rt.text.atlas,
            &f.rt.instances,
            f.size,
        );
        let (device, queue) = (f.device, f.queue);
        let mut calls = 0;
        f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site| {
            if site.mark == MARK {
                gpu.place(device, queue, pass, site, calls);
                calls += 1;
            }
        });
    }

    /// Rune let the device go: everything made on it is dropped, and the page
    /// lays out without the brain until a device draws again.
    fn release_gpu(&mut self) {
        self.gpu = None;
        if let Some(device) = &self.device {
            device.lost();
        }
    }

    /// True only while the brain turns or a part's colour fades, so a
    /// resting window draws no frames.
    fn animating(&self) -> bool {
        self.animating
    }

    fn draws_own(&self) -> bool {
        self.drew
    }

    /// Everything is drawn through Rune's renderer, and a frame where the
    /// brain is unchanged says so, so the window can redraw only what
    /// changed around it.
    fn partial_frames(&self) -> bool {
        true
    }
}

/// Each part's label anchor in window points, for its pill label and hover
/// card, with the brain turned to `angle` in `area` (window points: x, y,
/// width, height). The page labels only the modules it lists.
pub(crate) fn anchors(angle: Angle, area: [f32; 4]) -> Vec<(&'static str, [f32; 2])> {
    let camera = pick::Camera::new([area[2], area[3]], angle);
    pick::anchors(mesh::model(), &camera)
        .map(|(id, [x, y])| (id, [area[0] + x, area[1] + y]))
        .collect()
}

/// Where the middle of the brain shows and how far its outline reaches from there,
/// in window points, with the brain turned to `angle` in `area` (window points: x,
/// y, width, height). The pill label of each module needing attention stands above
/// and to the side of this middle, by this reach.
pub(crate) fn outline(angle: Angle, area: [f32; 4]) -> ([f32; 2], f32) {
    let camera = pick::Camera::new([area[2], area[3]], angle);
    let [x, y] = camera.project([0., 0.1, -0.05]);
    (
        [area[0] + x, area[1] + y],
        (camera.pixels_per_unit() * 0.95) as f32,
    )
}

/// The part under `pointer` (window points) on the brain drawn in `area`
/// (window points: x, y, width, height). Only parts whose module is
/// installed can be found; the rest are shell the pointer passes through.
pub(crate) fn part_at(view: &BrainView, area: [f32; 4], pointer: [f32; 2]) -> Option<&'static str> {
    let at = [pointer[0] - area[0], pointer[1] - area[1]];
    if at[0] < 0. || at[1] < 0. || at[0] > area[2] || at[1] > area[3] {
        return None;
    }
    let camera = pick::Camera::new([area[2], area[3]], view.angle);
    pick::pick(mesh::model(), &camera, at, |part| {
        view.light(part).is_some()
    })
}

#[cfg(test)]
mod tests {
    use alfonso_core::status_page::brain_motion::BrainMotion;
    use alfonso_core::status_page::{ANATOMY, Anchor};
    use rune::render::{OFFSCREEN_FORMAT, Renderer};
    use rune::{Cx, Env, Runtime, el, wgpu};

    use super::*;
    use crate::palette::Theme;

    /// The window's size in points, and the brain's rectangle in it.
    const WINDOW: (f32, f32) = (640., 480.);
    const AREA: [f32; 4] = [20., 20., 600., 440.];

    fn palette() -> Palette {
        Palette::of(&Theme::DEFAULT_LIGHT)
    }

    /// The brain with every module of the brain's anatomy installed and healthy, apart
    /// from the ones `words` names.
    fn motion(words: &[(&str, HealthWord)]) -> BrainMotion {
        let p = palette();
        let mut motion = BrainMotion::default();
        let word = |id: &str| {
            words
                .iter()
                .find(|(named, _)| *named == id)
                .map_or(HealthWord::Healthy, |(_, word)| *word)
        };
        motion.set_parts(
            ANATOMY
                .iter()
                .map(|part| (part.module_id, part_style(&p, word(part.module_id)))),
            Duration::ZERO,
        );
        motion
    }

    fn view(motion: &BrainMotion, now: Duration) -> BrainView {
        BrainView::new(&motion.sample(now), &palette())
    }

    /// A page holding the brain to draw, with the brain's slot at `area`
    /// while a device can draw it, beside a stand-in for the module list.
    struct Page {
        view: Option<BrainView>,
        area: [f32; 4],
        window: (f32, f32),
        device: BrainDevice,
    }

    /// The stand-in list's tag: an effect slot the brain's compositor leaves
    /// alone, so the test can find its rectangle.
    const LIST: u32 = 9;

    fn page(s: &Page, _: &mut Cx<Page>) -> El {
        let [x, y, w, h] = s.area;
        let page = el()
            .size(s.window.0, s.window.1)
            .child(rune::effect(LIST).absolute(0., 0.).size(10., 40.));
        if s.device.drawable() {
            page.child(slot([0.; 4]).absolute(x, y).size(w, h))
        } else {
            page
        }
    }

    fn view_of(s: &Page, _: [f32; 4], _: Duration) -> Option<BrainView> {
        s.view.clone()
    }

    fn device_of(s: &Page) -> &BrainDevice {
        &s.device
    }

    fn compositor() -> BrainCompositor<Page> {
        BrainCompositor::new(view_of, device_of)
    }

    fn runtime(view: Option<BrainView>, area: [f32; 4]) -> Runtime<Page> {
        let state = Page {
            view,
            area,
            window: WINDOW,
            device: BrainDevice::default(),
        };
        let mut rt = Runtime::new(state, page, WINDOW, Env::new(false, 1.));
        rt.frame(0.);
        rt
    }

    /// Lays the page out again, as the page does when its device state
    /// changes, and lets a removed slot's exit fade finish (the app turns
    /// Rune's motion off; this bare page keeps it).
    fn lay_out(rt: &mut Runtime<Page>) {
        rt.invalidate();
        rt.frame(0.016);
        rt.frame(5.);
    }

    /// A window drawn with no screen, on whichever adapter Rune's tests use:
    /// on the build servers, the software one.
    struct Window {
        renderer: Renderer,
        texture: wgpu::Texture,
        size: (u32, u32),
    }

    impl Window {
        fn new() -> Option<Window> {
            Self::sized((WINDOW.0 as u32, WINDOW.1 as u32))
        }

        fn sized(size: (u32, u32)) -> Option<Window> {
            // Every test of this program draws with one shared device: several
            // devices drawing at once crashed Windows' software driver.
            crate::screen_tests::gpu::with_device(|gpu| {
                let renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
                let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("brain test window"),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: OFFSCREEN_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                Some(Window {
                    renderer,
                    texture,
                    size,
                })
            })
        }

        /// Draws one frame through `compositor` and reads its pixels back.
        fn draw<S: 'static>(
            &mut self,
            compositor: &mut BrainCompositor<S>,
            rt: &mut Runtime<S>,
        ) -> Vec<u8> {
            crate::screen_tests::gpu::with_device(|gpu| self.draw_on(gpu, compositor, rt))
        }

        fn draw_on<S: 'static>(
            &mut self,
            gpu: &rune::render::Gpu,
            compositor: &mut BrainCompositor<S>,
            rt: &mut Runtime<S>,
        ) -> Vec<u8> {
            let (w, h) = self.size;
            let target = self.texture.create_view(&Default::default());
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            compositor.render(&mut Frame {
                device: &gpu.device,
                queue: &gpu.queue,
                encoder: &mut encoder,
                target: &target,
                format: OFFSCREEN_FORMAT,
                size: (w, h),
                dt: 0.,
                update_ms: 0.,
                rt,
                ui: &mut self.renderer,
            });
            self.renderer.submit(&gpu.queue, encoder);
            let row = (w * 4).div_ceil(256) * 256;
            let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("brain test read"),
                size: u64::from(row * h),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            encoder.copy_texture_to_buffer(
                self.texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: None,
                    },
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            gpu.queue.submit([encoder.finish()]);
            buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            gpu.device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("the read finishes");
            let mapped = buffer.slice(..).get_mapped_range().expect("the read maps");
            mapped
                .chunks(row as usize)
                .flat_map(|line| &line[..(w * 4) as usize])
                .copied()
                .collect()
        }
    }

    /// The pixel at (x, y) of a frame read back.
    fn pixel(frame: &[u8], x: usize, y: usize) -> [u8; 4] {
        let at = (y * WINDOW.0 as usize + x) * 4;
        [frame[at], frame[at + 1], frame[at + 2], frame[at + 3]]
    }

    /// How many pixels inside and outside `area` differ from the window's
    /// ground in the top left corner.
    fn painted(frame: &[u8], area: [f32; 4]) -> (usize, usize) {
        let ground = pixel(frame, 0, 0);
        let (mut inside, mut outside) = (0, 0);
        for y in 0..WINDOW.1 as usize {
            for x in 0..WINDOW.0 as usize {
                if pixel(frame, x, y) == ground {
                    continue;
                }
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                if fx > area[0] && fy > area[1] && fx < area[0] + area[2] && fy < area[1] + area[3]
                {
                    inside += 1;
                } else {
                    outside += 1;
                }
            }
        }
        (inside, outside)
    }

    #[test]
    fn every_module_in_the_anatomy_has_its_part() {
        let model = mesh::model();
        for part in ANATOMY {
            let found = model.parts.iter().find(|p| p.id == part.module_id);
            let found = found.unwrap_or_else(|| panic!("{} has a part", part.module_id));
            if let Anchor::Point(at) = part.anchor {
                assert_eq!(
                    found.anchor, at,
                    "{}'s label points where the design's does",
                    part.module_id
                );
            }
        }
        let ids: Vec<&str> = model.parts.iter().map(|p| p.id).collect();
        assert!(ids.contains(&"subc") && ids.contains(&"cortex"));
        assert_eq!(
            ids.len(),
            ANATOMY.len() + 2,
            "one part per module, the brainstem and the rest of the cortex"
        );
        // three.js's sphere of 220 by 150 segments has 220 × 149 × 2
        // triangles; the cortex's parts share them all.
        let cortex: u32 = model
            .draws
            .iter()
            .filter(|d| d.order == 3 && d.part != "cerebellum")
            .map(|d| match d.shape {
                mesh::Shape::Glass { count, .. } => count / 3,
                _ => 0,
            })
            .sum();
        assert_eq!(cortex, 220 * 149 * 2);
        let glass = model
            .draws
            .iter()
            .filter(|d| matches!(d.shape, mesh::Shape::Glass { .. }))
            .count();
        assert_eq!(
            glass, 34,
            "the design's glass meshes, the cortex counted once per part"
        );
    }

    #[test]
    fn each_anchor_is_projected_into_the_brains_rectangle() {
        let anchors = anchors(Angle::START, AREA);
        assert_eq!(anchors.len(), ANATOMY.len() + 1);
        for (id, [x, y]) in anchors {
            assert!(
                x > AREA[0] && y > AREA[1] && x < AREA[0] + AREA[2] && y < AREA[1] + AREA[3],
                "{id} at {x}, {y} is inside the brain's rectangle"
            );
        }
    }

    #[test]
    fn picking_finds_an_installed_part_and_passes_through_the_rest() {
        let p = palette();
        let mut only = BrainMotion::default();
        only.set_parts(
            [("claustrum", part_style(&p, HealthWord::Healthy))],
            Duration::ZERO,
        );
        let installed = view(&only, Duration::ZERO);
        let (_, at) = anchors(Angle::START, AREA)
            .into_iter()
            .find(|(id, _)| *id == "claustrum")
            .expect("the claustrum has an anchor");
        assert_eq!(part_at(&installed, AREA, at), Some("claustrum"));
        let none = view(&BrainMotion::default(), Duration::ZERO);
        assert_eq!(
            part_at(&none, AREA, at),
            None,
            "a part with no module is unpickable shell"
        );
        assert_eq!(
            part_at(&installed, AREA, [AREA[0] + 4., AREA[1] + 4.]),
            None
        );
        assert_eq!(
            part_at(&installed, AREA, [4., 4.]),
            None,
            "outside the brain's rectangle"
        );
    }

    #[test]
    fn the_health_lights_come_from_the_palette() {
        let p = palette();
        let light = |word| part_style(&p, word).colour;
        assert_eq!(light(HealthWord::Healthy), [p.ok.r, p.ok.g, p.ok.b]);
        assert_eq!(light(HealthWord::Degraded), [p.warn.r, p.warn.g, p.warn.b]);
        assert_eq!(
            light(HealthWord::Failing),
            [p.danger.r, p.danger.g, p.danger.b]
        );
        assert_eq!(
            light(HealthWord::NotReported),
            [p.ink_3.r, p.ink_3.g, p.ink_3.b]
        );
        assert_eq!(
            light(HealthWord::TurnedOff),
            [p.ink_4.r, p.ink_4.g, p.ink_4.b]
        );
    }

    #[test]
    fn a_windowless_render_draws_the_brain_in_its_slot_and_nothing_else() {
        let Some(mut window) = Window::new() else {
            return;
        };
        let mut rt = runtime(Some(view(&motion(&[]), Duration::ZERO)), AREA);
        let mut compositor = compositor();
        let frame = window.draw(&mut compositor, &mut rt);
        let (inside, outside) = painted(&frame, AREA);
        assert_eq!(outside, 0, "nothing is drawn outside the brain's rectangle");
        let area = (AREA[2] * AREA[3]) as usize;
        assert!(
            inside > area / 20,
            "the brain covers its rectangle: {inside} of {area} pixels"
        );
        assert!(compositor.draws_own());

        let mut empty = runtime(None, AREA);
        let frame = window.draw(&mut compositor, &mut empty);
        assert_eq!(
            painted(&frame, AREA),
            (0, 0),
            "with no brain to show, the slot stays empty"
        );
        assert!(!compositor.draws_own());
    }

    /// The log's check for a window whose frames reach no compositor: a
    /// frame the compositor drew is fine, and one drawn without it is
    /// reported, once.
    #[test]
    fn a_frame_whose_brain_slot_no_compositor_reached_is_reported_once() {
        let Some(mut window) = Window::new() else {
            return;
        };
        let mut rt = runtime(Some(view(&motion(&[]), Duration::ZERO)), AREA);
        let device = rt.state.device.clone();
        window.draw(&mut compositor(), &mut rt);
        assert!(
            !device.missed(0, rt.clock),
            "the compositor reached the slot in this frame"
        );
        // A frame laid out and drawn without the compositor.
        rt.frame(1.);
        assert!(device.missed(0, rt.clock), "no compositor reached it");
        assert!(!device.missed(0, rt.clock), "it is reported only once");
    }

    #[test]
    fn losing_and_recreating_the_device_redraws_the_brain() {
        let Some(mut first) = Window::new() else {
            return;
        };
        let mut rt = runtime(Some(view(&motion(&[]), Duration::ZERO)), AREA);
        let device = rt.state.device.clone();
        let mut compositor = compositor();
        let before = first.draw(&mut compositor, &mut rt);
        assert!(painted(&before, AREA).0 > 0, "the brain is drawn");

        compositor.release_gpu();
        assert!(
            compositor.gpu.is_none(),
            "nothing made on the lost device is kept"
        );
        assert!(!device.drawable());
        lay_out(&mut rt);
        assert!(
            rt.effect_slot(MARK).is_none(),
            "the page lays out without the brain"
        );

        // Rune makes a new device. Its first frame finds the page without
        // the brain and says the brain can be drawn again.
        let Some(mut second) = Window::new() else {
            return;
        };
        let without = second.draw(&mut compositor, &mut rt);
        assert!(device.drawable(), "the new device drew a frame");
        assert_eq!(painted(&without, AREA), (0, 0));
        lay_out(&mut rt);
        let after = second.draw(&mut compositor, &mut rt);
        assert_eq!(compositor.gpu.as_ref().map(|gpu| gpu.paints), Some(1));
        // Two devices may round differently: nearly everywhere by one step of
        // colour at most, and a little more on the smoothed edges, as the
        // graphics of a virtual Mac do. A missing part or another colour
        // differs far more, or in far more places.
        assert_eq!(after.len(), before.len());
        let steps = after.iter().zip(&before).map(|(a, b)| a.abs_diff(*b));
        let widest = steps.clone().max().unwrap();
        let differ = steps.filter(|&steps| steps > 1).count();
        // Four colour values make a pixel, and one in fifty of them may differ.
        let drawn = painted(&before, AREA).0 * 4;
        assert!(
            widest <= 24 && differ * 50 < drawn,
            "the new device draws the same brain: {differ} of {} colour values \
             differ, the widest by {widest}",
            after.len()
        );
    }

    #[test]
    fn a_failed_recreate_shows_the_page_without_the_brain_and_the_list_unchanged() {
        let Some(mut window) = Window::new() else {
            return;
        };
        let mut rt = runtime(Some(view(&motion(&[]), Duration::ZERO)), AREA);
        assert!(
            rt.state.device.drawable(),
            "the page shows the brain until a device is lost"
        );
        let mut compositor = compositor();
        window.draw(&mut compositor, &mut rt);
        let list = rt.effect_slot(LIST).map(|slot| slot.rect);
        assert!(rt.effect_slot(MARK).is_some());

        // Rune lets the device go and can't make another: no frame reaches
        // the compositor after this, and the page lays out without the brain.
        compositor.release_gpu();
        assert!(!rt.state.device.drawable());
        lay_out(&mut rt);
        assert!(rt.effect_slot(MARK).is_none(), "no brain is laid out");
        assert_eq!(
            rt.effect_slot(LIST).map(|slot| slot.rect),
            list,
            "the list stays where it was"
        );
    }

    #[test]
    fn a_loss_held_for_a_scene_lasts_through_frames_on_a_working_device() {
        let Some(mut window) = Window::new() else {
            return;
        };
        let mut rt = runtime(Some(view(&motion(&[]), Duration::ZERO)), AREA);
        rt.state.device.hold_lost();
        lay_out(&mut rt);
        let mut compositor = compositor();
        let frame = window.draw(&mut compositor, &mut rt);
        assert!(!rt.state.device.drawable(), "the loss is still held");
        lay_out(&mut rt);
        assert!(rt.effect_slot(MARK).is_none(), "no brain is laid out");
        assert_eq!(painted(&frame, AREA), (0, 0), "no brain is drawn");
    }

    #[test]
    fn the_brain_asks_for_frames_only_while_it_turns_or_fades() {
        let Some(mut window) = Window::new() else {
            return;
        };
        let mut moving = motion(&[]);
        let mut compositor = compositor();
        let mut rest = runtime(Some(view(&moving, Duration::ZERO)), AREA);
        window.draw(&mut compositor, &mut rest);
        assert!(!compositor.animating(), "at rest");
        window.draw(&mut compositor, &mut rest);
        assert_eq!(
            compositor.gpu.as_ref().map(|gpu| gpu.paints),
            Some(1),
            "an unchanged brain is not painted again"
        );

        let start = Duration::from_secs(1);
        moving.point_at_list(Some("claustrum"), start);
        let mut turning = runtime(
            Some(view(&moving, start + Duration::from_millis(100))),
            AREA,
        );
        window.draw(&mut compositor, &mut turning);
        assert!(compositor.animating(), "the turn to the claustrum runs");

        let mut turned = runtime(Some(view(&moving, start + Duration::from_secs(2))), AREA);
        window.draw(&mut compositor, &mut turned);
        assert!(!compositor.animating(), "the turn and the fade have ended");
    }

    #[test]
    fn a_resized_rectangle_gets_a_picture_of_its_new_size() {
        let Some(mut window) = Window::new() else {
            return;
        };
        let brain = view(
            &motion(&[("claustrum", HealthWord::Degraded)]),
            Duration::ZERO,
        );
        let mut compositor = compositor();
        for area in [AREA, [40., 60., 400., 300.]] {
            let mut rt = runtime(Some(brain.clone()), area);
            let frame = window.draw(&mut compositor, &mut rt);
            let (inside, outside) = painted(&frame, area);
            assert_eq!(outside, 0, "nothing is drawn outside {area:?}");
            assert!(inside > 0, "the brain fills {area:?}");
            let size = compositor.gpu.as_ref().and_then(|gpu| gpu.picture_size());
            assert_eq!(size, Some([area[2] as u32, area[3] as u32]));
        }
    }

    /// Draws frames of the app's window `1/60` s apart, each through the
    /// brain's compositor as Rune's window does, while the compositor asks
    /// for the next one. Returns how many frames it asked for, and checks
    /// that each of them painted a new picture of the brain.
    fn draw_while_moving(
        rt: &mut Runtime<crate::state::App>,
        window: &mut Window,
        compositor: &mut BrainCompositor<crate::state::App>,
    ) -> usize {
        let paints =
            |c: &BrainCompositor<crate::state::App>| c.gpu.as_ref().map_or(0, |gpu| gpu.paints);
        for asked in 0..600 {
            let before = paints(compositor);
            rt.frame(1. / 60.);
            window.draw(compositor, rt);
            assert!(compositor.draws_own(), "the page shows the brain");
            if !compositor.animating() {
                return asked;
            }
            assert_eq!(
                paints(compositor),
                before + 1,
                "frame {asked} of a turn or fade paints a new picture"
            );
        }
        panic!("the brain never comes to rest");
    }

    /// The status page as the app shows it. Rune's window draws frames of
    /// its own accord only while the compositor says it is animating; a
    /// wake while it rests runs the app's poll alone and draws only when
    /// that poll reports a change. So the brain keeps moving while the page
    /// shows only if the poll that hands the brain new health colours says
    /// it changed something, and every frame of the fade that follows paints
    /// a new picture and asks for the next.
    #[test]
    fn the_status_page_draws_every_frame_of_the_brains_fades_and_none_at_rest() {
        let scene = |name: &str| {
            crate::panes::status_page::scenes::SCENES
                .iter()
                .find(|(scene, _)| *scene == name)
                .unwrap_or_else(|| panic!("no scene {name}"))
                .1
        };
        let size = (1440, 900);
        let Some(mut window) = Window::sized(size) else {
            return;
        };
        let mut rt = crate::screen_tests::window_of((size.0 as f32, size.1 as f32));
        let healthy = scene("status-page-healthy");
        rt.update(|s, _| healthy(s));
        let mut compositor = BrainCompositor::new(
            crate::panes::status_page::brain_view,
            crate::panes::status_page::brain_device,
        );
        // The page shows its parts in their colours at once, and rests.
        let paints = |c: &BrainCompositor<crate::state::App>| c.gpu.as_ref().map(|gpu| gpu.paints);
        draw_while_moving(&mut rt, &mut window, &mut compositor);
        let rested = paints(&compositor);
        assert!(rested.is_some(), "the brain is painted");
        for _ in 0..3 {
            rt.frame(1. / 60.);
            window.draw(&mut compositor, &mut rt);
            assert!(
                !compositor.animating(),
                "at rest the brain asks for no frame"
            );
            assert_eq!(
                paints(&compositor),
                rested,
                "a frame at rest paints nothing new"
            );
        }

        // Credential Vault's health turns degraded. The poll that tells the
        // brain says so, and the poll after it, with nothing new, doesn't.
        let degraded = scene("status-page");
        rt.update(|s, _| degraded(s));
        let mut told = (false, true);
        rt.update(|s, tx| told.0 = crate::panes::status_page::poll(s, tx));
        rt.update(|s, tx| told.1 = crate::panes::status_page::poll(s, tx));
        assert_eq!(
            told,
            (true, false),
            "the poll reports the new colour it hands the brain, and only that"
        );
        assert!(
            draw_while_moving(&mut rt, &mut window, &mut compositor) > 1,
            "the vault's part fades to its new colour over several frames"
        );
        let rested = paints(&compositor);
        rt.frame(1. / 60.);
        window.draw(&mut compositor, &mut rt);
        assert!(
            !compositor.animating(),
            "after the fade the brain asks for no frame"
        );
        assert_eq!(
            paints(&compositor),
            rested,
            "a frame at rest paints nothing new"
        );
    }
}
