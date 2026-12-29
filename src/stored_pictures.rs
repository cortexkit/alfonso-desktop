//! The app's one store of stored pictures, by artifact id: the small copy
//! that asks and chats draw, and the size of the picture it was made from.
//! Every window and every opening of a dialog draws from it, so a picture
//! seen once is there at once the next time, in a frame of its final size.
//! A stored file never changes under its id, so nothing here goes stale.
//!
//! A picture comes from the cache folder when it was saved there
//! ([`picture_cache`]), and otherwise from the computer that keeps it; then
//! its small copy is made and saved. All of that runs off the window's
//! thread. A picture in sight starts at once. Those of the asks that wait
//! on the person are read ahead of being opened ([`read_ahead`]), a few at a
//! time and only while nothing the person looks at is being read.
//!
//! In memory the small copies share one bound with those of the pictures
//! the person sent ([`BUDGET`]); the ones used longest ago go first, and
//! never one on screen. Their sizes stay, so a frame still has its final
//! size when its picture has to come back from the folder.
//!
//! A run that may only look, such as a picture or a script, and one of the
//! sample neither reads nor writes the folder and reads nothing ahead.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use alfonso_core::attachments::{self, Staged};
use alfonso_core::panes::ask_dialog::photos::{self as rules, Preview, Tile};
use alfonso_core::panes::ask_dialog::read_ahead::{self, Needs};
use alfonso_core::panes::computers::may_read_ahead;
use alfonso_core::panes::reader_timing::ReadSpan;
use alfonso_core::wire::artifacts::{Address, Content, ReadContent};
use alfonso_core::wire::ask_again::AskAgain;
use alfonso_core::wire::picture_cache::{Folder, Small};
use rune::{Image, Tracked, Waker};

use crate::chat::files as chat_files;
use crate::chat::say_media;
use crate::creatures::Creatures;
use crate::panes::ask_dialog::thread_photos as asks;
use crate::shown::{Shown, ShownBy};
use crate::source::reader_reads::ReadReply;
use crate::source::{Data, Live};
use crate::state::App;

/// What the small copies of stored pictures and of the pictures the person
/// sent take in memory together, their decoded pixels included. The largest
/// copy counts for about four megabytes, so this holds the pictures of the
/// asks read ahead and as many again.
pub(crate) const BUDGET: usize = 96 * 1024 * 1024;
/// The box a small copy fits: three pixels for each point of the largest
/// frame an ask draws, which is larger than a chat's.
pub(crate) const PIXELS: (u32, u32) = (720, 540);
/// What an entry with no picture counts for, so those are let go as well.
const NO_PICTURE: usize = 1024;
/// How many pictures of chats are read at once: each read holds the whole
/// file until its small copy is made.
const CHAT_READS: usize = 8;
/// The longest pause before a chat's picture that couldn't be read is asked
/// for again.
const PAUSE: Duration = Duration::from_secs(300);

/// The read of one file named by an ask.
pub(crate) type AskRead = Receiver<ReadReply<Result<ReadContent, String>>>;

/// How a test answers the reads of files named by asks.
#[cfg(test)]
pub(crate) type AskReads = Box<dyn FnMut(Address) -> AskRead>;

/// What was read of a stored picture.
pub(crate) enum Held {
    Picture {
        image: Image,
        /// The stored picture's own width and height in pixels.
        size: [u32; 2],
    },
    /// The file is no picture the app draws in a small frame.
    Other { mime: Option<String> },
    /// The last read for a chat failed. With `again` it goes again by itself
    /// ([`StoredPictures::chat_may_read`]), and until that brings the picture
    /// the chat draws the same as before it. An ask reads the file again
    /// either way.
    Unreadable { again: bool },
}

/// Pictures by artifact id, each with its width and height in pixels.
type Sizes = Vec<(String, (u32, u32))>;

struct Entry {
    held: Held,
    bytes: usize,
    used: u64,
}

/// Who wants a picture that is being fetched.
#[derive(Clone)]
enum By {
    Ask { ask: String, name: String },
    Chat,
}

