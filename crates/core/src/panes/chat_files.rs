//! Files in an Alfonso's message box, from picking or pasting to sending.

use std::path::{Path, PathBuf};

use crate::attachments::{self, Bounds, Staged};
use crate::gate::Operation;
use crate::model::{Place, bytes};
use crate::wire::outbox::{SendState, Sent};
use crate::wire::transcript::{Message, Part};

pub use alfonso_chat::files::{is_picture, is_video};

/// The side of a picture above a sent chat message, in points. Both apps
/// use the same square so the row looks the same in either app.
pub const SENT_PICTURE_SIDE: f32 = 120.;

/// The chat's ability to take a file or read it on this computer.
#[derive(Clone, Copy)]
pub struct Target<'a> {
    /// Whether this box writes to an Alfonso's chat.
    pub writes_chat: bool,
    /// The file types its host takes, when the host has said.
    pub accepts: Option<&'a [String]>,
    /// The other computer that holds the Alfonso, or that it is moving to or from.
    pub elsewhere: Option<&'a str>,
}

/// Where the Alfonso runs when not here, or where it is moving to or from.
pub fn elsewhere(place: Option<&Place>) -> Option<&str> {
    let place = place?;
    let unnamed = "another computer";
    if let Some(moving) = &place.moving {
        return Some(moving.peer_name.as_deref().unwrap_or(unnamed));
    }
    (place.status == "held_elsewhere").then(|| place.holder_name.as_deref().unwrap_or(unnamed))
}

impl Target<'_> {
    /// Whether the message box offers to attach files.
    pub fn takes_files(self) -> bool {
        self.writes_chat && self.accepts.is_none_or(|types| !types.is_empty())
    }

    /// Whether a file can go into the message as a path on this computer.
    pub fn reads_local_paths(self) -> bool {
        self.writes_chat && self.elsewhere.is_none()
    }

    fn type_note(self, name: &str) -> String {
        let kinds = attachments::kinds(self.accepts.unwrap_or_default());
        match self.elsewhere {
            Some(computer) => format!(
                "This Fonso takes only {kinds} and runs on {computer}, so {name} was left out."
            ),
            None => format!("This Fonso takes only {kinds}, so {name} was left out."),
        }
    }

    /// Why the chat can't take `file`, which is ready to send; none when it
    /// can.
    pub fn leaves_out(self, file: &Staged) -> Option<String> {
        let types = self.accepts?;
        (!types.contains(&file.mime)).then(|| self.type_note(&file.name))
    }

    /// What the message box does with files from the computer, before reading them.
    pub fn paths(self) -> Paste {
        if self.takes_files() {
            Paste::Files
        } else if self.writes_chat {
            Paste::Paths
        } else {
            Paste::Field
        }
    }
}

/// The kinds of content the computer's clipboard holds, before the paste.
#[derive(Default)]
pub struct Clipboard {
    /// There is at least one file path from the computer.
    pub files: bool,
    /// There is a picture.
    pub picture: bool,
    /// There is text, even if it came with a picture.
    pub text: bool,
}

/// What the message box does with a paste.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paste {
    /// Read the files for the tray.
    Files,
    /// Name the files by their paths, rather than reading them.
    Paths,
    /// Prepare the pasted picture for the tray.
    Picture,
    /// Leave the paste to the text field.
    Field,
}

/// Files take priority; a picture with text is left to the field as text.
pub fn paste(target: Target<'_>, clipboard: Clipboard) -> Paste {
    if clipboard.files {
        target.paths()
    } else if target.takes_files() && clipboard.picture && !clipboard.text {
        Paste::Picture
    } else {
        Paste::Field
    }
}

/// The name of a pasted picture before preparing it, given its extension.
pub fn pasted_name(extension: &str) -> String {
    format!("Pasted image.{extension}")
}

/// A file's name, read bytes, and path, when it came from the computer.
pub type Added = (String, Vec<u8>, Option<PathBuf>);

/// The files set aside for one batch while the computer prepares them.
#[derive(Default)]
pub struct Reserved {
    count: usize,
    images: usize,
}

