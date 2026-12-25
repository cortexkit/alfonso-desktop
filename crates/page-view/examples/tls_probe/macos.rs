use std::ptr::NonNull;

use alfonso_page_view::measure_tls;
use objc2::{MainThreadMarker, MainThreadOnly as _, rc::autoreleasepool};
use objc2_app_kit::{NSApplication, NSBackingStoreType, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSDate, NSPoint, NSRect, NSRunLoop, NSSize};
use wry::raw_window_handle::{AppKitWindowHandle, RawWindowHandle, WindowHandle};

use super::BOUNDS;

pub(super) fn run() -> Result<i32, String> {
    autoreleasepool(|_| {
        let mtm = MainThreadMarker::new().ok_or("the TLS probe must run on the main thread")?;
        let app = NSApplication::sharedApplication(mtm);
        app.finishLaunching();
        // SAFETY: AppKit is running on its main thread; the probe owns the window
        // and does not close it while its child is attached.
        let parent = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(
                    NSPoint::new(0., 0.),
                    NSSize::new(BOUNDS.width.into(), BOUNDS.height.into()),
                ),
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        parent.center();
        parent.orderFront(None);
        let content = parent.contentView().ok_or("no AppKit content view")?;
        let raw = RawWindowHandle::AppKit(AppKitWindowHandle::new(NonNull::from(&*content).cast()));
        // SAFETY: The live parent and its content view outlast the probe child.
        let handle = unsafe { WindowHandle::borrow_raw(raw) };
        let run_loop = NSRunLoop::currentRunLoop();
        Ok(measure_tls(handle, BOUNDS, || {
            autoreleasepool(|_| run_loop.runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.01)));
        }))
    })
}