enum Step {
    /// The cache folder is asked first.
    Looking(Receiver<Option<Small>>),
    Asked(AskRead),
    Said(say_media::Read),
    /// The small copy is made from a file of this type.
    Making(Receiver<Option<Small>>, String),
    /// No connection to read it over yet.
    Waiting,
}

struct Work {
    step: Step,
    by: By,
    /// Nobody looks at the picture yet.
    ahead: bool,
}

/// What became of a file an ask names, for the open asks that show it.
pub(crate) enum Came {
    /// The whole file, which a press opens.
    Whole(Staged),
    Failed,
}

#[derive(Default)]
pub(crate) struct StoredPictures {
    held: HashMap<String, Entry>,
    bytes: usize,
    uses: u64,
    /// The size of every picture seen or saved, which outlives its copy.
    sizes: HashMap<String, (u32, u32)>,
    work: HashMap<String, Work>,
    /// Whole files read ahead, by artifact id.
    whole: HashMap<String, AskRead>,
    /// What was read ahead already, by artifact id and whether whole: a read
    /// that failed, or a copy let go since, isn't read ahead again while its
    /// ask waits.
    tried: HashSet<(String, bool)>,
    /// When the pictures a chat couldn't read go again.
    again: ChatAgain,
    /// [`Data::links_opened`] at the last poll.
    links: u64,
    /// The files the cache folder was asked for and doesn't hold.
    absent: HashSet<String>,
    /// What each draw read, so only the rows showing a picture that came or
    /// went are built again.
    watched: RefCell<HashMap<String, Tracked<()>>>,
    folder: Option<Folder>,
    saved_sizes: Option<Receiver<Sizes>>,
    changed: bool,
    #[cfg(test)]
    pub(crate) stand_in: StandIn,
}

struct ChatAgain(AskAgain<String, Instant>);

impl Default for ChatAgain {
    fn default() -> Self {
        Self(AskAgain::pausing_at_most(PAUSE))
    }
}

/// What a test puts in place of the connection, the cache folder and the
/// bound.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct StandIn {
    pub(crate) reads: Option<AskReads>,
    pub(crate) said: Option<say_media::ReadFn>,
    pub(crate) folder: Option<PathBuf>,
    pub(crate) reads_ahead: bool,
    pub(crate) budget: Option<usize>,
}

/// What starting a read needs of the app.
struct World<'a> {
    live: Option<&'a Live>,
    data: &'a Data,
    wake: Option<Waker>,
}

impl World<'_> {
    /// Whether files of ask `ask` may be read before anybody opens it.
    fn may_read_ahead(&self, ask: &str) -> bool {
        let Some(Some(computer)) = self.data.asks.computer_of(ask) else {
            return true;
        };
        let inventory = Shown::peek(&self.data.computers).inventory.as_ref();
        may_read_ahead(inventory.and_then(|inventory| {
            inventory
                .devices
                .iter()
                .find(|device| device.fingerprint == computer)
        }))
    }
}

/// Runs `work` on a thread of its own and wakes the window once its result
/// is there. `after` still runs on that thread, once nobody waits any more.
fn spawn<T: Send + 'static>(
    wake: Option<Waker>,
    work: impl FnOnce() -> (T, Option<Box<dyn FnOnce() + Send>>) + Send + 'static,
) -> Receiver<T> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let (result, after) = work();
        if send.send(result).is_ok()
            && let Some(wake) = wake
        {
            wake();
        }
        if let Some(after) = after {
            after();
        }
    });
    receive
}

fn save(folder: Option<Folder>, id: String, small: Small) -> Option<Box<dyn FnOnce() + Send>> {
    let folder = folder?;
    Some(Box::new(move || {
        if let Err(error) = folder.write(&id, &small) {
            alfonso_core::log_line!("pictures: {}: {error}", folder.dir().display());
        }
    }))
}

