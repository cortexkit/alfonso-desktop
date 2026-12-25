//! A fixed page and X11 input for the keyboard check. Run on a private X server.

use std::{
    ffi::c_ulong,
    ptr,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use alfonso_core::wire::page::{Bundle, Network};
use gtk::prelude::*;
use webkit2gtk::WebViewExt as _;
use wry::{
    WebViewExtUnix as _,
    raw_window_handle::{RawWindowHandle, WindowHandle, XlibWindowHandle},
};
use x11_dl::{keysym, xlib, xtest};

use super::{Rect, make_child, pump_native_events};

const PAGE: &str = r#"<!doctype html><title>0 down, 0 up</title><p>Keyboard probe</p>
<script>
let downs = 0, ups = 0;
function count() { document.title = `${downs} down, ${ups} up`; }
addEventListener('keydown', event => { ++downs; count(); event.preventDefault(); });
addEventListener('keyup', event => { ++ups; count(); event.preventDefault(); });
</script>"#;
const READY: &str = "0 down, 0 up";
const CONTROL: &str = "1 down, 1 up";
const LIMIT: Duration = Duration::from_secs(10);

/// Checks the fixed test page's keyboard handoff on an isolated X11 display.
/// Injects input into the display; run with `xvfb-run`, not on a user's desktop.
/// Prints observations and returns 0 for success, 1 for failure, 2 for no verdict.
pub fn measure_keyboard() -> i32 {
    match run() {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(error) => {
            eprintln!("keyboard probe: {error}");
            2
        }
    }
}

fn run() -> Result<bool, String> {
    gtk::init().map_err(|err| err.to_string())?;
    let x = XTest::open()?;
    let parent = gtk::Window::new(gtk::WindowType::Toplevel);
    parent.set_default_size(400, 250);
    parent.show();
    let parent_xid = parent
        .window()
        .ok_or("no parent GDK window")?
        .downcast::<gdkx11::X11Window>()
        .map_err(|_| "no parent X11 window")?
        .xid();
    let raw = RawWindowHandle::Xlib(XlibWindowHandle::new(parent_xid));
    // SAFETY: `parent` owns the window until after the child is dropped.
    let handle = unsafe { WindowHandle::borrow_raw(raw) };
    let bundle = Arc::new(Bundle::from_files(
        "index.html",
        Network::Yes,
        [(
            "index.html".into(),
            "text/html".into(),
            PAGE.as_bytes().to_vec(),
        )],
    ));
    let (links, _) = tokio::sync::mpsc::unbounded_channel();
    let mut view = make_child(
        &bundle,
        links,
        handle,
        Rect {
            x: 10.,
            y: 10.,
            width: 380.,
            height: 220.,
            scale: 1.,
        },
    )?;
    let deadline = Instant::now() + LIMIT;
    while !view.poll_ready()? {
        if Instant::now() >= deadline {
            return Err("the load rules never answered".into());
        }
        step();
    }
    view.set_visible(true)?;
    let web = view.child.webview().webview();
    let title_is = |title| web.title().as_deref() == Some(title);
    if !wait_until(LIMIT, || title_is(READY)) {
        return Err("the fixed page did not load".into());
    }

    let child = view.child.xid();
    x.click(parent_xid)?;
    if !wait_until(LIMIT, || x.focus() == child) {
        return Err("the click did not give the child X input focus".into());
    }
    x.key(keysym::XK_a, true)?;
    x.key(keysym::XK_a, false)?;
    if !wait_until(LIMIT, || title_is(CONTROL)) {
        return Err(format!(
            "the control key did not reach the page: {:?}",
            web.title()
        ));
    }
    println!(
        "keyboard probe: click focused the X child; ordinary key reached the page (1 down, 1 up)"
    );

    x.key(keysym::XK_Escape, true)?;
    // The hold crosses Xvfb's default repeat delay. A release delivered by
    // auto-repeat must not be mistaken for a physical key-up.
    let returned_early = wait_until(Duration::from_millis(900), || view.take_keyboard_return());
    let focus_while_held = x.focus();
    x.key(keysym::XK_Escape, false)?;
    if returned_early || focus_while_held != child {
        println!("keyboard probe: focus left the page during the hold");
        return Ok(false);
    }
    if !wait_until(LIMIT, || view.take_keyboard_return()) {
        println!(
            "keyboard probe: releasing Escape did not request the keyboard; page title: {:?}",
            web.title()
        );
        return Ok(false);
    }
    view.return_keyboard();
    if !wait_until(LIMIT, || x.focus() == parent_xid) {
        println!("keyboard probe: X input focus did not return to the parent");
        return Ok(false);
    }
    // Give the web process the opportunity to report a leaked release.
    if wait_until(Duration::from_millis(500), || !title_is(CONTROL)) {
        println!(
            "keyboard probe: Escape reached the page; page title: {:?}",
            web.title()
        );
        return Ok(false);
    }
    println!(
        "keyboard probe: Escape held focus until release, then focused the X parent; page still reports 1 down, 1 up"
    );
    Ok(true)
}

fn step() {
    pump_native_events();
    thread::sleep(Duration::from_millis(5));
}

fn wait_until(limit: Duration, mut ready: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        step();
        if ready() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
    }
}

