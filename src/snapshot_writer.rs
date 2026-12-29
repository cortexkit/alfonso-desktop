//! Each file has its own queue. Only the latest complete snapshot needs to follow a slow write.
//! The window thread takes measurements; the writer never touches a window.
//!
//! [`Saves`] holds the queues of the files the person's own work goes into,
//! by path, so that a quit can wait for every one of them.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use alfonso_core::saved_copies::write_private;
use rune::Waker;

/// The write of one snapshot. It says whether the disk took it.
struct Job {
    write: Box<dyn FnMut() -> bool + Send>,
    /// It is made again when it failed, until the disk takes it or a newer
    /// snapshot of its file does.
    again: bool,
}

/// How long a quit waits for the files still being written.
pub(crate) const AT_QUIT: Duration = Duration::from_secs(2);

/// How long a request waits for the file that has to hold it before it
/// leaves. A disk that takes longer doesn't stop the person's message.
pub(crate) const BEFORE_A_SEND: Duration = Duration::from_secs(5);

/// How long a snapshot that the disk didn't take waits for its next try after
/// `failures` of them in a row: a program that held the file has let go of it
/// soon, and a disk that stays full isn't asked without a pause.
fn again_after(failures: u32) -> Duration {
    Duration::from_secs(2u64.saturating_pow(failures.max(1)).min(30))
}

/// A test waits a tenth of it.
const PAUSE_PART: u32 = if cfg!(test) { 10 } else { 1 };

#[derive(Default)]
struct Slot {
    next: Option<Job>,
    failed: bool,
    /// How many snapshots were queued, and the last of them the disk has
    /// answered for. One that a newer snapshot replaced counts with that one.
    queued: u64,
    answered: u64,
}

/// Wakes the window for its next poll, once there is one.
type Wake = Arc<Mutex<Option<Waker>>>;

#[derive(Default)]
struct Shared {
    slot: Mutex<Slot>,
    answered: Condvar,
    wake: Wake,
}

/// The writes of one file. Its thread starts with the first save, so windows
/// that cannot save start none.
#[derive(Default)]
pub(super) struct Writes {
    writer: Option<Writer>,
    /// Told when the disk stops taking the file, and when it takes it again.
    wake: Wake,
}

impl Writes {
    /// Queues one try at writing a snapshot. A caller that keeps the state
    /// asks [`Self::failed`] and queues it again itself.
    pub(super) fn queue(&mut self, job: impl FnOnce() -> bool + Send + 'static) -> io::Result<()> {
        let mut once = Some(job);
        self.add(Job {
            write: Box::new(move || once.take().is_some_and(|write| write())),
            again: false,
        })
    }

    /// Has `write` write `file`, and again after a pause when it fails. Of the
    /// writes that wait while the disk is slow only the newest is made.
    pub(super) fn keep(
        &mut self,
        file: &Path,
        mut write: impl FnMut() -> Result<(), String> + Send + 'static,
    ) -> io::Result<()> {
        let name = file.to_owned();
        // A disk that stays full says so once, not at every try.
        let mut said = None;
        let write = move || match write() {
            Ok(()) => true,
            Err(error) => {
                if said.as_ref() != Some(&error) {
                    alfonso_core::log_line!("could not save {}: {error}", name.display());
                    said = Some(error);
                }
                false
            }
        };
        self.add(Job {
            write: Box::new(write),
            again: true,
        })
    }

    fn add(&mut self, job: Job) -> io::Result<()> {
        if self.writer.is_none() {
            self.writer = Some(Writer::start(self.wake.clone())?);
        }
        let writer = self.writer.as_ref().unwrap();
        {
            let mut slot = writer.shared.slot.lock().unwrap();
            slot.next = Some(job);
            slot.queued += 1;
        }
        match writer.wake.try_send(()) {
            // A pending wake will already pick up the replacement snapshot.
            Ok(()) | Err(mpsc::TrySendError::Full(())) => Ok(()),
            Err(mpsc::TrySendError::Disconnected(())) => {
                self.finish();
                Err(io::Error::other("window writer stopped"))
            }
        }
    }

