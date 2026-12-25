use std::{cell::Cell, ffi::c_ulong, ptr, rc::Rc, sync::Arc};

use alfonso_core::panes::page_view::{Failure, NEED_X11, NO_GTK_WINDOW, NO_GTK_X11, X11_CONNECT};
use alfonso_core::wire::page::Bundle;
use gtk::gdk::{
    EventType, ModifierType as Mods,
    keys::{Key as Keyval, constants::Escape},
};
use gtk::prelude::*;
use tokio::sync::mpsc;
use wry::raw_window_handle::{RawWindowHandle, WindowHandle};
use wry::{WebView, WebViewBuilder, WebViewBuilderExtUnix as _, WebViewExtUnix as _};
use x11_dl::xlib;

use super::Rect;
use crate::engine;
use crate::keyboard::{Key, Keyboard};

fn key(keyval: Keyval, kind: EventType, mods: Mods, fullscreen: bool) -> Key {
    if keyval != Escape {
        return Key::Other;
    }
    match kind {
        EventType::KeyPress => Key::EscapeDown {
            // Caps Lock and Num Lock are toggles, not chord modifiers.
            modified: mods.intersects(
                Mods::SHIFT_MASK
                    | Mods::CONTROL_MASK
                    | Mods::MOD1_MASK
                    | Mods::MOD3_MASK
                    | Mods::MOD4_MASK
                    | Mods::MOD5_MASK
                    | Mods::SUPER_MASK
                    | Mods::HYPER_MASK
                    | Mods::META_MASK,
            ),
            fullscreen,
            // GDK filters the synthetic releases in X11 auto-repeat pairs.
            // Further downs in the same press leave the decision unchanged.
            repeat: false,
        },
        EventType::KeyRelease => Key::EscapeUp,
        _ => Key::Other,
    }
}

fn hook_keyboard(host: &gtk::Window, web: &webkit2gtk::WebView, keyboard: Rc<Keyboard>) {
    use webkit2gtk::WebViewExt as _;

    let fullscreen = Rc::new(Cell::new(false));
    let entered = fullscreen.clone();
    web.connect_enter_fullscreen(move |_| {
        entered.set(true);
        false
    });
    let left = fullscreen.clone();
    web.connect_leave_fullscreen(move |_| {
        left.set(false);
        false
    });

    let pressed = keyboard.clone();
    web.connect_key_press_event(move |_, event| {
        pressed
            .consume(key(
                event.keyval(),
                EventType::KeyPress,
                event.state(),
                fullscreen.get(),
            ))
            .into()
    });
    let released = keyboard.clone();
    web.connect_key_release_event(move |_, event| {
        released
            .consume(key(
                event.keyval(),
                EventType::KeyRelease,
                event.state(),
                false,
            ))
            .into()
    });
    host.connect_focus_out_event(move |_, _| {
        // GTK3 does not distinguish a repeat after refocus from a new down.
        // If Esc is held across both transitions, it can request a hand-back
        // on release. That does not close the reader and needs no X key grab.
        keyboard.cancel();
        gtk::glib::Propagation::Proceed
    });
}

struct X11 {
    api: xlib::Xlib,
    display: *mut xlib::Display,
    parent: c_ulong,
}

impl X11 {
    fn open(parent: c_ulong) -> Result<Self, String> {
        let api = xlib::Xlib::open().map_err(|e| e.to_string())?;
        // SAFETY: This opens a private connection to the process's X11 display.
        let display = unsafe { (api.XOpenDisplay)(ptr::null()) };
        if display.is_null() {
            return Err(X11_CONNECT.into());
        }
        Ok(Self {
            api,
            display,
            parent,
        })
    }

    fn focus(&self, window: c_ulong) {
        // SAFETY: Both windows are still live on this display; callers only
        // focus on a pointer press or when releasing the child's current focus.
        unsafe {
            (self.api.XSetInputFocus)(
                self.display,
                window,
                xlib::RevertToParent,
                xlib::CurrentTime,
            );
            (self.api.XFlush)(self.display);
        }
    }
}

impl Drop for X11 {
    fn drop(&mut self) {
        // SAFETY: This is the independent connection opened by X11::open.
        unsafe { (self.api.XCloseDisplay)(self.display) };
    }
}

struct Host(gtk::Window);

impl Drop for Host {
    fn drop(&mut self) {
        let display = self.0.display();
        // The app may have destroyed its X11 window already. X11 destroys
        // its children as well, so GTK's last unmap can hit a dead window.
        let x11 = display.clone().downcast::<gdkx11::X11Display>().ok();
        if let Some(x11) = &x11 {
            x11.error_trap_push();
        }
        // GTK queues a window close on its event loop. Unmap the child now
        // so it cannot cover the app after the document has closed.
        self.0.hide();
        display.sync();
        self.0.close();
        // This may be the last view: give the queued close a bounded turn
        // here instead of waiting for another view to pump GTK.
        pump();
        display.sync();
        if let Some(x11) = x11 {
            x11.error_trap_pop_ignored();
        }
    }
}

struct Parent {
    host: Host,
    container: gtk::Box,
    x: Rc<X11>,
}

