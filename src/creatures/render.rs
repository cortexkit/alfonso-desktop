use std::fmt;
use std::sync::Arc;

use alfonso_core::{
    model::Mood,
    wire::{agent_details::Avatar, avatars::StoredGenome},
};
use avatar::{Alpha, DispatchError, GroundShadow, ImageOptions};
use rune::{Image, ImageCache};

use super::{Hue, POINT_SIZES, hue_of};

/// A row decoded once for all of its draws, including the notification.
#[derive(Clone)]
pub(crate) struct Prepared {
    pub(super) bytes: Vec<u8>,
    pub(super) avatar_type: String,
    pub(super) version: u32,
}

impl Prepared {
    pub(crate) fn read(row: &StoredGenome) -> Result<Self, Failure> {
        let version = row
            .version
            .ok_or_else(|| Failure::Malformed("its row has no version".into()))?;
        let bytes = hex::decode(row.genome.trim())
            .map_err(|error| Failure::Malformed(format!("its genome is not hex: {error}")))?;
        Ok(Self {
            bytes,
            avatar_type: row.avatar_type.clone(),
            version,
        })
    }

    pub(crate) fn image(&self, mood: Mood, size_px: u32) -> Result<avatar::Image, Failure> {
        self.raster(mood, size_px, Alpha::Straight)
    }

    pub(super) fn hue(&self, mood: Mood) -> Result<Option<Hue>, Failure> {
        // Keep the 24-pixel premultiplied colour sample used for the accent
        // and wash; presentation and PNGs use straight pixels.
        let image = self.raster(mood, 24, Alpha::Premultiplied)?;
        // The library refuses a type that has no background, such as
        // classic; that creature keeps the wash made from its pixels.
        let ground = avatar::background_colour(&self.bytes, &self.avatar_type, self.version)
            .ok()
            .map(|colour| [colour.r, colour.g, colour.b]);
        // A creature with a background takes its accent's saturation from
        // its identity colour, as the phone does, not from the picture's
        // pixels, whose outlines and shading would make the accent stronger
        // or weaker than the phone's. A creature without one (classic) keeps
        // the colours of its pixels, as the phone does too.
        let identity = ground
            .and_then(|_| {
                avatar::identity_colour(&self.bytes, &self.avatar_type, self.version).ok()
            })
            .and_then(|colour| {
                let [r, g, b] = [colour.r, colour.g, colour.b].map(|v| f64::from(v) / 255.);
                let top = r.max(g).max(b);
                let saturation = if top > 0. {
                    (top - r.min(g).min(b)) / top
                } else {
                    0.
                };
                Some((super::hsv_hue(r, g, b)? as f32, saturation as f32))
            });
        Ok(match (hue_of(&image.pixels), identity) {
            (Some(hue), Some((_, saturation))) => Some(Hue {
                saturation,
                ground,
                ..hue
            }),
            (Some(hue), None) => Some(Hue { ground, ..hue }),
            // A picture whose pixels share no clear hue still takes its
            // identity colour.
            (None, Some((hue, saturation))) => Some(Hue {
                hue,
                saturation,
                ground,
            }),
            (None, None) => None,
        })
    }

    fn raster(&self, mood: Mood, size_px: u32, alpha: Alpha) -> Result<avatar::Image, Failure> {
        raster(
            &self.bytes,
            &self.avatar_type,
            self.version,
            mood,
            size_px,
            alpha,
        )
    }
}

fn raster(
    bytes: &[u8],
    kind: &str,
    version: u32,
    mood: Mood,
    size_px: u32,
    alpha: Alpha,
) -> Result<avatar::Image, Failure> {
    let mood = match mood {
        Mood::Working => avatar::Mood::Working,
        Mood::Waiting => avatar::Mood::Waiting,
        Mood::Sleepy => avatar::Mood::Sleepy,
        Mood::Blocked => avatar::Mood::Blocked,
        Mood::Neutral => avatar::Mood::Neutral,
    };
    avatar::render_image(
        bytes,
        kind,
        version,
        mood,
        size_px,
        &ImageOptions {
            ground_shadow: GroundShadow::Drop,
            alpha,
        },
    )
    .map_err(|error| match error {
        DispatchError::UnsupportedType { .. } | DispatchError::UnsupportedVersion { .. } => {
            Failure::Unsupported(error)
        }
        other => Failure::Malformed(other.to_string()),
    })
}

