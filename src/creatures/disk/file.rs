use std::{
    collections::hash_map::DefaultHasher,
    fs::{self, File},
    hash::{Hash, Hasher},
    io::{self, Read},
    path::Path,
    sync::LazyLock,
};

use alfonso_core::{model::Mood, saved_copies::write_private};
use rune::ImageCache;
use serde::{Deserialize, Serialize};

use super::{POINTS, Prepared, Rest};

const MAX_FILE: u64 = 512 * 1024;
const SUFFIX: &str = ".creature";
const FORMAT: u32 = 1;

// Every avatar library component can affect the finished pixels, even if
// Cargo resolved the same version of the cortexkit-avatar package.
static RENDERER: LazyLock<u64> = LazyLock::new(|| {
    let mut tag = DefaultHasher::new();
    for package in include_str!("../../../Cargo.lock").split("[[package]]") {
        if package
            .trim_start()
            .starts_with("name = \"cortexkit-avatar")
        {
            package.hash(&mut tag);
        }
    }
    tag.finish()
});

#[derive(Deserialize, Serialize)]
struct Header<'a> {
    format: u32,
    renderer: u64,
    scale: f32,
    kind: &'a str,
    version: u32,
    genome: usize,
    checksum: u64,
}

pub(super) fn name(fingerprint: &str) -> Option<String> {
    (!fingerprint.is_empty() && fingerprint.len() <= 100)
        .then(|| format!("{}{SUFFIX}", hex::encode(fingerprint)))
}

pub(super) fn managed(name: &str) -> bool {
    let name = name
        .strip_prefix('.')
        .and_then(|name| name.strip_suffix(".new"))
        .unwrap_or(name);
    name.strip_suffix(SUFFIX).is_some_and(|stem| {
        !stem.is_empty() && stem.len() <= 200 && stem.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

pub(super) fn raw(path: &Path) -> Option<Vec<u8>> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(path)
        .ok()?
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 == meta.len()).then_some(bytes)
}

fn sides(scale: f32) -> Option<[u32; POINTS.len()]> {
    (scale.is_finite() && scale > 0. && scale <= 5.)
        .then(|| POINTS.map(|points| (f32::from(points) * scale).ceil() as u32))
}

fn pixel_bytes(side: u32) -> usize {
    (side * side * 4) as usize
}

pub(super) struct Entry<'a> {
    pub(super) scale: f32,
    sides: [u32; POINTS.len()],
    pixels: &'a [u8],
}

pub(super) fn entry(bytes: &[u8]) -> Option<Entry<'_>> {
    let split = bytes.iter().take(512).position(|&b| b == b'\n')?;
    let header: Header<'_> = serde_json::from_slice(&bytes[..split]).ok()?;
    if header.format != FORMAT
        || header.renderer != *RENDERER
        || header.version == 0
        || (header.kind != avatar::CLASSIC && super::super::avatar_kind(header.kind).is_none())
        || header.genome == 0
    {
        return None;
    }
    let sides = sides(header.scale)?;
    let body = &bytes[split + 1..];
    let pixels = body.get(header.genome..)?;
    if pixels.len() != sides.into_iter().map(pixel_bytes).sum::<usize>()
        || checksum(body) != header.checksum
    {
        return None;
    }
    Some(Entry {
        scale: header.scale,
        sides,
        pixels,
    })
}

pub(super) fn load(path: &Path, cache: &ImageCache) -> Option<Rest> {
    let bytes = raw(path)?;
    let Entry {
        sides, mut pixels, ..
    } = entry(&bytes)?;
    let images = sides.map(|side| {
        let (one, rest) = pixels.split_at(pixel_bytes(side));
        pixels = rest;
        cache.rgba(side, side, one.to_vec())
    });
    for image in &images {
        image.wait().ok()?;
    }
    Some(Rest(images))
}

pub(super) fn encode(scale: f32, genome: &Prepared) -> Option<Vec<u8>> {
    let sides = sides(scale)?;
    let mut body =
        Vec::with_capacity(genome.bytes.len() + sides.into_iter().map(pixel_bytes).sum::<usize>());
    body.extend_from_slice(&genome.bytes);
    for side in sides {
        body.extend_from_slice(&genome.image(Mood::Neutral, side).ok()?.pixels);
    }
    let mut bytes = serde_json::to_vec(&Header {
        format: FORMAT,
        renderer: *RENDERER,
        scale,
        kind: &genome.avatar_type,
        version: genome.version,
        genome: genome.bytes.len(),
        checksum: checksum(&body),
    })
    .ok()?;
    bytes.push(b'\n');
    bytes.extend(body);
    (bytes.len() as u64 <= MAX_FILE).then_some(bytes)
}

fn checksum(bytes: &[u8]) -> u64 {
    let mut hash = DefaultHasher::new();
    hash.write(bytes);
    hash.finish()
}

pub(super) fn write(folder: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
    }
    write_private(folder, name, bytes)
}
