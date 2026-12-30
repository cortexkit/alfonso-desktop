//! Files in an Alfonso's message box, from picking or pasting to sending.

use std::path::{Path, PathBuf};

use crate::attachments::{self, Bounds, Staged};
use crate::computer_labels::Machines;
use crate::gate::Operation;
use crate::model::Place;
use crate::sizes::size as bytes;
use crate::wire::outbox::{SavedFile, SendState, Sent};
use crate::wire::transcript::{Message, Part};

pub use alfonso_chat::files::{is_picture, is_video};

pub mod removals;
mod restore;
pub use restore::Restore;
use restore::count_note;

/// What the paperclip in a message box does.
pub const ATTACH: &str = "Attach files";

/// What Send is called while it does nothing because a file of the message is
/// still being read or prepared.
pub const WAITING_FOR_FILE: &str = "Waiting for a file";

/// The paperclip's tooltip, with the keys that press it from the chat or its
/// message box.
pub fn attach_tip(mac: bool) -> String {
    let keys = if mac {
        "\u{2318}\u{21e7}A"
    } else {
        "Ctrl+Shift+A"
    };
    format!("{ATTACH} ({keys})")
}

/// The side of a picture above a sent chat message, in points. Both apps
/// use the same square so the row looks the same in either app.
pub const SENT_PICTURE_SIDE: f32 = 120.;

/// The chat's ability to take a file or read it on this computer.
#[derive(Clone)]
pub struct Target<'a> {
    /// Whether this box writes to an Alfonso's chat.
    pub writes_chat: bool,
    /// The file types its host takes, when the host has said.
    pub accepts: Option<&'a [String]>,
    /// The other computer that holds the Alfonso, or that it is moving to or from.
    pub elsewhere: Option<String>,
}

/// Where the Alfonso runs when not here, or where it is moving to or from.
pub fn elsewhere(place: Option<&Place>, computers: &Machines<'_>) -> Option<String> {
    let place = place?.named(computers);
    let unnamed = || "another computer".to_owned();
    if let Some(moving) = place.moving {
        return Some(moving.peer_name.unwrap_or_else(unnamed));
    }
    (place.status == "held_elsewhere").then(|| place.holder_name.unwrap_or_else(unnamed))
}

impl Target<'_> {
    /// Whether the message box offers to attach files.
    pub fn takes_files(&self) -> bool {
        self.writes_chat && self.accepts.is_none_or(|types| !types.is_empty())
    }

    /// Whether a file can go into the message as a path on this computer.
    pub fn reads_local_paths(&self) -> bool {
        self.writes_chat && self.elsewhere.is_none()
    }

    fn type_note(&self, name: &str) -> String {
        let kinds = attachments::kinds(self.accepts.unwrap_or_default());
        match &self.elsewhere {
            Some(computer) => format!(
                "This Fonso takes only {kinds} and runs on {computer}, so {name} was left out."
            ),
            None => format!("This Fonso takes only {kinds}, so {name} was left out."),
        }
    }

    /// Why the chat can't take `file`, which is ready to send; none when it
    /// can.
    pub fn leaves_out(&self, file: &Staged) -> Option<String> {
        let types = self.accepts?;
        (!types.contains(&file.mime)).then(|| self.type_note(&file.name))
    }

    /// What the message box does with files from the computer, before reading them.
    pub fn paths(&self) -> Paste {
        if self.takes_files() {
            Paste::Files
        } else if self.writes_chat {
            Paste::Paths
        } else {
            Paste::Field
        }
    }
}