/// A file that is ready to join the tray or that was turned away in preparation,
/// with its path when the person picked or dropped it from the computer.
pub type Prepared = (Result<Staged, String>, Option<PathBuf>);

/// Files staged or preparing for the message box, and its last reason line.
#[derive(Default)]
pub struct ChatFiles {
    /// Files ready to send, in tray order.
    pub staged: Vec<Staged>,
    /// Why a file was left out, until the next file change or send.
    pub note: Option<String>,
    preparing: usize,
    preparing_images: usize,
    pending_paths: Vec<String>,
}

impl ChatFiles {
    /// The number of placeholder tiles after the files already staged.
    pub fn preparing(&self) -> usize {
        self.preparing
    }

    /// Whether the box holds words or files for a message.
    pub fn has_message(&self, has_words: bool) -> bool {
        has_words || !self.staged.is_empty()
    }

    /// A message must wait for its files to finish preparing before it can go.
    pub fn can_send(&self, has_words: bool) -> bool {
        self.preparing == 0 && self.has_message(has_words)
    }

    /// Sets aside the files the chat can take by type. Pictures can change
    /// type when prepared, so they are checked again when their bytes are ready.
    pub fn by_type(&mut self, files: Vec<Added>, target: Target<'_>) -> Vec<Added> {
        self.note = None;
        let Some(types) = target.accepts else {
            return files;
        };
        let takes_images = types.iter().any(|t| t.starts_with("image/"));
        files
            .into_iter()
            .filter_map(|file| {
                let mime = attachments::mime_of(&file.0);
                if types.iter().any(|t| t == mime) || (mime.starts_with("image/") && takes_images) {
                    Some(file)
                } else {
                    self.leave_out(target, &file.0, file.2);
                    None
                }
            })
            .collect()
    }

    fn leave_out(&mut self, target: Target<'_>, name: &str, path: Option<PathBuf>) {
        if let Some(path) = path.filter(|_| target.reads_local_paths()) {
            self.pending_paths.push(path.display().to_string());
        } else {
            self.note = Some(target.type_note(name));
        }
    }

    /// Keeps what fits in the image and other file counts, including files
    /// preparing in earlier batches. Each kept file holds a place in the tray.
    pub fn reserve(&mut self, files: Vec<Added>, bounds: Bounds) -> (Vec<Added>, Reserved) {
        let mut images = self
            .staged
            .iter()
            .filter(|file| file.mime.starts_with("image/"))
            .count()
            + self.preparing_images;
        let mut others = self.staged.len() + self.preparing - images;
        let mut left_out = [0usize; 2];
        let mut take = Vec::new();
        let mut image_count = 0;
        for file in files {
            let image = attachments::mime_of(&file.0).starts_with("image/");
            let hit = if image && images >= bounds.images {
                Some(0)
            } else if !image && others >= bounds.other_files {
                Some(1)
            } else {
                None
            };
            if let Some(hit) = hit {
                left_out[hit] += 1;
            } else {
                images += usize::from(image);
                others += usize::from(!image);
                image_count += usize::from(image);
                take.push(file);
            }
        }
        let different = bounds.images != bounds.other_files;
        let notes = [
            (bounds.images, if different { "images" } else { "files" }),
            (
                bounds.other_files,
                if different { "other files" } else { "files" },
            ),
        ]
        .into_iter()
        .zip(left_out)
        .filter(|(_, n)| *n > 0)
        .map(|((limit, kind), n)| {
            format!(
                "A message carries up to {limit} {kind}, so {n} {} left out.",
                if n == 1 { "was" } else { "were" }
            )
        });
        let said: Vec<_> = self.note.take().into_iter().chain(notes).collect();
        self.note = (!said.is_empty()).then(|| said.join(" "));
        let count = take.len();
        self.preparing += count;
        self.preparing_images += image_count;
        (
            take,
            Reserved {
                count,
                images: image_count,
            },
        )
    }

