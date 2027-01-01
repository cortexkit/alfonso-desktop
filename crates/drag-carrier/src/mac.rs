//! Owns the invisible window, not the permission guide drawn under it.

// AppKit's dragging-source callbacks use the names declared by objc2.
#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::io;
use std::process::exit;
use std::ptr::null_mut;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use alfonso_drag_carrier::{
    CHECK_WAIT, COMMAND_LINE, Check, Command, Frame, Frames, Picture, Reply, STILL_WAIT, read_line,
    valid_path, write_line,
};
use dispatch2::DispatchQueue;
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, class, define_class, msg_send, sel};
use objc2_app_kit::{
    NSDragOperation, NSDraggingContext, NSDraggingSession, NSDraggingSource, NSPanel, NSView,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSObjectProtocol, NSString};

#[link(name = "AppKit", kind = "framework")]
#[allow(non_upper_case_globals)]
unsafe extern "C" {
    static NSCalibratedRGBColorSpace: *const AnyObject;
}

thread_local! {
    static PANEL: RefCell<Option<Retained<Panel>>> = const { RefCell::new(None) };
    static TILE: RefCell<Option<Retained<Tile>>> = const { RefCell::new(None) };
}

const FRONT_WAIT: f64 = 0.3;

#[derive(Default)]
struct Answer {
    check: Check,
    send: Option<Sender<bool>>,
}

pub(super) fn run() -> i32 {
    let Some(main) = MainThreadMarker::new() else {
        return 1;
    };
    autoreleasepool(|_| {
        let input = io::stdin();
        let result = read_line(&mut input.lock(), COMMAND_LINE);
        let Ok(Some(Command::Show {
            frames,
            path,
            picture,
            scale,
        })) = result
        else {
            return if matches!(result, Ok(None)) { 0 } else { 1 };
        };
        if !frames.valid() || !valid_path(&path) || !matches!(scale, 1. ..=2.) {
            return 1;
        }
        let answer = Arc::new(Mutex::new(Answer::default()));
        // SAFETY: all window and image creation takes place on the main
        // thread. The input thread below only sends data to that thread.
        unsafe {
            let Some(app) = accessory_app(main) else {
                return 1;
            };
            let Some(image) = image(picture) else {
                return 1;
            };
            let url: Retained<AnyObject> =
                msg_send![class!(NSURL), fileURLWithPath: &*NSString::from_str(&path)];
            let Some(panel) = panel(main, frames) else {
                return 1;
            };
            let tile = Tile::alloc(main).set_ivars(TileState {
                frames: Cell::new(frames),
                url,
                image,
                down: Cell::new(None),
                inside: Cell::new(false),
                dragging: Cell::new(false),
                front: RefCell::new(None),
                answer: answer.clone(),
            });
            let tile: Retained<Tile> = msg_send![super(tile), initWithFrame: local(frames.tile)];
            let _: () = msg_send![&*tile, setAccessibilityElement: false];
            let _: () = msg_send![&*tile, setWantsLayer: true];
            let _: () = msg_send![&*panel, setContentView: &*tile];
            tile.track();
            PANEL.with_borrow_mut(|held| *held = Some(panel.clone()));
            TILE.with_borrow_mut(|held| *held = Some(tile));
            if std::thread::Builder::new()
                .name("drag-input".into())
                .spawn(move || listen(input, answer))
                .is_err()
            {
                return 1;
            }
            let _: () = msg_send![&*app, finishLaunching];
            let _: () = msg_send![&*panel, orderFrontRegardless];
            reply(Reply::Ready {});
            let _: () = msg_send![&*app, run];
        }
        0
    })
}

pub(super) fn accessory_app(_main: MainThreadMarker) -> Option<Retained<AnyObject>> {
    // SAFETY: the marker proves AppKit is being called on its main thread.
    unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let accessory: bool = msg_send![&*app, setActivationPolicy: 1isize];
        accessory.then_some(app)
    }
}

fn listen(input: io::Stdin, answer: Arc<Mutex<Answer>>) {
    let mut input = input.lock();
    let pending = Arc::new(Mutex::new(None));
    loop {
        match read_line(&mut input, COMMAND_LINE) {
            Ok(None | Some(Command::Hide {})) => exit(0),
            Ok(Some(Command::Moved { frames })) if frames.valid() => {
                let first = pending.lock().unwrap().replace(frames).is_none();
                if first {
                    let pending = pending.clone();
                    DispatchQueue::main().exec_async(move || {
                        if let Some(frames) = pending.lock().unwrap().take() {
                            TILE.with_borrow(|tile| {
                                if let Some(tile) = tile {
                                    tile.moved(frames);
                                }
                            });
                        }
                    });
                }
            }
            Ok(Some(command @ (Command::Go {} | Command::Changed {}))) => {
                let mut answer = answer.lock().unwrap();
                let (Some(send), Ok(go)) = (
                    answer.send.take(),
                    answer.check.answer(Instant::now(), command),
                ) else {
                    exit(1)
                };
                if send.send(go).is_err() {
                    exit(1);
                }
            }
            _ => exit(1),
        }
    }
}

