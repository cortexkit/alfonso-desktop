//! The window side of the chat's files: system input, background reads and
//! thumbnail drawing. The message box decisions belong to the core crate.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Weak, mpsc};
use std::time::{Duration, Instant};

use alfonso_core::attachments::{self, Bounds, Staged};
use alfonso_core::history::Document;
use alfonso_core::panes::chat_files::removals::{Item, Step};
use alfonso_core::panes::chat_files::{
    self, Added, ChatFiles, Clipboard, Paste, Prepared, ReadFile, Reserved, SENT_PICTURE_SIDE,
    Target,
};
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::{
    media,
    outbox::{Outbox, SavedFile, Sent},
    transcript::{Key, Message},
    upload::sha256,
};
use rune::{ClipboardContent, FileDialogOptions, Image, TextEdit, Tracked, Tx, Waker};

use super::chat_ref::ChatRef;
use crate::shown::Shown;
use crate::source::Data;
use crate::source::quick_sessions::chats as quick;
use crate::state::{App, Which};
use crate::ui::scale::{RADIUS_CARD, S2, S6, S8, S10, S12};

/// How many files that were added together are read at once. A folder on the
/// network can go away, and a read there never ends, which must not hold up the
/// files beside it.
const READERS: usize = 8;

/// Whose files a piece of background work is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Owner {
    /// A Fonso's box, which every window shares, by its id; or an ask by its id.
    Id(String),
    /// A window's own box over a quick session, by the window's number.
    Quick(u64, QuickChatKey),
}

impl From<&str> for Owner {
    fn from(id: &str) -> Self {
        Self::Id(id.to_owned())
    }
}

impl Owner {
    /// The box over `chat` that window `which` shows.
    fn of(s: &App, which: impl Which, chat: ChatRef) -> Self {
        match chat {
            ChatRef::Agent(agent) => agent.into(),
            ChatRef::Quick(chat) => Self::Quick(s.windows.number(which), chat.clone()),
        }
    }

    /// Window `which`'s box over the quick session `chat`, which files are added
    /// to now.
    fn quick(s: &mut App, which: impl Which, chat: &QuickChatKey) -> Self {
        let window = s.windows.number(which);
        s.data.quick_sessions.chats.draft_mut(window, chat);
        Self::Quick(window, chat.clone())
    }

    /// The files of this box, to change. None once the box is gone.
    fn files<'a>(&self, s: &'a mut App) -> Option<&'a mut ChatFiles> {
        match self {
            Self::Id(agent) => {
                App::composer_entry(&mut s.chat_composers, agent).map(|chat| chat.files_mut())
            }
            Self::Quick(window, chat) => s.data.quick_sessions.chats.files_mut(*window, chat),
        }
    }

    fn target<'a>(&self, s: &'a App) -> Target<'a> {
        match self {
            Self::Id(agent) => target(&s.data, agent),
            // A quick session has no project folder, so a path never stands in
            // for a file. Which types the model takes is said beside each file,
            // since the model can still be changed.
            Self::Quick(..) => Target {
                writes_chat: false,
                accepts: None,
                elsewhere: None,
            },
        }
    }

    fn bounds(&self, s: &App) -> Bounds {
        match self {
            Self::Id(agent) => crate::source::chat_files::bounds(&s.data, agent),
            Self::Quick(_, chat) => {
                let details = s.data.quick_sessions.chats.details(chat);
                attachments::occipital_bounds(details.and_then(|details| details.attachments))
            }
        }
    }

    /// Files joined the box, or left it, so it holds another message now.
    fn changed(&self, s: &mut App) {
        if let Self::Quick(window, chat) = self {
            s.data.quick_sessions.chats.edited(*window, chat);
        }
    }
}

/// The results of work that does not run on the window's thread.
enum Ready {
    Paths(Vec<PathBuf>),
    /// Files that were read, or that turned out to be folders, each by its place
    /// in the box.
    Read(Vec<(u64, Option<ReadFile>)>),
    Prepared(Reserved, Vec<WithPicture>),
    Restored {
        place: u64,
        index: usize,
        file: WithPicture,
    },
    AskPhotos(&'static str, u64, Vec<WithPicture>),
    ReaderPicture(String, Weak<[u8]>, Option<Vec<u8>>),
    /// The small pictures of files that were in the box when the app closed.
    Kept(Vec<WithPicture>),
}

struct WithPicture {
    file: Prepared,
    picture: Option<(String, Vec<u8>)>,
}

impl WithPicture {
    fn new(file: Prepared) -> Self {
        let picture = file.0.as_ref().ok().and_then(|file| {
            let png = thumbnail(file)?;
            Some((sha256(&file.bytes), png))
        });
        Self { file, picture }
    }

