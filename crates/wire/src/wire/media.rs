//! Files in a chat, read from Occipital by their digest: a thumbnail for the
//! tile above a message, and the original in pieces for the reader.
//!
//! Occipital serves both through `session.media {session, harness, sha256,
//! size}` for a session whose runner keeps uploaded files, and only for a
//! digest that chat references. A thumbnail is at most 1024 pixels on its
//! longest side and upright; the original comes unchanged, so a viewer
//! applies its EXIF orientation itself. A file an agent sends with `say` is
//! named by its artifact and the message that sends it instead, and only its
//! thumbnail is served ([`Name::Said`]).

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::conn::Conn;
use super::quick_chat::listed_session;
#[cfg(test)]
use super::request;
use super::transcript::Key;
use super::{Op, call_options};

/// The most of a chat file the document reader loads into memory.
pub const FULL_LIMIT: u64 = 8 * 1024 * 1024;

/// A thumbnail: its bytes as encoded (JPEG, or PNG when any pixel is
/// transparent) and its size in pixels as drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thumb {
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

/// A picture's thumbnail, or a video's facts and its first frame if available.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Thumbnail {
    Picture(Thumb),
    Video {
        facts: VideoFacts,
        frame: Option<Thumb>,
    },
}

impl Thumbnail {
    pub fn frame(&self) -> Option<&Thumb> {
        match self {
            Self::Picture(picture) => Some(picture),
            Self::Video { frame, .. } => frame.as_ref(),
        }
    }
}

pub use alfonso_chat::media::VideoFacts;

/// One piece of an original: its bytes from `offset`, and the whole file's
/// size, so the reader knows when it has all of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub mime: String,
    pub size: u64,
    pub offset: u64,
    pub bytes: Vec<u8>,
}

/// Why an image can't be shown, as Occipital refuses it. Each is final for
/// that image in that chat: asking again gets the same answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The chat doesn't reference this digest, or the `say` message named
    /// doesn't send this artifact.
    UnknownMedia,
    /// The file does not decode as a supported picture or video.
    NotImage,
    /// Over 32 MiB or 50 megapixels.
    TooLarge,
    /// The session's runner keeps no files to read.
    Unsupported,
}

impl Refused {
    fn of(code: &str) -> Option<Self> {
        Some(match code {
            "unknown_media" => Refused::UnknownMedia,
            "media_not_image" => Refused::NotImage,
            "media_too_large_to_thumb" => Refused::TooLarge,
            "unsupported" => Refused::Unsupported,
            _ => return None,
        })
    }
}

/// How a read ended when it got no image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failed {
    /// Occipital refused it for good.
    Refused(Refused),
    /// No answer that settles it: Occipital not running, a refusal this app
    /// doesn't know (such as an Occipital without image reads), or a reply it
    /// can't read. Worth asking again later.
    Retry(String),
}

/// What names a chat's file for its thumbnail read, and the name its
/// thumbnail is held under in [`Thumbs`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Name {
    /// A file the person sent, by its digest.
    Digest(String),
    /// A file an agent sent with `say`: its artifact in prefrontal and the
    /// id of the message that sends it. Occipital serves the still of only a
    /// file that message sends.
    Said { artifact: String, message: String },
}

impl Name {
    /// The name its thumbnail is held under. An artifact names the same
    /// bytes wherever it is sent, as a digest does, so one thumbnail serves
    /// every message that sends it. The two can't be mistaken for each
    /// other: a digest is bare hexadecimal and an artifact's id is not.
    pub fn held_as(&self) -> &str {
        match self {
            Self::Digest(digest) => digest,
            Self::Said { artifact, .. } => artifact,
        }
    }

    /// The request for its thumbnail in chat `key`.
    pub fn thumb_params(&self, key: &Key) -> Value {
        match self {
            Self::Digest(digest) => params(key, digest, "thumb", None),
            Self::Said { artifact, message } => said_params(key, artifact, message),
        }
    }
}

/// The thumbnail request for `artifact`, which message `message` of chat
/// `key` sends with `say`. It names the harness except on Broca, as the
/// exact message read does: Occipital reads a chat that names none on
/// Broca. Only a thumbnail is served for an artifact; its bytes are read
/// from prefrontal.
pub fn said_params(key: &Key, artifact: &str, message: &str) -> Value {
    let mut params = json!({
        "session": listed_session(key),
        "artifact": artifact,
        "messageId": message,
        "size": "thumb",
    });
    if key.0 != "broca" {
        params["harness"] = json!(key.0);
    }
    params
}