fn reply(reply: Reply) {
    if write_line(&mut io::stdout().lock(), reply).is_err() {
        exit(1);
    }
}

fn rect(f: Frame) -> CGRect {
    CGRect::new(CGPoint::new(f.x, f.y), CGSize::new(f.width, f.height))
}

fn local(f: Frame) -> CGRect {
    rect(Frame { x: 0., y: 0., ..f })
}

define_class!(
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "AlfonsoPermissionDragPanel"]
    pub(super) struct Panel;

    impl Panel {
        // The card underneath supplies the keyboard and accessibility target.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool { false }

        #[unsafe(method(accessibilityIsIgnored))]
        fn accessibility_ignored(&self) -> bool { true }
    }
);

pub(super) fn panel(main: MainThreadMarker, frames: Frames) -> Option<Retained<Panel>> {
    // SAFETY: AppKit is running on its main thread; the arguments match
    // NSPanel's initializer and the window is retained for the run loop.
    unsafe {
        let panel: Option<Retained<Panel>> = msg_send![
            Panel::alloc(main), initWithContentRect: rect(frames.tile), styleMask: 1usize << 7,
            backing: 2usize, defer: false
        ];
        let panel = panel?;
        let clear: Retained<AnyObject> = msg_send![class!(NSColor), clearColor];
        let _: () = msg_send![&*panel, setLevel: 21isize];
        let _: () = msg_send![&*panel, setHidesOnDeactivate: false];
        let _: () = msg_send![&*panel, setOpaque: false];
        let _: () = msg_send![&*panel, setHasShadow: false];
        let _: () = msg_send![&*panel, setBackgroundColor: &*clear];
        // AppKit would otherwise let presses through a fully clear window.
        let _: () = msg_send![&*panel, setIgnoresMouseEvents: false];
        let _: () = msg_send![&*panel, setCollectionBehavior: (1usize << 1) | (1 << 8)];
        let _: () = msg_send![&*panel, setAccessibilityElement: false];
        let _: () = msg_send![&*panel, setAccessibilityHidden: true];
        Some(panel)
    }
}

unsafe fn image(picture: Picture) -> Option<Retained<AnyObject>> {
    let bytes = picture.pixels()?;
    let (width, height) = (picture.width as isize, picture.height as isize);
    // Alfonso supplies its drag picture at two pixels per point. AppKit
    // chooses the right backing scale when it draws it on this screen.
    let size = CGSize::new(width as f64 / 2., height as f64 / 2.);
    // SAFETY: a nil plane list asks AppKit to allocate its own bitmap. The
    // checked image data has the exact dimensions and stride passed here.
    unsafe {
        let alloc: Allocated<AnyObject> = msg_send![class!(NSBitmapImageRep), alloc];
        let bitmap: Option<Retained<AnyObject>> = msg_send![alloc,
            initWithBitmapDataPlanes: null_mut::<*mut u8>(), pixelsWide: width, pixelsHigh: height,
            bitsPerSample: 8isize, samplesPerPixel: 4isize, hasAlpha: true, isPlanar: false,
            colorSpaceName: NSCalibratedRGBColorSpace, bitmapFormat: 2usize,
            bytesPerRow: width * 4, bitsPerPixel: 32isize
        ];
        let bitmap = bitmap?;
        let dest: *mut u8 = msg_send![&*bitmap, bitmapData];
        if dest.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), dest, bytes.len());
        let srgb: Retained<AnyObject> = msg_send![class!(NSColorSpace), sRGBColorSpace];
        let bitmap: Option<Retained<AnyObject>> =
            msg_send![&*bitmap, bitmapImageRepByRetaggingWithColorSpace: &*srgb];
        let bitmap = bitmap?;
        let _: () = msg_send![&*bitmap, setSize: size];
        let alloc: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        let image: Retained<AnyObject> = msg_send![alloc, initWithSize: size];
        let _: () = msg_send![&*image, addRepresentation: &*bitmap];
        Some(image)
    }
}