/// Makes and saves the small copy of the picture `bytes`.
fn make(
    wake: Option<Waker>,
    folder: Option<Folder>,
    id: String,
    bytes: Arc<[u8]>,
) -> Receiver<Option<Small>> {
    spawn(wake, move || {
        let small = attachments::display_thumbnail_with_size(&bytes, PIXELS.0, PIXELS.1).map(
            |(png, [width, height])| Small {
                png: png.into(),
                size: (width, height),
            },
        );
        drop(bytes);
        let saves = small.clone().and_then(|small| save(folder, id, small));
        (small, saves)
    })
}

/// Whether the app draws a file of this type in a small frame.
pub(crate) fn drawable(mime: &str) -> bool {
    rules::tile(None, Preview::Held { mime, made: false }) == Tile::Frame
}

/// `Err` once the sender is gone, which counts as an answer that failed.
fn landed<T>(receive: &Receiver<T>) -> Option<Result<T, ()>> {
    match receive.try_recv() {
        Ok(value) => Some(Ok(value)),
        Err(TryRecvError::Disconnected) => Some(Err(())),
        Err(TryRecvError::Empty) => None,
    }
}

impl StoredPictures {
    /// What is held of `id`, for a draw, which is built again when that
    /// changes.
    pub(crate) fn look(&self, id: &str) -> Option<&Held> {
        let mut watched = self.watched.borrow_mut();
        Tracked::token(watched.entry(id.to_owned()).or_default()).record();
        self.get(id)
    }

    pub(crate) fn get(&self, id: &str) -> Option<&Held> {
        Some(&self.held.get(id)?.held)
    }

    /// The width and height of the picture `id` in pixels, once any reading
    /// of it, now or before the app last started, told.
    pub(crate) fn size(&self, id: &str) -> Option<(u32, u32)> {
        self.sizes.get(id).copied()
    }

    /// Whether a chat showing `id` still waits for the picture: it is being
    /// read, or has yet to be, for the first time or again.
    pub(crate) fn chat_needs(&self, id: &str) -> bool {
        matches!(self.get(id), None | Some(Held::Unreadable { again: true }))
    }

    /// Whether a picture that a chat needs may be read at `now`: no read of it
    /// is under way, nor the pause after one that failed.
    pub(crate) fn chat_may_read(&self, id: &str, now: Instant) -> bool {
        self.chat_needs(id) && !self.work.contains_key(id) && self.again.0.may_ask(id, now)
    }

    /// When the pause ends after which a chat asks for `id` again.
    pub(crate) fn chat_pause_ends(&self, id: &str) -> Option<Instant> {
        self.again.0.pause_ends(id)
    }

    /// Whether any picture of a chat waits to be asked for again.
    pub(crate) fn pauses(&self) -> bool {
        self.again.0.next().is_some()
    }

    /// Whether the last read of `id` for a chat failed.
    fn unreadable(&self, id: &str) -> bool {
        matches!(self.get(id), Some(Held::Unreadable { .. }))
    }

    /// A read of `id` for a chat failed at `now`. What the chat draws changes
    /// only the first time, so its row isn't built again at each try.
    fn chat_failed(&mut self, id: &str, missing: say_media::Missing, now: Instant) {
        let again = missing == say_media::Missing::ForNow;
        if again {
            self.again.0.failed(id.to_owned(), now);
        } else {
            self.again.0.answered(id);
        }
        match self.held.get_mut(id) {
            Some(entry) if matches!(entry.held, Held::Unreadable { .. }) => {
                entry.held = Held::Unreadable { again };
            }
            _ => self.put(id, Held::Unreadable { again }, NO_PICTURE),
        }
    }

    /// Whether an ask showing `id` has it to read or is still waiting for
    /// it.
    fn ask_needs(&self, id: &str) -> bool {
        !matches!(
            self.get(id),
            Some(Held::Picture { .. } | Held::Other { .. })
        )
    }

    fn put(&mut self, id: &str, held: Held, bytes: usize) {
        self.uses += 1;
        if let Held::Picture { size: [w, h], .. } = held {
            self.sizes.insert(id.to_owned(), (w, h));
        }
        if !matches!(held, Held::Unreadable { .. }) {
            self.again.0.answered(id);
        }
        let entry = Entry {
            held,
            bytes,
            used: self.uses,
        };
        self.bytes += bytes;
        if let Some(before) = self.held.insert(id.to_owned(), entry) {
            self.bytes -= before.bytes;
        }
        self.touch(id);
    }