    fn install(self, files: &mut Files, creatures: &crate::creatures::Creatures) -> Prepared {
        if let (Ok(staged), Some((digest, png))) = (&self.file.0, self.picture)
            && let Some(display) = Display::new(png, creatures)
        {
            files.install(
                picture_key(staged),
                digest,
                Arc::downgrade(&staged.bytes),
                display,
            );
        }
        self.file
    }
}

fn thumbnail(file: &Staged) -> Option<Vec<u8>> {
    // The attachment tray and sent message crop the same display copy at draw time.
    chat_files::is_picture(&file.mime)
        .then(|| attachments::display_thumbnail(&file.bytes, 720, 540))
        .flatten()
}

/// Charge decoded RGBA pixels, their mip levels, and the encoded display copy.
/// What these take also counts for the bound of the stored pictures, whose
/// store takes what this leaves ([`crate::stored_pictures::BUDGET`]).
const DISPLAY_BUDGET: usize = 32 * 1024 * 1024;

/// How many bytes of whole pictures stay in memory after they were sent or
/// opened, the newest first. A picture the person just sent, or closed a
/// moment ago, then opens at once instead of being read back from its chat.
const ORIGINAL_BUDGET: usize = 64 * 1024 * 1024;

#[derive(Clone)]
struct Display {
    image: Image,
    bytes: usize,
}

impl Display {
    fn new(png: Vec<u8>, creatures: &crate::creatures::Creatures) -> Option<Self> {
        let (width, height) = attachments::pixel_size(&png)?;
        let bytes = png.len() + 8 * width as usize * height as usize;
        Some(Self {
            image: creatures.picture(png.into())?,
            bytes,
        })
    }
}

struct Local {
    digest: String,
    // The weak reference also prevents the pointer key from being reused.
    original: Weak<[u8]>,
    display: Display,
}

impl Local {
    /// Whether a draft, a send or a reader still has the whole picture. The
    /// copy that [`Files`] keeps for itself doesn't count, or it would keep
    /// this much larger display copy too, past [`DISPLAY_BUDGET`].
    fn in_use(&self, originals: &VecDeque<(String, Arc<[u8]>)>) -> bool {
        let kept = originals.iter().any(|(digest, bytes)| {
            *digest == self.digest && std::ptr::addr_eq(Arc::as_ptr(bytes), self.original.as_ptr())
        });
        self.original.strong_count() > usize::from(kept)
    }
}

type Position = (String, String, usize);
type ScenePicture = (usize, String, Weak<[u8]>, Vec<u8>);

#[derive(Default)]
struct LocalChange {
    version: Tracked<()>,
    evicted: bool,
}

/// The background results for every draft and the thumbnails they made.
pub struct Files {
    results: mpsc::Receiver<(Owner, Ready)>,
    send: mpsc::Sender<(Owner, Ready)>,
    waker: Option<Waker>,
    pictures: HashMap<usize, Local>,
    sent: HashMap<String, Display>,
    sent_order: VecDeque<String>,
    sent_bytes: usize,
    sent_limit: usize,
    /// The whole pictures sent or opened last, by digest, the newest last
    /// ([`ORIGINAL_BUDGET`]).
    originals: VecDeque<(String, Arc<[u8]>)>,
    positions: HashMap<Position, String>,
    local_changes: RefCell<HashMap<String, LocalChange>>,
    stored: HashMap<String, Image>,
    /// The stored pictures that asks and chats draw, by artifact id.
    pub(crate) by_artifact: crate::stored_pictures::StoredPictures,
    /// The stored thumbnails the chat rows on screen want, by
    /// the pane that draws them. A draw writes it and the poll only reads it
    /// (dropping what is held), so a pane Rune keeps without drawing it again
    /// still wants what its rows showed when they were last built.
    wanted: RefCell<HashMap<u64, PaneWants>>,
    scene_pictures: Vec<ScenePicture>,
    scene_thumbs: Vec<(String, Vec<u8>)>,
    scene_store: Option<(String, Key, Sent, Message)>,
    /// The work of a test that says when each piece is done.
    #[cfg(test)]
    held_back: RefCell<Option<Vec<HeldBack>>>,
}

#[cfg(test)]
type HeldBack = (Owner, Box<dyn FnOnce() -> Ready + Send>);

impl Default for Files {
    fn default() -> Self {
        let (send, results) = mpsc::channel();
        Self {
            results,
            send,
            waker: None,
            pictures: HashMap::new(),
            sent: HashMap::new(),
            sent_order: VecDeque::new(),
            sent_bytes: 0,
            sent_limit: DISPLAY_BUDGET,
            originals: VecDeque::new(),
            positions: HashMap::new(),
            local_changes: RefCell::new(HashMap::new()),
            stored: HashMap::new(),
            by_artifact: Default::default(),
            wanted: Default::default(),
            scene_pictures: Vec::new(),
            scene_thumbs: Vec::new(),
            scene_store: None,
            #[cfg(test)]
            held_back: RefCell::default(),
        }
    }
}

impl Files {
    pub fn start(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    fn work(&self, of: impl Into<Owner>, work: impl FnOnce() -> Ready + Send + 'static) {
        let of = of.into();
        #[cfg(test)]
        if let Some(held) = &mut *self.held_back.borrow_mut() {
            held.push((of, Box::new(work)));
            return;
        }
        let (send, waker) = (self.send.clone(), self.waker.clone());
        std::thread::spawn(move || {
            if send.send((of, work())).is_ok()
                && let Some(wake) = waker
            {
                wake();
            }
        });
    }

    pub fn picture(&self, key: usize) -> Option<&Image> {
        self.pictures.get(&key).map(|local| &local.display.image)
    }

    fn local_picture(&self, digest: &str) -> Option<&Image> {
        let mut changes = self.local_changes.borrow_mut();
        let _: &() = &changes.entry(digest.to_owned()).or_default().version;
        self.held(digest)
    }

    /// A thumbnail already decoded for a stored chat picture, or the matching
    /// local copy when this window still holds one.
    pub(crate) fn stored_picture(&self, digest: &str) -> Option<&Image> {
        self.local_picture(digest)
            .or_else(|| self.stored.get(digest))
    }

    fn held(&self, digest: &str) -> Option<&Image> {
        self.pictures
            .values()
            .find(|local| local.digest == digest && local.in_use(&self.originals))
            .map(|local| &local.display.image)
            .or_else(|| self.sent.get(digest).map(|display| &display.image))
    }

    pub(crate) fn original(&self, digest: &str) -> Option<Arc<[u8]>> {
        self.originals
            .iter()
            .find(|(kept, _)| kept == digest)
            .map(|(_, bytes)| bytes.clone())
            .or_else(|| {
                self.pictures
                    .values()
                    .filter(|local| local.digest == digest)
                    .find_map(|local| local.original.upgrade())
            })
    }

    /// Keeps `bytes`, the picture `digest`, as the newest whole picture, and
    /// lets the oldest go while they are too many.
    fn keep_original(&mut self, digest: String, bytes: Arc<[u8]>) {
        self.originals.retain(|(kept, _)| *kept != digest);
        self.originals.push_back((digest, bytes));
        let mut held: usize = self.originals.iter().map(|(_, bytes)| bytes.len()).sum();
        while held > ORIGINAL_BUDGET
            && let Some((_, oldest)) = self.originals.pop_front()
        {
            held -= oldest.len();
        }
    }

    fn install(&mut self, key: usize, digest: String, original: Weak<[u8]>, display: Display) {
        if let Some(change) = self.local_changes.get_mut().get(&digest) {
            Tracked::touch(&change.version);
        }
        self.pictures.insert(
            key,
            Local {
                digest,
                original,
                display,
            },
        );
    }

    fn retain_display(&mut self, digest: String, display: Display) -> bool {
        if self.sent.contains_key(&digest) || display.bytes > self.sent_limit {
            return false;
        }
        self.sent_bytes += display.bytes;
        self.sent_order.push_back(digest.clone());
        self.sent.insert(digest, display);
        while self.sent_bytes > self.sent_limit {
            let oldest = self.sent_order.pop_front().expect("a charged display copy");
            self.sent_bytes -= self
                .sent
                .remove(&oldest)
                .expect("the oldest display copy")
                .bytes;
            self.positions.retain(|_, digest| *digest != oldest);
            let change = self.local_changes.get_mut().entry(oldest).or_default();
            change.evicted = true;
            Tracked::touch(&change.version);
        }
        true
    }

    fn keep_send(&mut self, sent: &Sent, message: Option<&Message>) -> bool {
        let mut changed = false;
        for file in &sent.files {
            if let Some(local) = self.pictures.get(&picture_key(file)) {
                let digest = local.digest.clone();
                changed |= self.retain_display(digest.clone(), local.display.clone());
                self.keep_original(digest, file.bytes.clone());
            }
        }
        if let Some(message) = message {
            for (index, file) in chat_files::sent_picture_fallbacks(sent, message) {
                if let Some(local) = self.pictures.get(&picture_key(file))
                    && self.sent.contains_key(&local.digest)
                {
                    let previous = self.positions.insert(
                        (sent.session.clone(), message.message_id.clone(), index),
                        local.digest.clone(),
                    );
                    changed |= previous.as_deref() != Some(local.digest.as_str());
                }
            }
        }
        changed
    }

    /// Keeps the same display handles the draft used, before the outbox
    /// relinquishes the originals. Only a file without a digest needs its
    /// stored message's position linked to the local display copy.
    ///
    /// Keeps the pictures of the sends `arrived`, which their chats' lists have
    /// now. `found` has the stored message of each that has one.
    pub(crate) fn settle_listed(
        &mut self,
        outbox: &Outbox,
        arrived: &[String],
        found: &[(String, Message)],
    ) -> bool {
        let sent = outbox.sent.iter().filter(|sent| arrived.contains(&sent.id));
        let mut changed = false;
        for sent in sent {
            let message = found.iter().find(|(id, _)| *id == sent.id);
            changed |= self.keep_send(sent, message.map(|(_, message)| message));
        }
        changed
    }

    /// Makes the small pictures of the files that stand in `agent`'s message
    /// box again after a start.
    pub(crate) fn show_kept(&self, agent: &str, files: Vec<Staged>) {
        if files.iter().any(|file| chat_files::is_picture(&file.mime)) {
            self.work(agent, move || {
                let made = files
                    .into_iter()
                    .map(|file| WithPicture::new((Ok(file), None)));
                Ready::Kept(made.collect())
            });
        }
    }

    pub(crate) fn reader_picture(&self, digest: &str, original: &Arc<[u8]>) {
        if self.original(digest).is_some() {
            return;
        }
        let digest = digest.to_owned();
        let original = original.clone();
        self.work("", move || {
            let png = (sha256(&original) == digest)
                .then(|| attachments::display_thumbnail(&original, 720, 540))
                .flatten();
            Ready::ReaderPicture(digest, Arc::downgrade(&original), png)
        });
    }

    /// What the copies of pictures the person sent take in memory.
    pub(crate) fn sent_bytes(&self) -> usize {
        self.sent_bytes
    }

    #[cfg(test)]
    pub(crate) fn charge_for_test(&mut self, limit: usize) {
        self.sent_limit = limit;
    }

    /// Every thumbnail a pane's rows still want, by the name each is held
    /// under, for tests.
    #[cfg(test)]
    pub fn wants(&self) -> HashSet<(Key, String)> {
        self.wanted
            .borrow()
            .values()
            .flat_map(|pane| pane.rows.values().flatten())
            .map(|(chat, name)| (chat.clone(), name.held_as().to_owned()))
            .collect()
    }

    /// Pane `pane` is being built to show chat `chat`, whose rows are
    /// `rows`: forgets what rows the chat no longer has said, and all of it
    /// when the pane showed another chat. Building the same pane again with
    /// the same rows changes nothing, so a build Rune throws away (its debug
    /// check of a kept pane) does no harm.
    pub(crate) fn pane_built(&self, pane: u64, chat: &str, rows: &super::rows::List) {
        let mut wanted = self.wanted.borrow_mut();
        let Some(wants) = wanted.get_mut(&pane) else {
            return;
        };
        if wants.chat != chat {
            *wants = PaneWants::of(chat);
        } else {
            wants.rows.retain(|key, _| rows.place(key).is_some());
            wants.say.retain(|key, _| rows.place(key).is_some());
            wants.said.retain(|key, _| rows.place(key).is_some());
        }
    }

    /// Row `row` of chat `chat` was built in pane `pane` showing `pictures`,
    /// stored pictures and videos whose thumbnails are not held yet. Returns
    /// whether that asks for something the pane did not want before.
    pub(crate) fn row_built(
        &self,
        pane: u64,
        chat: &str,
        row: &str,
        pictures: Vec<(Key, media::Name)>,
    ) -> bool {
        let mut wanted = self.wanted.borrow_mut();
        if pictures.is_empty() {
            if let Some(wants) = wanted.get_mut(&pane) {
                wants.rows.remove(row);
            }
            return false;
        }
        let wants = PaneWants::showing(&mut wanted, pane, chat);
        let new = wants
            .rows
            .get(row)
            .is_none_or(|before| pictures.iter().any(|picture| !before.contains(picture)));
        wants.rows.insert(row.to_string(), pictures);
        new
    }

    pub(super) fn say_row_built(&self, pane: u64, chat: &str, row: &super::rows::Row) -> bool {
        let super::rows::What::Item(item) = &row.what else {
            return false;
        };
        let super::items::Item::Media { items, .. } = &**item else {
            return false;
        };
        let shown: Vec<_> = items
            .iter()
            .filter_map(|item| alfonso_core::panes::say_media::preview(&item.media))
            .map(str::to_owned)
            .collect();
        if shown.is_empty() {
            return false;
        }
        let mut pictures = shown.clone();
        pictures.retain(|id| self.by_artifact.chat_needs(id));
        let mut wanted = self.wanted.borrow_mut();
        let wants = PaneWants::showing(&mut wanted, pane, chat);
        wants.said.insert(row.key.to_string(), shown);
        if pictures.is_empty() {
            wants.say.remove(&*row.key);
            return false;
        }
        if wants
            .say
            .get(&*row.key)
            .is_some_and(|want| want.pictures == pictures)
        {
            return false;
        }
        wants.say.insert(
            row.key.to_string(),
            SayWant {
                pictures,
                fresh: true,
            },
        );
        true
    }

    /// The size of picture `id`, which a `say` in pane `pane`'s chat sends
    /// without naming it, when it was known as the pane first drew it. A
    /// frame drawn without a size keeps the size it has while the pane shows
    /// this chat, so nothing around it moves when the picture comes.
    pub(super) fn say_size(&self, pane: u64, chat: &str, id: &str) -> Option<[u32; 2]> {
        let mut wanted = self.wanted.borrow_mut();
        let unsized_pictures = &mut PaneWants::showing(&mut wanted, pane, chat).unsized_pictures;
        let size = self
            .by_artifact
            .size(id)
            .filter(|_| !unsized_pictures.contains(id));
        if size.is_none() {
            unsized_pictures.insert(id.to_owned());
        }
        size.map(|(width, height)| [width, height])
    }

    /// Whether pane `pane` drew the person's stored picture `digest` as a
    /// square since it shows this chat, `now` when it does so now.
    fn square_drawn(&self, pane: u64, chat: &str, digest: &str, now: bool) -> bool {
        let mut wanted = self.wanted.borrow_mut();
        let squares = &mut PaneWants::showing(&mut wanted, pane, chat).squares;
        if now && !squares.contains(digest) {
            squares.insert(digest.to_owned());
        }
        squares.contains(digest)
    }

    /// Rune reported rows `visible` of pane `pane`'s chat in sight.
    pub(crate) fn saw(&self, pane: u64, chat: &str, visible: std::ops::Range<usize>) {
        let mut wanted = self.wanted.borrow_mut();
        let wants = wanted.entry(pane).or_insert_with(|| PaneWants::of(chat));
        if wants.chat == chat {
            wants.seen = visible;
        }
    }

    pub(crate) fn thumbs_changed(
        &self,
        thumbs: &media::Thumbs,
        creatures: &crate::creatures::Creatures,
    ) -> bool {
        self.has_released()
            || self
                .stored
                .keys()
                .any(|digest| thumbs.get(digest).is_none())
            || (creatures.can_load_picture()
                && thumbs.kept().any(|digest| {
                    !self.stored.contains_key(&digest)
                        && matches!(thumbs.get(&digest), Some(media::Held::Ready(thumb)) if thumb.frame().is_some())
                }))
    }

    /// Takes thumbnail answers and lets go of images the host cache evicted.
    pub fn take_thumbs(&mut self, thumbs: &media::Thumbs, creatures: &crate::creatures::Creatures) {
        self.stored.retain(|digest, _| thumbs.get(digest).is_some());
        for digest in thumbs.kept() {
            if !self.stored.contains_key(&digest)
                && let Some(media::Held::Ready(thumb)) = thumbs.get(&digest)
                && let Some(frame) = thumb.frame()
                && let Some(image) = creatures.picture(Arc::from(frame.bytes.as_slice()))
            {
                self.stored.insert(digest, image);
            }
        }
        self.prune();
    }

    fn prune(&mut self) {
        let changes = self.local_changes.get_mut();
        let originals = &self.originals;
        self.pictures.retain(|_, local| {
            if local.in_use(originals) {
                return true;
            }
            if !self.sent.contains_key(&local.digest)
                && let Some(change) = changes.get(&local.digest)
            {
                Tracked::touch(&change.version);
            }
            false
        });
    }

    /// Whether a picture's upload bytes were let go, so `prune` has work.
    fn has_released(&self) -> bool {
        self.pictures
            .values()
            .any(|local| !local.in_use(&self.originals))
    }
}

#[cfg(test)]
impl Files {
    /// No work gets done from here on, as if every read were from a folder that
    /// doesn't answer.
    pub(crate) fn hold_work_back(&self) {
        *self.held_back.borrow_mut() = Some(Vec::new());
    }

