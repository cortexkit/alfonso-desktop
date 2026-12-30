//! Each Alfonso's creature as a picture, and the colour it lends its Alfonso.
//!
//! A live Alfonso's creature is drawn from its stored genome, in its mood,
//! by the shared avatar renderer. A sample Alfonso uses one of the images in
//! `fixtures/avatars`.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use alfonso_core::model::{Agent, Model, Mood, Source};
use alfonso_core::wire::avatars::Genomes;
use rune::{Image, ImageCache, Waker};

use crate::notifications::creature::Writer;
use crate::source::Live;

mod disk;
mod fixture_rows;
mod kinds;
mod render;
pub(crate) mod scenes;
#[cfg(test)]
mod size_fence;
#[cfg(test)]
mod size_tests;
pub(crate) use kinds::{AVATAR_KINDS, avatar_kind};
pub(crate) use render::{Failure, Finished, Job, Prepared};
pub(crate) use render::{PickerSize, picker_picture};
use render::{Rendered, Target};

/// The sample fleet's creatures, by `<Alfonso>-<mood>`, from `build.rs`.
const SAMPLE: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/sample_avatars.rs"));

/// Every live avatar slot's side, in window points.
pub(crate) const POINT_SIZES: [u8; 15] =
    [12, 16, 18, 19, 20, 22, 24, 26, 28, 30, 32, 34, 36, 40, 46];

/// The sample's SVGs still share a raster and its smaller copies.
const SAMPLE_POINTS: f32 = 46.;

/// What to show for a creature.
pub enum Drawn<'a> {
    Picture(&'a Image),
    /// Not drawn yet: a plain disc holds its place.
    NotYet,
    /// The Alfonso has no creature: its initials go on the disc.
    None,
    /// This build can't draw it, or its row is malformed: nothing shows.
    Cannot,
}

/// The colour a creature lends its Alfonso: the hue its coloured pixels
/// share, from 0 to 1, and how saturated they are, with the creature's own
/// background colour when its type has one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hue {
    pub hue: f32,
    pub saturation: f32,
    /// The light background the avatar library gives this creature, as red,
    /// green and blue. Classic creatures have none.
    pub ground: Option<[u8; 3]>,
}

impl Hue {
    /// The Alfonso's accent, `#rrggbb`, for the light appearance. As on the
    /// phone, it takes the background's hue when the creature has a coloured
    /// background, so the accent and the card's ground agree; a grey
    /// background has no hue, so the pixels' own hue stands in.
    pub fn accent(self) -> String {
        let hue = self
            .ground
            .and_then(|[r, g, b]| {
                let [r, g, b] = [r, g, b].map(|v| f64::from(v) / 255.);
                hsv_hue(r, g, b)
            })
            .map_or(self.hue, |hue| hue as f32);
        rgb_hex(hue, self.saturation.clamp(0.38, 0.62), 0.60)
    }

    /// The pale wash of the Alfonso's colour, `#rrggbb`, for the light
    /// appearance. A creature with a background shows that instead
    /// ([`Hue::ground_hex`]).
    pub fn wash(self) -> String {
        rgb_hex(self.hue, 0.13, 0.985)
    }

    /// The creature's background colour, `#rrggbb`, when it has one.
    pub fn ground_hex(self) -> Option<String> {
        self.ground
            .map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"))
    }
}

/// `#rrggbb` for a colour given as hue, saturation and brightness, each 0..1.
fn rgb_hex(hue: f32, saturation: f32, brightness: f32) -> String {
    let h = hue.rem_euclid(1.0) * 6.0;
    let c = brightness * saturation;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.),
        1 => (x, c, 0.),
        2 => (0., c, x),
        3 => (0., x, c),
        4 => (x, 0., c),
        _ => (c, 0., x),
    };
    let m = brightness - c;
    let byte = |v: f32| ((v + m).clamp(0., 1.) * 255.).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b))
}

