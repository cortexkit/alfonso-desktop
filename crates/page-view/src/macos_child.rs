use std::{
    ptr::{self, NonNull},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use alfonso_core::panes::page_view::{Failure, MAIN_THREAD, NEED_APPKIT, NEED_APPKIT_CONTENT};
use alfonso_core::wire::page::Bundle;
use objc2::{
    MainThreadMarker, MainThreadOnly as _, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{
    NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSView, NSWindow,
    NSWindowDidResignKeyNotification, NSWindowOrderingMode,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSPoint, NSRect, NSSize};
use objc2_web_kit::{WKFullscreenState, WKWebView};
use tokio::sync::mpsc;
use wry::raw_window_handle::{RawWindowHandle, WindowHandle};
use wry::{WebView, WebViewExtMacOS as _};

use super::Rect;
use crate::engine;
use crate::keyboard::{Key, Keyboard};

pub(super) struct Child {
    _keyboard: KeyboardMonitor,
    web: WebView,
    content: Retained<NSView>,
    clip: Retained<NSView>,
}

struct KeyboardMonitor {
    events: Retained<AnyObject>,
    resign: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Drop for KeyboardMonitor {
    fn drop(&mut self) {
        // SAFETY: These are the live tokens returned by AppKit and Foundation.
        unsafe {
            NSEvent::removeMonitor(&self.events);
            NSNotificationCenter::defaultCenter().removeObserver(self.resign.as_ref());
        }
    }
}

fn in_page(window: &NSWindow, clip: &NSView) -> bool {
    window.firstResponder().is_some_and(|responder| {
        responder
            .downcast_ref::<NSView>()
            .is_some_and(|view| view.isDescendantOf(clip))
    })
}

fn hook_keyboard(
    mtm: MainThreadMarker,
    window: Retained<NSWindow>,
    clip: Retained<NSView>,
    web: Retained<WKWebView>,
    keyboard: Rc<Keyboard>,
) -> Result<KeyboardMonitor, String> {
    let deactivated = Arc::new(AtomicBool::new(false));
    let lost_key_window = deactivated.clone();
    let host = window.clone();
    let handle = block2::RcBlock::new(move |event: NonNull<NSEvent>| {
        // SAFETY: AppKit calls local monitors on the main thread and the
        // event stays alive throughout the callback.
        let key = unsafe { event.as_ref() };
        if lost_key_window.swap(false, Ordering::Relaxed)
            || !host.isKeyWindow()
            || !in_page(&host, &clip)
        {
            keyboard.cancel();
        }
        if !host.isKeyWindow()
            || key.window(mtm).as_deref() != Some(&*host)
            || !in_page(&host, &clip)
        {
            return event.as_ptr();
        }
        // AppKit's virtual key code for the physical Escape key (kVK_Escape).
        let input = match (key.keyCode(), key.r#type()) {
            (53, NSEventType::KeyDown) => {
                use NSEventModifierFlags as Mods;
                Key::EscapeDown {
                    modified: key.modifierFlags().intersects(
                        Mods::Shift
                            | Mods::Control
                            | Mods::Option
                            | Mods::Command
                            | Mods::Function
                            | Mods::Help
                            | Mods::NumericPad,
                    ),
                    // WebKit's fullscreen window is outside the clip. Also
                    // leave Esc with WebKit during the transition to it.
                    fullscreen: unsafe { web.fullscreenState() }
                        != WKFullscreenState::NotInFullscreen,
                    repeat: key.isARepeat(),
                }
            }
            (53, NSEventType::KeyUp) => Key::EscapeUp,
            _ => Key::Other,
        };
        if keyboard.consume(input) {
            ptr::null_mut()
        } else {
            event.as_ptr()
        }
    });
    // SAFETY: The handler returns either the incoming event or null to stop
    // dispatch, and the window is retained until the monitor is removed.
    let events = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(
            NSEventMask::KeyDown | NSEventMask::KeyUp,
            &handle,
        )
    }
    .ok_or_else(|| Failure::Open.words("AppKit could not monitor the page keyboard"))?;
    let resign = block2::RcBlock::new(move |_: NonNull<NSNotification>| {
        deactivated.store(true, Ordering::Relaxed);
    });
    // SAFETY: Only the specified window posts to this observer. The block
    // captures an atomic flag, so it can be called on the posting thread.
    let resign = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSWindowDidResignKeyNotification),
            Some(&window),
            None,
            &resign,
        )
    };
    Ok(KeyboardMonitor { events, resign })
}

