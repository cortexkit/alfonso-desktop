use alfonso_page_view::{measure_tls, pump_native_events};
use gtk::prelude::*;
use wry::raw_window_handle::{RawWindowHandle, WindowHandle, XlibWindowHandle};

use super::BOUNDS;

pub(super) fn run() -> Result<i32, String> {
    gtk::init().map_err(|error| error.to_string())?;
    let parent = gtk::Window::new(gtk::WindowType::Toplevel);
    parent.set_default_size(BOUNDS.width as i32, BOUNDS.height as i32);
    parent.set_accept_focus(false);
    parent.show();
    let xid = parent
        .window()
        .ok_or("no parent GDK window")?
        .downcast::<gdkx11::X11Window>()
        .map_err(|_| "the TLS probe needs an X11 display")?
        .xid();
    let raw = RawWindowHandle::Xlib(XlibWindowHandle::new(xid));
    // SAFETY: The GTK parent remains live on this thread until the probe drops its child.
    let handle = unsafe { WindowHandle::borrow_raw(raw) };
    Ok(measure_tls(handle, BOUNDS, pump_native_events))
}