    /// How many pieces of work are held back.
    pub(crate) fn held_back(&self) -> usize {
        self.held_back.borrow().as_ref().map_or(0, Vec::len)
    }

    /// Does the piece of work at `at` of those that are held back.
    #[track_caller]
    pub(crate) fn do_held_back(&self, at: usize) {
        let mut held = self.held_back.borrow_mut();
        let (of, work) = held.as_mut().expect("work is held back").remove(at);
        std::mem::drop(held);
        let _ = self.send.send((of, work()));
    }
}

/// Forgets the picture wants of chat rows no longer drawn: those of a pane
/// that left the view or shows something other than a chat now, and those of
/// a dialog's chat once the dialog is gone. `view` is the tree of panes the
/// holder draws, or none while something else stands in its place.
pub(crate) fn keep_drawn(s: &App, which: impl Which, view: Option<&crate::views::Node>) {
    let mut wanted = s.chat_files.wanted.borrow_mut();
    if wanted.is_empty() {
        return;
    }
    let panes = view.map(|root| root.panes()).unwrap_or_default();
    // The run chart's and the delegated work's dialogs each draw a chat under
    // the one id no pane of a view has (`dialog::work::PANE`).
    let dialog_chat = matches!(
        &*s.windows.get(which).dialog,
        Some(crate::dialog::Dialog::RunChart(_) | crate::dialog::Dialog::Work(_))
    );
    wanted.retain(|pane, _| match panes.iter().find(|(id, _)| id == pane) {
        Some((_, component)) => component.is_chat(),
        None => dialog_chat && *pane == crate::dialog::work::PANE,
    });
}

/// What one pane's chat rows want read.
#[derive(Default)]
struct PaneWants {
    /// The chat the pane shows.
    chat: String,
    /// The rows Rune last reported in sight in this pane.
    seen: std::ops::Range<usize>,
    /// By row key, the stored pictures and videos the row showed when it
    /// was last built, with the chat each is read from.
    rows: HashMap<String, Vec<(Key, media::Name)>>,
    say: HashMap<String, SayWant>,
    /// By row key, every stored picture the `say` in the row shows, whether
    /// or not it is held: those on screen are never let go.
    said: HashMap<String, Vec<String>>,
    /// The pictures drawn here before their size was known
    /// ([`Files::say_size`]).
    unsized_pictures: HashSet<String>,
    /// The person's stored pictures drawn here as squares
    /// ([`Files::square_drawn`]).
    squares: HashSet<String>,
}

impl PaneWants {
    fn of(chat: &str) -> Self {
        Self {
            chat: chat.to_owned(),
            ..Self::default()
        }
    }

    /// What pane `pane` wants while it shows `chat`: afresh when it showed
    /// another chat.
    fn showing<'a>(wanted: &'a mut HashMap<u64, Self>, pane: u64, chat: &str) -> &'a mut Self {
        let wants = wanted.entry(pane).or_insert_with(|| Self::of(chat));
        if wants.chat != chat {
            *wants = Self::of(chat);
        }
        wants
    }
}

struct SayWant {
    pictures: Vec<String>,
    fresh: bool,
}

/// A new row starts reading as soon as it is built near the viewport, just
/// like a chat row showing a file part's picture.
/// If the read couldn't start then, or failed, the row must still be in sight
/// when a connection or a read slot becomes available, or the pause after the
/// failure ends.
pub(crate) fn say_due(s: &App, which: impl Which, now: Instant) -> Vec<String> {
    let files = Shown::peek(&s.chat_files);
    let held = &files.by_artifact;
    let mut due = Vec::new();
    let mut asked = HashSet::new();
    for (&pane, wants) in files.wanted.borrow_mut().iter_mut() {
        if wants.say.is_empty() {
            continue;
        }
        let chat = s.chat_reader(which, pane, &wants.chat);
        let seen = &wants.seen;
        wants.say.retain(|row, want| {
            want.pictures.retain(|id| held.chat_needs(id));
            let fresh = std::mem::take(&mut want.fresh);
            if fresh
                || chat
                    .and_then(|chat| chat.row_index(row))
                    .is_some_and(|at| seen.contains(&at))
            {
                for id in &want.pictures {
                    if held.chat_may_read(id, now) && asked.insert(id.clone()) {
                        due.push(id.clone());
                    }
                }
            }
            !want.pictures.is_empty()
        });
    }
    due
}

/// How long until the first picture on screen that couldn't be read is asked
/// for again, for the window's wake.
pub(crate) fn say_again_in(s: &App, now: Instant) -> Option<Duration> {
    let store = &Shown::peek(&s.chat_files).by_artifact;
    if !store.pauses() {
        return None;
    }
    let shown = say_on_screen(s);
    let ends = shown.iter().filter_map(|id| store.chat_pause_ends(id));
    Some(ends.min()?.saturating_duration_since(now))
}

/// The stored pictures the `say` messages on screen in any window show.
pub(crate) fn say_on_screen(s: &App) -> HashSet<String> {
    let wanted = Shown::peek(&s.chat_files).wanted.borrow();
    let mut shown = HashSet::new();
    for (&pane, wants) in wanted.iter().filter(|(_, wants)| !wants.said.is_empty()) {
        let chats: Vec<_> = s
            .windows
            .ids()
            .into_iter()
            .filter_map(|window| s.chat_reader(window, pane, &wants.chat))
            .collect();
        for (row, ids) in &wants.said {
            if chats.iter().any(|chat| {
                chat.row_index(row)
                    .is_some_and(|at| wants.seen.contains(&at))
            }) {
                shown.extend(ids.iter().cloned());
            }
        }
    }
    shown
}

/// The stored pictures and videos row `one` shows whose thumbnails are not
/// held, with the chat each is read from: the person's files, and the videos
/// a `say` sends. `agent` is the Alfonso whose chat it is.
pub(crate) fn row_pictures(
    s: &App,
    agent: Option<&str>,
    one: &super::rows::Row,
) -> Vec<(Key, media::Name)> {
    use super::items::{FilePicture, Item};
    let super::rows::What::Item(item) = &one.what else {
        return Vec::new();
    };
    if let Item::Media { items, .. } = &**item {
        return items
            .iter()
            .filter_map(|item| {
                let name =
                    alfonso_core::panes::say_media::video(&item.media, item.message.as_deref()?)?;
                if s.chat_files.stored.contains_key(name.held_as()) {
                    return None;
                }
                let session = item
                    .stored_chat
                    .clone()
                    .or_else(|| agent.and_then(|agent| s.data.chat_of(agent)))?;
                Some((session, name))
            })
            .collect();
    }
    let Item::User(user) = &**item else {
        return Vec::new();
    };
    user.files
        .iter()
        .filter_map(|file| {
            let Some(FilePicture::Stored(digest) | FilePicture::StoredVideo(digest, _)) =
                &file.picture
            else {
                return None;
            };
            let cache = Shown::peek(&s.chat_files);
            if (matches!(&file.picture, Some(FilePicture::Stored(_)))
                && cache.local_picture(digest).is_some())
                || s.chat_files.stored.contains_key(digest)
            {
                return None;
            }
            let session = file
                .stored_chat
                .clone()
                .or_else(|| agent.and_then(|agent| s.data.chat_of(agent)))?;
            Some((session, media::Name::Digest(digest.clone())))
        })
        .collect()
}