/// Complete live sets, and the sample's shared SVG images.
pub struct Creatures {
    sheet: scenes::Sheet,
    cache: Option<ImageCache>,
    native_cache: Option<Arc<ImageCache>>,
    disk: Option<disk::Worker>,
    rest: HashMap<String, (String, Arc<disk::Rest>)>,
    sample: HashMap<(String, Mood), Option<Image>>,
    live: HashMap<String, (Target, Box<[Image]>)>,
    pending: HashMap<String, Target>,
    cannot: HashSet<String>,
    /// Scale learned by the root view, and the last scale the poll acted on.
    drawn_scale: Cell<f32>,
    requested_scale: f32,
    hues: HashMap<String, Colour>,
    /// Whether a picture is waited for when it is made: a run with no window
    /// takes its picture on the first frame, before a decode thread answers.
    wait: bool,
    /// Pictures decoded at their full size, for zoom.
    full: crate::pictures::FullPictures,
    /// The window's waker, which a picture decoded at full size on a
    /// thread of its own calls when done.
    waker: Option<Waker>,
}

enum Colour {
    // Keep the first mood even if another picture is requested before its
    // job finishes. Previously the first request picked the hue inline.
    Pending(Mood),
    Known(Option<Hue>),
}

impl Default for Creatures {
    fn default() -> Self {
        Self {
            sheet: scenes::Sheet::default(),
            cache: None,
            native_cache: None,
            disk: None,
            rest: HashMap::new(),
            sample: HashMap::new(),
            live: HashMap::new(),
            pending: HashMap::new(),
            cannot: HashSet::new(),
            drawn_scale: Cell::new(2.),
            requested_scale: 2.,
            hues: HashMap::new(),
            wait: false,
            full: crate::pictures::FullPictures::default(),
            waker: None,
        }
    }
}

impl Creatures {
    /// Ready to draw: `waker` redraws the window when a picture finishes
    /// decoding, and `wait` makes each picture finish before going on.
    pub fn start(&mut self, waker: Waker, wait: bool) {
        self.waker = Some(waker.clone());
        self.cache = Some(ImageCache::new(waker));
        // The inbox wakes the window once the complete set is ready, not
        // when individual images finish building their mip levels.
        self.native_cache = Some(Arc::new(ImageCache::new(Arc::new(|| {}))));
        self.wait = wait;
    }

    pub(crate) fn start_disk(
        &mut self,
        folder: impl FnOnce() -> Option<std::path::PathBuf> + Send + 'static,
        wake: Waker,
    ) {
        if let Some(cache) = &self.native_cache {
            self.disk = disk::Worker::start(folder, Arc::clone(cache), wake);
        }
    }

    pub(crate) fn disk_arrived(&self) -> bool {
        self.disk.as_ref().is_some_and(disk::Worker::arrived)
    }

    #[cfg(test)]
    pub(crate) fn uses_test_disk(&self) -> bool {
        self.disk.is_some()
    }

    pub(crate) fn take_rest(&mut self, model: &Model) -> bool {
        let Some(disk) = &mut self.disk else {
            return false;
        };
        let mut changed = false;
        disk.take(|fingerprint, pictures| {
            for agent in &model.agents {
                if agent.creature.as_deref() == Some(&fingerprint)
                    && self
                        .live
                        .get(&agent.id)
                        .is_none_or(|(target, _)| target.fingerprint != fingerprint)
                {
                    self.live.remove(&agent.id);
                    self.rest.insert(
                        agent.id.clone(),
                        (fingerprint.clone(), Arc::clone(&pictures)),
                    );
                    changed = true;
                }
            }
        });
        changed
    }

    /// Record what size the window actually drew at, without invalidating
    /// the panes that still show the last finished images.
    pub(crate) fn saw_scale(&self, scale: f32) -> bool {
        if self.drawn_scale.get() == scale {
            return false;
        }
        self.drawn_scale.set(scale);
        true
    }

