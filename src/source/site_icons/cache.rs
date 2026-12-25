//! The icons saved in the app's cache folder: for each website, its picture
//! and its record, named by the digest of the website's name
//! ([`file_names`]). Read and written on a thread for slow work, never the
//! window's.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use alfonso_core::site_icons::PIXELS;
use alfonso_core::site_icons::record::{Outcome, RECORD_LIMIT, Record, SAVED_LIMIT, file_names};
use image::{ImageFormat, ImageReader};

/// A website's record and saved picture, as read from the cache.
pub(super) type Saved = (Option<Record>, Option<Vec<u8>>);

/// A website's record and saved picture. The picture is read only when the
/// record says the website has one, and kept only when it can be drawn. A
/// found icon whose picture is missing or broken reads as no record at
/// all, so a window that may download fetches it again.
pub(super) fn read(folder: &Path, host: &str) -> Saved {
    let Some((picture, record)) = file_names(host) else {
        return (None, None);
    };
    let record =
        at_most(&folder.join(record), RECORD_LIMIT).and_then(|bytes| Record::decode(&bytes));
    let png = record
        .filter(|record| record.outcome != Outcome::None)
        .and_then(|_| at_most(&folder.join(picture), SAVED_LIMIT))
        .filter(|png| drawable(png));
    match record {
        Some(Record {
            outcome: Outcome::Found,
            ..
        }) if png.is_none() => (None, None),
        _ => (record, png),
    }
}

/// The whole file at `path` when it holds at most `limit` bytes; none for
/// a longer file, which is never read whole.
fn at_most(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    // The file may have grown since its length was read.
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

/// Whether `png` is a picture this app saved and can draw: a whole PNG of
/// [`PIXELS`] a side. Its header is checked before any pixels are made.
pub(super) fn drawable(png: &[u8]) -> bool {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(PIXELS);
    limits.max_image_height = Some(PIXELS);
    let mut reader = ImageReader::with_format(io::Cursor::new(png), ImageFormat::Png);
    reader.limits(limits);
    reader
        .decode()
        .is_ok_and(|picture| picture.width() == PIXELS && picture.height() == PIXELS)
}

/// Saves `host`'s record and, when one was made, its picture. A website
/// that now has no icon loses the one saved; a failed refresh keeps it.
pub(super) fn write(
    folder: &Path,
    host: &str,
    record: Record,
    png: Option<&[u8]>,
) -> io::Result<()> {
    let Some((picture, name)) = file_names(host) else {
        return Ok(());
    };
    fs::create_dir_all(folder)?;
    match png {
        Some(png) => replace(&folder.join(picture), png)?,
        None if record.outcome == Outcome::None => match fs::remove_file(folder.join(picture)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        },
        None => {}
    }
    replace(&folder.join(name), &record.encode())
}

/// Writes `bytes` to `path` whole: to a file beside it first, then moved
/// over it, so a reader never meets half a file.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut partial = path.as_os_str().to_owned();
    partial.push(format!(".{}.part", std::process::id()));
    let partial = PathBuf::from(partial);
    fs::write(&partial, bytes)?;
    fs::rename(&partial, path).inspect_err(|_| {
        let _ = fs::remove_file(&partial);
    })
}