    fn touch(&mut self, id: &str) {
        self.changed = true;
        if let Some(watched) = self.watched.get_mut().get(id) {
            Tracked::touch(watched);
        }
    }

    fn keep(&mut self, id: &str, small: &Small, creatures: &Creatures) {
        // One already drawn stays: another copy of it would only decode
        // again.
        if matches!(self.get(id), Some(Held::Picture { .. })) {
            return;
        }
        let Some(image) = creatures.picture(small.png.clone()) else {
            return;
        };
        let (w, h) = attachments::pixel_size(&small.png).unwrap_or_default();
        let size = [small.size.0, small.size.1];
        let bytes = small.png.len() + 8 * w as usize * h as usize;
        self.put(id, Held::Picture { image, size }, bytes);
    }

    /// A picture the person sent from this window is stored as `id` now.
    /// `image` is the copy already drawn for it, when there is one, so the
    /// picture doesn't blink as its message is replaced by the stored one.
    fn sent(&mut self, id: &str, file: Staged, image: Option<Image>, wake: Option<Waker>) {
        if !drawable(&file.mime) {
            self.put(
                id,
                Held::Other {
                    mime: Some(file.mime),
                },
                NO_PICTURE,
            );
            return;
        }
        if let Some((w, h)) = file.pixels() {
            self.sizes.insert(id.to_owned(), (w, h));
            if let Some(image) = image {
                let bytes = image
                    .size()
                    .map_or(4 * 1024 * 1024, |[w, h]| 8 * w as usize * h as usize);
                self.put(
                    id,
                    Held::Picture {
                        image,
                        size: [w, h],
                    },
                    bytes,
                );
            }
        }
        let making = make(wake, self.folder.clone(), id.to_owned(), file.bytes);
        self.work.insert(
            id.to_owned(),
            Work {
                step: Step::Making(making, file.mime),
                by: By::Ask {
                    ask: String::new(),
                    name: file.name,
                },
                ahead: false,
            },
        );
    }

    /// The reader shows the stored picture `id`, whose bytes these are. A chat
    /// that couldn't read it, or is reading it, draws its small copy from them.
    pub(crate) fn opened(&mut self, id: &str, mime: &str, bytes: &Arc<[u8]>, wake: Option<Waker>) {
        let reading = self.work.get(id).is_some_and(|work| {
            matches!(work.by, By::Chat) && matches!(work.step, Step::Said(_) | Step::Waiting)
        });
        let idle = !self.work.contains_key(id);
        if !(reading || idle && self.unreadable(id)) {
            return;
        }
        let making = make(wake, self.folder.clone(), id.to_owned(), bytes.clone());
        self.work.insert(
            id.to_owned(),
            Work {
                step: Step::Making(making, mime.to_owned()),
                by: By::Chat,
                ahead: false,
            },
        );
    }

    /// Starts using or leaves the cache folder, as this run and its windows
    /// allow. The sizes saved there are read once.
    fn use_folder(&mut self, folder: Option<PathBuf>, wake: Option<Waker>) {
        match folder {
            None => self.folder = None,
            Some(dir) if self.folder.as_ref().is_none_or(|held| held.dir() != dir) => {
                let folder = Folder::new(dir);
                self.folder = Some(folder.clone());
                self.saved_sizes = Some(spawn(wake, move || (folder.sizes(), None)));
            }
            Some(_) => {}
        }
        if let Some(sizes) = &self.saved_sizes
            && let Some(sizes) = landed(sizes)
        {
            self.saved_sizes = None;
            for (id, size) in sizes.unwrap_or_default() {
                self.sizes.entry(id).or_insert(size);
            }
        }
    }

