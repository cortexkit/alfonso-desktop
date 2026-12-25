//! The app's log: one line per event, on standard error and, once the app
//! names one with [`to_file`], in a file of its own.
//!
//! Standard error alone loses the log whenever the app is opened by the
//! system rather than from a terminal or a launcher that keeps it, as from
//! the Dock or the Start menu; the file keeps it however the app started.

use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, TryLockError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// Writes one line to standard error: "alfonso:", the time in UTC to the
/// millisecond, then the message. The time lets a line be matched against
/// other modules' logs, and two lines of one moment be told apart, as a
/// click and the read it starts.
#[macro_export]
macro_rules! log_line {
    ($($arg:tt)*) => {
        $crate::log::line(format_args!($($arg)*))
    };
}

/// How large the log file may grow before it is set aside as the previous one
/// and a new one starts, so a long run can't fill the disk.
pub const MOST_BYTES: u64 = 32 * 1024 * 1024;

/// How many earlier logs are kept beside the one being written. One was too
/// few: in an incident the app is opened again and again, and the second
/// reopening threw away the log of the run the incident happened in.
pub const KEPT: usize = 5;

/// The log file being written, if the app named one.
struct Sink {
    file: File,
    path: PathBuf,
    written: u64,
}

static SINK: Mutex<Option<Sink>> = Mutex::new(None);

/// The file being written is this run's last ([`start_no_new_file`]).
static LAST_FILE: AtomicBool = AtomicBool::new(false);

// The producer lock protects only the short handoff, never the sink. A
// presence change is logged from the window thread while switching chats.
static QUEUE: Mutex<Option<Queue>> = Mutex::new(None);

struct Queue {
    sender: mpsc::SyncSender<(u64, String)>,
    skipped: u64,
}

impl Queue {
    fn offer(&mut self, line: String) {
        // A single free slot must admit the next real line, not just a
        // warning that its predecessors were dropped.
        self.skipped = match self.sender.try_send((self.skipped, line)) {
            Ok(()) => 0,
            Err(_) => self.skipped.saturating_add(1),
        };
    }
}

/// Keeps the writer running until the app quits, while it owns the log.
#[must_use]
pub struct Writer(Option<thread::JoinHandle<()>>);

/// Use one bounded queue for the installed app, with no background work
/// for a picture run or a program that logs only during startup.
pub fn background() -> std::io::Result<Writer> {
    alfonso_chat::log::to(line);
    let mut slot = QUEUE.lock().unwrap();
    if slot.is_some() {
        return Err(std::io::Error::other("the log writer already started"));
    }
    let (sender, lines) = mpsc::sync_channel::<(u64, String)>(1024);
    let thread = thread::Builder::new()
        .name("desktop-log".into())
        .spawn(move || {
            for (skipped, line) in lines {
                report_gap(skipped);
                emit(&line);
            }
        })?;
    *slot = Some(Queue { sender, skipped: 0 });
    Ok(Writer(Some(thread)))
}