    /// Releases the places held by a batch and returns its staged files, still
    /// in order. The caller puts them in the draft the person added them to.
    pub fn finish(
        &mut self,
        reserved: Reserved,
        prepared: impl IntoIterator<Item = Prepared>,
        target: Target<'_>,
        budget: Option<(u64, &str)>,
    ) -> Vec<Staged> {
        self.preparing -= reserved.count;
        self.preparing_images -= reserved.images;
        // Occipital counts the prepared non-image parts, not photos or paths
        // named in the draft.
        let mut budget = budget.map(|(limit, model)| {
            let total: u128 = self.staged.iter().filter_map(document_bytes).sum();
            (total, limit, model)
        });
        prepared
            .into_iter()
            .filter_map(|(result, path)| match result {
                Ok(file)
                    if target
                        .accepts
                        .is_some_and(|types| !types.contains(&file.mime)) =>
                {
                    self.leave_out(target, &file.name, path);
                    None
                }
                Ok(file) => {
                    if let Some((total, limit, model)) = &mut budget
                        && let Some(size) = document_bytes(&file)
                    {
                        let with_file = *total + size;
                        if with_file > u128::from(*limit) {
                            self.note = Some(attachments::document_budget_note(*limit, model));
                            return None;
                        }
                        *total = with_file;
                    }
                    Some(file)
                }
                Err(reason) => {
                    self.note = Some(reason);
                    None
                }
            })
            .collect()
    }

    /// Takes out one file and clears the reason line when a file was removed.
    pub fn remove(&mut self, index: usize) -> bool {
        if index >= self.staged.len() {
            return false;
        }
        self.staged.remove(index);
        self.note = None;
        true
    }

    /// Clears the tray and its reason line when the message leaves the box.
    pub fn sent(&mut self) {
        self.staged.clear();
        self.note = None;
    }
}

/// The result of checking and reading one file picked or dropped here.
pub type ReadFile = Result<Added, (String, Option<PathBuf>)>;

/// Reads a file from the computer, skipping folders and checking its size
/// before reading its bytes. Call off the window's thread. A photo can still
/// be made smaller, so this checks the source limit, not the sending limit.
pub fn read_path(path: PathBuf, bounds: Bounds) -> Option<ReadFile> {
    if !path.is_file() {
        return None;
    }
    let name = file_name(&path, "file");
    let size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
    let max = bounds.source_bytes_for(attachments::mime_of(&name));
    Some(if size > max {
        Err((
            format!(
                "{name} is {}, over the {} a file may have.",
                bytes(size),
                bytes(max)
            ),
            Some(path),
        ))
    } else {
        std::fs::read(&path)
            .map(|bytes| (name.clone(), bytes, Some(path)))
            .map_err(|error| (format!("{name} could not be read: {error}"), None))
    })
}