    pub(crate) fn scale_changed(&self) -> bool {
        self.drawn_scale.get() != self.requested_scale
    }

    pub(crate) fn drawn_scale(&self) -> f32 {
        self.drawn_scale.get()
    }

    /// Starts any missing set. Tests and windows that only take a picture
    /// finish each set here; real windows take the results from their inbox.
    pub(crate) fn ensure(
        &mut self,
        model: &Model,
        genomes: &Genomes,
        writer: Option<&Writer>,
        live: Option<&Live>,
    ) -> bool {
        self.ensure_with(
            model,
            genomes,
            writer,
            live.map(|live| move |job| live.render_avatar(job)),
        )
    }

    fn ensure_with(
        &mut self,
        model: &Model,
        genomes: &Genomes,
        writer: Option<&Writer>,
        mut launch: Option<impl FnMut(Job)>,
    ) -> bool {
        self.requested_scale = self.drawn_scale.get();
        if model.source == Source::Sample {
            return self.ensure_sample(model);
        }
        let Some(cache) = self.native_cache.clone() else {
            return false;
        };
        let has_creature = |id: &String| {
            model
                .agents
                .iter()
                .any(|agent| &agent.id == id && agent.creature.is_some())
        };
        self.live.retain(|id, _| has_creature(id));
        self.rest.retain(|id, _| has_creature(id));
        self.pending.retain(|id, held| has_avatar(model, id, held));
        if let Some(disk) = &mut self.disk {
            disk.want(
                !model.agents.is_empty(),
                model.agents.iter().filter_map(|agent| {
                    let fingerprint = agent.creature.as_ref()?;
                    Some((
                        fingerprint,
                        self.live
                            .get(&agent.id)
                            .is_none_or(|(target, _)| &target.fingerprint != fingerprint)
                            && self
                                .rest
                                .get(&agent.id)
                                .is_none_or(|(held, _)| held != fingerprint),
                    ))
                }),
            );
        }
        let mut drew = self.take_rest(model);
        for agent in &model.agents {
            let Some((fingerprint, genome)) = genomes.by_agent.get(&agent.id) else {
                continue;
            };
            if agent.creature.as_ref() != Some(fingerprint) || self.cannot.contains(fingerprint) {
                continue;
            }
            let target = Target {
                mood: model.mood(agent),
                fingerprint: fingerprint.clone(),
                scale: self.requested_scale,
            };
            if self
                .live
                .get(&agent.id)
                .is_some_and(|(held, _)| *held == target)
                || self.pending.get(&agent.id) == Some(&target)
                || (!self.wait && launch.is_none())
            {
                continue;
            }
            self.pending.insert(agent.id.clone(), target.clone());
            let colour = self
                .hues
                .entry(fingerprint.clone())
                .or_insert(Colour::Pending(target.mood));
            let hue_mood = match colour {
                Colour::Pending(mood) => Some(*mood),
                Colour::Known(_) => None,
            };
            let job = Job {
                agent: agent.id.clone(),
                hue_mood,
                target,
                genome: genome.clone(),
                cache: Arc::clone(&cache),
            };
            if self.wait {
                drew |= self.take(job.draw(), model, writer);
            } else if let Some(launch) = &mut launch {
                launch(job);
            }
        }
        drew
    }

    fn ensure_sample(&mut self, model: &Model) -> bool {
        let Some(cache) = &self.cache else {
            return false;
        };
        let mut drew = false;
        for agent in &model.agents {
            let mood = model.mood(agent);
            let key = (agent.id.clone(), mood);
            if self.sample.contains_key(&key) {
                continue;
            }
            drew = true;
            let named = |mood: Mood| {
                let name = format!("{}-{}", agent.id, mood.name());
                SAMPLE.iter().find(|(n, _)| *n == name).map(|(_, svg)| *svg)
            };
            let picture = named(mood).or_else(|| named(Mood::Neutral)).map(|svg| {
                let image = cache.svg(svg, SAMPLE_POINTS, 2.);
                if self.wait {
                    image.wait().ok();
                }
                image
            });
            self.sample.insert(key, picture);
        }
        drew
    }