/// The request for `sha256`'s `size` ("thumb" or "full") in chat `key`,
/// from `offset` for a piece of the original.
pub fn params(key: &Key, sha256: &str, size: &str, offset: Option<u64>) -> Value {
    let mut params = json!({
        "harness": key.0,
        "session": listed_session(key),
        "sha256": sha256,
        "size": size,
    });
    if let Some(offset) = offset {
        params["offset"] = json!(offset);
    }
    params
}

#[derive(Deserialize)]
struct RawThumb {
    // A picture has no video header.
    #[serde(default)]
    video: Option<VideoFacts>,
    // A video without a decoded frame has no frame format.
    #[serde(default)]
    mime: Option<String>,
    // Without a frame, its pixel width is also absent.
    #[serde(default)]
    width: Option<u32>,
    // Without a frame, its pixel height is also absent.
    #[serde(default)]
    height: Option<u32>,
    // Without a frame, there are no image bytes.
    #[serde(default)]
    data: Option<String>,
}

#[derive(Deserialize)]
struct RawPiece {
    mime: String,
    size: u64,
    offset: u64,
    data: String,
}

fn bytes_of(data: &str) -> Result<Vec<u8>, String> {
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|error| format!("its data is not base64: {error}"))
}

/// A thumbnail reply has an image, video facts, or both.
pub fn decode_thumb(body: &[u8]) -> Result<Thumbnail, String> {
    let raw: RawThumb = super::decode(body).map_err(|error| error.to_string())?;
    let frame = match (raw.mime, raw.width, raw.height, raw.data) {
        (Some(mime), Some(width), Some(height), Some(data)) => Some(Thumb {
            bytes: bytes_of(&data)?,
            mime,
            width,
            height,
        }),
        (None, None, None, None) => None,
        _ => return Err("The thumbnail's image is incomplete.".into()),
    };
    match (raw.video, frame) {
        (Some(facts), frame) => Ok(Thumbnail::Video { facts, frame }),
        (None, Some(frame)) => Ok(Thumbnail::Picture(frame)),
        (None, None) => Err("The thumbnail has neither a picture nor video details.".into()),
    }
}

/// A piece of an original's reply body, `{"result": {mime, size, offset,
/// data}}`.
pub fn decode_piece(body: &[u8]) -> Result<Piece, String> {
    let raw: RawPiece = super::decode(body).map_err(|error| error.to_string())?;
    Ok(Piece {
        bytes: bytes_of(&raw.data)?,
        mime: raw.mime,
        size: raw.size,
        offset: raw.offset,
    })
}

/// Turns a module call error into the image failure the window can show.
pub fn failed(error: CallError) -> Failed {
    if let CallError::Module(refusal) = &error
        && let Some(refused) = Refused::of(&refusal.code)
    {
        return Failed::Refused(refused);
    }
    Failed::Retry(super::out_of_reach("occipital", &error))
}

async fn media(conn: &Conn, params: Value) -> Result<Vec<u8>, Failed> {
    conn.call(Op::OccipitalMedia, &params, call_options())
        .await
        .map_err(failed)
}

/// Reads the thumbnail of the file `name` names in chat `key`.
pub async fn thumb(conn: &Conn, key: &Key, name: &Name) -> Result<Thumbnail, Failed> {
    let reply = conn
        .call(Op::OccipitalMedia, &name.thumb_params(key), call_options())
        .await;
    thumb_reply(name, reply)
}

/// The thumbnail a reply to `name`'s read gives, or how the read ended
/// without one. Occipital refusing a file a `say` message names as one that
/// message doesn't send means the chat's page and Occipital disagree; that
/// is logged, and the chat draws the file.
pub fn thumb_reply(name: &Name, reply: Result<Vec<u8>, CallError>) -> Result<Thumbnail, Failed> {
    let result = reply
        .map_err(failed)
        .and_then(|body| decode_thumb(&body).map_err(Failed::Retry));
    if let (Name::Said { artifact, message }, Err(Failed::Refused(Refused::UnknownMedia))) =
        (name, &result)
    {
        crate::log_line!(
            "media: occipital says message {message} doesn't send file {artifact}; it is drawn as a file"
        );
    }
    result
}