/// The thumbnails to read now for the pictures the chats on screen show, and
/// how long until a failed read may be asked for again, at `now`.
///
/// A picture never asked for is read as soon as a row that shows it was
/// built, which Rune does a little before the row scrolls into sight. A read
/// that failed is asked for again only once its wait has passed and while
/// its row is in sight in the pane, as Rune last reported, in any window: a
/// pane Rune keeps is not built again, so its rows' build cannot ask. A
/// want goes once its thumbnail is held or refused for good.
pub(crate) fn thumbs_due(s: &App, now: Instant) -> (Vec<(Key, media::Name)>, Option<Duration>) {
    let cache = Shown::peek(&s.chat_files);
    let mut wanted = cache.wanted.borrow_mut();
    let mut due = Vec::new();
    let mut asked = HashSet::new();
    let mut wait: Option<Duration> = None;
    let windows = s.windows.ids();
    for (&pane, wants) in wanted.iter_mut() {
        let readers: Vec<_> = windows
            .iter()
            .filter_map(|window| s.chat_reader(*window, pane, &wants.chat))
            .collect();
        let seen = &wants.seen;
        wants.rows.retain(|row, pictures| {
            pictures.retain(|(session, name)| {
                let digest = name.held_as();
                if cache.held(digest).is_some() {
                    return false;
                }
                let in_sight = || {
                    readers
                        .iter()
                        .any(|chat| chat.row_index(row).is_some_and(|at| seen.contains(&at)))
                };
                match s.data.chat_thumbs.get(digest) {
                    Some(media::Held::Ready(_) | media::Held::Refused(_)) => return false,
                    Some(media::Held::Reading) => {}
                    None => {
                        let evicted = cache
                            .local_changes
                            .borrow()
                            .get(digest)
                            .is_some_and(|change| change.evicted);
                        if (!evicted || in_sight()) && asked.insert(digest.to_owned()) {
                            due.push((session.clone(), name.clone()));
                        }
                    }
                    Some(media::Held::Failed(until, _)) if in_sight() => {
                        if now >= *until {
                            if asked.insert(digest.to_owned()) {
                                due.push((session.clone(), name.clone()));
                            }
                        } else {
                            let left = *until - now;
                            wait = Some(wait.map_or(left, |wait| wait.min(left)));
                        }
                    }
                    Some(media::Held::Failed(..)) => {}
                }
                true
            });
            !pictures.is_empty()
        });
    }
    (due, wait)
}

/// Pictures are shared by reference through staging and the outbox.
pub fn picture_key(file: &Staged) -> usize {
    Arc::as_ptr(&file.bytes) as *const u8 as usize
}

/// What the host can take and whether the Alfonso can read paths here.
pub fn target<'a>(data: &'a Data, agent: &str) -> Target<'a> {
    Target {
        writes_chat: !data.says_no_link(agent),
        accepts: data.chat_of(agent).and_then(|key| data.chat_accepts(&key)),
        elsewhere: chat_files::elsewhere(data.place_of(agent), &data.machines()),
    }
}

pub fn pick(s: &mut App, agent: &str, tx: &mut Tx) {
    if !target(&s.data, agent).takes_files() {
        return;
    }
    let agent = agent.to_string();
    if !s.windows.get(tx.window_key()).gate.looks_only()
        && let Some(chat) = s.composer_mut(&agent)
        && chat.files.note.as_deref() == Some(PICK_UNAVAILABLE)
    {
        chat.files_mut().note = None;
    }
    pick_files(s, tx, "Attach", move |s, answer, _| match answer {
        Ok(Some(paths)) => add_paths(s, &agent, paths, Paste::Files),
        Ok(None) => {}
        Err(_) => {
            if let Some(chat) = s.composer_mut(&agent) {
                chat.files_mut().note = Some(PICK_UNAVAILABLE.into());
            }
        }
    });
}

pub(crate) const PICK_UNAVAILABLE: &str =
    "The file picker isn’t available. You can drop or paste a file instead.";

pub(crate) fn pick_files(
    s: &App,
    tx: &mut Tx,
    title: &'static str,
    done: impl FnOnce(&mut App, Result<Option<Vec<PathBuf>>, String>, &mut Tx) + 'static,
) {
    if s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let options = FileDialogOptions {
        title: title.into(),
        ..Default::default()
    };
    tx.open_files(options, move |s: &mut App, answer, tx| {
        let answer = answer.map_err(|error| error.to_string());
        if let Err(error) = &answer {
            alfonso_core::log_line!("{title}: {error}");
        }
        done(s, answer, tx);
    });
}

/// A focused editor takes paths at its selection; otherwise append without
/// disturbing whichever control has focus.
pub(crate) fn insert_paths(
    edit: &mut TextEdit,
    focused: bool,
    words: impl FnOnce(&str, &str) -> String,
) {
    if !focused {
        let end = edit.text.len();
        edit.set_selection(end, end);
    }
    // The selection will be replaced; only the text on either side of
    // it determines the spaces around the paths.
    let start = edit.anchor.min(edit.focus);
    let end = edit.anchor.max(edit.focus);
    let words = words(&edit.text[..start], &edit.text[end..]);
    edit.undo_group(|edit| edit.insert(&words));
}

pub(crate) fn clipboard(content: &ClipboardContent) -> Clipboard {
    Clipboard {
        files: !content.files().is_empty(),
        picture: content.image().is_some(),
        text: !content.text().is_empty(),
    }
}

pub(crate) fn pasted_picture(content: &ClipboardContent) -> (String, Vec<u8>) {
    let image = content.image().expect("the clipboard has a picture");
    (chat_files::pasted_name("png"), image.png().to_vec())
}

pub fn paste(s: &mut App, agent: &str, content: &ClipboardContent) -> bool {
    match chat_files::paste(target(&s.data, agent), clipboard(content)) {
        Paste::Files => add_paths(s, agent, content.files().to_vec(), Paste::Files),
        Paste::Paths => add_paths(s, agent, content.files().to_vec(), Paste::Paths),
        Paste::Picture => {
            let (name, bytes) = pasted_picture(content);
            prepare(s, &agent.into(), vec![(name, bytes, None)]);
        }
        Paste::Field => return false,
    }
    true
}

pub(crate) fn prepare_ask_photos(
    s: &App,
    ask: &str,
    field: &'static str,
    batch: u64,
    prepare: impl FnOnce() -> Vec<Result<Staged, String>> + Send + 'static,
) {
    s.chat_files.work(ask, move || {
        Ready::AskPhotos(
            field,
            batch,
            prepare()
                .into_iter()
                .map(|file| WithPicture::new((file, None)))
                .collect(),
        )
    });
}

pub fn drop(s: &mut App, agent: &str, paths: &[PathBuf]) {
    add_paths(s, agent, paths.to_vec(), target(&s.data, agent).paths());
}

fn add_paths(s: &mut App, agent: &str, paths: Vec<PathBuf>, how: Paste) {
    match how {
        Paste::Files => read(s, &agent.into(), paths),
        Paste::Paths => s.chat_files.work(agent, move || {
            Ready::Paths(paths.into_iter().filter(|path| path.is_file()).collect())
        }),
        _ => {}
    }
}

/// Adds the files at `paths` to the box `of`. Each has its place there at once,
/// and is read away from the window's thread.
fn read(s: &mut App, of: &Owner, paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    let bounds = of.bounds(s);
    let Some(files) = of.files(s) else {
        return;
    };
    let files: Vec<_> = files.begin_reading(&paths).into_iter().zip(paths).collect();
    for share in files.chunks(files.len().div_ceil(READERS)) {
        let share = share.to_vec();
        s.chat_files.work(of.clone(), move || {
            let read = |(place, path)| (place, chat_files::read_path(path, bounds));
            Ready::Read(share.into_iter().map(read).collect())
        });
    }
}

/// Adds the files at `paths` to window `which`'s box over the quick session
/// `chat`.
pub(crate) fn add_quick(s: &mut App, which: impl Which, chat: &QuickChatKey, paths: &[PathBuf]) {
    let of = Owner::quick(s, which, chat);
    read(s, &of, paths.to_vec());
    refresh_quick(s, &of);
}

/// Takes on the files of the box `of` that were added together, once all of
/// them are read.
fn take_read(s: &mut App, of: &Owner) {
    while let Some(read) = of.files(s).and_then(ChatFiles::take_read) {
        // What the chat is may be borrowed only while the box isn't.
        let mut own = of.files(s).map(std::mem::take).unwrap_or_default();
        let (files, refused) = own.read_files(read, of.target(s));
        if let Some(files) = of.files(s) {
            *files = own;
        }
        prepare(s, of, files);
        if let Some(refused) = refused
            && let Some(files) = of.files(s)
        {
            files.note = Some(refused);
        }
    }
}

fn prepare(s: &mut App, of: &Owner, files: Vec<Added>) {
    let bounds = of.bounds(s);
    let Some(mut own) = of.files(s).map(std::mem::take) else {
        return;
    };
    let files = own.by_type(files, of.target(s));
    let (files, reserved) = own.reserve(files, bounds);
    if let Some(files) = of.files(s) {
        *files = own;
    }
    if !files.is_empty() {
        s.chat_files.work(of.clone(), move || {
            Ready::Prepared(reserved, prepared(files, bounds))
        });
    }
}