pub fn quick_file_refusal(name: &str) -> String {
    format!("{name} \u{b7} the model can\u{2019}t take this file")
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

/// The places of one batch of files while the computer prepares them, in the
/// files' order.
#[derive(Default)]
pub struct Reserved(Vec<u64>);

/// A file that was added and isn't ready yet. It holds a place in the tray, so
/// the person sees it, and Send waits for it.
struct Waiting {
    /// The number the place goes by. No other place of the box ever has it.
    id: u64,
    name: String,
    stage: Stage,
    source: removals::Source,
}

enum Stage {
    /// It is being read, or it was and others that were added with it still
    /// are. They are decided on together: which are too many, and what the box
    /// says of those it leaves out.
    Reading { batch: u64, read: Option<ReadFile> },
    /// It was read, and counts as one of the message's files.
    Preparing { image: bool },
}

/// A file that is ready to join the tray or that was turned away in preparation,
/// with its path when the person picked or dropped it from the computer.
pub type Prepared = (Result<Staged, String>, Option<PathBuf>);

/// Files staged or preparing for the message box, and its last reason line.
#[derive(Default)]
pub struct ChatFiles {
    /// Files ready to send, in tray order.
    pub staged: Vec<Staged>,
    /// Files from before the app closed whose kept copies are gone. The
    /// message waits until the person takes them out: its words would arrive
    /// without them.
    pub lost: Vec<SavedFile>,
    /// Why a file was left out, until the next file change or send.
    pub note: Option<String>,
    pub removals: removals::History,
    /// The files that aren't ready, in the order they were added.
    waiting: Vec<Waiting>,
    /// The number of the last place that was given.
    last_place: u64,
    pending_paths: Vec<String>,
}

impl ChatFiles {
    /// The files as the drafts file keeps them with the message.
    pub fn kept(&self) -> Vec<SavedFile> {
        let staged = self.staged.iter().map(SavedFile::of);
        staged.chain(self.lost.iter().cloned()).collect()
    }

    /// Puts files the drafts file kept back into the box, in front of what it
    /// holds. Returns those that are there.
    pub fn take_kept(&mut self, kept: &[SavedFile]) -> Vec<Staged> {
        let (lost, there): (Vec<_>, Vec<_>) = kept.iter().partition(|file| file.is_missing());
        let there: Vec<Staged> = there.into_iter().map(SavedFile::staged).collect();
        self.staged.splice(0..0, there.iter().cloned());
        self.lost.splice(0..0, lost.into_iter().cloned());
        there
    }

    /// Takes out a file whose kept copy is gone.
    pub fn remove_lost(&mut self, index: usize) -> bool {
        let there = index < self.lost.len();
        if there {
            self.lost.remove(index);
        }
        there
    }

    /// The number of placeholder tiles after the files already staged.
    pub fn preparing(&self) -> usize {
        self.waiting.len()
    }

    /// The places of the files that aren't ready, and the files' names.
    pub fn waiting(&self) -> impl Iterator<Item = (u64, &str)> {
        self.waiting.iter().map(|file| (file.id, &*file.name))
    }

    fn wait_for(&mut self, name: String, stage: Stage, source: removals::Source) -> u64 {
        self.last_place += 1;
        let id = self.last_place;
        self.waiting.push(Waiting {
            id,
            name,
            stage,
            source,
        });
        id
    }

    /// Gives each of these files a place, for as long as they are read
    /// ([`Self::file_read`]). They were added together. Returns the places in
    /// the files' order.
    pub fn begin_reading(&mut self, paths: &[PathBuf]) -> Vec<u64> {
        let batch = self.last_place + 1;
        paths
            .iter()
            .map(|path| {
                self.wait_for(
                    file_name(path, "file"),
                    Stage::Reading { batch, read: None },
                    removals::Source::Path(path.clone()),
                )
            })
            .collect()
    }

    /// The file with this place was read. None for a folder, whose place goes
    /// without a word. If the person took the file out meanwhile, nothing comes
    /// of it.
    pub fn file_read(&mut self, place: u64, file: Option<ReadFile>) {
        let Some(file) = file else {
            self.leave(place);
            return;
        };
        let held = self.waiting.iter_mut().find(|held| held.id == place);
        if let Some(Stage::Reading { read, .. }) = held.map(|held| &mut held.stage) {
            *read = Some(file);
        }
    }

    /// Files that were added together, once all of them are read, in the order
    /// they were added. Their places go: those that the message can carry get
    /// new ones at once ([`Self::reserve`]).
    pub fn take_read(&mut self) -> Option<Vec<ReadFile>> {
        let reading = |held: &Waiting| match &held.stage {
            Stage::Reading { batch, read } => Some((*batch, read.is_some())),
            Stage::Preparing { .. } => None,
        };
        let batches = || self.waiting.iter().filter_map(reading);
        let is_open = |batch: u64| batches().any(|(own, is_read)| own == batch && !is_read);
        let (done, _) = batches().find(|(batch, _)| !is_open(*batch))?;
        let is_done = |held: &mut Waiting| reading(held).is_some_and(|(batch, _)| batch == done);
        let read = self.waiting.extract_if(.., is_done);
        let read = read.filter_map(|held| match held.stage {
            Stage::Reading { read, .. } => read,
            Stage::Preparing { .. } => None,
        });
        Some(read.collect())
    }

    /// Takes out a file that isn't ready, by its place, and with it the reason
    /// line. What still comes of the file is let go. Returns whether it was
    /// there.
    pub fn give_up(&mut self, place: u64) -> bool {
        let was_there = self.leave(place);
        if was_there {
            self.note = None;
        }
        was_there
    }

    /// Lets go of every file that isn't ready: no message goes from here any
    /// more.
    pub fn give_up_all(&mut self) {
        self.waiting.clear();
    }

    fn leave(&mut self, place: u64) -> bool {
        let at = self.waiting.iter().position(|held| held.id == place);
        at.map(|at| self.waiting.remove(at)).is_some()
    }

    /// Whether the box holds words or files for a message.
    pub fn has_message(&self, has_words: bool) -> bool {
        has_words || !self.staged.is_empty()
    }

    /// A message must wait for its files to be read and prepared before it can
    /// go, and for the person to take out those that are gone.
    pub fn can_send(&self, has_words: bool) -> bool {
        self.waiting.is_empty() && self.lost.is_empty() && self.has_message(has_words)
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
                    self.leave_out(&target, &file.0, file.2);
                    None
                }
            })
            .collect()
    }

    fn leave_out(&mut self, target: &Target<'_>, name: &str, path: Option<PathBuf>) {
        if let Some(path) = path.filter(|_| target.reads_local_paths()) {
            self.pending_paths.push(path.display().to_string());
        } else {
            self.note = Some(target.type_note(name));
        }
    }

    /// Keeps what fits in the image and other file counts, including files
    /// preparing in earlier batches. Each kept file holds a place in the tray.
    pub fn reserve(&mut self, files: Vec<Added>, bounds: Bounds) -> (Vec<Added>, Reserved) {
        let (mut images, mut others) = self.occupied();
        let mut left_out = [0usize; 2];
        let mut take = Vec::new();
        let mut places = Vec::new();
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
                let source = match &file.2 {
                    Some(path) => removals::Source::Path(path.clone()),
                    None => removals::Source::Paste {
                        name: file.0.clone(),
                        bytes: file.1.as_slice().into(),
                    },
                };
                places.push(self.wait_for(file.0.clone(), Stage::Preparing { image }, source));
                take.push(file);
            }
        }
        let notes = [true, false]
            .into_iter()
            .zip(left_out)
            .filter(|(_, n)| *n > 0)
            .map(|(image, n)| count_note(bounds, image, n));
        let said: Vec<_> = self.note.take().into_iter().chain(notes).collect();
        self.note = (!said.is_empty()).then(|| said.join(" "));
        (take, Reserved(places))
    }

    fn occupied(&self) -> (usize, usize) {
        self.staged
            .iter()
            .map(|file| file.mime.starts_with("image/"))
            .chain(self.waiting.iter().filter_map(|held| match held.stage {
                Stage::Reading { .. } => None,
                Stage::Preparing { image } => Some(image),
            }))
            .fold((0, 0), |(images, others), image| {
                (images + usize::from(image), others + usize::from(!image))
            })
    }

    /// Releases the places held by a batch and returns its staged files, still
    /// in order, without those that the person took out meanwhile. The caller
    /// puts them in the draft the person added them to.
    pub fn finish(
        &mut self,
        reserved: Reserved,
        prepared: impl IntoIterator<Item = Prepared>,
        target: Target<'_>,
        budget: Option<(u64, &str)>,
    ) -> Vec<Staged> {
        let prepared = reserved.0.into_iter().zip(prepared);
        let prepared: Vec<Prepared> = prepared
            .filter_map(|(place, file)| self.leave(place).then_some(file))
            .collect();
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
                    self.leave_out(&target, &file.name, path);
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
        self.removals.clear();
    }
}