    /// The read of `id` from the computer that keeps it; none without a
    /// connection to it, or for a file nobody looks at while its computer's
    /// connection is slow.
    fn ask_for(&mut self, world: &World<'_>, id: &str, by: &By, ahead: bool) -> Option<Step> {
        match by {
            By::Ask { ask, .. } => {
                let address = Address::Artifact(id.to_owned());
                self.read(world, ask, address, ahead).map(Step::Asked)
            }
            By::Chat => {
                #[cfg(test)]
                if let Some(read) = &mut self.stand_in.said {
                    return Some(Step::Said(read(id)));
                }
                let live = world.live?;
                live.read_say_picture(world.data, id).map(Step::Said)
            }
        }
    }

    /// Reads the file at `address`, which ask `ask` names.
    fn read(
        &mut self,
        world: &World<'_>,
        ask: &str,
        address: Address,
        ahead: bool,
    ) -> Option<AskRead> {
        if ahead && !world.may_read_ahead(ask) {
            return None;
        }
        #[cfg(test)]
        if let Some(read) = &mut self.stand_in.reads {
            return Some(read(address));
        }
        world.live?.read_ask_file(world.data, ask, address)
    }

    /// Fetches `id`, or goes on with a fetch begun ahead as one somebody
    /// waits for. Returns whether it is under way.
    fn begin(&mut self, world: &World<'_>, id: &str, by: By, ahead: bool) -> bool {
        if let Some(work) = self.work.get_mut(id) {
            work.ahead &= ahead;
            return true;
        }
        // A failed read goes again only while the picture is in sight, so it
        // isn't left waiting for a connection that may come much later.
        let again = matches!(by, By::Chat) && self.unreadable(id);
        let saved = self.folder.clone().filter(|_| !self.absent.contains(id));
        let step = if let Some(folder) = saved {
            let id = id.to_owned();
            Step::Looking(spawn(world.wake.clone(), move || (folder.read(&id), None)))
        } else if let Some(step) = self.ask_for(world, id, &by, ahead) {
            step
        } else if matches!(by, By::Chat) && !again {
            Step::Waiting
        } else {
            return false;
        };
        if again {
            self.again.0.begin(id);
        }
        self.work.insert(id.to_owned(), Work { step, by, ahead });
        true
    }

    /// Takes each step that ended, and starts the next one. Returns what
    /// became of the files of asks, and the reads whose bytes were checked,
    /// for the reader to open at once.
    fn advance(&mut self, world: &World<'_>, creatures: &Creatures, now: Instant) -> Advanced {
        let mut out = Advanced::default();
        let mut wholes = std::mem::take(&mut self.whole);
        wholes.retain(|_, read| match landed(read) {
            None => true,
            Some(reply) => {
                if let Ok(ReadReply {
                    value: Ok(read), ..
                }) = reply
                {
                    out.reads.push(read);
                }
                false
            }
        });
        self.whole = wholes;
        // Images are made on the window's cache, which the first frame
        // starts; until then the results wait where they are.
        if !creatures.can_load_picture() || self.work.is_empty() {
            return out;
        }
        for (id, Work { step, by, ahead }) in std::mem::take(&mut self.work) {
            let next = match step {
                Step::Looking(receive) => match landed(&receive) {
                    None => Some(Step::Looking(receive)),
                    Some(Ok(Some(small))) => {
                        self.keep(&id, &small, creatures);
                        None
                    }
                    Some(_) => {
                        self.absent.insert(id.clone());
                        self.next_read(world, &id, &by, ahead)
                    }
                },
                Step::Waiting => self.next_read(world, &id, &by, ahead),
                Step::Asked(receive) => match landed(&receive) {
                    None => Some(Step::Asked(receive)),
                    Some(reply) => self.asked(world, &id, &by, reply.ok(), &mut out),
                },
                Step::Said(receive) => match landed(&receive) {
                    None => Some(Step::Said(receive)),
                    Some(Ok(Ok(say_media::Preview { png, size }))) => {
                        let small = Small {
                            png: png.into(),
                            size: (size[0], size[1]),
                        };
                        self.keep(&id, &small, creatures);
                        self.absent.remove(&id);
                        if let Some(save) = save(self.folder.clone(), id.clone(), small) {
                            drop(spawn(None, move || ((), Some(save))));
                        }
                        None
                    }
                    Some(answer) => {
                        // A read that was dropped unanswered, as a connection
                        // that closes does to those over it, says nothing
                        // about the file.
                        let missing = answer
                            .ok()
                            .and_then(Result::err)
                            .unwrap_or(say_media::Missing::ForNow);
                        self.chat_failed(&id, missing, now);
                        None
                    }
                },
                Step::Making(receive, mime) => match landed(&receive) {
                    None => Some(Step::Making(receive, mime)),
                    Some(Ok(Some(small))) => {
                        self.keep(&id, &small, creatures);
                        self.absent.remove(&id);
                        None
                    }
                    Some(_) => {
                        self.put(&id, Held::Other { mime: Some(mime) }, NO_PICTURE);
                        None
                    }
                },
            };
            if let Some(step) = next {
                self.work.insert(id, Work { step, by, ahead });
            }
        }
        out
    }