impl Parent {
    fn new(window: WindowHandle<'_>, bounds: Rect) -> Result<Self, String> {
        let handle = window.as_raw();
        engine::check_window(handle)?;
        let xid = match handle {
            RawWindowHandle::Xlib(parent) => parent.window,
            RawWindowHandle::Xcb(parent) => parent.window.get().into(),
            _ => return Err(NEED_X11.into()),
        };
        gtk::init().map_err(|error| error.to_string())?;
        let x = Rc::new(X11::open(xid)?);
        // A realized GTK toplevel owns a GDK frame clock. Wrapping the
        // app's foreign XID in GDK instead would leave WebKit without one.
        let host = Host(gtk::Window::new(gtk::WindowType::Toplevel));
        host.0.set_decorated(false);
        host.0.set_focus_on_map(false);
        host.0
            .set_default_size(bounds.width.round() as i32, bounds.height.round() as i32);
        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        host.0.add(&container);
        Ok(Self { host, container, x })
    }

    fn embed(self, web: WebView, bounds: Rect, keyboard: Rc<Keyboard>) -> Result<Child, String> {
        self.host.0.realize();
        let gdk = self.host.0.window().ok_or(NO_GTK_WINDOW)?;
        let xid = gdk
            .clone()
            .downcast::<gdkx11::X11Window>()
            .map_err(|_| NO_GTK_X11)?
            .xid();
        gdk.set_override_redirect(true);
        gdk.display().sync();
        let (left, top, _, _) = bounds.physical();
        // SAFETY: These are live XIDs from the same display. Reparent before
        // mapping, so the child cannot appear as its own window on the desktop.
        unsafe {
            (self.x.api.XReparentWindow)(self.x.display, xid, self.x.parent, left, top);
            (self.x.api.XSync)(self.x.display, 0);
        }
        let x = self.x.clone();
        web.webview().connect_button_press_event(move |_, _| {
            // The X server does not give this child input focus on click.
            x.focus(xid);
            gtk::glib::Propagation::Proceed
        });
        hook_keyboard(&self.host.0, &web.webview(), keyboard);
        let child = Child {
            web,
            gdk,
            xid,
            parent: self,
            bounds: Cell::new(bounds),
        };
        child.place(bounds)?;
        Ok(child)
    }
}

pub(super) struct Child {
    web: WebView,
    gdk: gtk::gdk::Window,
    xid: c_ulong,
    parent: Parent,
    bounds: Cell<Rect>,
}

pub(super) fn make(
    bundle: &Arc<Bundle>,
    links: mpsc::UnboundedSender<String>,
    window: WindowHandle<'_>,
    bounds: Rect,
    keyboard: Rc<Keyboard>,
    refused: Option<mpsc::UnboundedSender<String>>,
) -> Result<(Child, engine::Keep), String> {
    let parent = Parent::new(window, bounds)?;
    let (web, keep) = engine::make(
        bundle,
        links,
        refused,
        |builder: WebViewBuilder<'_>| {
            builder
                .with_focused(false)
                .build_gtk(&parent.container)
                .map_err(|error| Failure::Open.words(error))
        },
        |view| view,
    )?;
    Ok((parent.embed(web, bounds, keyboard)?, keep))
}

pub(super) fn pump() {
    if gtk::is_initialized_main_thread() {
        // The app owns the main loop. Bound each turn so WebKit cannot starve it.
        for _ in 0..64 {
            if !gtk::events_pending() {
                break;
            }
            gtk::main_iteration_do(false);
        }
    }
}

impl Child {
    #[cfg(feature = "measure")]
    pub(super) fn xid(&self) -> c_ulong {
        self.xid
    }

    pub(super) fn webview(&self) -> &WebView {
        &self.web
    }

    pub(super) fn place(&self, bounds: Rect) -> Result<(), String> {
        self.bounds.set(bounds);
        let (left, top, width, height) = bounds.physical();
        let x = &self.parent.x;
        // SAFETY: The realized child is still live. These are parent-relative
        // pixel coordinates and the size is never zero.
        unsafe {
            (x.api.XMoveResizeWindow)(x.display, self.xid, left, top, width, height);
            (x.api.XFlush)(x.display);
        }
        Ok(())
    }

    pub(super) fn set_visible(&self, visible: bool) -> Result<(), String> {
        if visible {
            self.parent.host.0.show_all();
            self.gdk.display().sync();
            self.place(self.bounds.get())?;
        } else {
            self.parent.host.0.hide();
            self.gdk.display().sync();
        }
        Ok(())
    }

    pub(super) fn return_keyboard(&self) {
        let x = &self.parent.x;
        let mut focus = 0;
        let mut revert_to = 0;
        // SAFETY: The display is live and Xlib writes to initialized locals.
        unsafe { (x.api.XGetInputFocus)(x.display, &mut focus, &mut revert_to) };
        if focus == self.xid {
            x.focus(x.parent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gtk_key_mapping_hands_back_only_unmodified_non_fullscreen_escape() {
        let keyboard = Keyboard::default();
        let up = key(Escape, EventType::KeyRelease, Mods::empty(), false);
        for modifier in [
            Mods::SHIFT_MASK,
            Mods::CONTROL_MASK,
            Mods::MOD1_MASK,
            Mods::SUPER_MASK,
            Mods::MOD5_MASK,
        ] {
            assert!(!keyboard.consume(key(Escape, EventType::KeyPress, modifier, false)));
            assert!(!keyboard.consume(up));
        }
        assert!(!keyboard.consume(key(Escape, EventType::KeyPress, Mods::empty(), true)));
        assert!(!keyboard.consume(up));
        assert!(!keyboard.take_return());
        assert!(keyboard.consume(key(Escape, EventType::KeyPress, Mods::empty(), false)));
        assert!(keyboard.consume(up));
        assert!(keyboard.take_return());
    }
}