/// Each picker picture is rendered at the size it will be shown. The large
/// preview isn't part of the set prepared for every agent in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PickerSize {
    Rest,
    /// An Alfonso over the list of pages in the window of its details, and the
    /// smaller size for a low window.
    Portrait,
    LowPortrait,
    Preview,
    Tile,
    Earlier,
}

impl PickerSize {
    pub(crate) const fn points(self) -> u8 {
        match self {
            Self::Rest => 46,
            Self::Portrait => 96,
            Self::LowPortrait => 64,
            Self::Preview => 104,
            Self::Tile => 40,
            Self::Earlier => 28,
        }
    }
}

/// Reuses the renderer for stored avatars with a separate cache and sizes.
pub(crate) fn picker_picture(
    avatar: &Avatar,
    size: PickerSize,
    scale: f32,
    cache: &ImageCache,
) -> Result<Image, Failure> {
    let side = (f32::from(size.points()) * scale).ceil() as u32;
    let raster = raster(
        &avatar.genome,
        &avatar.wire,
        avatar.version,
        Mood::Neutral,
        side,
        Alpha::Straight,
    )?;
    let image = cache.rgba(side, side, raster.pixels);
    image
        .wait()
        .map_err(|why| Failure::Decode(why.to_string()))?;
    Ok(image)
}

#[derive(Debug)]
pub(crate) enum Failure {
    Unsupported(DispatchError),
    Malformed(String),
    Decode(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(error) => write!(f, "this build cannot draw it: {error}"),
            Self::Malformed(reason) => write!(f, "malformed avatar row: {reason}"),
            Self::Decode(reason) => write!(f, "could not prepare avatar pixels: {reason}"),
        }
    }
}

/// A request is identified by everything that can change what its slot shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Target {
    pub(crate) fingerprint: String,
    pub(crate) mood: Mood,
    pub(crate) scale: f32,
}

pub(crate) struct Job {
    pub(crate) agent: String,
    pub(crate) target: Target,
    pub(crate) genome: StoredGenome,
    pub(crate) cache: Arc<ImageCache>,
    pub(crate) hue_mood: Option<Mood>,
}

pub(crate) struct Finished {
    pub(crate) agent: String,
    pub(crate) target: Target,
    pub(crate) result: Result<Rendered, Failure>,
}

pub(crate) struct Rendered {
    pub(crate) pictures: Box<[Image]>,
    pub(crate) hue: Option<Option<Hue>>,
    pub(crate) prepared: Prepared,
}

impl Job {
    pub(crate) fn draw(self) -> Finished {
        let result = self.render();
        Finished {
            agent: self.agent,
            target: self.target,
            result,
        }
    }

    fn render(&self) -> Result<Rendered, Failure> {
        let prepared = Prepared::read(&self.genome)?;
        let mood = self.target.mood;
        let pictures: Box<[Image]> = POINT_SIZES
            .iter()
            .map(|&points| {
                let side = (f32::from(points) * self.target.scale).ceil() as u32;
                let pixels = prepared.image(mood, side)?;
                Ok(self.cache.rgba(side, side, pixels.pixels))
            })
            .collect::<Result<_, Failure>>()?;
        // Rune can prepare mip levels asynchronously. Nothing can show until
        // every handle in the set has pixels ready to paint.
        for picture in pictures.iter() {
            picture
                .wait()
                .map_err(|error| Failure::Decode(error.to_string()))?;
        }
        let hue = self.hue_mood.map(|mood| prepared.hue(mood)).transpose()?;
        Ok(Rendered {
            pictures,
            hue,
            prepared,
        })
    }
}