    /// Takes an entire set in one replacement. While work is pending the
    /// only held set still stands in, even after another mood is requested.
    pub(crate) fn take(
        &mut self,
        finished: Finished,
        model: &Model,
        writer: Option<&Writer>,
    ) -> bool {
        self.take_logged(finished, model, writer, |agent, reason| {
            alfonso_core::log_line!("creature of {agent} cannot be drawn: {reason}");
        })
    }

    fn take_logged(
        &mut self,
        finished: Finished,
        model: &Model,
        writer: Option<&Writer>,
        log: impl FnOnce(&str, Failure),
    ) -> bool {
        let Finished {
            agent,
            target,
            result,
        } = finished;
        if self.pending.get(&agent) != Some(&target) {
            return false;
        }
        self.pending.remove(&agent);
        let still_wanted = target.scale == self.drawn_scale.get()
            && model.source == Source::Live
            && model.agents.iter().any(|row| {
                row.id == agent
                    && row.creature.as_ref() == Some(&target.fingerprint)
                    && model.mood(row) == target.mood
            });
        if !still_wanted {
            return false;
        }
        match result {
            Ok(Rendered {
                pictures,
                hue,
                prepared,
            }) => {
                if let Some(hue) = hue {
                    let colour = self
                        .hues
                        .entry(target.fingerprint.clone())
                        .or_insert(Colour::Pending(target.mood));
                    if matches!(colour, Colour::Pending(_)) {
                        *colour = Colour::Known(hue);
                    }
                }
                if let Some(disk) = &mut self.disk {
                    disk.remember(&target, &prepared);
                }
                if let Some(writer) = writer {
                    writer.queue(&target.fingerprint, target.mood, prepared);
                }
                self.rest.remove(&agent);
                self.live.insert(agent, (target, pictures));
                true
            }
            Err(reason) => {
                if !self.cannot.insert(target.fingerprint) {
                    return false;
                }
                log(&agent, reason);
                true
            }
        }
    }

    /// How many pictures have been asked for so far, and how many of those
    /// have finished decoding.
    #[cfg(test)]
    pub(crate) fn asked_and_decoded(&self) -> (usize, usize) {
        let asked = self.sample.values().flatten();
        (
            asked.clone().count(),
            asked.filter(|picture| picture.is_ready()).count(),
        )
    }

    /// Applies the colours already known, without starting any new drawing.
    pub(crate) fn colour(&self, model: &mut Model, mut changed: impl FnMut(&str)) {
        if model.source == Source::Live {
            for agent in &mut model.agents {
                let hue = agent.creature.as_ref().and_then(|fp| self.hues.get(fp));
                if let Some(Colour::Known(Some(hue))) = hue {
                    let (accent, tint, ground) = (hue.accent(), hue.wash(), hue.ground_hex());
                    if agent.accent != accent || agent.tint != tint || agent.ground != ground {
                        agent.accent = accent;
                        agent.tint = tint;
                        agent.ground = ground;
                        changed(&agent.id);
                    }
                }
            }
        }
    }

    /// A picture the window holds as encoded bytes, such as an artifact,
    /// decoded on the same cache as the creatures. None before the window
    /// has started. Where the app was started only to take a picture, which
    /// it takes on its first frame, the decode is waited for, as a
    /// creature's is.
    pub(crate) fn can_load_picture(&self) -> bool {
        self.cache.is_some()
    }

    /// The window's image cache, which [`Creatures::picture`] decodes on,
    /// and whether a picture made there is waited for, as it is there.
    /// None before the window has started.
    pub(crate) fn picture_cache(&self) -> Option<(&ImageCache, bool)> {
        Some((self.cache.as_ref()?, self.wait))
    }