/// Stages the box's own words as a text file. It is already in memory and
/// needs no image work. The caller clears the box only if it joined the tray.
pub(super) fn stage_message_text(
    s: &mut App,
    which: impl Which,
    chat: ChatRef,
    text: String,
) -> bool {
    let of = Owner::of(s, which, chat);
    let bounds = of.bounds(s);
    let model = match &of {
        Owner::Id(agent) => attachment_model(s, agent),
        Owner::Quick(..) => None,
    };
    let budget = bounds
        .document_bytes_per_request
        .map(|limit| (limit, model.as_deref().unwrap_or("this model")));
    let Some(mut own) = of.files(s).map(std::mem::take) else {
        return false;
    };
    let added = own.by_type(
        vec![("message.txt".into(), text.into_bytes(), None)],
        of.target(s),
    );
    let (added, reserved) = own.reserve(added, bounds);
    let joined = own.finish(
        reserved,
        added
            .into_iter()
            .map(|file| chat_files::prepare(file, bounds)),
        of.target(s),
        budget,
    );
    let staged = !joined.is_empty();
    own.staged.extend(joined);
    if let Some(files) = of.files(s) {
        *files = own;
    }
    if staged {
        of.changed(s);
    }
    refresh_quick(s, &of);
    staged
}

fn prepared(files: Vec<Added>, bounds: Bounds) -> Vec<WithPicture> {
    files
        .into_iter()
        .map(|file| WithPicture::new(chat_files::prepare(file, bounds)))
        .collect()
}

/// Takes completed reads and preparations, named for the draft that asked.
pub fn poll(s: &mut App, tx: &Tx) -> bool {
    // Each queue and the pruning below is looked at through a shared borrow
    // first: a mutable borrow of the files' cell builds again every chat
    // pane that draws a picture, even when nothing was taken.
    let seeds = if s.chat_files.scene_pictures.is_empty() {
        Vec::new()
    } else {
        std::mem::take(&mut s.chat_files.scene_pictures)
    };
    let mut changed = !seeds.is_empty();
    for (at, digest, bytes, png) in seeds {
        if let Some(display) = Display::new(png, &s.creatures) {
            s.chat_files.install(at, digest, bytes, display);
        }
    }
    if s.chat_files.scene_store.is_some()
        && let Some((agent, key, sent, message)) = s.chat_files.scene_store.take()
    {
        s.chat_files.keep_send(&sent, Some(&message));
        scene_message(s, &agent, key, message);
        changed = true;
    }
    if !s.chat_files.scene_thumbs.is_empty() {
        for (digest, png) in std::mem::take(&mut s.chat_files.scene_thumbs) {
            if let Some(image) = s.creatures.picture(png.into()) {
                s.chat_files.stored.insert(digest, image);
                changed = true;
            }
        }
    }
    let mut quick_changed = false;
    while let Ok((of, ready)) = s.chat_files.results.try_recv() {
        if let Ready::ReaderPicture(digest, original, png) = ready {
            if let Some(display) = png.and_then(|png| Display::new(png, &s.creatures)) {
                let files = Shown::quiet(&mut s.chat_files);
                let at = original.as_ptr() as *const u8 as usize;
                if let Some(whole) = original.upgrade() {
                    files.keep_original(digest.clone(), whole);
                }
                files.install(at, digest.clone(), original, display.clone());
                files.retain_display(digest, display);
                changed = true;
            }
            continue;
        }
        if let Ready::Kept(files) = ready {
            for file in files {
                // The file is in its box already; only its picture was missing.
                let _ = file.install(&mut s.chat_files, &s.creatures);
            }
            changed = true;
            continue;
        }
        if let Ready::AskPhotos(field, batch, photos) = ready {
            let photos = photos
                .into_iter()
                .map(|photo| photo.install(&mut s.chat_files, &s.creatures).0)
                .collect();
            if let Owner::Id(ask) = &of {
                changed |= crate::panes::ask_dialog::photos_ready(s, ask, field, batch, photos);
            }
            continue;
        }
        let is_there = match &of {
            Owner::Id(agent) => s.composer(agent).is_some(),
            Owner::Quick(..) => of.files(s).is_some(),
        };
        if !is_there {
            continue;
        }
        changed = true;
        quick_changed |= matches!(of, Owner::Quick(..));
        match ready {
            Ready::Paths(paths) => {
                if let Owner::Id(agent) = &of
                    && let Some(chat) = App::composer_entry(&mut s.chat_composers, agent)
                {
                    let target = target(&s.data, agent);
                    chat.files_mut().paths_as_text(paths, target);
                }
            }
            Ready::Read(read) => {
                if let Some(files) = of.files(s) {
                    for (place, file) in read {
                        files.file_read(place, file);
                    }
                }
                take_read(s, &of);
            }
            Ready::Prepared(reserved, batch) => {
                let bounds = of.bounds(s);
                let model = match &of {
                    Owner::Id(agent) if bounds.document_bytes_per_request.is_some() => {
                        attachment_model(s, agent)
                    }
                    _ => None,
                };
                let budget = bounds
                    .document_bytes_per_request
                    .map(|limit| (limit, model.as_deref().unwrap_or("this model")));
                let prepared = batch
                    .into_iter()
                    .map(|file| file.install(&mut s.chat_files, &s.creatures))
                    .collect::<Vec<_>>();
                let mut own = of.files(s).map(std::mem::take).unwrap_or_default();
                let joined = own.finish(reserved, prepared, of.target(s), budget);
                let joins = !joined.is_empty();
                own.staged.extend(joined);
                if let Some(files) = of.files(s) {
                    *files = own;
                }
                if joins {
                    of.changed(s);
                }
            }
            Ready::Restored { place, index, file } => {
                if !history_files(s, &of)
                    .is_some_and(|files| files.waiting().any(|(id, _)| id == place))
                {
                    continue;
                }
                let prepared = file.install(&mut s.chat_files, &s.creatures).0;
                change_files(s, &of, |files, rules| {
                    files.finish_restore(place, index, prepared, rules)
                });
                of.changed(s);
            }
            Ready::AskPhotos(..) | Ready::ReaderPicture(..) | Ready::Kept(..) => unreachable!(),
        }
        let Owner::Id(agent) = of else {
            continue;
        };
        if s.composer(&agent)
            .is_some_and(|chat| chat.files.has_paths())
        {
            let root = &s.view_of(tx.window_key()).root;
            let field_focused = root
                .groups()
                .iter()
                .filter(|(_, shown)| *shown == agent)
                .flat_map(|(group, _)| root.group_panes(*group))
                .any(|(pane, part)| {
                    part.is_chat()
                        && tx.focus_within(
                            &crate::composer_mentions::BoxAt::Chat {
                                pane,
                                agent: agent.clone(),
                            }
                            .key(),
                        )
                });
            // The paths go into the message box of the window whose poll
            // took them, at its caret when its field has the keyboard, and
            // from there to the shared draft and every other window.
            let which = tx.window_key();
            let Some(chat) = App::composer_entry(&mut s.chat_composers, &agent) else {
                continue;
            };
            let own = s.windows.get_mut(which).boxes.chat_mut(
                &agent,
                &chat.draft,
                crate::shown::ShownBy::peek(&s.model),
            );
            insert_paths(
                &mut own.editor.draft.after,
                field_focused,
                |before, after| chat.files_mut().take_paths(before, after),
            );
            s.keep_chat_draft(which, &agent);
        }
    }
    if quick_changed {
        crate::source::quick_sessions::look::refresh(s);
    }
    if s.chat_files.has_released() {
        Shown::quiet(&mut s.chat_files).prune();
    }
    changed
}

pub(crate) fn attachment_model(s: &App, agent: &str) -> Option<String> {
    super::pane::named_model(s, s.agent(agent)?).map(|(model, _)| model.words)
}

/// Takes the file at `index` out of the box over `chat`: the one shared by
/// every window for an Alfonso's chat, the window `which`'s own for a quick
/// session's. The files that aren't ready count on after those that are.
pub(super) fn unstage(s: &mut App, pane: u64, chat: ChatRef, index: usize, tx: &mut Tx) {
    take_out_of(s, pane, chat, tx, |files| files.take_item(index));
}

fn take_out_of(
    s: &mut App,
    pane: u64,
    chat: ChatRef,
    tx: &mut Tx,
    take: impl FnOnce(&mut ChatFiles) -> Option<Item>,
) {
    let of = Owner::of(s, tx.window_key(), chat);
    let Some(item) = of.files(s).and_then(take) else {
        return;
    };
    let Some(words) = super::composer::file_removed(s, pane, chat, tx) else {
        return;
    };
    let restarted = matches!(item, Item::Waiting { .. });
    if let Some(files) = of.files(s) {
        files.removals.record(words, item);
    }
    file_changed(s, &of, restarted);
}

pub(super) fn history<'a>(
    s: &'a App,
    which: impl Which,
    chat: ChatRef,
) -> Option<&'a chat_files::removals::History> {
    Some(&history_files(s, &Owner::of(s, which, chat))?.removals)
}

fn history_files<'a>(s: &'a App, of: &Owner) -> Option<&'a ChatFiles> {
    match of {
        Owner::Id(agent) => Some(&s.composer(agent)?.files),
        Owner::Quick(window, chat) => {
            Some(&s.data.quick_sessions.chats.draft(*window, chat)?.files)
        }
    }
}

pub(super) fn history_mut<'a>(
    s: &'a mut App,
    which: impl Which,
    chat: ChatRef,
) -> Option<&'a mut chat_files::removals::History> {
    // Recording a quote is not itself a change to the files.
    match chat {
        ChatRef::Agent(agent) => Some(
            &mut crate::shown::ShownBy::quiet(&mut s.chat_composers)
                .get_mut(agent)?
                .files
                .removals,
        ),
        ChatRef::Quick(key) => {
            let window = s.windows.number(which);
            Some(
                &mut s
                    .data
                    .quick_sessions
                    .chats
                    .draft_mut(window, key)
                    .files
                    .removals,
            )
        }
    }
}