    /// The read after the cache folder had nothing. An ask in sight asks
    /// again by itself while there is no connection; a chat's row asked once
    /// and waits.
    fn next_read(&mut self, world: &World<'_>, id: &str, by: &By, ahead: bool) -> Option<Step> {
        let step = self.ask_for(world, id, by, ahead);
        if step.is_some() {
            return step;
        }
        // Due again once there is a connection that may carry it.
        self.tried.remove(&(id.to_owned(), false));
        matches!(by, By::Chat).then_some(Step::Waiting)
    }

    /// Takes the whole file of an ask, and starts making its small copy.
    fn asked(
        &mut self,
        world: &World<'_>,
        id: &str,
        by: &By,
        reply: Option<ReadReply<Result<ReadContent, String>>>,
        out: &mut Advanced,
    ) -> Option<Step> {
        let span = reply.as_ref().and_then(|reply| reply.span);
        let Some(Ok(read)) = reply.map(|reply| reply.value) else {
            out.came.push((id.to_owned(), Came::Failed, span));
            return None;
        };
        if read.verified() {
            out.reads.push(read.clone());
        }
        match read.into_content() {
            Content::Bytes { mime, bytes, .. } => {
                let file = Staged {
                    name: match by {
                        By::Ask { name, .. } => name.clone(),
                        By::Chat => String::new(),
                    },
                    mime,
                    bytes: bytes.as_slice().into(),
                };
                let (mime, bytes) = (file.mime.clone(), file.bytes.clone());
                out.came.push((id.to_owned(), Came::Whole(file), span));
                if drawable(&mime) {
                    let making = make(
                        world.wake.clone(),
                        self.folder.clone(),
                        id.to_owned(),
                        bytes,
                    );
                    return Some(Step::Making(making, mime));
                }
                self.put(id, Held::Other { mime: Some(mime) }, NO_PICTURE);
            }
            Content::TooLarge { .. } => self.put(id, Held::Other { mime: None }, NO_PICTURE),
            Content::Reading | Content::Failed { .. } => {
                out.came.push((id.to_owned(), Came::Failed, span));
            }
        }
        None
    }

    /// Whether something the person looks at is still being fetched here.
    fn busy(&self) -> bool {
        self.work.values().any(|work| !work.ahead)
    }