    /// A test's window decodes its pictures on the decoders' threads, as a
    /// person's does, rather than waiting for each as it is made.
    #[cfg(test)]
    pub(crate) fn decode_in_background(&mut self) {
        self.wait = false;
    }

    /// Loads an encoded picture once the window's image cache exists: whole,
    /// as Rune decodes it, or, past the largest side Rune decodes whole,
    /// scaled down to that side ([`crate::pictures::preview`]), so a picture
    /// of any size shows.
    pub fn picture(&self, bytes: std::sync::Arc<[u8]>) -> Option<Image> {
        self.picture_at(bytes, crate::pictures::FULL_SIDE)
    }

    /// The picture of `bytes` at its full size, for zoom, shown at `now`
    /// ([`crate::pictures::FullPictures::get`]). None before the window's
    /// image cache exists.
    pub(crate) fn full_picture(
        &self,
        bytes: &std::sync::Arc<[u8]>,
        now: std::time::Instant,
    ) -> Option<crate::pictures::Full> {
        let full = self
            .full
            .get(bytes, self.cache.as_ref()?, self.waker.as_ref()?, now);
        if self.wait {
            match &full {
                crate::pictures::Full::Whole(image) => drop(image.wait()),
                crate::pictures::Full::Tiled(done) => drop(done.wait()),
            }
        }
        Some(full)
    }

    /// Lets go of the pictures at full size no view has shown for a while,
    /// or past their bound; how long until the next is due to go.
    pub(crate) fn keep_full(&self, now: std::time::Instant) -> Option<std::time::Duration> {
        self.full.keep(now)
    }

    /// [`Creatures::picture`] for a frame whose longer side takes `side`
    /// device pixels: a larger picture is scaled down to fit it.
    pub(crate) fn picture_at(&self, bytes: std::sync::Arc<[u8]>, side: u32) -> Option<Image> {
        let image = crate::pictures::preview(self.cache.as_ref()?, bytes, side);
        if self.wait {
            image.wait().ok();
        }
        Some(image)
    }

    /// The creature of `agent` in `mood`, drawn for `points`. While that mood
    /// isn't drawn, the same creature in another mood stands in. Sample
    /// creatures ignore `points`: Rune shares one sample image across sizes.
    #[track_caller]
    pub fn of(&self, agent: &Agent, mood: Mood, source: Source, points: f32) -> Drawn<'_> {
        if source == Source::Sample {
            let exact = self.sample.get(&(agent.id.clone(), mood));
            let stand_in = || {
                self.sample
                    .iter()
                    .find(|((held, _), picture)| *held == agent.id && picture.is_some())
                    .map(|(_, picture)| picture)
            };
            return match exact.or_else(stand_in) {
                Some(Some(picture)) => Drawn::Picture(picture),
                Some(None) => Drawn::Cannot,
                None => Drawn::NotYet,
            };
        }
        let index = point_index(points);
        let Some(fingerprint) = &agent.creature else {
            return Drawn::None;
        };
        let last = self.live.get(&agent.id);
        let local = last.filter(|(target, _)| &target.fingerprint == fingerprint);
        let other = || {
            self.live
                .values()
                .filter(|(target, _)| &target.fingerprint == fingerprint)
        };
        let picture = local
            .filter(|(target, _)| target.mood == mood)
            .or_else(|| other().find(|(target, _)| target.mood == mood))
            .or(local)
            .or_else(|| other().next());
        if let Some((_, pictures)) = picture {
            return Drawn::Picture(&pictures[index]);
        }
        let rest = self.rest.get(&agent.id);
        if let Some((_, pictures)) = rest.filter(|(held, _)| held == fingerprint) {
            return Drawn::Picture(pictures.at(points));
        }
        if let Some((_, pictures)) = self.rest.values().find(|(held, _)| held == fingerprint) {
            return Drawn::Picture(pictures.at(points));
        }
        // The Fonso has a new creature that this Alfonso can't draw. Its old
        // one would look as if nothing had changed.
        if self.cannot.contains(fingerprint) {
            return Drawn::Cannot;
        }
        // A new fingerprint names the next creature, not a reason to clear
        // the one the person was just looking at.
        if let Some((_, pictures)) = last {
            return Drawn::Picture(&pictures[index]);
        }
        rest.map_or(Drawn::NotYet, |(_, pictures)| {
            Drawn::Picture(pictures.at(points))
        })
    }
}