fn change_files<R>(
    s: &mut App,
    of: &Owner,
    change: impl FnOnce(&mut ChatFiles, &chat_files::Restore<'_>) -> R,
) -> Option<R> {
    let mut files = of.files(s).map(std::mem::take)?;
    let bounds = of.bounds(s);
    let mut target = of.target(s);
    if let Owner::Quick(_, chat) = of {
        target.accepts = Some(s.data.chat_accepts(&chat.listed()).unwrap_or_default());
    }
    let model = match of {
        Owner::Id(agent) if bounds.document_bytes_per_request.is_some() => {
            attachment_model(s, agent)
        }
        _ => None,
    };
    let rules = chat_files::Restore {
        target,
        bounds,
        model: model.as_deref().unwrap_or("this model"),
        quick: matches!(of, Owner::Quick(..)),
    };
    let changed = change(&mut files, &rules);
    *of.files(s)? = files;
    Some(changed)
}

pub(super) fn file_history(
    s: &mut App,
    chat: ChatRef,
    step: Step,
    item: Item,
    tx: &mut Tx,
) -> Option<Item> {
    let of = Owner::of(s, tx.window_key(), chat);
    if step == Step::Redo {
        let item = of.files(s)?.take_again(&item)?;
        file_changed(s, &of, matches!(item, Item::Waiting { .. }));
        return Some(item);
    }
    let restored = match item {
        Item::File { index, file } => {
            let inserted = change_files(s, &of, |files, rules| {
                files.restore_file(index, file.clone(), rules)
            });
            refresh_quick(s, &of);
            inserted.filter(|put| *put)?;
            announce_file(tx, &file.name);
            Item::File { index, file }
        }
        Item::Lost { index, file } => {
            let files = of.files(s)?;
            files.lost.insert(index.min(files.lost.len()), file.clone());
            announce_file(tx, file.name());
            Item::Lost { index, file }
        }
        Item::Waiting { index, source } => {
            let place = change_files(s, &of, |files, rules| {
                files.restore_pending_file(index, source.clone(), rules)
            });
            refresh_quick(s, &of);
            let place = place.flatten()?;
            let name = source.name();
            let work = source.clone();
            let bounds = of.bounds(s);
            announce_file(tx, &name);
            s.chat_files.work(of.clone(), move || {
                use chat_files::removals::Source;
                let file = match work {
                    Source::Path(path) => chat_files::read_path(path, bounds)
                        .unwrap_or_else(|| Err((format!("{name} could not be read."), None)))
                        .map_err(|(reason, path)| (Err(reason), path)),
                    Source::Paste { name, bytes } => Ok((name, bytes.to_vec(), None)),
                };
                let prepared = match file {
                    Ok(file) => chat_files::prepare(file, bounds),
                    Err(refused) => refused,
                };
                Ready::Restored {
                    place,
                    index,
                    file: WithPicture::new(prepared),
                }
            });
            Item::Restoring { place, source }
        }
        _ => return None,
    };
    file_changed(s, &of, false);
    Some(restored)
}

pub(crate) fn announce_file(tx: &mut Tx, name: &str) {
    tx.announce(
        format!("{name} is back in your message"),
        rune::LiveRegion::Polite,
    );
}

/// Has the windows draw what changed in a quick session's box. A Fonso's box
/// needs none: what draws it follows its files itself.
fn refresh_quick(s: &mut App, of: &Owner) {
    if matches!(of, Owner::Quick(..)) {
        crate::source::quick_sessions::look::refresh(s);
    }
}

fn file_changed(s: &mut App, of: &Owner, waiting_removed: bool) {
    if waiting_removed {
        // Those that were added with it may have waited for it alone. The next
        // poll takes them on, as it does when a read ends.
        let taken_out = (of.clone(), Ready::Read(Vec::new()));
        let _ = s.chat_files.send.send(taken_out);
        s.wake_for_poll();
    }
    of.changed(s);
    refresh_quick(s, of);
    Shown::quiet(&mut s.chat_files).prune();
}

/// The file at `index` in the box over `chat` in the window `which`.
fn staged_at<'a>(s: &'a App, which: impl Which, chat: ChatRef, index: usize) -> Option<&'a Staged> {
    match chat {
        ChatRef::Agent(agent) => s.composer(agent)?.files.staged.get(index),
        ChatRef::Quick(chat) => s
            .data
            .quick_sessions
            .chats
            .draft(s.windows.number(which), chat)?
            .files
            .staged
            .get(index),
    }
}

/// Pastes the clipboard's files or picture into the window `which`'s box
/// over the quick session `chat`, where the session takes files. A quick
/// session has no project folder, so no path is ever pasted in their place.
/// False leaves the clipboard to the field.
pub(super) fn paste_quick(
    s: &mut App,
    which: impl Which,
    chat: &QuickChatKey,
    content: &ClipboardContent,
) -> bool {
    if !quick::files::offered(s, which, chat) {
        return false;
    }
    let holds = clipboard(content);
    if holds.files {
        add_quick(s, which, chat, content.files());
        true
    } else if holds.picture && !holds.text {
        let (name, bytes) = pasted_picture(content);
        let of = Owner::quick(s, which, chat);
        prepare(s, &of, vec![(name, bytes, None)]);
        refresh_quick(s, &of);
        true
    } else {
        false
    }
}

use crate::{
    icons,
    palette::Palette,
    ui::{MEDIUM, REGULAR, icon, pressable},
};
use rune::{Color, Cursor, El, SurfaceFit, TextStyle, col, el, row, text};

pub(super) fn words(value: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight).lh(size * crate::panes::LINE_HEIGHT))
        .color(color)
}

const TILE: f32 = 52.;
const MEDIA_RADIUS: f32 = 10.;
const MEDIA_EDGE: f32 = 1.;

/// Keep the frame outside the picture's rounded clip, so the clip cannot
/// cut the border at the corners.
pub(super) fn media_frame(frame: El, fill: Color, rim: Color) -> El {
    frame
        .radius(MEDIA_RADIUS)
        .fill(fill)
        .border(MEDIA_EDGE, rim)
        .border_layout()
}

pub(super) fn media_pixels() -> El {
    el().w_full()
        .h_full()
        .clip_rounded(MEDIA_RADIUS - MEDIA_EDGE)
}

/// The chat and ask trays crop the same display copy into a square.
pub(crate) fn photo_tile(s: &App, file: &Staged, size: f32) -> El {
    let p = &s.palette;
    let frame = el()
        .size(size, size)
        .radius(8.)
        .fill(p.sheet_2)
        .border(1., p.rule)
        .border_layout()
        .role("img")
        .label(file.name.clone());
    match s.chat_files.picture(picture_key(file)) {
        Some(image) => picture_or_cannot(s, frame, image, false),
        None => frame,
    }
}

/// `frame` filled with `image`, or, once it has failed to decode, with the
/// mark that says it can't be shown ([`crate::pictures::cannot_show`]).
fn picture_or_cannot(s: &App, frame: El, image: &Image, inside_frame: bool) -> El {
    match crate::pictures::cannot_show(
        &s.picture_decodes,
        image,
        None,
        "a chat picture",
        false,
        &s.palette,
    ) {
        Some(cannot) => frame.child(cannot),
        None if s.picture_decodes.ready(image) && inside_frame => {
            frame.child(media_pixels().pixels_fit(image.pixels(), SurfaceFit::Fill))
        }
        None if s.picture_decodes.ready(image) => {
            frame.pixels_fit(image.pixels(), SurfaceFit::Fill)
        }
        None => frame,
    }
}

pub(super) fn open_staged(s: &mut App, file: &Staged, tx: Option<&mut Tx>) {
    crate::panes::document::open(
        s,
        Document::Held {
            known: None,
            name: file.name.clone(),
            mime: file.mime.clone(),
            bytes: file.bytes.clone(),
        },
        tx,
    );
}

/// The quiet square that holds a file's place in a tray while the file is
/// being prepared, at the size its tile will have once it is ready, so the
/// tray keeps its height when the file arrives. The chat's message box and
/// the ask dialog's photo trays both draw it.
pub(crate) fn preparing_tile(p: &crate::palette::Palette, size: f32) -> El {
    row()
        .size(size, size)
        .center()
        .radius(RADIUS_CARD)
        .fill(p.sheet_2)
        .child(words("…", 11., REGULAR, p.ink_3))
}

/// The control on the corner of a file's square that takes the file `name` out.
pub(crate) fn take_out(
    p: &crate::palette::Palette,
    key: String,
    name: &str,
    act: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    pressable(
        row()
            .key(key)
            .role("button")
            .label(chat_files::remove_label(name))
            .focusable(true)
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .pin(None, Some(-6.), Some(-6.), None)
            .size(18., 18.)
            .radius(9.)
            .center()
            .fill(p.sheet)
            .border(1., p.rule_2)
            .border_layout()
            .child(icon(&icons::X, 10., p.ink_2)),
        act,
    )
}

/// A file with no picture: its name over `line`.
pub(crate) fn named_tile(p: &Palette, name: &str, line: String, ink: Color) -> El {
    row()
        .h(TILE)
        .gap(S8)
        .px(S10)
        .center_y()
        .radius(8.)
        .fill(p.sheet_2)
        .border(1., p.rule)
        .border_layout()
        .child(icon(&icons::FILE_TEXT, 18., p.ink_3))
        .child(
            col()
                .min_w(0.)
                .shrink()
                .max_w(190.)
                .child(
                    words(name.to_owned(), 12.5, MEDIUM, p.ink)
                        .truncate_middle()
                        .shrink(),
                )
                .child(words(line, 11.5, REGULAR, ink)),
        )
}