/// The result of checking and reading one file picked or dropped here: the file,
/// or why it can't be taken.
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

    /// An edited message goes before the words typed while it was waiting.
    /// Leave quotes in the draft in place and upload the files afresh.
    pub fn restore_waiting(&mut self, draft: &mut crate::drafts::Draft, sent: &Sent) {
        let first = draft
            .quotes
            .first_mut()
            .map_or(&mut draft.text, |quote| &mut quote.before);
        if !sent.text.is_empty() {
            if first.is_empty() {
                first.clone_from(&sent.text);
            } else {
                first.insert_str(0, "\n\n");
                first.insert_str(0, &sent.text);
            }
        }
        let mut missing = Vec::new();
        let files = sent.files.iter().enumerate().filter_map(|(at, file)| {
            if sent.missing(at).is_none() {
                Some(file.clone())
            } else {
                missing.push(file.name.as_str());
                None
            }
        });
        self.staged.splice(0..0, files);
        if !missing.is_empty() {
            self.note = Some(format!("Add these files again: {}", missing.join(", ")));
        }
    }

    /// Edit puts the words and files after what the box already holds. A
    /// file whose bytes are gone can't come back, and the box says so.
    pub fn restore_editing(&mut self, current: &str, sent: &Sent) -> String {
        let files = sent.files.iter().enumerate();
        let there = files.filter(|(at, _)| sent.missing(*at).is_none());
        let before = self.staged.len();
        self.staged.extend(there.map(|(_, file)| file.clone()));
        if self.staged.len() - before < sent.files.len() {
            self.note = Some(crate::wire::files::Failure::Missing.words());
        }
        after_words(current, &sent.text)
    }
}

