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

type Job = Box<dyn FnOnce() -> bool + Send>;

/// How long a quit waits for the files still being written.
pub(crate) const AT_QUIT: Duration = Duration::from_secs(2);

/// How long a request waits for the file that has to hold it before it
/// leaves. A disk that takes longer doesn't stop the person's message.
const BEFORE_A_SEND: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Slot {
    next: Option<Job>,
    failed: bool,
    /// How many snapshots were queued, and the last of them the disk has
    /// answered for. One that a newer snapshot replaced counts with that one.
    queued: u64,
    answered: u64,
}

#[derive(Default)]
struct Shared {
    slot: Mutex<Slot>,
    answered: Condvar,
}

/// Started on the first save. Windows that cannot save start no writer.
#[derive(Default)]
pub(super) struct Writes(Option<Writer>);

impl Writes {
    pub(super) fn queue(&mut self, job: impl FnOnce() -> bool + Send + 'static) -> io::Result<()> {
        if self.0.is_none() {
            self.0 = Some(Writer::start()?);
        }
        let writer = self.0.as_ref().unwrap();
        {
            let mut slot = writer.shared.slot.lock().unwrap();
            slot.next = Some(Box::new(job));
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
        self.0.as_ref().is_some_and(|writer| {
            writer.thread.is_finished() || writer.shared.slot.lock().unwrap().failed
        })
    }

    pub(super) fn finish(&mut self) -> bool {
        let Some(writer) = self.0.take() else {
            return true;
        };
        // Closing the channel still delivers the last queued wake. Join before
        // a synchronous save so an older rename can never overwrite it.
        drop(writer.wake);
        writer.thread.join().is_ok() && !writer.shared.slot.lock().unwrap().failed
    }

    /// What was queued so far, to wait for; none before the first save.
    fn queued(&self) -> Option<Queued> {
        let shared = self.0.as_ref()?.shared.clone();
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
    fn start() -> io::Result<Self> {
        let shared = Arc::<Shared>::default();
        let held = shared.clone();
        let (wake, ready) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("snapshot-save".into())
            .spawn(move || {
                while ready.recv().is_ok() {
                    let (job, upto) = {
                        let mut slot = held.slot.lock().unwrap();
                        (slot.next.take(), slot.queued)
                    };
                    if let Some(write) = job {
                        // Neither the file nor the error log is touched under the lock.
                        let failed = !write();
                        let mut slot = held.slot.lock().unwrap();
                        slot.failed = failed;
                        slot.answered = upto;
                        drop(slot);
                        held.answered.notify_all();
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
/// over it, so neither a crash nor a full disk leaves half of one.
#[derive(Clone, Default)]
pub(crate) struct Saves {
    files: Arc<Mutex<HashMap<PathBuf, Writes>>>,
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

    /// Writes `bytes` as `file`.
    pub(crate) fn save(&self, file: &Path, bytes: Vec<u8>) {
        let to = file.to_owned();
        self.queue(file, move || {
            let folder = to.parent().unwrap_or(Path::new(""));
            let name = to.file_name().unwrap_or_default().to_string_lossy();
            write_private(folder, &name, &bytes).map_err(|error| error.to_string())
        });
    }

    /// Has `write` write `file`. Of the writes that wait while the disk is
    /// slow only the newest is made.
    pub(crate) fn queue(
        &self,
        file: &Path,
        write: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) {
        let name = file.to_owned();
        let job = move || match write() {
            Ok(()) => true,
            Err(error) => {
                alfonso_core::log_line!("could not save {}: {error}", name.display());
                false
            }
        };
        let started = {
            let mut files = self.files.lock().unwrap();
            files.entry(file.to_owned()).or_default().queue(job)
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
    /// at most `limit`. For a quit, whose process ends right after.
    pub(crate) fn wait(&self, limit: Duration) {
        let deadline = Instant::now() + limit;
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
}