/// Reads `sha256`'s original in chat `key`, piece by piece, until it has all
/// of it, and turns it upright ([`upright`]). A file larger than `limit`
/// bytes is not read.
pub async fn full(
    conn: &Conn,
    key: &Key,
    sha256: &str,
    limit: u64,
) -> Result<(String, Vec<u8>), Failed> {
    let (_, (mime, bytes)) = full_for_reader(conn, key, sha256, limit).await?;
    Ok((mime, bytes))
}

/// Also gives the stored MIME type so the reader can find the outside copy,
/// even if the viewer needed a different format to show it upright.
pub async fn full_for_reader(
    conn: &Conn,
    key: &Key,
    sha256: &str,
    limit: u64,
) -> Result<(String, (String, Vec<u8>)), Failed> {
    let mut bytes = Vec::new();
    loop {
        let offset = bytes.len() as u64;
        let body = media(conn, params(key, sha256, "full", Some(offset))).await?;
        let piece = decode_piece(&body).map_err(Failed::Retry)?;
        if piece.size > limit {
            return Err(Failed::Refused(Refused::TooLarge));
        }
        if piece.offset != offset || (piece.bytes.is_empty() && offset < piece.size) {
            return Err(Failed::Retry(format!(
                "{} sent a piece at {} for one asked at {offset}",
                crate::module_names::OCCIPITAL,
                piece.offset
            )));
        }
        bytes.extend_from_slice(&piece.bytes);
        if bytes.len() as u64 >= piece.size {
            bytes.truncate(piece.size as usize);
            return Ok((piece.mime.clone(), upright(piece.mime, bytes)));
        }
    }
}

/// Save the original bytes, not the viewer's orientation-adjusted rendering, and check their digest.
pub async fn save_file(
    conn: &Conn,
    key: &Key,
    sha256: &str,
    folder: &std::path::Path,
    title: &str,
    choice: super::download::CopyChoice,
) -> Result<super::download::SavedFile, String> {
    save_file_with(key, sha256, folder, title, choice, |params| {
        media(conn, params)
    })
    .await
}

pub async fn save_file_with<F: std::future::Future<Output = Result<Vec<u8>, Failed>>>(
    key: &Key,
    sha256: &str,
    folder: &std::path::Path,
    title: &str,
    choice: super::download::CopyChoice,
    mut call: impl FnMut(Value) -> F,
) -> Result<super::download::SavedFile, String> {
    use super::download::{CopyFile, NOT_INTACT, SavedFile, file_name};
    let mut offset = 0;
    let mut saved = None;
    loop {
        let body = call(params(key, sha256, "full", Some(offset)))
            .await
            .map_err(|failed| match failed {
                Failed::Refused(Refused::TooLarge) => super::download::TOO_LARGE.into(),
                Failed::Refused(Refused::UnknownMedia) => {
                    "This chat no longer holds this image.".into()
                }
                Failed::Refused(Refused::NotImage) => {
                    "This file isn’t an image that can be opened.".into()
                }
                Failed::Refused(Refused::Unsupported) => {
                    "This chat keeps no copy of the files sent to it.".into()
                }
                Failed::Retry(reason) => reason,
            })?;
        let piece = decode_piece(&body)?;
        if offset == 0 {
            let source = CopyFile::new(
                folder.join(file_name(title, &piece.mime)),
                Some(piece.size),
                sha256,
            );
            let (path, download) = source.begin(choice)?;
            let Some(download) = download else {
                return Ok(SavedFile { path, source });
            };
            saved = Some((source, download, piece.size));
        }
        let (_, download, size) = saved.as_mut().expect("first piece starts the download");
        if piece.size != *size
            || piece.offset != offset
            || (piece.bytes.is_empty() && offset < *size)
            || piece.bytes.len() as u64 > size.saturating_sub(offset)
        {
            return Err(NOT_INTACT.into());
        }
        download.push(&piece.bytes)?;
        offset += piece.bytes.len() as u64;
        if offset == *size {
            let (source, download, _) = saved.take().expect("complete download");
            return Ok(SavedFile {
                path: download.finish()?,
                source,
            });
        }
    }
}