pub(super) fn make(
    bundle: &Arc<Bundle>,
    links: mpsc::UnboundedSender<String>,
    window: WindowHandle<'_>,
    bounds: Rect,
    keyboard: Rc<Keyboard>,
) -> Result<(Child, engine::Keep), String> {
    let RawWindowHandle::AppKit(raw) = window.as_raw() else {
        return Err(NEED_APPKIT.into());
    };
    let mtm = MainThreadMarker::new().ok_or(MAIN_THREAD)?;
    // SAFETY: The borrowed window handle names a live AppKit content view on
    // this thread. Retain it while it parents the clipping view.
    let content = unsafe { Retained::retain(raw.ns_view.as_ptr().cast::<NSView>()) }
        .ok_or(NEED_APPKIT_CONTENT)?;
    let host = content.window().ok_or(NEED_APPKIT_CONTENT)?;
    let (web, keep) = engine::make(
        bundle,
        links,
        |builder| {
            builder
                .with_visible(false)
                .with_focused(false)
                .build_as_child(&window)
                .map_err(|error| Failure::Open.words(error))
        },
        |view| view,
    )?;

    let clip = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
    clip.setWantsLayer(true);
    clip.setHidden(true);
    content.addSubview_positioned_relativeTo(&clip, NSWindowOrderingMode::Above, None);
    // SAFETY: The live, layer-backed view owns this CALayer. Keep the page's
    // paint inside the slot and above the window's drawing, without making
    // the parent window transparent or changing the order of its layers.
    unsafe {
        let layer: *const AnyObject = msg_send![&*clip, layer];
        if let Some(layer) = layer.as_ref() {
            let _: () = msg_send![layer, setMasksToBounds: Bool::YES];
            let _: () = msg_send![layer, setZPosition: 2.0f64];
        }
    }
    let native = web.webview();
    native.removeFromSuperview();
    clip.addSubview(&native);
    native.setHidden(false);
    let monitor = hook_keyboard(mtm, host, clip.clone(), native.into_super(), keyboard);
    let _keyboard = match monitor {
        Ok(monitor) => monitor,
        Err(error) => {
            clip.removeFromSuperview();
            return Err(error);
        }
    };
    let child = Child {
        _keyboard,
        web,
        content,
        clip,
    };
    child.place(bounds)?;
    Ok((child, keep))
}

impl Child {
    pub(super) fn webview(&self) -> &WebView {
        &self.web
    }

    pub(super) fn place(&self, bounds: Rect) -> Result<(), String> {
        let size = NSSize::new(bounds.width.into(), bounds.height.into());
        let parent = self.content.bounds();
        let top = f64::from(bounds.y);
        let y = if self.content.isFlipped() {
            top
        } else {
            parent.size.height - top - size.height
        };
        self.clip.setFrame(NSRect::new(
            NSPoint::new(parent.origin.x + f64::from(bounds.x), parent.origin.y + y),
            size,
        ));
        self.web
            .webview()
            .setFrame(NSRect::new(NSPoint::ZERO, size));
        Ok(())
    }

    pub(super) fn set_visible(&self, visible: bool) -> Result<(), String> {
        self.clip.setHidden(!visible);
        Ok(())
    }

    pub(super) fn return_keyboard(&self) {
        if let Some(window) = self.content.window()
            && in_page(&window, &self.clip)
        {
            window.makeFirstResponder(Some(&self.content));
        }
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        self.clip.removeFromSuperview();
    }
}