/// The files `staged` in the box over `chat`, those `lost` since the app last
/// ran, and those `waiting` that aren't ready yet, each by its place and its
/// name.
pub(super) fn tray<'a>(
    s: &App,
    pane: u64,
    chat: ChatRef,
    staged: &[Staged],
    lost: &[SavedFile],
    waiting: impl Iterator<Item = (u64, &'a str)>,
) -> Option<El> {
    let mut waiting = waiting.peekable();
    if staged.is_empty() && lost.is_empty() && waiting.peek().is_none() {
        return None;
    }
    let p = &s.palette;
    let staged = staged.iter().enumerate().map(|(index, file)| {
        let body = if chat_files::is_picture(&file.mime) {
            // Drawing the control must not keep a removed draft's bytes or
            // cached thumbnail alive. Look up the same file when it is pressed.
            let photo = Arc::downgrade(&file.bytes);
            let owner = chat.owned();
            pressable(
                photo_tile(s, file, TILE)
                    .key(format!("open-staged-{index}"))
                    .role("button")
                    .label(chat_files::show_label(&file.name))
                    .focusable(true)
                    .cursor(Cursor::Pointer),
                move |s, tx| {
                    if let Some(file) = staged_at(s, tx.window_key(), owner.as_ref(), index)
                        .filter(|file| Weak::ptr_eq(&photo, &Arc::downgrade(&file.bytes)))
                        .cloned()
                    {
                        open_staged(s, &file, Some(tx));
                    }
                },
            )
        } else {
            named_tile(p, &file.name, chat_files::size_label(file), p.ink_3)
        };
        let owner = chat.owned();
        row()
            .key(format!("staged-{index}"))
            .min_w(0.)
            .shrink()
            .child(body.min_w(0.).shrink())
            .child(take_out(
                p,
                format!("unstage-{index}"),
                &file.name,
                move |s, tx| unstage(s, pane, owner.as_ref(), index, tx),
            ))
    });
    let lost = lost.iter().enumerate().map(|(index, file)| {
        let owner = chat.owned();
        let gone = alfonso_core::wire::files::Failure::Missing.words();
        let act = move |s: &mut App, tx: &mut Tx| {
            take_out_of(s, pane, owner.as_ref(), tx, |files| {
                files.take_item(files.staged.len() + index)
            });
        };
        row()
            .key(format!("lost-{index}"))
            .min_w(0.)
            .shrink()
            .child(
                named_tile(p, file.name(), gone, p.danger)
                    .min_w(0.)
                    .shrink(),
            )
            .child(take_out(p, format!("drop-lost-{index}"), file.name(), act))
    });
    let waiting = waiting.map(|(place, name)| {
        let owner = chat.owned();
        let act = move |s: &mut App, tx: &mut Tx| {
            take_out_of(s, pane, owner.as_ref(), tx, |files| {
                files.take_waiting(place)
            });
        };
        row()
            .key(format!("waiting-{place}"))
            .child(preparing_tile(p, TILE))
            .child(take_out(p, format!("give-up-{place}"), name, act))
    });
    Some(
        row()
            .key("chat-file-tray")
            .w_full()
            .min_w(0.)
            .flex_wrap()
            .gap(S10)
            .pl(14.)
            .pr(20.)
            .pt(S12)
            .children(staged)
            .children(lost)
            .children(waiting),
    )
}

/// Draws carried files above the person's message. Stored files open in the reader.
pub(super) fn message_files(
    a: &super::draw::Around,
    message: &str,
    files: &[super::items::MessageFile],
    width: f32,
) -> Option<El> {
    use super::items::FilePicture;
    if files.is_empty() {
        return None;
    }
    let s = a.s;
    let agent = a.agent.map(|agent| agent.id.as_str());
    let p = &s.palette;
    Some(
        row()
            .key("message-files")
            .max_w(width)
            .min_w(0.)
            .flex_wrap()
            .justify_end()
            .gap(S6)
            .children(files.iter().enumerate().map(|(index, file)| {
                let key = format!("message-file-{index}");
                let opens = message_document(file);
                let openable = |chip: El, label: Option<String>| {
                    if let Some(doc) = opens.clone() {
                        a.ring(chip, super::ring::file_id(message, index))
                            .role("button")
                            .label(label.unwrap_or_else(|| chat_files::chip_open_label(&file.name)))
                            .focusable(true)
                            .keyboard_focus_only()
                            .cursor(rune::Cursor::Pointer)
                            .hover(p.sheet_3)
                            .hover_border(p.ink_4)
                            .on_press(move |s: &mut App, tx: &mut Tx| {
                                crate::panes::document::open(s, doc.clone(), Some(tx))
                            })
                    } else {
                        chip
                    }
                };
                if let Some(FilePicture::StoredVideo(digest, page)) = &file.picture
                    && let Some(facts) =
                        chat_files::video_tile(page.as_ref(), s.data.chat_thumbs.get(digest))
                {
                    let length = facts.duration_ms.map(chat_files::video_length);
                    let label = chat_files::video_play_label(&file.name, length.as_deref());
                    return openable(
                        video_tile(
                            p,
                            key,
                            chat_files::video_tile_size(facts, width),
                            s.chat_files
                                .stored
                                .get(digest)
                                .filter(|image| s.picture_decodes.ready(image)),
                            length,
                        ),
                        Some(label),
                    );
                }
                let cache = Shown::peek(&s.chat_files);
                let image = match &file.picture {
                    Some(FilePicture::Held(at)) => s.chat_files.picture(*at),
                    // The row's build says which of these it wants read
                    // (`row_pictures`); the poll reads them.
                    Some(FilePicture::Stored(digest)) => cache
                        .local_picture(digest)
                        .or_else(|| s.chat_files.stored.get(digest)),
                    Some(FilePicture::SentPosition(message, index)) => file
                        .stored_chat
                        .as_ref()
                        .and_then(|(_, session)| {
                            cache
                                .positions
                                .get(&(session.clone(), message.clone(), *index))
                        })
                        .and_then(|digest| cache.local_picture(digest)),
                    Some(FilePicture::StoredVideo(..)) | None => None,
                };
                let waiting = image.is_none()
                    && match &file.picture {
                        Some(FilePicture::Held(_)) => true,
                        Some(FilePicture::Stored(digest)) => {
                            (file.stored_chat.is_some()
                                || agent.is_some_and(|agent| s.data.chat_of(agent).is_some()))
                                && !matches!(
                                    s.data.chat_thumbs.get(digest),
                                    Some(media::Held::Refused(_) | media::Held::Failed(..))
                                )
                        }
                        Some(FilePicture::SentPosition(..) | FilePicture::StoredVideo(..))
                        | None => false,
                    };
                // A picture whose read failed after its square was drawn keeps
                // the square, marked, so the rows around it stay in place.
                let failed = match &file.picture {
                    Some(FilePicture::Stored(digest)) => {
                        let drawn = image.is_some() || waiting;
                        cache.square_drawn(a.pane, a.key, digest, drawn) && !drawn
                    }
                    _ => false,
                };
                if image.is_some() || waiting || failed {
                    let frame = media_frame(
                        el().key(key)
                            .role("img")
                            .label(file.name.clone())
                            .size(SENT_PICTURE_SIDE, SENT_PICTURE_SIDE),
                        p.sheet_2,
                        p.rule,
                    );
                    return openable(
                        match image {
                            Some(image) => picture_or_cannot(s, frame, image, true),
                            None if failed => frame.child(crate::pictures::cannot(
                                alfonso_core::panes::reader::PICTURE_CANT_SHOW,
                                false,
                                p,
                            )),
                            None => frame,
                        },
                        None,
                    );
                }
                let icon_name = if file
                    .mime
                    .as_deref()
                    .is_some_and(|mime| mime.starts_with("image/"))
                {
                    &icons::IMAGE
                } else {
                    &icons::FILE_TEXT
                };
                let label = file.bytes.map_or_else(
                    || file.name.clone(),
                    |size| format!("{} · {}", file.name, alfonso_core::sizes::size(size)),
                );
                openable(
                    row()
                        .key(key)
                        .max_w(width)
                        .min_w(0.)
                        .shrink()
                        .h(28.)
                        .gap(S6)
                        .px(S8)
                        .center_y()
                        .radius(6.)
                        .fill(p.sheet_2)
                        .border(1., p.rule)
                        .border_layout()
                        .child(icon(icon_name, 13., p.ink_3))
                        .child(
                            words(label, 11.5, REGULAR, p.ink_2)
                                .max_w(220.)
                                .min_w(0.)
                                .shrink()
                                .truncate_middle(),
                        ),
                    None,
                )
            })),
    )
}

/// A video's tile: its first frame once read, a play mark and its length.
/// The same tile draws a video the person sends and one a `say` sends.
pub(super) fn video_tile(
    p: &crate::palette::Palette,
    key: String,
    (width, height): (f32, f32),
    image: Option<&Image>,
    length: Option<String>,
) -> El {
    let mut tile = media_frame(el().key(key).size(width, height), p.sheet_2, p.rule);
    if let Some(image) = image {
        tile = tile.child(media_pixels().pixels_fit(image.pixels(), SurfaceFit::Fill));
    }
    let play = width.min(height).min(32.);
    tile = tile.child(
        row().absolute(0., 0.).w_full().h_full().center().child(
            row()
                .key("message-video-play")
                .size(play, play)
                .radius(play / 2.)
                .center()
                .fill(p.media_badge_fill)
                .child(icon(&icons::PLAY, play / 2., p.media_badge_ink)),
        ),
    );
    if let Some(length) = length {
        tile = tile.child(
            row()
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .justify_end()
                .items_end()
                .px(5.)
                .py(5.)
                .child(
                    row()
                        .key("message-video-length")
                        .px(5.)
                        .py(S2)
                        .radius(RADIUS_CARD)
                        .fill(p.media_badge_fill)
                        .child(words(length, 10., REGULAR, p.media_badge_ink)),
                ),
        );
    }
    tile
}

/// A video a `say` sends, as the same tile as a video the person sends
/// ([`video_tile`]), sized for a column `column` wide, with the words a
/// reader hears for it. None draws it as a file
/// ([`alfonso_core::panes::say_media::video_tile`]).
pub(super) fn say_video_tile(
    s: &App,
    media: &alfonso_core::wire::transcript::SayMedia,
    key: String,
    column: f32,
) -> Option<(El, String)> {
    use alfonso_core::panes::say_media::{self, Kind};
    let artifact = say_media::artifact(media)?;
    let facts = say_media::video_tile(media, s.data.chat_thumbs.get(artifact))?;
    let length = facts.duration_ms.map(chat_files::video_length);
    let label = chat_files::video_play_label(Kind::File.name(media), length.as_deref());
    let tile = video_tile(
        &s.palette,
        key,
        chat_files::video_tile_size(facts, column),
        s.chat_files
            .stored
            .get(artifact)
            .filter(|image| s.picture_decodes.ready(image)),
        length,
    );
    Some((tile, label))
}

