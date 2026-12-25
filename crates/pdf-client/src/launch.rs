//! Starting the renderer and seeing one request through: writing it,
//! reading and checking the reply, and waiting for the exit, all within one
//! deadline, or stopping the renderer when the request is cancelled.

use crate::schedule::{Admitted, Ended, Reply, Work};
use alfonso_pdf_wire::{Measure, Render, Request, WireError};
#[cfg(not(target_os = "macos"))]
use std::process::{Child, Command, Stdio};
use std::{
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
    process::ExitStatus,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
#[cfg(target_os = "macos")]
use subc_os::child_spawn::{IsolatedChild as Child, spawn_piped_isolated};

/// What a running request's supervisor hears about.
pub(crate) enum Event {
    /// The request was written and the renderer's input closed, or writing
    /// it failed.
    Wrote(bool),
    /// The reply was read to its end and checked, or wasn't valid.
    Read(Result<Reply, WireError>),
    /// The request is no longer wanted.
    Cancel,
}

/// The longest pause between looks at whether the renderer has exited,
/// once it has closed its output.
const EXIT_POLL: Duration = Duration::from_millis(20);

/// A pipe on macOS is briefly inheritable between creation and setting
/// close-on-exec. If a second renderer inherits the first one's writer,
/// the first cannot see the end of its request until the second exits.
/// The isolated launcher gives the child only its three standard streams.
#[cfg(target_os = "macos")]
fn spawn(program: &Path) -> Option<Child> {
    spawn_piped_isolated(program, [] as [&str; 0], program.parent()?).ok()
}

/// How the renderer is started: with nothing from the app's environment,
/// in its own folder, with no arguments, its input and output piped to the
/// app and its error output discarded, so nothing it writes there reaches
/// the app's own output. On Windows it gets `SystemRoot`, which a program
/// needs to start at all, and opens no console window.
#[cfg(not(target_os = "macos"))]
fn spawn(program: &Path) -> Option<Child> {
    let folder = program.parent()?;
    let mut command = Command::new(program);
    command.env_clear();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        /// Windows' CREATE_NO_WINDOW: a console program started by an app
        /// with no console would otherwise open a console window.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Some(root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", root);
        }
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    command.spawn().ok()
}

/// Runs `admitted` on `program` and says how it ended. `inbox` hears from
/// this run's writer and reader threads, through `events`, and hears a
/// cancellation from the service.
pub(crate) fn run(
    program: Option<&Path>,
    deadline: Duration,
    admitted: &Admitted,
    events: mpsc::Sender<Event>,
    inbox: &mpsc::Receiver<Event>,
) -> Ended {
    let end = Instant::now() + deadline;
    // Not found, not allowed or not a program this system runs: all mean
    // the renderer can't be used here, never that the document is bad.
    let Some(mut child) = program.and_then(spawn) else {
        return Ended::NotStarted;
    };
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        stop(&mut child);
        return Ended::Failed;
    };
    let writer = write(
        input,
        admitted.document.clone(),
        admitted.work,
        events.clone(),
    );
    let reader = read(output, admitted.work, events.clone());
    let ended = match (&writer, &reader) {
        (Ok(_), Ok(_)) => supervise(&mut child, end, inbox),
        _ => Ended::Failed,
    };
    if !matches!(ended, Ended::Answered(_)) {
        stop(&mut child);
    }
    // With the renderer gone, its pipes are closed, so both threads have
    // ended or are about to.
    for thread in [writer.ok(), reader.ok()].into_iter().flatten() {
        let _ = thread.join();
    }
    // Keep a sender alive until here, so `inbox` never reports the channel
    // closed while the run is supervised.
    drop(events);
    ended
}

/// Waits for the request to be written, the reply read and checked, and
/// the renderer to exit with status 0, all by `end`.
fn supervise(child: &mut Child, end: Instant, inbox: &mpsc::Receiver<Event>) -> Ended {
    let mut wrote = false;
    let mut reply = None;
    while !(wrote && reply.is_some()) {
        let Some(left) = end.checked_duration_since(Instant::now()) else {
            return Ended::Failed;
        };
        match inbox.recv_timeout(left) {
            Ok(Event::Wrote(true)) => wrote = true,
            Ok(Event::Read(Ok(read))) => reply = Some(read),
            Ok(Event::Cancel) => return Ended::Cancelled,
            Ok(Event::Wrote(false) | Event::Read(Err(_))) | Err(_) => return Ended::Failed,
        }
    }
    match exit(child, end, inbox) {
        Ok(status) if status.success() => reply.map_or(Ended::Failed, Ended::Answered),
        Ok(_) => Ended::Failed,
        Err(ended) => ended,
    }
}

/// Waits for the renderer to exit by `end`. It has closed its output by
/// now, which it does as it exits, so this is normally at once; the pause
/// between looks grows to [`EXIT_POLL`] for one that lingers.
fn exit(
    child: &mut Child,
    end: Instant,
    inbox: &mpsc::Receiver<Event>,
) -> Result<ExitStatus, Ended> {
    let mut pause = Duration::from_millis(1);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(_) => return Err(Ended::Failed),
        }
        let Some(left) = end.checked_duration_since(Instant::now()) else {
            return Err(Ended::Failed);
        };
        match inbox.recv_timeout(pause.min(left)) {
            Ok(Event::Cancel) => return Err(Ended::Cancelled),
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Ended::Failed),
        }
        pause = (pause * 2).min(EXIT_POLL);
    }
}

/// Kills the renderer this request started, if it is still running, and
/// reaps it. Only this child is ever signalled, never a process found by
/// name or id.
fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Writes the request on its own thread, then closes the renderer's input
/// so it sees where the request ends. A renderer that stops reading blocks
/// this thread until the renderer is stopped.
fn write(
    input: impl Write + Send + 'static,
    document: Arc<Vec<u8>>,
    work: Work,
    events: mpsc::Sender<Event>,
) -> std::io::Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("pdf-renderer-input".into())
        .spawn(move || {
            let request = match work {
                Work::Measure => Request::measure(document.as_slice()),
                Work::Render { page, .. } => {
                    Request::render(document.as_slice(), page.page, page.width)
                }
            };
            let wrote = request.is_ok_and(|request| {
                let mut input = BufWriter::new(input);
                request.write_to(&mut input).is_ok() && input.flush().is_ok()
            });
            let _ = events.send(Event::Wrote(wrote));
        })
}

/// Reads and checks the reply on its own thread. The reader stops at the
/// first fault, and allocates for pixels only once the reply's size is
/// known to be one the request accepts.
fn read(
    output: impl Read + Send + 'static,
    work: Work,
    events: mpsc::Sender<Event>,
) -> std::io::Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("pdf-renderer-output".into())
        .spawn(move || {
            let mut output = BufReader::new(output);
            let reply = match work.expect() {
                None => Measure::read_from(&mut output).map(Reply::Measure),
                Some(expect) => Render::read_from(&mut output, &expect).map(Reply::Render),
            };
            let _ = events.send(Event::Read(reply));
        })
}
