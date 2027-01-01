//! Runs the separate macOS drag source. Rune's tile stays live beneath it;
//! if the overlay goes away, the next press goes directly to Rune.

use std::io::{self, BufReader, Write};
use std::os::fd::AsRawFd;
use std::process::{Child, ChildStdin, Command as Process, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use alfonso_core::wire::permission_setup::VerifiedFile;
use alfonso_drag_carrier::{
    CHECK_WAIT, Command, Frame, Frames, PROGRAM, READY_WAIT, REPLY_LINE, Reply, Sequence, invalid,
    read_line, write_line,
};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_core_foundation::CGRect;
use objc2_foundation::NSString;
use rune::{Tx, Waker, WindowHandle, raw_window_handle::RawWindowHandle};

use super::{draw, held, looks_only, reveal};
use crate::shown::Shown;
use crate::state::App;

pub(super) struct Carrier {
    pipe: Pipe,
    action: Receiver<Action>,
    observation: Retained<AnyObject>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    Clicked,
    Changed,
}

impl Drop for Carrier {
    fn drop(&mut self) {
        self.pipe.stop();
        // SAFETY: the observer was added on this window's thread and only
        // lives as long as its card. The center retains the callback block.
        unsafe {
            let center: Retained<AnyObject> =
                msg_send![class!(NSNotificationCenter), defaultCenter];
            let _: () = msg_send![&*center, removeObserver: &*self.observation];
        }
    }
}

pub(super) fn mount(s: &mut App, tx: &mut Tx) {
    if looks_only(s) {
        return;
    }
    let wake = s.poll_waker();
    let Some(card) = Shown::quiet(&mut s.permission_card).card.as_mut() else {
        return;
    };
    if tx.window_key() != Some(&card.key) || card.changed {
        return;
    }
    let (Some(window), Some(picture)) = (card.window.as_ref(), card.carrier_picture.take()) else {
        return;
    };
    let Some(program) = alfonso_own_files::installed("Helpers", PROGRAM) else {
        return;
    };
    let file = card.handoff.file.clone();
    let Some(path) = file.path_now().and_then(|path| path.to_str()) else {
        return;
    };
    if !alfonso_drag_carrier::valid_path(path) {
        return;
    }
    let path = path.to_owned();
    card.carrier = native(window, |window| {
        let frames = frames(window)?;
        // SAFETY: this is our titleless NSWindow on the window thread.
        let scale: f64 = unsafe { msg_send![window, backingScaleFactor] };
        if !(1. ..=2.).contains(&scale) {
            return None;
        }
        let (pipe, action) = launch(
            Process::new(program),
            Command::Show {
                frames,
                path,
                picture,
                scale,
            },
            file,
            wake,
        )?;
        let observation = observe(window, pipe.clone());
        Some(Carrier {
            pipe,
            action,
            observation,
        })
    })
    .flatten();
}

pub(super) enum Event {
    Reply(Reply, Instant),
    Moved(Frames),
    Stop,
}

#[derive(Clone)]
pub(super) struct Pipe {
    pub(super) send: SyncSender<Event>,
    pub(super) stopped: Arc<AtomicBool>,
}

impl Pipe {
    pub(super) fn send(&self, event: Event) -> bool {
        if self.send.try_send(event).is_err() {
            self.stopped.store(true, Ordering::Release);
            return false;
        }
        true
    }

    pub(super) fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        let _ = self.send.try_send(Event::Stop);
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}

pub(super) fn launch(
    mut program: Process,
    show: Command,
    file: VerifiedFile,
    wake: Option<Waker>,
) -> Option<(Pipe, Receiver<Action>)> {
    let deadline = Instant::now() + READY_WAIT;
    let (send, events) = sync_channel(32);
    let (actions, action) = sync_channel(2);
    let pipe = Pipe {
        send,
        stopped: Arc::new(AtomicBool::new(false)),
    };
    let reader = pipe.clone();
    std::thread::Builder::new()
        .name("permission-drag".into())
        .spawn(move || {
            if reader.stopped() {
                return;
            }
            let Ok(child) = program
                .env_clear()
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            else {
                return;
            };
            let mut child = Running(child);
            let (Some(mut input), Some(output)) = (child.0.stdin.take(), child.0.stdout.take())
            else {
                return;
            };
            if nonblocking(&input).is_err() {
                return;
            }
            let stop = reader.clone();
            let listen = move || {
                let mut output = BufReader::new(output);
                while let Ok(Some(message)) = read_line(&mut output, REPLY_LINE) {
                    if !reader.send(Event::Reply(message, Instant::now())) {
                        break;
                    }
                }
                reader.stop();
            };
            if std::thread::Builder::new()
                .name("permission-drag-output".into())
                .spawn(listen)
                .is_err()
            {
                return;
            }
            let _ = drive(
                &mut input,
                &events,
                &stop,
                show,
                &file,
                deadline,
                |action| {
                    if actions.try_send(action).is_ok()
                        && let Some(wake) = &wake
                    {
                        wake();
                    }
                },
            );
            let _ = send_line(&mut input, Command::Hide {}, Instant::now());
        })
        .ok()?;
    Some((pipe, action))
}

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn nonblocking(input: &ChildStdin) -> io::Result<()> {
    let fd = input.as_raw_fd();
    // SAFETY: fd is borrowed from the live pipe. Only this worker writes
    // into it, and an unresponsive helper cannot block the worker in write.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags == -1 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) == -1 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn send_line(input: &mut impl Write, message: Command, deadline: Instant) -> io::Result<()> {
    let mut line = Vec::new();
    write_line(&mut line, message)?;
    let mut remaining = line.as_slice();
    while !remaining.is_empty() {
        match input.write(remaining) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => remaining = &remaining[n..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error)
                if error.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub(super) fn drive(
    input: &mut impl Write,
    events: &Receiver<Event>,
    pipe: &Pipe,
    show: Command,
    file: &VerifiedFile,
    deadline: Instant,
    mut notify: impl FnMut(Action),
) -> io::Result<()> {
    let Command::Show {
        ref path,
        mut frames,
        ..
    } = show
    else {
        return Err(invalid());
    };
    let path = path.clone();
    if pipe.stopped() {
        return Ok(());
    }
    send_line(input, show, deadline)?;
    let mut sequence = Sequence::default();
    let mut ready = false;
    let mut click = None;
    while !pipe.stopped() {
        let stall = if ready {
            Duration::from_secs(60)
        } else {
            deadline.saturating_duration_since(Instant::now())
        };
        match events.recv_timeout(stall) {
            Ok(Event::Stop) => break,
            // No status from the helper replaces the original drag tile or
            // schedules a frame. Only a click or a file refusal reaches App.
            Ok(Event::Reply(reply, at)) if !pipe.stopped() => {
                sequence.receive(reply)?;
                match reply {
                    Reply::Ready {} => {
                        if at >= deadline {
                            return Err(invalid());
                        }
                        ready = true;
                    }
                    Reply::Check {} => {
                        let deadline = at + CHECK_WAIT;
                        let same = file.path_now().and_then(|path| path.to_str()) == Some(&path);
                        if pipe.stopped() {
                            break;
                        }
                        if Instant::now() >= deadline {
                            return Err(invalid());
                        }
                        if same {
                            send_line(input, Command::Go {}, deadline)?;
                            sequence.allow();
                        } else {
                            send_line(input, Command::Changed {}, deadline)?;
                            notify(Action::Changed);
                            break;
                        }
                    }
                    Reply::Clicked {} => {
                        // Click replies wake Alfonso to reveal the file in
                        // Finder. Refuse a burst before it can keep either app busy.
                        if click.is_some_and(|last| at - last < CHECK_WAIT) {
                            return Err(invalid());
                        }
                        click = Some(at);
                        notify(Action::Clicked);
                    }
                    _ => {}
                }
            }
            Ok(Event::Moved(next)) if next != frames => {
                frames = next;
                send_line(
                    input,
                    Command::Moved { frames },
                    Instant::now() + CHECK_WAIT,
                )?;
            }
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) if ready => {}
            Err(_) => break,
        }
        if !ready && Instant::now() >= deadline {
            break;
        }
    }
    Ok(())
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) {
    let action = held(s).and_then(|card| card.carrier.as_ref()?.action.try_recv().ok());
    if looks_only(s) {
        return;
    }
    match action {
        Some(Action::Clicked) => reveal(s, tx),
        Some(Action::Changed) => {
            if let Some(card) = held(s) {
                card.refused.set(true);
            }
        }
        None => {}
    }
}

fn native<T>(window: &WindowHandle, use_window: impl FnOnce(&AnyObject) -> T) -> Option<T> {
    window
        .with_raw_handle(|raw| {
            let RawWindowHandle::AppKit(raw) = raw.as_raw() else {
                return None;
            };
            // SAFETY: Rune lends us its live NSView on the window thread.
            unsafe {
                let view = &*raw.ns_view.as_ptr().cast::<AnyObject>();
                let window: Option<Retained<AnyObject>> = msg_send![view, window];
                let window = window?;
                Some(use_window(&window))
            }
        })
        .ok()
        .flatten()
}

fn frames(window: &AnyObject) -> Option<Frames> {
    // SAFETY: callers pass the card's live NSWindow on its main thread.
    let bounds: CGRect = unsafe { msg_send![window, frame] };
    let card = Frame {
        x: bounds.origin.x,
        y: bounds.origin.y,
        width: bounds.size.width,
        height: bounds.size.height,
    };
    let tile = Frame {
        x: card.x + f64::from(draw::TILE_AT.0),
        y: card.y + card.height - f64::from(draw::TILE_AT.1 + draw::TILE_SIZE.1),
        width: f64::from(draw::TILE_SIZE.0),
        height: f64::from(draw::TILE_SIZE.1),
    };
    let frames = Frames { card, tile };
    frames.valid().then_some(frames)
}

fn observe(window: &AnyObject, pipe: Pipe) -> Retained<AnyObject> {
    let callback = RcBlock::new(move |notification: *mut AnyObject| {
        // SAFETY: the observation is specifically for the card NSWindow,
        // and AppKit posts movement from the window thread.
        let window: Retained<AnyObject> = unsafe { msg_send![notification, object] };
        if let Some(frames) = frames(&window) {
            pipe.send(Event::Moved(frames));
        }
    });
    // SAFETY: notification center copies the block. The token is removed
    // before dropping the card; callbacks run on the posting thread.
    unsafe {
        let center: Retained<AnyObject> = msg_send![class!(NSNotificationCenter), defaultCenter];
        let name = NSString::from_str("NSWindowDidMoveNotification");
        msg_send![&*center, addObserverForName: &*name, object: window,
            queue: None::<&AnyObject>, usingBlock: &*callback]
    }
}