pub(super) fn message_document(
    file: &super::items::MessageFile,
) -> Option<alfonso_core::history::Document> {
    let shown = alfonso_core::step_log::ShownFile {
        name: file.name.clone(),
        mime: file.mime.clone(),
        bytes: file.bytes,
        sha256: file.sha256.clone(),
        width: file.width,
        height: file.height,
    };
    chat_files::chip_document(&shown, file.stored_chat.as_ref())
}

/// Queues a safe, made-up stored thumbnail for a scene. The normal files poll
/// decodes it once the window's image cache exists.
pub(crate) fn scene_stored_picture(s: &mut App, digest: &str, png: Vec<u8>) {
    s.chat_files.scene_thumbs.push((digest.into(), png));
}

/// Provides a safe, local picture for the built-in chat scenes.
pub fn scene_picture(s: &mut App, file: &Staged) {
    if let Some(png) = thumbnail(file) {
        s.chat_files.scene_pictures.push((
            picture_key(file),
            sha256(&file.bytes),
            Arc::downgrade(&file.bytes),
            png,
        ));
    }
}

/// [`scene_picture`] with `png` as the display copy the tray draws, in
/// place of one made from the file.
#[cfg(test)]
pub(crate) fn scene_picture_drawn_from(s: &mut App, file: &Staged, png: Vec<u8>) {
    s.chat_files.scene_pictures.push((
        picture_key(file),
        sha256(&file.bytes),
        Arc::downgrade(&file.bytes),
        png,
    ));
}

/// Shows a stored message with a document and a small picture, without a daemon.
pub(crate) fn scene_chips(s: &mut App, same_name: bool) -> Key {
    use alfonso_core::wire::transcript::Part;
    let file =
        |name: &str, mime: &str, digest: Option<&str>, size: Option<(u32, u32)>| Part::File {
            name: Some(name.into()),
            mime: Some(mime.into()),
            bytes: None,
            sha256: digest.map(str::to_owned),
            width: size.map(|s| s.0),
            height: size.map(|s| s.1),
            video: None,
        };
    let picture = "b".repeat(64);
    let mut parts = vec![
        Part::Text("The survey and a photo from the north path.".into()),
        file("survey.txt", "text/plain", Some(&"a".repeat(64)), None),
        file(
            if same_name {
                "survey.txt"
            } else {
                "north-path.png"
            },
            "image/png",
            Some(&picture),
            Some((144, 96)),
        ),
    ];
    if same_name {
        parts.push(file("only-a-description.txt", "text/plain", None, None));
    }
    let png = include_bytes!("../panes/document/scene-garden.png");
    s.chat_files.scene_thumbs.push((picture, png.to_vec()));
    scene_file_message(s, parts)
}

/// The scene's sent pictures, with the bytes of the `at`th's display copy
/// replaced by bytes that are no picture, so a test sees how a picture
/// that fails to decode draws.
#[cfg(test)]
pub(crate) fn scene_sent_pictures_one_unreadable(s: &mut App, at: usize) -> Key {
    let key = scene_sent_pictures(s, false);
    s.chat_files.scene_thumbs[at].1 = b"\x89PNG\r\n\x1a\nnot a picture".to_vec();
    key
}

pub(crate) fn scene_sent_pictures(s: &mut App, extra: bool) -> Key {
    use alfonso_core::wire::transcript::Part;
    let mut parts = vec![Part::Text(
        "Three photos from the observatory survey.".into(),
    )];
    let pictures = [
        ("Northern ridge panorama.png", (360, 160), true, true),
        ("Observatory trail.png", (160, 360), true, true),
        ("Survey marker.png", (48, 32), true, true),
        ("Unmeasured picture.png", (80, 160), false, true),
        ("Picture still loading.png", (360, 160), true, false),
    ];
    for (index, (name, (width, height), measured, loaded)) in pictures
        .into_iter()
        .take(if extra { 5 } else { 3 })
        .enumerate()
    {
        let digest = format!("{index:064x}");
        if loaded {
            s.chat_files
                .scene_thumbs
                .push((digest.clone(), super::scenes::map_png(width, height, index)));
        }
        parts.push(Part::File {
            name: Some(name.into()),
            mime: Some("image/png".into()),
            bytes: None,
            sha256: Some(digest),
            width: measured.then_some(width),
            height: measured.then_some(height),
            video: None,
        });
    }
    scene_file_message(s, parts)
}

fn scene_file_message(s: &mut App, parts: Vec<alfonso_core::wire::transcript::Part>) -> Key {
    use alfonso_core::wire::transcript::Role;
    let agent = crate::rail::order(&s.model, None)[0].id.clone();
    let chat = ("broca".into(), "alfonso:survey-record".into());
    let message = Message {
        message_id: "survey".into(),
        ordinal: Some(1),
        role: Role::User,
        reply_method: Default::default(),
        parts,
        host_frames: Vec::new(),
        orders: Vec::new(),
        rich_ui: None,
        created_at_ms: None,
        client_message_id: None,
        marks: Default::default(),
        error: None,
        model_fallback: None,
        runner_entry: None,
    };
    scene_message(s, &agent, chat.clone(), message);
    chat
}

/// A page of a chat with this message of the person's alone, as Chat Views would
/// have it.
fn scene_page(message: &Message) -> serde_json::Value {
    use alfonso_core::wire::transcript::Part;
    use serde_json::json;
    let parts: Vec<_> = message
        .parts
        .iter()
        .zip(0..)
        .map(|(part, at)| match part {
            Part::Text(text) => json!({"type": "text", "text": text, "partIndex": at}),
            Part::File {
                name,
                mime,
                bytes,
                sha256,
                width,
                height,
                video,
            } => json!({
                "type": "file", "filename": name, "mime": mime, "byteCount": bytes,
                "sha256": sha256, "width": width, "height": height, "video": video,
                "partIndex": at,
            }),
            other => unreachable!("a sample message of the person's has no {other:?}"),
        })
        .collect();
    json!({"messages": [{
        "messageId": message.message_id, "ordinal": message.ordinal, "role": "user",
        "createdAtMs": message.created_at_ms, "clientMessageId": message.client_message_id,
        "parts": parts,
    }]})
}

fn scene_message(s: &mut App, agent: &str, chat: Key, message: Message) {
    let page = scene_page(&message);
    scene_chat(s, agent, &chat, &page);
}

/// Shows the chat of `agent` alone, with the messages of `page`.
fn scene_chat(s: &mut App, agent: &str, chat: &Key, page: &serde_json::Value) {
    use super::levels::Level;
    s.show_alone(agent.to_owned());
    s.chat_pick(s.windows.first_id(), agent, Level::Everything);
    let row = serde_json::json!({
        "agentId": agent, "activity": "idle",
        "residence": {"harness": chat.0, "session": chat.1, "state": "active"},
    });
    let row = serde_json::from_value(row).expect("a row of the fleet reads");
    s.data.residences.rows.insert(agent.to_owned(), row);
    super::scenes::hold_page(s, chat, page);
    s.project_recorded_chat();
}

/// Synthetic views of the same pictures, with no daemon send or thumbnail reply.
pub(crate) fn local_send_scene(s: &mut App, stored: bool, from_elsewhere: bool) {
    use alfonso_core::wire::{
        outbox,
        transcript::{Part, Role},
    };
    let agent = crate::rail::order(&s.model, None)[0].id.clone();
    s.show_alone(agent.clone());
    s.chat_pick(
        s.windows.first_id(),
        &agent,
        super::levels::Level::Everything,
    );
    let chat = ("broca".into(), "alfonso:local-survey".into());
    let words = "These three very different maps show the northern ridge, the long observatory trail, and the marker from the afternoon survey. Please compare them with the calibration notes before the next walk.";
    let files = [(540, 220), (200, 500), (320, 320)]
        .into_iter()
        .enumerate()
        .map(|(at, (w, h))| {
            attachments::stage(
                &format!(
                    "Observatory survey map with a very long filename {}.png",
                    at + 1
                ),
                super::scenes::map_png(w, h, at),
            )
            .expect("the illustrated sample photo")
        })
        .collect::<Vec<_>>();
    if !from_elsewhere {
        for file in &files {
            scene_picture(s, file);
        }
    }
    if !stored {
        // Start from an empty transcript, as in the two stored views, so the
        // same row starts at the same place in all three pictures.
        scene_chat(s, &agent, &chat, &serde_json::json!({"messages": []}));
        s.data.outbox.sent.push(outbox::new_sent(
            &agent,
            &chat,
            words.into(),
            files,
            s.model.now,
            false,
            None,
        ));
        return;
    }
    let mut parts = vec![Part::Text(words.into())];
    parts.extend(files.iter().map(|file| Part::File {
        name: Some(file.name.clone()),
        mime: Some(file.mime.clone()),
        sha256: Some(sha256(&file.bytes)),
        bytes: Some(file.bytes.len() as u64),
        width: None,
        height: None,
        video: None,
    }));
    let mut message = Message {
        message_id: "observatory-survey".into(),
        ordinal: Some(1),
        role: Role::User,
        reply_method: Default::default(),
        parts,
        host_frames: Vec::new(),
        orders: Vec::new(),
        rich_ui: None,
        created_at_ms: Some(s.model.now),
        client_message_id: None,
        marks: Default::default(),
        error: None,
        model_fallback: None,
        runner_entry: None,
    };
    if from_elsewhere {
        scene_message(s, &agent, chat, message);
    } else {
        let sent = outbox::new_sent(&agent, &chat, words.into(), files, s.model.now, false, None);
        message.client_message_id = Some(sent.id.clone());
        s.chat_files.scene_store = Some((agent, chat, sent, message));
    }
}