struct XTest {
    api: xlib::Xlib,
    input: xtest::Xf86vmode,
    display: *mut xlib::Display,
}

impl XTest {
    fn open() -> Result<Self, String> {
        let api = xlib::Xlib::open().map_err(|error| error.to_string())?;
        // The bindings crate names its XTEST library `Xf86vmode` by mistake.
        // The type in the `xtest` module loads libXtst and has the XTest calls.
        let input = xtest::Xf86vmode::open().map_err(|error| error.to_string())?;
        // SAFETY: This opens the private test display selected by DISPLAY.
        let display = unsafe { (api.XOpenDisplay)(ptr::null()) };
        if display.is_null() {
            return Err("could not open the X11 display".into());
        }
        let x = Self {
            api,
            input,
            display,
        };
        let (mut event, mut error, mut major, mut minor) = (0, 0, 0, 0);
        // SAFETY: Xlib owns the display and writes four integer results.
        if unsafe {
            (x.input.XTestQueryExtension)(display, &mut event, &mut error, &mut major, &mut minor)
        } == 0
        {
            return Err("the display does not support XTEST".into());
        }
        Ok(x)
    }

    fn focus(&self) -> c_ulong {
        let (mut window, mut revert) = (0, 0);
        // SAFETY: The display is open and Xlib writes into these locals.
        unsafe { (self.api.XGetInputFocus)(self.display, &mut window, &mut revert) };
        window
    }

    fn click(&self, parent: c_ulong) -> Result<(), String> {
        let (mut x, mut y, mut child) = (0, 0, 0);
        // SAFETY: This is the test's live parent. The server sends the click
        // through its usual hit test at a point inside the child page.
        let sent = unsafe {
            let root = (self.api.XDefaultRootWindow)(self.display);
            (self.api.XTranslateCoordinates)(
                self.display,
                parent,
                root,
                70,
                70,
                &mut x,
                &mut y,
                &mut child,
            ) != 0
                && (self.input.XTestFakeMotionEvent)(self.display, -1, x, y, 0) != 0
                && (self.input.XTestFakeButtonEvent)(self.display, 1, 1, 0) != 0
                && (self.input.XTestFakeButtonEvent)(self.display, 1, 0, 0) != 0
        };
        // SAFETY: The test's X connection remains live throughout the run.
        unsafe { (self.api.XSync)(self.display, 0) };
        sent.then_some(())
            .ok_or_else(|| "could not send the click through XTEST".into())
    }

    fn key(&self, symbol: u32, down: bool) -> Result<(), String> {
        // SAFETY: The display resolves a standard keysym to its keycode. The
        // X server routes the test key through the real input focus path.
        let sent = unsafe {
            let keycode = (self.api.XKeysymToKeycode)(self.display, symbol.into());
            let sent = keycode != 0
                && (self.input.XTestFakeKeyEvent)(self.display, keycode.into(), down.into(), 0)
                    != 0;
            (self.api.XSync)(self.display, 0);
            sent
        };
        sent.then_some(())
            .ok_or_else(|| "could not send the key through XTEST".into())
    }
}

impl Drop for XTest {
    fn drop(&mut self) {
        // SAFETY: This is the connection opened by XTest::open.
        unsafe { (self.api.XCloseDisplay)(self.display) };
    }
}