/// `words` below what the message box holds.
pub fn after_words(current: &str, words: &str) -> String {
    if current.is_empty() {
        words.to_owned()
    } else {
        format!("{current}\n{words}")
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

/// One press on Delete or Edit under a message that was refused takes it back
/// from its chat, for every device that shows it.
pub fn take_back_operation(session: &str, message: &str) -> Operation {
    Operation {
        kind: "session.chat_take_back",
        target: session.to_string(),
        choice: message.to_string(),
    }
}

/// Send again on a message that is over for good sends a new one and takes the
/// refused one, `old`, back. The press names both.
pub fn send_in_place_operation(send: Operation, old: &str) -> Operation {
    debug_assert_eq!(send.kind, "session.enqueue_user_message");
    Operation {
        kind: "session.chat_take_back+session.enqueue_user_message",
        target: send.target,
        choice: serde_json::json!([old, send.choice]).to_string(),
    }
}

/// A send that first clears the person's sleep claim names both changes.
/// An authorization for only the message cannot clear the claim.
pub fn send_with_wake(mut send: Operation, agent: &str) -> Operation {
    send.kind = match send.kind {
        "session.enqueue_user_message" => "dnd.clear+session.enqueue_user_message",
        "session.retry_unsent" => "dnd.clear+session.retry_unsent",
        "session.promote_send" => "dnd.clear+session.promote_send",
        "session.stop+session.enqueue_user_message" => {
            "dnd.clear+session.stop+session.enqueue_user_message"
        }
        "session.chat_take_back+session.enqueue_user_message" => {
            "dnd.clear+session.chat_take_back+session.enqueue_user_message"
        }
        _ => unreachable!("only message sends can wake a Fonso"),
    };
    send.choice = serde_json::json!([agent, send.choice]).to_string();
    send
}

pub use super::room::quote_box::record_deletion;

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
