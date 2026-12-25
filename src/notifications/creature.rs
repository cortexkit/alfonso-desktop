//! On-disk thumbnails of the creatures already prepared for the window.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use alfonso_core::model::Mood;
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use tokio::sync::mpsc;

use crate::{creatures::Prepared, instance::Run, source::Live};

const FOLDER: &str = "notification-creatures";
const LIMIT: usize = 300;
const SIDE: u32 = 256;
const MOODS: [Mood; 5] = [
    Mood::Neutral,
    Mood::Working,
    Mood::Waiting,
    Mood::Sleepy,
    Mood::Blocked,
];

#[derive(Clone, Debug)]
pub(crate) struct Cache(PathBuf);

impl Cache {
    pub(crate) fn for_run(
        run: Run,
        lock: Option<&File>,
        folder: impl FnOnce() -> Option<PathBuf>,
    ) -> Option<Self> {
        lock?;
        let root = run.desktop(folder)??;
        root.is_absolute()
            .then(|| Self(root.join("Alfonso").join(FOLDER)))
    }

    pub(super) fn path(&self, fingerprint: &str, mood: Mood) -> Option<PathBuf> {
        let path = self.0.join(file_name(fingerprint, mood)?);
        if path.is_file() {
            return Some(path);
        }
        MOODS
            .into_iter()
            .filter(|other| *other != mood)
            .find_map(|other| {
                let path = self.0.join(file_name(fingerprint, other)?);
                path.is_file().then_some(path)
            })
    }

    pub(super) fn start(&self, live: &Live) -> Writer {
        let (send, receive) = mpsc::unbounded_channel();
        live.launch(self.clone().write_queued(receive));
        Writer(send)
    }

    async fn write_queued(self, mut receive: mpsc::UnboundedReceiver<Picture>) {
        // Prune before writing to avoid removing a file just as a draw queues it.
        let mut logged = false;
        let root = self.0.clone();
        log_once(
            &mut logged,
            tokio::task::spawn_blocking(move || prune(&root)).await,
        );
        while let Some(Picture { name, genome, mood }) = receive.recv().await {
            let path = self.0.join(name);
            log_once(
                &mut logged,
                tokio::task::spawn_blocking(move || store(&path, &genome, mood)).await,
            );
        }
    }
}

pub(crate) struct Writer(mpsc::UnboundedSender<Picture>);

struct Picture {
    name: String,
    genome: Prepared,
    mood: Mood,
}

impl Writer {
    pub(crate) fn queue(&self, fingerprint: &str, mood: Mood, genome: Prepared) {
        if let Some(name) = file_name(fingerprint, mood) {
            let _ = self.0.send(Picture { name, genome, mood });
        }
    }
}

fn file_name(fingerprint: &str, mood: Mood) -> Option<String> {
    // Only accept a single safe path component, even if the daemon supplied a malformed row.
    (matches!(fingerprint.len(), 1..=128) && fingerprint.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| format!("{}-{}.png", fingerprint.to_ascii_lowercase(), mood.name()))
}

fn log_once(logged: &mut bool, result: Result<io::Result<()>, tokio::task::JoinError>) {
    let error = match result {
        Ok(Ok(())) => return,
        Ok(Err(error)) => error.to_string(),
        Err(error) => error.to_string(),
    };
    if !std::mem::replace(logged, true) {
        alfonso_core::log_line!("notifications: could not maintain creature pictures: {error}");
    }
}

fn store(path: &Path, genome: &Prepared, mood: Mood) -> io::Result<()> {
    if path.try_exists()? {
        return Ok(());
    }
    let png = render(genome, mood)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let written = file.write_all(&png);
    // Windows needs the file closed before moving it into place.
    drop(file);
    let written = written.and_then(|()| fs::rename(&temp, path));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

fn render(genome: &Prepared, mood: Mood) -> io::Result<Vec<u8>> {
    let image = genome
        .image(mood, SIDE)
        .map_err(|error| io::Error::other(error.to_string()))?;
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(
            &image.pixels,
            image.size_px,
            image.size_px,
            ExtendedColorType::Rgba8,
        )
        .map_err(io::Error::other)?;
    Ok(bytes)
}

fn prune(root: &Path) -> io::Result<()> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            files.push((entry.metadata()?.modified()?, entry.path()));
        }
    }
    files.sort_unstable();
    let excess = files.len().saturating_sub(LIMIT);
    let mut result = Ok(());
    for (_, path) in files.into_iter().take(excess) {
        if let Err(error) = fs::remove_file(path) {
            result = Err(error);
        }
    }
    result
}

#[cfg(test)]
mod tests;