impl Drop for Writer {
    fn drop(&mut self) {
        let skipped = QUEUE
            .lock()
            .unwrap()
            .take()
            .map_or(0, |queue| queue.skipped);
        // All accepted lines precede the end of the channel.
        if let Some(thread) = self.0.take() {
            let _ = thread.join();
        }
        report_gap(skipped);
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static CAPTURE: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

/// Captures log lines produced on this thread during a test interaction.
#[cfg(any(test, feature = "test-support"))]
pub fn capture(f: impl FnOnce()) -> Vec<String> {
    alfonso_chat::log::to(line);
    CAPTURE.with_borrow_mut(|lines| *lines = Some(Vec::new()));
    f();
    CAPTURE.with_borrow_mut(|lines| lines.take().unwrap())
}

fn report_gap(skipped: u64) {
    if skipped > 0 {
        emit(&entry(format_args!(
            "log: skipped {skipped} entries while the writer was busy"
        )));
    }
}

fn entry(message: std::fmt::Arguments) -> String {
    format!(
        "alfonso: {} {message}\n",
        chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ")
    )
}

/// Timestamp the event on its caller, before the disk can delay it.
pub fn line(message: std::fmt::Arguments) {
    let line = entry(message);
    #[cfg(any(test, feature = "test-support"))]
    CAPTURE.with_borrow_mut(|lines| {
        if let Some(lines) = lines {
            lines.push(line.clone());
        }
    });
    // A panic can end the process before the queue drains. Its hook must
    // not wait on a lock that the panicking thread might own.
    if !thread::panicking()
        && let Some(queue) = QUEUE.lock().unwrap().as_mut()
    {
        queue.offer(line);
        return;
    }
    // `eprint!` panics once whoever read standard error is gone, and then the
    // file would miss the line.
    if thread::panicking() || LAST_FILE.load(Ordering::Relaxed) {
        emit(&line);
    } else {
        // Keep the test harness's per-test standard error capture.
        eprint!("{line}");
        append(&line);
    }
}

fn emit(line: &str) {
    let _ = std::io::stderr().write_all(line.as_bytes());
    append(line);
}

fn append(line: &str) {
    let mut sink = if thread::panicking() {
        let Ok(sink) = SINK.try_lock() else { return };
        sink
    } else {
        let Ok(sink) = SINK.lock() else { return };
        sink
    };
    let Some(open) = sink.as_mut() else { return };
    if open.written + line.len() as u64 > MOST_BYTES {
        if LAST_FILE.load(Ordering::Relaxed) {
            return;
        }
        match start(&open.path) {
            Ok(file) => {
                open.file = file;
                open.written = 0;
            }
            // A file that can't be started again stops the file log; standard
            // error still has every line.
            Err(error) => {
                let _ = writeln!(
                    std::io::stderr(),
                    "alfonso: the log file couldn't start again: {error}"
                );
                *sink = None;
                return;
            }
        }
    }
    if open.file.write_all(line.as_bytes()).is_ok() {
        open.written += line.len() as u64;
    }
}

/// Also writes the log to `path` from now on. The file a previous run left
/// there is kept beside it as `<name>.previous.log`, and the [`KEPT`] runs
/// before that as `<name>.previous.2.log` and on, so the runs before a
/// problem can still be read. Call it only from the copy of the app that
/// holds the single-copy lock: a second copy that exits at once must not set
/// aside the running copy's log.
pub fn to_file(path: &Path) -> std::io::Result<()> {
    alfonso_chat::log::to(line);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = start(path)?;
    if let Ok(mut sink) = SINK.lock() {
        *sink = Some(Sink {
            file,
            path: path.to_path_buf(),
            written: 0,
        });
    }
    Ok(())
}

/// Keeps this run to the file it has open, if any, from now on. Call it
/// before giving up the single-copy lock: from then on the log's path can
/// belong to a new copy of the app, whose log must not be set aside. The open
/// file stays this run's own, wherever the new copy moves it, and takes lines
/// until it is full. After that a line goes to standard error alone.
///
/// A line that is starting a new file just now finishes first, but holds the
/// caller up for no longer than `limit`: a disk can stall without end.
pub fn start_no_new_file(limit: Duration) {
    let until = Instant::now() + limit;
    loop {
        match SINK.try_lock() {
            // Set while the lock is held, so the next line sees it.
            Ok(sink) => return LAST_FILE.store(sink.is_some(), Ordering::Relaxed),
            Err(TryLockError::WouldBlock) if Instant::now() < until => {
                thread::sleep(Duration::from_millis(1));
            }
            Err(_) => return LAST_FILE.store(true, Ordering::Relaxed),
        }
    }
}

/// Sets aside the log at `path`, if any, as the previous one, and opens a new
/// empty one there. Each earlier log moves one place back, and the oldest of
/// [`KEPT`] is dropped.
fn start(path: &Path) -> std::io::Result<File> {
    if path.exists() {
        for age in (1..KEPT).rev() {
            let from = earlier(path, age);
            if from.exists() {
                std::fs::rename(from, earlier(path, age + 1))?;
            }
        }
        std::fs::rename(path, previous(path))?;
    }
    File::create(path)
}

/// Where the log at `path` goes when a new one starts: `alfonso.log` becomes
/// `alfonso.previous.log`.
pub fn previous(path: &Path) -> PathBuf {
    earlier(path, 1)
}

/// The log of the run `age` runs before the one being written: the first is
/// `alfonso.previous.log`, the second `alfonso.previous.2.log`, and on.
pub fn earlier(path: &Path, age: usize) -> PathBuf {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("alfonso");
    path.with_file_name(match age {
        0 | 1 => format!("{stem}.previous.log"),
        age => format!("{stem}.previous.{age}.log"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_queue_never_waits_and_reports_the_gap_in_order() {
        let (sender, lines) = mpsc::sync_channel(2);
        let mut queue = Queue { sender, skipped: 0 };
        for text in ["one", "two", "three", "four"] {
            queue.offer(text.to_string());
        }
        assert_eq!(lines.try_recv().unwrap(), (0, "one".into()));
        queue.offer("five".to_string());
        assert_eq!(lines.try_recv().unwrap(), (0, "two".into()));
        assert_eq!(lines.try_recv().unwrap(), (2, "five".into()));
        assert_eq!(queue.skipped, 0);
        assert!(lines.try_recv().is_err());
    }

    /// One test touches the one global sink, so the steps can't interleave
    /// with another test's.
    #[test]
    fn the_log_file_keeps_the_last_run_and_starts_again_when_full() {
        let dir = std::env::temp_dir().join(format!("alfonso-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("alfonso.log");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "the run before\n").unwrap();

        to_file(&path).unwrap();
        crate::log_line!("first line of this run");
        let now = std::fs::read_to_string(&path).unwrap();
        assert!(now.contains("first line of this run"), "{now}");
        assert!(!now.contains("the run before"), "{now}");
        assert_eq!(
            std::fs::read_to_string(previous(&path)).unwrap(),
            "the run before\n",
            "the last run's log is kept beside the new one"
        );

        // Full: the next line starts a new file and sets the full one aside.
        SINK.lock().unwrap().as_mut().unwrap().written = MOST_BYTES;
        crate::log_line!("after the file filled up");
        let now = std::fs::read_to_string(&path).unwrap();
        assert!(now.contains("after the file filled up"), "{now}");
        assert!(!now.contains("first line of this run"), "{now}");
        assert!(
            std::fs::read_to_string(previous(&path))
                .unwrap()
                .contains("first line of this run")
        );
        // The run before that moved one place back and is still there: a
        // second new log must not throw away the first one set aside.
        assert_eq!(
            std::fs::read_to_string(earlier(&path, 2)).unwrap(),
            "the run before\n"
        );

        // After more new logs than are kept, the oldest is gone and the
        // newest ones remain.
        for _ in 0..KEPT {
            start(&path).unwrap();
        }
        assert!(earlier(&path, KEPT).exists());
        assert!(!earlier(&path, KEPT + 1).exists());
        let kept: String = (1..=KEPT)
            .map(|age| std::fs::read_to_string(earlier(&path, age)).unwrap())
            .collect();
        assert!(!kept.contains("the run before"), "{kept}");

        // Hold the real sink as if a filesystem write were stalled. The
        // caller must return before we let the disk accept another byte.
        to_file(&path).unwrap();
        let writer = background().unwrap();
        let stalled = SINK.lock().unwrap();
        let (done, finished) = mpsc::channel();
        let caller = thread::spawn(move || {
            crate::log_line!("first switch");
            crate::log_line!("second switch");
            done.send(()).unwrap();
        });
        let before_release = finished.recv_timeout(Duration::from_secs(5));
        drop(stalled);
        caller.join().unwrap();
        drop(writer);
        before_release.expect("switching waited for the disk");
        let last = std::fs::read_to_string(&path).unwrap();
        assert!(last.find("first switch").unwrap() < last.find("second switch").unwrap());

        // The app has quit and a new copy sets this run's log aside. Lines
        // still go to this run's own file, and once that is full to neither.
        start_no_new_file(Duration::from_secs(5));
        let ours = previous(&path);
        std::fs::rename(&path, &ours).unwrap();
        std::fs::write(&path, "the new copy\n").unwrap();
        crate::log_line!("said after the quit");
        SINK.lock().unwrap().as_mut().unwrap().written = MOST_BYTES;
        crate::log_line!("said once the file was full");
        // A sink stuck in a write holds nobody up for longer than asked.
        LAST_FILE.store(false, Ordering::Relaxed);
        let stalled = SINK.lock().unwrap();
        start_no_new_file(Duration::from_millis(5));
        drop(stalled);
        assert!(LAST_FILE.load(Ordering::Relaxed));
        let read = |path: &Path| std::fs::read_to_string(path).unwrap();
        assert_eq!(read(&path), "the new copy\n");
        assert!(read(&ours).contains("said after the quit"));
        assert!(!read(&ours).contains("once the file was full"));

        *SINK.lock().unwrap() = None;
        LAST_FILE.store(false, Ordering::Relaxed);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