    /// Starts reading `files` ahead, in their order, while few enough are
    /// under way.
    fn read_ahead(&mut self, world: &World<'_>, files: &[read_ahead::File]) {
        self.tried.retain(|(id, whole)| {
            files.iter().any(|file| {
                file.artifact == *id && matches!(file.needs, Needs::Whole { .. }) == *whole
            })
        });
        for file in files {
            let under_way = self.whole.len() + self.work.values().filter(|work| work.ahead).count();
            if under_way >= read_ahead::AT_ONCE {
                return;
            }
            let id = &file.artifact;
            let key = (id.clone(), matches!(file.needs, Needs::Whole { .. }));
            if self.tried.contains(&key) {
                continue;
            }
            let begun = match file.needs {
                Needs::Picture if !self.ask_needs(id) || self.work.contains_key(id) => continue,
                Needs::Picture => {
                    let by = By::Ask {
                        ask: file.ask.clone(),
                        name: file.name.clone(),
                    };
                    self.begin(world, id, by, true)
                }
                Needs::Whole { .. } if world.data.artifacts.content.get(id).is_some() => continue,
                Needs::Whole { index } => {
                    // The same address the reader opens the attachment by.
                    let address = Address::Attachment {
                        ask: file.ask.clone(),
                        index,
                        artifact: id.clone(),
                    };
                    let read = self.read(world, &file.ask, address, true);
                    let begun = read.is_some();
                    self.whole.extend(read.map(|read| (id.clone(), read)));
                    begun
                }
            };
            if begun {
                self.tried.insert(key);
            }
        }
    }

    /// Marks the pictures on screen as used now, and lets go of those used
    /// longest ago while the rest take more than `most`.
    fn fit(&mut self, most: usize, on_screen: &HashSet<String>) {
        self.uses += 1;
        for id in on_screen {
            if let Some(entry) = self.held.get_mut(id) {
                entry.used = self.uses;
            }
        }
        while self.bytes > most {
            let Some(oldest) = self
                .held
                .iter()
                .filter(|(id, _)| !on_screen.contains(*id))
                .min_by_key(|(_, entry)| entry.used)
                .map(|(id, _)| id.clone())
            else {
                return;
            };
            self.bytes -= self.held.remove(&oldest).expect("a held picture").bytes;
            // Nothing says any more that it failed, so its next sight reads it
            // as if for the first time.
            self.again.0.answered(&oldest);
            self.touch(&oldest);
        }
    }