fn has_avatar(model: &Model, id: &str, target: &Target) -> bool {
    model
        .agents
        .iter()
        .any(|agent| agent.id == id && agent.creature.as_ref() == Some(&target.fingerprint))
}

#[track_caller]
fn point_index(points: f32) -> usize {
    if let Some(index) = POINT_SIZES
        .iter()
        .position(|&size| f32::from(size) == points)
    {
        return index;
    }
    let place = std::panic::Location::caller();
    #[cfg(debug_assertions)]
    panic!("avatar size {points} points is not rendered natively ({place})");
    #[cfg(not(debug_assertions))]
    {
        use std::sync::{LazyLock, Mutex};
        type BadSize = (&'static std::panic::Location<'static>, u32);
        static LOGGED: LazyLock<Mutex<HashSet<BadSize>>> = LazyLock::new(Mutex::default);
        let index = POINT_SIZES
            .iter()
            .position(|&size| f32::from(size) >= points)
            .unwrap_or(POINT_SIZES.len() - 1);
        if let Ok(mut seen) = LOGGED.lock()
            && seen.insert((place, points.to_bits()))
        {
            let fallback = POINT_SIZES[index];
            alfonso_core::log_line!(
                "avatar size {points} points at {place} is not rendered natively; using {fallback} points"
            );
        }
        index
    }
}

/// Circular mean of premultiplied RGBA pixels' hues, weighted by saturation.
fn hue_of(pixels: &[u8]) -> Option<Hue> {
    let (mut x, mut y, mut weights, mut saturations) = (0f64, 0f64, 0f64, 0f64);
    for pixel in pixels.as_chunks::<4>().0 {
        let alpha = f64::from(pixel[3]) / 255.;
        if alpha <= 0.6 {
            continue;
        }
        let [red, green, blue] =
            [pixel[0], pixel[1], pixel[2]].map(|v| f64::from(v) / 255. / alpha);
        let top = red.max(green).max(blue);
        let delta = top - red.min(green).min(blue);
        if top <= 0.2 || delta <= 0.12 {
            continue;
        }
        let saturation = delta / top;
        let Some(hue) = hsv_hue(red, green, blue) else {
            continue;
        };
        let weight = alpha * saturation * saturation;
        let angle = hue * std::f64::consts::TAU;
        x += angle.cos() * weight;
        y += angle.sin() * weight;
        weights += weight;
        saturations += saturation * weight;
    }
    if weights <= 0. {
        return None;
    }
    let mean = (y.atan2(x) / std::f64::consts::TAU).rem_euclid(1.);
    Some(Hue {
        hue: mean as f32,
        saturation: (saturations / weights) as f32,
        ground: None,
    })
}

/// The hue of a colour given as red, green and blue from 0 to 1, as a turn
/// from 0 to 1 (red 0, green a third, blue two thirds), or None for a grey,
/// which has no hue.
fn hsv_hue(red: f64, green: f64, blue: f64) -> Option<f64> {
    let top = red.max(green).max(blue);
    let delta = top - red.min(green).min(blue);
    if delta <= 0. {
        return None;
    }
    let sixths = if top == red {
        (green - blue) / delta
    } else if top == green {
        2. + (blue - red) / delta
    } else {
        4. + (red - green) / delta
    };
    Some((sixths / 6.).rem_euclid(1.))
}

#[cfg(test)]
mod tests;