struct TileState {
    frames: Cell<Frames>,
    url: Retained<AnyObject>,
    image: Retained<AnyObject>,
    down: Cell<Option<CGPoint>>,
    inside: Cell<bool>,
    dragging: Cell<bool>,
    /// The program that was in front when the drag began.
    front: RefCell<Option<Retained<AnyObject>>>,
    answer: Arc<Mutex<Answer>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "AlfonsoPermissionDragTile"]
    #[ivars = TileState]
    struct Tile;

    unsafe impl NSObjectProtocol for Tile {}

    unsafe impl NSDraggingSource for Tile {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn draggingSession_sourceOperationMaskForDraggingContext(
            &self, _session: &NSDraggingSession, _context: NSDraggingContext,
        ) -> NSDragOperation {
            NSDragOperation::Copy | NSDragOperation::Link
        }

        #[unsafe(method(draggingSession:willBeginAtPoint:))]
        fn draggingSession_willBeginAtPoint(&self, _session: &NSDraggingSession, _point: CGPoint) {
            reply(Reply::Began {});
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn draggingSession_endedAtPoint_operation(
            &self, _session: &NSDraggingSession, _point: CGPoint, operation: NSDragOperation,
        ) {
            self.ivars().dragging.set(false);
            reply(Reply::Ended { accepted: !operation.is_empty() });
            self.place(self.ivars().frames.get().tile);
            self.give_back();
            // macOS may still be bringing this program forward.
            // SAFETY: the delayed selector runs on AppKit's main loop, on a
            // view that lives as long as the program.
            let _: () = unsafe { msg_send![self, performSelector: sel!(giveBackTheFront:),
                withObject: None::<&AnyObject>, afterDelay: FRONT_WAIT] };
        }
    }

    impl Tile {
        #[unsafe(method(giveBackTheFront:))]
        fn give_back_the_front(&self, _unused: Option<&AnyObject>) { self.give_back(); }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&AnyObject>) -> bool { true }

        #[unsafe(method(resetCursorRects))]
        fn cursor(&self) {
            // SAFETY: this is NSView's main-thread cursor reset callback.
            unsafe {
                let cursor: Retained<AnyObject> = msg_send![class!(NSCursor), pointingHandCursor];
                let bounds: CGRect = msg_send![self, bounds];
                let _: () = msg_send![self, addCursorRect: bounds, cursor: &*cursor];
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn entered(&self, _event: &AnyObject) { self.hover(true); }

        #[unsafe(method(mouseExited:))]
        fn exited(&self, _event: &AnyObject) { self.hover(false); }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &AnyObject) {
            if !self.ivars().dragging.get() {
                self.ivars().down.set(Some(point(event)));
                reply(Reply::Pressed {});
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &AnyObject) {
            if self.ivars().down.take().is_none() { return; }
            let p = point(event);
            let tile = self.ivars().frames.get().tile;
            let inside = (0. ..=tile.width).contains(&p.x) && (0. ..=tile.height).contains(&p.y);
            reply(if inside { Reply::Clicked {} } else { Reply::Out {} });
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &AnyObject) {
            let Some(down) = self.ivars().down.get() else { return };
            let p = point(event);
            if (down.x - p.x).hypot(down.y - p.y) <= 3.99 { return; }
            self.ivars().down.set(None);
            self.begin(event, p);
        }

        #[unsafe(method(showStillTile:))]
        fn show_still_tile(&self, _unused: Option<&AnyObject>) {
            self.place(self.ivars().frames.get().tile);
            PANEL.with_borrow(|panel| {
                if let Some(panel) = panel {
                    // SAFETY: this delayed selector runs on AppKit's main loop.
                    let _: () = unsafe { msg_send![&**panel, orderFrontRegardless] };
                }
            });
        }
    }
);

fn point(event: &AnyObject) -> CGPoint {
    // SAFETY: AppKit hands these callbacks an NSEvent.
    unsafe { msg_send![event, locationInWindow] }
}

impl Tile {
    /// macOS makes the source of a drag that lasts longer than a moment the
    /// active program. Its window takes no keys, so Return would do nothing in
    /// the window that just received the drop until somebody clicks into it.
    fn give_back(&self) {
        let front = self.ivars().front.borrow();
        let Some(front) = &*front else { return };
        // SAFETY: NSApplication and NSRunningApplication are used on the main
        // thread. Yielding exists since macOS 14; before it, the active
        // program could always activate another one.
        unsafe {
            let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
            let active: bool = msg_send![&*app, isActive];
            let gone: bool = msg_send![&**front, isTerminated];
            if !active || gone || self.ivars().dragging.get() {
                return;
            }
            let yields: bool =
                msg_send![&*app, respondsToSelector: sel!(yieldActivationToApplication:)];
            if yields {
                let _: () = msg_send![&*app, yieldActivationToApplication: &**front];
            }
            let _: bool = msg_send![&**front, activateWithOptions: 0usize];
        }
    }

    fn track(&self) {
        // SAFETY: the tracking area is attached to its main-thread view.
        unsafe {
            let alloc: Allocated<AnyObject> = msg_send![class!(NSTrackingArea), alloc];
            let bounds: CGRect = msg_send![self, bounds];
            let area: Retained<AnyObject> = msg_send![alloc, initWithRect: bounds,
                options: 1usize | (1 << 7) | (1 << 9), owner: self, userInfo: None::<&AnyObject>];
            let _: () = msg_send![self, addTrackingArea: &*area];
        }
    }

    fn hover(&self, inside: bool) {
        let changed = self.ivars().inside.replace(inside) != inside;
        if changed && self.ivars().down.get().is_none() && !self.ivars().dragging.get() {
            reply(if inside {
                Reply::Over {}
            } else {
                Reply::Out {}
            });
        }
    }

    fn place(&self, frame: Frame) {
        PANEL.with_borrow(|panel| {
            if let Some(panel) = panel {
                // SAFETY: the panel is only accessed on AppKit's main thread.
                let _: () = unsafe { msg_send![&**panel, setFrame: rect(frame), display: true] };
            }
        });
    }

    fn moved(&self, frames: Frames) {
        self.ivars().frames.set(frames);
        if self.ivars().dragging.get() {
            return;
        }
        if self.ivars().down.take().is_some() {
            reply(Reply::Out {});
        }
        PANEL.with_borrow(|panel| {
            if let Some(panel) = panel {
                // SAFETY: AppKit's panel and delayed selectors live on the
                // main loop. Cancel the previous placement before rearming.
                unsafe {
                    let _: () = msg_send![&**panel, orderOut: None::<&AnyObject>];
                    let show = sel!(showStillTile:);
                    let _: () = msg_send![class!(NSObject), cancelPreviousPerformRequestsWithTarget: self,
                        selector: show, object: None::<&AnyObject>];
                    let _: () = msg_send![self, performSelector: show, withObject: None::<&AnyObject>,
                        afterDelay: STILL_WAIT.as_secs_f64()];
                }
            }
        });
    }

    fn begin(&self, event: &AnyObject, point: CGPoint) {
        let (send, receive) = channel();
        let started = Instant::now();
        {
            let mut answer = self.ivars().answer.lock().unwrap();
            answer.check.begin(started);
            answer.send = Some(send);
        }
        reply(Reply::Check {});
        match receive.recv_timeout(CHECK_WAIT.saturating_sub(started.elapsed())) {
            Ok(true) if started.elapsed() < CHECK_WAIT => {}
            Ok(false) => exit(0),
            _ => exit(1),
        }
        self.ivars().dragging.set(true);
        // SAFETY: both are AppKit's own shared objects, read on the main thread.
        *self.ivars().front.borrow_mut() = unsafe {
            let workspace: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
            msg_send![&*workspace, frontmostApplication]
        };
        // SAFETY: the NSEvent is still in its mouseDragged callback, and
        // NSURL conforms to NSPasteboardWriting. All objects stay on the main
        // thread and the dragging session owns its item when this call returns.
        unsafe {
            let alloc: Allocated<AnyObject> = msg_send![class!(NSDraggingItem), alloc];
            let item: Retained<AnyObject> =
                msg_send![alloc, initWithPasteboardWriter: &*self.ivars().url];
            let size: CGSize = msg_send![&*self.ivars().image, size];
            let frame = CGRect::new(
                CGPoint::new(point.x - size.width / 2., point.y - size.height / 2.),
                size,
            );
            let _: () = msg_send![&*item, setDraggingFrame: frame, contents: &*self.ivars().image];
            let items: Retained<AnyObject> = msg_send![class!(NSArray), arrayWithObject: &*item];
            let source: &ProtocolObject<dyn NSDraggingSource> = ProtocolObject::from_ref(self);
            let _: Retained<AnyObject> = msg_send![self, beginDraggingSessionWithItems: &*items, event: event, source: source];
        }
        // AppKit places the drag picture using the starting window frame.
        // Growing first would displace the picture from the pointer.
        if self.ivars().dragging.get() {
            self.place(self.ivars().frames.get().card);
        }
    }
}