    pub(super) fn failed(&self) -> bool {
        self.writer.as_ref().is_some_and(|writer| {
            writer.thread.is_finished() || writer.shared.slot.lock().unwrap().failed
        })
    }

    /// Whether the disk hasn't taken the newest snapshot, because it refused it
    /// or because it hasn't answered yet.
    fn owes(&self) -> bool {
        self.writer.as_ref().is_some_and(|writer| {
            let slot = writer.shared.slot.lock().unwrap();
            slot.failed || slot.answered < slot.queued
        })
    }

    pub(super) fn finish(&mut self) -> bool {
        let Some(writer) = self.writer.take() else {
            return true;
        };
        // Closing the channel still delivers the last queued wake. Join before
        // a synchronous save so an older rename can never overwrite it.
        drop(writer.wake);
        writer.thread.join().is_ok() && !writer.shared.slot.lock().unwrap().failed
    }

    /// Has a snapshot that the disk didn't take tried again now.
    fn try_again(&self) {
        let Some(writer) = &self.writer else { return };
        let mut slot = writer.shared.slot.lock().unwrap();
        if slot.failed {
            slot.queued += 1;
            drop(slot);
            // With a wake already waiting, that one does it.
            let _ = writer.wake.try_send(());
        }
    }

    /// What was queued so far, to wait for; none before the first save.
    fn queued(&self) -> Option<Queued> {
        let shared = self.writer.as_ref()?.shared.clone();
        let upto = shared.slot.lock().unwrap().queued;
        Some(Queued { shared, upto })
    }
}

impl Drop for Writes {
    fn drop(&mut self) {
        self.finish();
    }
}

struct Writer {
    shared: Arc<Shared>,
    wake: mpsc::SyncSender<()>,
    thread: thread::JoinHandle<()>,
}

impl Writer {
    fn start(told: Wake) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            wake: told,
            ..Shared::default()
        });
        let held = shared.clone();
        let (wake, ready) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("snapshot-save".into())
            .spawn(move || {
                let mut owed: Option<Job> = None;
                let mut failures = 0;
                loop {
                    let ended = if owed.is_some() {
                        let woken = ready.recv_timeout(again_after(failures) / PAUSE_PART);
                        woken == Err(mpsc::RecvTimeoutError::Disconnected)
                    } else {
                        ready.recv().is_err()
                    };
                    let (next, upto) = {
                        let mut slot = held.slot.lock().unwrap();
                        (slot.next.take(), slot.queued)
                    };
                    // A newer snapshot takes the place of the one still owed, and
                    // gets its own quick tries.
                    if next.is_some() {
                        failures = 0;
                    }
                    let failed = next.or_else(|| owed.take()).map(|mut job| {
                        // Neither the file nor the error log is touched under the lock.
                        let failed = !(job.write)();
                        failures = if failed { failures + 1 } else { 0 };
                        owed = Some(job).filter(|job| failed && job.again);
                        failed
                    });
                    // With nothing left to write, what somebody waits for was
                    // written by the try before.
                    let mut slot = held.slot.lock().unwrap();
                    let before = slot.failed;
                    slot.failed = failed.unwrap_or(before);
                    slot.answered = upto;
                    let changed = slot.failed != before;
                    drop(slot);
                    held.answered.notify_all();
                    if changed && let Some(wake) = &*held.wake.lock().unwrap() {
                        wake();
                    }
                    if ended {
                        break;
                    }
                }
            })?;
        Ok(Self {
            shared,
            wake,
            thread,
        })
    }
}

/// The snapshots of one file that were queued at one moment.
pub(crate) struct Queued {
    shared: Arc<Shared>,
    upto: u64,
}

impl Queued {
    /// Some actions need a durable record before they can leave: for example,
    /// taking a message back can remove the last copy on another device.
    pub(crate) fn saved(&self) -> Option<bool> {
        let slot = self.shared.slot.lock().unwrap();
        (slot.answered >= self.upto).then_some(!slot.failed)
    }

