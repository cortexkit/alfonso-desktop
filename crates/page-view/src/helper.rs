//! Standalone WebKitGTK renderer. Command input runs off the GTK thread so
//! work on a page continues even while the app sends nothing.

use std::{
    cell::Cell,
    io,
    process::ExitCode,
    rc::Rc,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use alfonso_core::wire::page::Bundle;
use alfonso_page_view_client::protocol::{self, Command, Event};
use webkit2gtk::WebViewExt as _;
use wry::{
    WebViewExtUnix as _,
    raw_window_handle::{RawWindowHandle, WindowHandle, XlibWindowHandle},
};

use super::{NativeView, Rect, make_child_inner, pump_native_events};

enum Input {
    Page(u32, Rect, Bundle),
    Command(Command),
    Eof,
    Error(io::Error),
}

fn receive_commands(pipe: &mut impl io::Read, queue: &mpsc::SyncSender<Input>) {
    let mut first = true;
    loop {
        let input = match protocol::receive(pipe) {
            Ok(Some(Command::ShowPage {
                parent,
                bounds,
                bundle,
            })) if first => match bundle.receive_files(pipe) {
                Ok(bundle) => Input::Page(parent, rect(bounds), bundle),
                Err(error) => Input::Error(error),
            },
            Ok(Some(Command::ShowPage { .. })) => {
                Input::Error(io::Error::other("the helper already has a page"))
            }
            Ok(Some(command)) => Input::Command(command),
            Ok(None) => Input::Eof,
            Err(error) => Input::Error(error),
        };
        first = false;
        let done = matches!(
            input,
            Input::Eof | Input::Error(_) | Input::Command(Command::Close)
        );
        if queue.send(input).is_err() || done {
            break;
        }
    }
}

enum View {
    Page(Box<NativeView>),
    #[cfg(feature = "measure")]
    Probe(Box<super::Measurement>),
}

impl View {
    fn native(&self) -> &NativeView {
        match self {
            Self::Page(view) => view,
            #[cfg(feature = "measure")]
            Self::Probe(probe) => probe.view(),
        }
    }

    fn ready(&mut self) -> Result<bool, String> {
        match self {
            Self::Page(view) => view.poll_ready(),
            #[cfg(feature = "measure")]
            Self::Probe(probe) => probe.poll_ready(),
        }
    }
}

fn rect(bounds: protocol::Rect) -> Rect {
    Rect {
        x: bounds.x,
        y: bounds.y,
        width: bounds.width,
        height: bounds.height,
        scale: bounds.scale,
    }
}

fn x11(parent: u32) -> WindowHandle<'static> {
    let raw = RawWindowHandle::Xlib(XlibWindowHandle::new(parent.into()));
    // SAFETY: The app supplied the live X11 window identifier and holds its
    // window for the view. make_child uses only that number, not app memory.
    unsafe { WindowHandle::borrow_raw(raw) }
}

/// Runs the Linux renderer. Stdout is reserved for replies, never diagnostics.
pub fn run_helper() -> ExitCode {
    let (writer, commands) = mpsc::sync_channel(64);
    thread::spawn(move || receive_commands(&mut io::stdin().lock(), &writer));
    let mut out = io::stdout().lock();
    match run(&commands, &mut out) {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            let _ = protocol::send(&mut out, &Event::Failed(reason));
            ExitCode::FAILURE
        }
    }
}

fn run(commands: &mpsc::Receiver<Input>, out: &mut impl io::Write) -> Result<(), String> {
    let Ok(first) = commands.recv() else {
        return Ok(());
    };
    if matches!(first, Input::Eof | Input::Command(Command::Close)) {
        return Ok(());
    }
    if let Input::Error(error) = first {
        return Err(error.to_string());
    }
    // The app may use X11 in a Wayland session. GTK has to use the same X
    // server as the app window, even if a Wayland display is also available.
    gtk::gdk::set_allowed_backends("x11");
    let (links, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let (refused, mut denied) = tokio::sync::mpsc::unbounded_channel();
    let mut view = match first {
        Input::Page(parent, bounds, bundle) => View::Page(Box::new(make_child_inner(
            &Arc::new(bundle),
            links,
            x11(parent),
            bounds,
            Some(refused),
        )?)),
        #[cfg(feature = "measure")]
        Input::Command(Command::Measure { parent, bounds }) => {
            View::Probe(Box::new(super::measure(x11(parent), rect(bounds))?))
        }
        _ => return Err("the page view helper expected a page as its first command".into()),
    };
    let crashed = Rc::new(Cell::new(None));
    let crash = Rc::clone(&crashed);
    view.native()
        .child
        .webview()
        .webview()
        .connect_web_process_terminated(move |_, reason| {
            crash.set(Some(reason));
        });
    let mut ready = false;
    loop {
        match commands.recv_timeout(Duration::from_millis(16)) {
            Ok(Input::Command(Command::SetBounds(bounds))) => view.native().place(rect(bounds))?,
            Ok(Input::Command(Command::SetVisible(visible))) => {
                view.native().set_visible(visible)?
            }
            Ok(Input::Command(Command::ReturnKeyboard)) => view.native().return_keyboard(),
            Ok(Input::Command(Command::Close) | Input::Eof)
            | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Ok(Input::Error(error)) => return Err(error.to_string()),
            Ok(_) => return Err("the page view helper already has a page".into()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        pump_native_events();
        if let Some(reason) = crashed.take() {
            return Err(format!("the WebKit page process terminated: {reason:?}"));
        }
        let mut send = |event| protocol::send(out, &event).map_err(|error| error.to_string());
        if !ready && view.ready()? {
            ready = true;
            send(Event::Ready)?;
        }
        if let Ok(url) = asked.try_recv() {
            send(Event::OpenLink(url))?;
        }
        if let Ok(url) = denied.try_recv() {
            send(Event::NavigationRefused(url))?;
        }
        if view.native().take_keyboard_return() {
            send(Event::KeyboardReturn)?;
        }
        #[cfg(feature = "measure")]
        if let View::Probe(probe) = &mut view
            && let Some(report) = probe.poll_report()
        {
            send(Event::Report(report))?;
        }
    }
}