    /// The pictures held, for tests.
    #[cfg(test)]
    pub(crate) fn pictures(&self) -> HashSet<String> {
        self.held
            .iter()
            .filter(|(_, entry)| matches!(entry.held, Held::Picture { .. }))
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Whether nothing is being fetched, for tests.
    #[cfg(test)]
    pub(crate) fn at_rest(&self) -> bool {
        self.work.is_empty() && self.whole.is_empty() && self.saved_sizes.is_none()
    }

    /// Shows `png` as the small copy of a picture of `size`, for a scene.
    pub(crate) fn scene(&mut self, id: &str, png: Vec<u8>, size: [u32; 2]) {
        let (send, receive) = mpsc::channel();
        let _ = send.send(Ok(say_media::Preview { png, size }));
        self.work.insert(
            id.to_owned(),
            Work {
                step: Step::Said(receive),
                by: By::Chat,
                ahead: false,
            },
        );
    }
}

/// What the ended steps of one poll brought.
#[derive(Default)]
struct Advanced {
    came: Vec<(String, Came, Option<ReadSpan>)>,
    reads: Vec<ReadContent>,
}

/// Whether this run is the person's own app over its connection, with no
/// window that may only look.
fn is_the_persons(s: &App) -> bool {
    let run = s.run();
    #[cfg(not(test))]
    let own = run.desktop(|| ()).is_some() && !s.sample();
    #[cfg(test)]
    let own = true;
    own && !run.draws_pictures() && !s.windows.iter().any(|window| window.gate.looks_only())
}

/// The folder the small copies are saved in; none in a run that reads and
/// saves nothing there.
fn folder(s: &App) -> Option<PathBuf> {
    if !is_the_persons(s) {
        return None;
    }
    #[cfg(test)]
    {
        store(s).stand_in.folder.clone()
    }
    #[cfg(not(test))]
    {
        dirs::cache_dir()
            .filter(|folder| folder.is_absolute())
            .map(|folder| folder.join("Alfonso").join("pictures"))
    }
}

/// The files to read ahead now, in their order.
fn ahead(s: &App) -> Vec<read_ahead::File> {
    #[cfg(test)]
    let reads = store(s).stand_in.reads_ahead;
    #[cfg(not(test))]
    let reads = s.live.is_some();
    if reads && is_the_persons(s) {
        read_ahead::wanted(&ShownBy::peek(&s.model).asks)
    } else {
        Vec::new()
    }
}

/// Whether something else the person looks at is being read.
fn reading_in_sight(s: &App) -> bool {
    Shown::peek(&s.data.artifacts).reading_in_sight()
        || s.data.chat_thumbs.any_reading()
        || crate::panes::document::any_reading(s)
}

/// The store, for code that draws nothing from it.
pub(crate) fn store(s: &App) -> &StoredPictures {
    &Shown::peek(&s.chat_files).by_artifact
}

/// Takes what was fetched, starts what the open asks and chats show, and
/// then what the waiting asks will show. Returns whether anything drawn
/// changed.
pub(crate) fn poll(s: &mut App) -> bool {
    let folder = folder(s);
    let wake = s.poll_waker();
    let (mut changed, settled) = asks::take_settled(s);
    let now = crate::gate::now(s);
    let links = s.data.links_opened;
    let store = &mut Shown::quiet(&mut s.chat_files).by_artifact;
    if std::mem::replace(&mut store.links, links) != links {
        store.again.0.all_at_once();
    }
    let said = s.in_sight(|window| chat_files::say_due(s, window, now));

    let store = &mut Shown::quiet(&mut s.chat_files).by_artifact;
    let world = World {
        live: s.live.as_ref(),
        data: &s.data,
        wake: wake.clone(),
    };
    store.use_folder(folder, wake.clone());
    for (id, file, image) in settled {
        store.sent(&id, file, image, wake.clone());
    }
    let Advanced { came, reads } = store.advance(&world, &s.creatures, now);
    let mut chats = store
        .work
        .values()
        .filter(|work| matches!(work.by, By::Chat))
        .count();
    for id in said {
        if chats >= CHAT_READS {
            break;
        }
        // One whose last read failed in this very poll waits for its pause.
        if store.chat_may_read(&id, now) && store.begin(&world, &id, By::Chat, false) {
            chats += 1;
        }
    }
    for read in &reads {
        Shown::apply(&mut s.data.artifacts, |held| held.keep_unasked(read));
    }
    changed |= asks::take_came(s, came);

    // What the asks show goes first, and what they will show only while
    // nothing the person looks at is being read.
    let in_sight = asks::in_sight(s);
    let ahead = ahead(s);
    let waits = !ahead.is_empty() && reading_in_sight(s);
    let store = &mut Shown::quiet(&mut s.chat_files).by_artifact;
    let world = World {
        live: s.live.as_ref(),
        data: &s.data,
        wake,
    };
    let mut begun = Vec::new();
    for asks::Wanted {
        ask,
        artifact,
        name,
    } in in_sight
    {
        let under_way = store.work.get(&artifact).is_some_and(|work| !work.ahead);
        if store.ask_needs(&artifact)
            && !under_way
            && store.begin(&world, &artifact, By::Ask { ask, name }, false)
        {
            begun.push(artifact);
        }
    }
    if ahead.is_empty() {
        store.tried.clear();
    } else if !waits && !store.busy() {
        store.read_ahead(&world, &ahead);
    }
    asks::reads_begun(s, &begun);
    changed |= asks::poll(s);
    fit(s);
    changed | std::mem::take(&mut Shown::quiet(&mut s.chat_files).by_artifact.changed)
}

/// Keeps the pictures within their bound.
fn fit(s: &mut App) {
    let files = Shown::peek(&s.chat_files);
    #[cfg(test)]
    let budget = files.by_artifact.stand_in.budget.unwrap_or(BUDGET);
    #[cfg(not(test))]
    let budget = BUDGET;
    let most = budget.saturating_sub(files.sent_bytes());
    let mut on_screen = asks::on_screen(s);
    if files.by_artifact.bytes > most {
        on_screen.extend(chat_files::say_on_screen(s));
    }
    Shown::quiet(&mut s.chat_files)
        .by_artifact
        .fit(most, &on_screen);
}

#[cfg(test)]
#[path = "stored_pictures_tests.rs"]
mod tests;