/// The original as a viewer should draw it: turned upright when its EXIF
/// orientation says it was stored turned, as a phone held upright stores a
/// photo. A turned image comes back re-encoded as PNG; anything else, or an
/// image that can't be decoded, comes back unchanged.
pub fn upright(mime: String, bytes: Vec<u8>) -> (String, Vec<u8>) {
    match turned(&bytes) {
        Some(png) => ("image/png".into(), png),
        None => (mime, bytes),
    }
}

/// `bytes` turned upright and encoded as PNG, when their EXIF orientation
/// says the image was stored turned.
fn turned(bytes: &[u8]) -> Option<Vec<u8>> {
    use image::ImageDecoder as _;
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().ok()?;
    if orientation == image::metadata::Orientation::NoTransforms {
        return None;
    }
    let mut picture = image::DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    let mut png = Vec::new();
    picture
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

/// How long a read with no settling answer waits before it is asked again.
pub const RETRY_AFTER: Duration = Duration::from_secs(300);

/// How many thumbnails are kept. Each is up to a few hundred kilobytes.
pub const KEPT: usize = 64;

/// What the app holds for one image.
#[derive(Clone, Debug)]
pub enum Held {
    Reading,
    Ready(Arc<Thumbnail>),
    Refused(Refused),
    /// Ask again once this time has passed.
    Failed(Instant, String),
}

/// The thumbnails of images in the chats on screen, by digest. A digest
/// names the same bytes in every chat, so one thumbnail serves them all.
#[derive(Default)]
pub struct Thumbs {
    held: HashMap<String, Held>,
    /// The order thumbnails were made, oldest first, for letting the oldest
    /// go past [`KEPT`].
    order: VecDeque<String>,
}

impl Thumbs {
    /// What is held for `sha256`.
    pub fn get(&self, sha256: &str) -> Option<&Held> {
        self.held.get(sha256)
    }

    /// The digests whose thumbnails are held.
    pub fn kept(&self) -> impl Iterator<Item = String> + '_ {
        self.order.iter().cloned()
    }

    /// Whether `sha256`'s thumbnail should be read now: never asked, or a
    /// failed read whose wait has passed. Changes nothing.
    pub fn due(&self, sha256: &str, now: Instant) -> bool {
        match self.held.get(sha256) {
            None => true,
            Some(Held::Failed(until, _)) => now >= *until,
            Some(_) => false,
        }
    }

    /// Whether any thumbnail is being read now.
    pub fn any_reading(&self) -> bool {
        self.held.values().any(|held| matches!(held, Held::Reading))
    }

    /// Notes that `sha256`'s thumbnail is being read.
    pub fn reading(&mut self, sha256: &str) {
        self.held.insert(sha256.to_string(), Held::Reading);
    }

    /// Forgets every read that has not ended, so each is due again. For
    /// when the reads under way were closed and no answer will come: a
    /// digest left as being read is never asked for again. Returns whether
    /// any was forgotten. An answer that still arrives is kept as usual.
    pub fn drop_unanswered(&mut self) -> bool {
        let before = self.held.len();
        self.held.retain(|_, held| !matches!(held, Held::Reading));
        self.held.len() != before
    }

    /// Forgets the read of `sha256` if it has not ended, so it is due again:
    /// the chat it was read for can't take its answer any more (its
    /// session was deleted, say), and another chat may show the same file.
    pub fn let_go(&mut self, sha256: &str) {
        if matches!(self.held.get(sha256), Some(Held::Reading)) {
            self.held.remove(sha256);
        }
    }

    /// Keeps how `sha256`'s read ended.
    pub fn landed(&mut self, sha256: &str, result: Result<Thumbnail, Failed>, now: Instant) {
        let held = match result {
            Ok(thumb) => {
                self.order.retain(|kept| kept != sha256);
                self.order.push_back(sha256.to_string());
                while self.order.len() > KEPT {
                    if let Some(oldest) = self.order.pop_front() {
                        self.held.remove(&oldest);
                    }
                }
                Held::Ready(Arc::new(thumb))
            }
            Err(Failed::Refused(refused)) => Held::Refused(refused),
            Err(Failed::Retry(reason)) => Held::Failed(now + RETRY_AFTER, reason),
        };
        self.held.insert(sha256.to_string(), held);
    }

    /// Lets a person's Try again ask for a failed thumbnail immediately.
    /// Returns false when there is no retryable failure to clear.
    pub fn retry(&mut self, sha256: &str) -> bool {
        if matches!(self.held.get(sha256), Some(Held::Failed(..))) {
            self.held.remove(sha256);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
#[path = "media/video_tests.rs"]
mod video_tests;

#[cfg(test)]
#[path = "media/say_video_tests.rs"]
mod say_video_tests;

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn reader_file_image_streams_original_and_checks_digest() {
        use base64::Engine as _;
        let folder =
            std::env::temp_dir().join(format!("alfonso-image-download-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let key = ("opencode".into(), "session".into());
        let digest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let mut offsets = Vec::new();
        let path = save_file_with(&key, digest, &folder, "photo", super::super::download::CopyChoice::Working, |params| {
            assert_eq!(params["size"], "full");
            let offset = params["offset"].as_u64().unwrap();
            offsets.push(offset);
            let data = if offset == 0 { b"ab".as_slice() } else { b"c".as_slice() };
            std::future::ready(Ok(serde_json::to_vec(&serde_json::json!({"result":{"mime":"image/jpeg","size":3,"offset":offset,"data":base64::engine::general_purpose::STANDARD.encode(data)}})).unwrap()))
        }).await.unwrap().path;
        assert_eq!(path, folder.join("photo.jpg"));
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        assert_eq!(offsets, [0, 2]);
        let result = save_file_with(&key, digest, &folder, "bad", super::super::download::CopyChoice::Working, |_| {
            std::future::ready(Ok(serde_json::to_vec(
                &serde_json::json!({"result":{"mime":"image/jpeg","size":3,"offset":0,"data":"YWJk"}}),
            )
            .unwrap()))
        })
        .await;
        assert_eq!(result.unwrap_err(), super::super::download::NOT_INTACT);
        assert!(!folder.join("bad.jpg").exists());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    use super::*;

    #[test]
    fn audit_recovery_description_outage_does_not_mean_unsupported_media() {
        let refusal: subc_protocol::ErrorBody = serde_json::from_slice(fixture_bytes!(
            "phone-reader-recovery-v2/04-media-description-unavailable.json"
        ))
        .unwrap();
        assert_eq!(refusal.code, "provider_unavailable");
        assert!(matches!(
            failed(CallError::Module(refusal)),
            Failed::Retry(_)
        ));
    }

    fn key() -> Key {
        ("opencode2".into(), "ses_head".into())
    }

    #[test]
    fn requests_match_occipitals_samples() {
        for (recorded, sha, size) in [
            (
                &fixture_bytes!("phone-reader-files-v2/02-thumb.request.json")[..],
                "d23fb9ff8ae52d72404ce3e36d0f1624939ee1691c64274b24e79b1e8036add3",
                "thumb",
            ),
            (
                &fixture_bytes!("phone-reader-files-v2/03-full.request.json")[..],
                "b1ff9c8ea3a780bad09b346c423d2d0e46815926879b18e841d928376a946640",
                "full",
            ),
        ] {
            let recorded: Value = serde_json::from_slice(recorded).unwrap();
            let (_, _, body) = request(Op::OccipitalMedia, &params(&key(), sha, size, None));
            let sent: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(sent, recorded, "{size}");
        }
    }

    #[test]
    fn a_thumbnail_and_a_piece_decode_from_occipitals_samples() {
        let Thumbnail::Picture(thumb) =
            decode_thumb(fixture_bytes!("phone-reader-files-v2/02-thumb.json")).unwrap()
        else {
            panic!("a picture thumbnail");
        };
        assert_eq!(
            (thumb.mime.as_str(), thumb.width, thumb.height),
            ("image/jpeg", 4, 8)
        );
        assert!(
            thumb.bytes.starts_with(&[0xff, 0xd8]),
            "a JPEG's first bytes"
        );
        let piece = decode_piece(fixture_bytes!("phone-reader-files-v2/03-full.json")).unwrap();
        assert_eq!((piece.size, piece.offset, piece.bytes.len()), (69, 0, 69));
        assert!(piece.bytes.starts_with(b"\x89PNG"));
    }

    #[test]
    fn refusals_are_final_and_other_failures_are_asked_again() {
        for (body, refused) in [
            (
                &fixture_bytes!("phone-reader-files-v2/refusal-unknown_media.json")[..],
                Refused::UnknownMedia,
            ),
            (
                &fixture_bytes!("phone-reader-files-v2/refusal-media_not_image.json")[..],
                Refused::NotImage,
            ),
        ] {
            let body: Value = serde_json::from_slice(body).unwrap();
            let code = body["code"].as_str().unwrap().to_string();
            assert_eq!(Refused::of(&code), Some(refused), "{code}");
        }
        assert_eq!(Refused::of("unknown_method"), None);
        let now = Instant::now();
        let mut thumbs = Thumbs::default();
        assert!(thumbs.due("a", now));
        thumbs.reading("a");
        assert!(
            !thumbs.due("a", now),
            "a thumbnail being read is asked again"
        );
        thumbs.landed("a", Err(Failed::Refused(Refused::NotImage)), now);
        assert!(
            !thumbs.due("a", now + RETRY_AFTER * 10),
            "a refusal is asked again"
        );
        thumbs.landed("b", Err(Failed::Retry("down".into())), now);
        assert!(matches!(
            thumbs.get("b"),
            Some(Held::Failed(_, reason)) if reason == "down"
        ));
        assert!(!thumbs.due("b", now));
        assert!(thumbs.due("b", now + RETRY_AFTER));
        assert!(thumbs.retry("b"), "the person may try a failure again now");
        assert!(thumbs.due("b", now));
        assert!(!thumbs.retry("b"), "there is no second failure to clear");
    }

    #[test]
    fn a_photo_stored_turned_is_drawn_upright() {
        // A photo stored 8 wide and 4 tall with EXIF orientation 6, as in
        // Occipital's sample set, is drawn 4 wide and 8 tall. The set holds
        // no original of it, so the test makes one: a JPEG with an EXIF
        // block naming only the orientation.
        let mut jpeg = Vec::new();
        image::DynamicImage::new_rgb8(8, 4)
            .write_to(
                &mut std::io::Cursor::new(&mut jpeg),
                image::ImageFormat::Jpeg,
            )
            .unwrap();
        let exif: [u8; 36] = [
            0xff, 0xe1, 0x00, 0x22, b'E', b'x', b'i', b'f', 0, 0, // APP1, "Exif"
            b'M', b'M', 0x00, 0x2a, 0, 0, 0, 8, // big-endian TIFF, first IFD at 8
            0, 1, // one entry
            0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, // Orientation, SHORT, 6
            0, 0, 0, 0, // no next IFD
        ];
        jpeg.splice(2..2, exif);
        let (mime, bytes) = upright("image/jpeg".into(), jpeg);
        let drawn = image::load_from_memory(&bytes).unwrap();
        assert_eq!((drawn.width(), drawn.height()), (4, 8), "{mime}");
        assert_eq!(mime, "image/png");
        // The PNG has no orientation and comes back as it was.
        let piece = decode_piece(fixture_bytes!("phone-reader-files-v2/03-full.json")).unwrap();
        let (mime, bytes) = upright("image/png".into(), piece.bytes.clone());
        assert_eq!((mime.as_str(), bytes), ("image/png", piece.bytes));
    }

    // When the reads under way are closed, as when their Alfonso is read
    // from another computer from now on, no answer comes for them. Left as
    // being read, such a picture would never be asked for again.
    #[test]
    fn a_read_that_was_closed_is_due_again_and_what_ended_is_kept() {
        let now = Instant::now();
        let mut thumbs = Thumbs::default();
        thumbs.reading("under way");
        thumbs.landed("refused", Err(Failed::Refused(Refused::NotImage)), now);
        thumbs.landed("failed", Err(Failed::Retry("down".into())), now);
        assert!(thumbs.drop_unanswered());
        assert!(thumbs.due("under way", now));
        assert!(matches!(thumbs.get("refused"), Some(Held::Refused(_))));
        assert!(matches!(thumbs.get("failed"), Some(Held::Failed(..))));
        assert!(!thumbs.drop_unanswered(), "nothing is under way now");
    }

    #[test]
    fn only_the_newest_thumbnails_are_kept() {
        let now = Instant::now();
        let mut thumbs = Thumbs::default();
        let thumb = Thumbnail::Picture(Thumb {
            mime: "image/png".into(),
            width: 1,
            height: 1,
            bytes: Vec::new(),
        });
        for n in 0..=KEPT {
            thumbs.landed(&n.to_string(), Ok(thumb.clone()), now);
        }
        assert!(
            thumbs.get("0").is_none(),
            "the oldest was kept past the limit"
        );
        assert!(matches!(
            thumbs.get(&KEPT.to_string()),
            Some(Held::Ready(_))
        ));
    }
}