fn file_name(path: &Path, fallback: &str) -> String {
    path.file_name().map_or_else(
        || fallback.to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Prepares a read or pasted file to join the tray. Call off the window's thread.
pub fn prepare((name, bytes, path): Added, bounds: Bounds) -> Prepared {
    (attachments::stage_with_bounds(&name, bytes, bounds), path)
}

impl ChatFiles {
    /// Keeps the files that could be read, takes oversize paths as text when
    /// the Alfonso can read them here, and returns the last refusal, if any.
    pub fn read_files(
        &mut self,
        read: impl IntoIterator<Item = ReadFile>,
        target: Target<'_>,
    ) -> (Vec<Added>, Option<String>) {
        let mut files = Vec::new();
        let mut refused = None;
        for result in read {
            match result {
                Ok(file) => files.push(file),
                Err((_, Some(path))) if target.reads_local_paths() => {
                    self.pending_paths.push(path.display().to_string());
                }
                Err((reason, _)) => refused = Some(reason),
            }
        }
        (files, refused)
    }

    /// Deals with picked or dropped files when the host takes no files at
    /// all. Returns whether there was a file to show or name in the box.
    pub fn paths_as_text(&mut self, paths: Vec<PathBuf>, target: Target<'_>) -> bool {
        if !target.writes_chat {
            return false;
        }
        let Some(last) = paths.last() else {
            return false;
        };
        if let Some(computer) = target.elsewhere {
            let name = file_name(last, "the file");
            self.note = Some(format!(
                "This Fonso takes no files and runs on {computer}, so {name} was left out."
            ));
        } else {
            self.pending_paths
                .extend(paths.iter().map(|path| path.display().to_string()));
            self.note = None;
        }
        true
    }

    /// The paths the message box has yet to put at the caret.
    pub fn has_paths(&self) -> bool {
        !self.pending_paths.is_empty()
    }

    /// Takes the pending paths as the text to insert at the caret, with
    /// spaces as needed to keep them apart from the surrounding words.
    pub fn take_paths(&mut self, before: &str, after: &str) -> String {
        path_words(std::mem::take(&mut self.pending_paths), before, after)
    }

    /// An attachment limit refusal never enqueued the message. Its words and files go
    /// ahead of what the person has written and staged since sending it.
    pub fn restore_refused(&mut self, current: &str, sent: &Sent) -> Option<String> {
        let SendState::TooManyFiles(reason) = &sent.state else {
            return None;
        };
        let text = if current.is_empty() {
            sent.text.clone()
        } else {
            format!("{}\n\n{current}", sent.text)
        };
        self.staged.splice(0..0, sent.files.iter().cloned());
        self.note = Some(reason.clone());
        Some(text)
    }

    /// Edit puts the words and files after what the box already holds.
    pub fn restore_editing(&mut self, current: &str, sent: &Sent) -> String {
        self.staged.extend(sent.files.iter().cloned());
        if current.is_empty() {
            sent.text.clone()
        } else {
            format!("{current}\n{}", sent.text)
        }
    }
}

/// Paths as text at the caret. Backticks keep a path with whitespace together;
/// the surrounding spaces keep it apart from the words already in the field.
pub fn path_words(paths: impl IntoIterator<Item = String>, before: &str, after: &str) -> String {
    let text = paths
        .into_iter()
        .map(|path| {
            if path.contains(char::is_whitespace) {
                format!("`{path}`")
            } else {
                path
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let lead = before
        .chars()
        .next_back()
        .is_some_and(|c| !c.is_whitespace());
    let trail = after.chars().next().is_none_or(|c| !c.is_whitespace());
    format!(
        "{}{text}{}",
        if lead { " " } else { "" },
        if trail { " " } else { "" }
    )
}

fn document_bytes(file: &Staged) -> Option<u128> {
    (!file.mime.starts_with("image/")).then_some(file.bytes.len() as u128)
}

/// The facts a video's tile is drawn from, or none while the video stays a
/// chip. Facts on the chat's page come with the message, so its tile has its
/// final size from the first frame it is drawn in, and the thumbnail's frame
/// only fills it in. Without them, the video keeps its chip until the
/// thumbnail read gives its shown size, even if the host could not make a
/// frame. Facts without a size give no tile.
pub fn video_tile<'a>(
    page: Option<&'a crate::wire::media::VideoFacts>,
    thumb: Option<&'a crate::wire::media::Held>,
) -> Option<&'a crate::wire::media::VideoFacts> {
    use crate::wire::media::{Held, Thumbnail};
    let sized = |facts: &&crate::wire::media::VideoFacts| facts.width > 0 && facts.height > 0;
    page.filter(sized).or_else(|| {
        let Some(Held::Ready(thumb)) = thumb else {
            return None;
        };
        match thumb.as_ref() {
            Thumbnail::Video { facts, .. } => Some(facts).filter(sized),
            Thumbnail::Picture(_) => None,
        }
    })
}

/// Fit inside the picture tile's bounds without stretching the displayed video.
pub fn video_tile_size(facts: &crate::wire::media::VideoFacts, column: f32) -> (f32, f32) {
    let (width, height) = (facts.width as f32, facts.height as f32);
    let scale = (SENT_PICTURE_SIDE.min(column) / width).min(SENT_PICTURE_SIDE / height);
    (width * scale, height * scale)
}

/// The length printed on a video tile, without counting an unfinished second.
pub fn video_length(duration_ms: u64) -> String {
    let seconds = duration_ms / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours == 0 {
        format!("{minutes}:{seconds:02}")
    } else {
        format!("{hours}:{minutes:02}:{seconds:02}")
    }
}

/// What a reader hears when the tile can play a video.
pub fn video_play_label(name: &str, length: Option<&str>) -> String {
    match length {
        Some(length) => format!("Video, {length}, {name}. Press to play."),
        None => format!("Video, {name}. Press to play."),
    }
}

/// For a stored copy of our send, recover the local picture at a file position
/// whose stored part has no digest. Count all file parts, not only pictures;
/// when the lists differ in length, a file may have been delivered as a path
/// instead and the positions are not trustworthy.
pub fn sent_picture_fallbacks<'a>(sent: &'a Sent, message: &Message) -> Vec<(usize, &'a Staged)> {
    let files = message
        .parts
        .iter()
        .filter(|part| matches!(part, Part::File { .. }));
    if files.clone().count() != sent.files.len() {
        return Vec::new();
    }
    files
        .zip(&sent.files)
        .enumerate()
        .filter_map(|(at, (part, staged))| {
            (matches!(part, Part::File { sha256: None, mime, .. }
                if mime.as_deref().is_some_and(|mime| mime.starts_with("image/")))
                && is_picture(&staged.mime))
            .then_some((at, staged))
        })
        .collect()
}

/// What a reader hears on a tile that opens a picture.
pub fn show_label(name: &str) -> String {
    format!("Show {name}")
}

/// What a reader hears on the button that takes a file out of the box.
pub fn remove_label(name: &str) -> String {
    format!("Remove {name}")
}

/// The size under a file's name in the tray.
pub fn size_label(file: &Staged) -> String {
    bytes(file.bytes.len() as u64)
}

/// One press authorizes sending the words and the files named on the tray.
pub fn send_operation(session: &str, text: &str, files: &[Staged]) -> Operation {
    let mut choice = text.to_string();
    for file in files {
        choice.push_str(&format!("\n[{}]", file.name));
    }
    Operation {
        kind: "session.enqueue_user_message",
        target: session.to_string(),
        choice,
    }
}

/// A send that first clears the person's sleep claim names both changes.
/// An authorization for only the message cannot clear the claim.
pub fn send_with_wake(mut send: Operation, agent: &str) -> Operation {
    send.kind = match send.kind {
        "session.enqueue_user_message" => "dnd.clear+session.enqueue_user_message",
        "session.promote_send" => "dnd.clear+session.promote_send",
        "session.stop+session.enqueue_user_message" => {
            "dnd.clear+session.stop+session.enqueue_user_message"
        }
        _ => unreachable!("only message sends can wake a Fonso"),
    };
    send.choice = serde_json::json!([agent, send.choice]).to_string();
    send
}

pub use super::room::quote_box::record_deletion;

/// The last file a fresh Backspace in an empty chat box takes out. The
/// shared quote-box rules also handle chats with more than one field.
pub fn backspace(
    field: &str,
    held: bool,
    deleting_words: &mut bool,
    files: usize,
) -> Option<usize> {
    use super::room::quote_box::{Remove, backspace_removes};
    match backspace_removes(field, held, deleting_words, 0, 1, files) {
        Some(Remove::File(index)) => Some(index),
        _ => None,
    }
}

/// The original file a message's chip or picture can open. Without a host
/// chat and a stored checksum, the message only has a description to show.
pub fn chip_document(
    file: &crate::step_log::ShownFile,
    chat: Option<&crate::wire::transcript::Key>,
) -> Option<crate::history::Document> {
    chat.zip(file.sha256.clone())
        .map(|(chat, sha256)| crate::history::Document::ChatFile {
            chat: chat.clone(),
            sha256,
            name: file.name.clone(),
            mime: file.mime.clone(),
        })
}

/// The label a screen reader speaks for a file that opens.
pub fn chip_open_label(name: &str) -> String {
    format!("Open {name}")
}

#[cfg(test)]
mod tests;