    /// A time limit or an unsuccessful write is not evidence that the file
    /// will be there after a restart. Unlike `before_a_send`, require success.
    pub(crate) async fn saved_before_request(self) -> bool {
        if let Some(saved) = self.saved() {
            return saved;
        }
        let deadline = Instant::now() + BEFORE_A_SEND;
        tokio::task::spawn_blocking(move || self.wait_until(deadline) && self.saved() == Some(true))
            .await
            .unwrap_or(false)
    }

    /// Blocks until the disk has answered for them, whether it took them or
    /// not, or until `deadline`. Returns whether it has answered.
    fn wait_until(&self, deadline: Instant) -> bool {
        let slot = self.shared.slot.lock().unwrap();
        let left = deadline.saturating_duration_since(Instant::now());
        let (slot, _) = self
            .shared
            .answered
            .wait_timeout_while(slot, left, |slot| slot.answered < self.upto)
            .unwrap();
        slot.answered >= self.upto
    }

    fn answered(&self) -> bool {
        self.shared.slot.lock().unwrap().answered >= self.upto
    }
}

/// Waits until the disk has answered for what is `queued`, for a request
/// that must be in a file before it leaves this computer, so that neither a
/// lost answer nor a restart loses it. A disk that failed, or that doesn't
/// answer in [`BEFORE_A_SEND`], stops nothing.
pub(crate) async fn before_a_send(queued: Option<Queued>) {
    let Some(queued) = queued.filter(|queued| !queued.answered()) else {
        return;
    };
    let waited =
        tokio::task::spawn_blocking(move || queued.wait_until(Instant::now() + BEFORE_A_SEND));
    if !matches!(waited.await, Ok(true)) {
        alfonso_core::log_line!("a request leaves before the disk took what it is kept in");
    }
}

/// The app's own files that change as the person works, such as the unsent
/// drafts and the pages, each with its queue ([`Writes`]). A file is written
/// away from the window's thread, whole beside the old one and then moved
/// over it, so neither a crash nor a full disk leaves half of one. What the
/// disk doesn't take is tried again until it does, so that words written
/// while it was full or another program held the file aren't lost.
#[derive(Clone, Default)]
pub(crate) struct Saves {
    files: Arc<Mutex<HashMap<PathBuf, Writes>>>,
    wake: Wake,
    /// A window test reads a file right after the press that saves it, so
    /// saving waits for the disk there. A test of the wait itself doesn't.
    #[cfg(test)]
    apart: bool,
}

impl Saves {
    #[cfg(test)]
    pub(crate) fn apart() -> Self {
        Self {
            apart: true,
            ..Self::default()
        }
    }

    /// Has `waker` wake the window when the disk stops taking a file, and when
    /// it takes it again.
    pub(crate) fn wake_with(&self, waker: Waker) {
        *self.wake.lock().unwrap() = Some(waker);
    }

    /// Whether what was last saved as `file` isn't on the disk.
    pub(crate) fn owes(&self, file: &Path) -> bool {
        let files = self.files.lock().unwrap();
        files.get(file).is_some_and(Writes::owes)
    }

    /// Has the disk try `file` once more where it hasn't taken it, waits for its
    /// answer for at most `limit`, and returns whether it has the file now.
    pub(crate) fn last_try(&self, file: &Path, limit: Duration) -> bool {
        let queued = {
            let files = self.files.lock().unwrap();
            let Some(writes) = files.get(file).filter(|writes| writes.owes()) else {
                return true;
            };
            writes.try_again();
            writes.queued()
        };
        if let Some(queued) = queued {
            queued.wait_until(Instant::now() + limit);
        }
        !self.owes(file)
    }

    /// Writes `bytes` as `file`.
    pub(crate) fn save(&self, file: &Path, bytes: Vec<u8>) {
        let to = file.to_owned();
        self.queue(file, move || {
            let folder = to.parent().unwrap_or(Path::new(""));
            let name = to.file_name().unwrap_or_default().to_string_lossy();
            write_private(folder, &name, &bytes).map_err(|error| error.to_string())
        });
    }

    /// [`Writes::keep`] for one of the app's files.
    pub(crate) fn queue(
        &self,
        file: &Path,
        write: impl FnMut() -> Result<(), String> + Send + 'static,
    ) {
        let started = {
            let mut files = self.files.lock().unwrap();
            let writes = files.entry(file.to_owned()).or_default();
            writes.wake = self.wake.clone();
            writes.keep(file, write)
        };
        if let Err(error) = started {
            alfonso_core::log_line!("could not start saving {}: {error}", file.display());
        }
        #[cfg(test)]
        if !self.apart {
            self.wait(Duration::from_secs(20));
        }
    }

    /// What was queued for `file` so far, to wait for.
    pub(crate) fn queued(&self, file: &Path) -> Option<Queued> {
        self.files.lock().unwrap().get(file)?.queued()
    }

    /// Blocks until the disk has answered for everything queued so far, for
    /// at most `limit`, and once more for what it didn't take before. For a
    /// quit, whose process ends right after.
    pub(crate) fn wait(&self, limit: Duration) {
        let deadline = Instant::now() + limit;
        for writes in self.files.lock().unwrap().values() {
            writes.try_again();
        }
        let queued: Vec<_> = self
            .files
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(file, writes)| Some((file.clone(), writes.queued()?)))
            .collect();
        for (file, queued) in queued {
            if !queued.wait_until(deadline) {
                alfonso_core::log_line!("{} wasn't saved in time", file.display());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    const LONG: Duration = Duration::from_secs(20);

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("alfonso-writer-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Holds `file`'s disk back: returns the word that lets it go on, once
    /// the write has begun.
    fn hold(saves: &Saves, file: &Path) -> mpsc::Sender<()> {
        let (go, wait) = channel();
        let (begin, begun) = channel();
        saves.queue(file, move || {
            begin.send(()).unwrap();
            let _ = wait.recv_timeout(LONG);
            Ok(())
        });
        begun.recv_timeout(LONG).unwrap();
        go
    }

    /// A slow disk holds up neither the caller nor another file. Of what
    /// piled up behind it only the newest state is written, after it.
    #[test]
    fn a_slow_disk_holds_nobody_up_and_only_the_newest_state_follows() {
        let folder = Folder::new("newest");
        let saves = Saves::apart();
        let (slow, other) = (folder.0.join("drafts.json"), folder.0.join("views.json"));
        let go = hold(&saves, &slow);
        let (made, wrote) = channel();
        for state in ["second", "third", "last"] {
            let made = made.clone();
            saves.queue(&slow, move || {
                made.send(state).unwrap();
                Ok(())
            });
        }
        saves.save(&other, b"pages".to_vec());
        let others = saves.queued(&other).unwrap();
        assert!(others.wait_until(Instant::now() + LONG));
        assert_eq!(std::fs::read(&other).unwrap(), b"pages");
        assert!(wrote.try_recv().is_err(), "the first write isn't over");
        go.send(()).unwrap();
        saves.wait(LONG);
        assert_eq!(wrote.try_iter().collect::<Vec<_>>(), ["last"]);
    }

    #[test]
    fn the_pause_between_two_tries_grows_to_half_a_minute() {
        let pauses = [1, 2, 3, 4, 5, 6, 70].map(|failures| again_after(failures).as_secs());
        assert_eq!(pauses, [2, 4, 8, 16, 30, 30, 30]);
    }

    /// The window has to hear both of a disk that takes nothing more and of one
    /// that does again, since nothing else may happen in it, and only then.
    #[test]
    fn a_disk_that_refuses_and_one_that_takes_again_each_wake_the_window_once() {
        let folder = Folder::new("wakes");
        let saves = Saves::apart();
        let (woke, wakes) = channel();
        saves.wake_with(Arc::new(move || woke.send(()).unwrap()));
        let file = folder.0.join("drafts.json");
        saves.save(&file, b"taken".to_vec());
        saves.wait(LONG);
        assert!(!saves.owes(&file));
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir_all(file.join("in the way")).unwrap();
        for words in [b"some".to_vec(), b"more".to_vec()] {
            saves.save(&file, words);
            saves.wait(LONG);
            assert!(saves.owes(&file));
        }
        wakes.recv_timeout(LONG).unwrap();
        std::fs::remove_dir_all(&file).unwrap();
        // Nobody asks for the next try.
        wakes.recv_timeout(LONG).unwrap();
        assert!(!saves.owes(&file));
        assert_eq!(std::fs::read(&file).unwrap(), b"more");
        assert!(wakes.try_recv().is_err(), "an ordinary save wakes nobody");
    }

    /// What the disk didn't take, the drafts and the pages alike, is tried
    /// again by itself, and at once by a quit.
    #[test]
    fn a_save_that_failed_is_still_owed() {
        let folder = Folder::new("failed");
        for (name, quits) in [("drafts.json", true), ("views.json", false)] {
            let saves = Saves::apart();
            let file = folder.0.join(name);
            std::fs::create_dir_all(file.join("in the way")).unwrap();
            saves.save(&file, b"the last words".to_vec());
            saves.wait(LONG);
            assert!(file.is_dir(), "the save failed");
            std::fs::remove_dir_all(&file).unwrap();
            if quits {
                saves.wait(LONG);
            }
            let end = Instant::now() + if quits { Duration::ZERO } else { LONG };
            while !file.exists() && Instant::now() < end {
                thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(std::fs::read(&file).unwrap(), b"the last words", "{name}");
        }
    }

    /// A quit waits for what is still being written, and not without end.
    #[test]
    fn a_wait_ends_with_the_write_or_with_its_limit() {
        let folder = Folder::new("limit");
        let saves = Saves::apart();
        let file = folder.0.join("drafts.json");
        let go = hold(&saves, &file);
        saves.save(&file, b"the last words".to_vec());
        let began = Instant::now();
        saves.wait(Duration::from_millis(50));
        assert!(began.elapsed() < LONG, "the wait had no end");
        assert!(!file.exists(), "the disk had not answered");
        go.send(()).unwrap();
        saves.wait(LONG);
        assert_eq!(std::fs::read(&file).unwrap(), b"the last words");
    }

    /// A request goes once the file holds it, and a failed write doesn't
    /// keep it back.
    #[test]
    fn a_request_waits_for_the_file_it_is_kept_in() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let folder = Folder::new("request");
        let saves = Saves::apart();
        let file = folder.0.join("drafts.json");
        runtime.block_on(before_a_send(saves.queued(&file)));
        let go = hold(&saves, &file);
        saves.save(&file, b"a message".to_vec());
        let queued = saves.queued(&file);
        let there = file.clone();
        let left = thread::spawn(move || {
            runtime.block_on(before_a_send(queued));
            let held = std::fs::read(there);
            (runtime, held)
        });
        go.send(()).unwrap();
        let (runtime, held) = left.join().unwrap();
        assert_eq!(held.unwrap(), b"a message", "it left too early");
        saves.queue(&file, || Err("the disk is full".into()));
        runtime.block_on(before_a_send(saves.queued(&file)));
        assert!(saves.queued(&file).unwrap().answered());
    }

    #[test]
    fn a_vault_access_request_needs_a_successful_save() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let folder = Folder::new("vault-request");
        let file = folder.0.join("requests.json");
        let saves = Saves::apart();
        saves.queue(&file, || Err("the disk is full".into()));
        assert!(!runtime.block_on(saves.queued(&file).unwrap().saved_before_request()));
        saves.save(&file, b"retried".to_vec());
        assert!(runtime.block_on(saves.queued(&file).unwrap().saved_before_request()));
        assert_eq!(std::fs::read(file).unwrap(), b"retried");
    }
}
