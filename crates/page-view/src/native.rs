//! The native child host owns its view and loads only the entry it was made for.

use std::{rc::Rc, sync::Arc};

use alfonso_core::panes::page_view::{Failure, RULES_NOT_APPLIED};
use alfonso_core::wire::page::{Bundle, Network};
use tokio::sync::{mpsc, oneshot};
use wry::raw_window_handle::WindowHandle;

use crate::{address, engine, keyboard::Keyboard};

#[cfg(all(feature = "measure", target_os = "linux"))]
#[path = "keyboard_probe.rs"]
mod keyboard_probe;
#[cfg(feature = "measure")]
#[path = "measure.rs"]
mod measure;
#[cfg(all(feature = "measure", target_os = "linux"))]
pub use keyboard_probe::measure_keyboard;
#[cfg(target_os = "linux")]
#[path = "linux_child.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos_child.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows_child.rs"]
mod platform;
#[cfg(feature = "measure")]
pub use measure::measure_tls;
#[cfg(feature = "measure")]
pub use measure::{Measurement, MeasurementReport, measure};
#[cfg(target_os = "linux")]
#[path = "helper.rs"]
mod helper;
#[cfg(target_os = "linux")]
pub use helper::run_helper;

/// A rectangle in logical coordinates measured from the host's top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    /// Left edge in logical units.
    pub x: f32,
    /// Top edge in logical units.
    pub y: f32,
    /// Width in logical units.
    pub width: f32,
    /// Height in logical units.
    pub height: f32,
    /// Physical pixels per logical unit in the host window.
    pub scale: f32,
}

impl Rect {
    #[cfg(not(target_os = "macos"))]
    fn physical(self) -> (i32, i32, u32, u32) {
        let px = |n: f32| (n * self.scale).round() as i32;
        let (x, y) = (px(self.x), px(self.y));
        let width = px(self.x + self.width).saturating_sub(x).max(1) as u32;
        let height = px(self.y + self.height).saturating_sub(y).max(1) as u32;
        (x, y, width, height)
    }
}

/// A page attached to a native window. The host can move it and govern its
/// visibility, but cannot run code in it or read from its document.
///
/// ```compile_fail
/// fn run(view: &alfonso_page_view::NativeView) {
///     view.evaluate_script("document.title");
/// }
/// ```
pub struct NativeView {
    child: platform::Child,
    _keep: engine::Keep,
    load: Load,
    keyboard: Rc<Keyboard>,
}

enum Load {
    Guarding(oneshot::Receiver<Result<(), String>>, String),
    Showing,
    Failed(String),
}

/// Attaches an initially hidden child and begins installing the load rules.
/// Only the bundle's entry is loaded when the rules are ready. HTTP(S) links
/// are reported to the host, not opened. Call on the window's UI thread and
/// drop the view before closing its parent window.
pub fn make_child(
    bundle: &Arc<Bundle>,
    links: mpsc::UnboundedSender<String>,
    window: WindowHandle<'_>,
    bounds: Rect,
) -> Result<NativeView, String> {
    make_child_inner(
        bundle,
        links,
        window,
        bounds,
        #[cfg(target_os = "linux")]
        None,
    )
}

fn make_child_inner(
    bundle: &Arc<Bundle>,
    links: mpsc::UnboundedSender<String>,
    window: WindowHandle<'_>,
    bounds: Rect,
    #[cfg(target_os = "linux")] refused: Option<mpsc::UnboundedSender<String>>,
) -> Result<NativeView, String> {
    let keyboard = Rc::new(Keyboard::default());
    let (child, keep) = platform::make(
        bundle,
        links,
        window,
        bounds,
        keyboard.clone(),
        #[cfg(target_os = "linux")]
        refused,
    )?;
    let (done, guarded) = oneshot::channel();
    engine::guard_loads(child.webview(), bundle.network != Network::No, done);
    Ok(NativeView {
        child,
        _keep: keep,
        load: Load::Guarding(guarded, address(&bundle.entry)),
        keyboard,
    })
}

/// Turns the native engine's event loop on the host's UI thread. Only Linux
/// has a separate loop; there is nothing to dispatch until a view is made.
pub fn pump_native_events() {
    #[cfg(target_os = "linux")]
    platform::pump();
}

impl NativeView {
    /// Advances preparation. Returns true when the guarded entry has started
    /// loading, false while the rules are pending, or the reason it failed.
    pub fn poll_ready(&mut self) -> Result<bool, String> {
        if let Load::Guarding(guarded, entry) = &mut self.load {
            let guarded = match guarded.try_recv() {
                Ok(outcome) => outcome,
                Err(oneshot::error::TryRecvError::Empty) => return Ok(false),
                Err(oneshot::error::TryRecvError::Closed) => Err(RULES_NOT_APPLIED.into()),
            };
            self.load = match guarded.and_then(|()| {
                self.child
                    .webview()
                    .load_url(entry)
                    .map_err(|error| Failure::Load.words(error))
            }) {
                Ok(()) => Load::Showing,
                Err(reason) => Load::Failed(reason),
            };
        }
        match &self.load {
            Load::Showing => Ok(true),
            Load::Failed(reason) => Err(reason.clone()),
            Load::Guarding(..) => Ok(false),
        }
    }

    /// Moves and sizes the child within its host window.
    pub fn place(&self, bounds: Rect) -> Result<(), String> {
        self.child.place(bounds)
    }

    /// Shows a prepared child without giving it the keyboard, or hides it.
    /// A child whose rules are not ready remains hidden.
    pub fn set_visible(&self, visible: bool) -> Result<(), String> {
        if visible && !matches!(self.load, Load::Showing) {
            return Ok(());
        }
        if !visible {
            self.return_keyboard();
        }
        self.child.set_visible(visible)
    }

    /// Returns the keyboard to the host window if it is in the page.
    pub fn return_keyboard(&self) {
        self.keyboard.cancel();
        self.child.return_keyboard();
    }

    /// Wakes the host when the view has consumed an Escape press and release.
    pub fn set_keyboard_waker(&self, wake: impl Fn() + 'static) {
        self.keyboard.set_waker(wake);
    }

    /// Takes the view's request to return the keyboard, once. The host can
    /// now return native focus and restore the reader's logical focus together.
    pub fn take_keyboard_return(&self) -> bool {
        self.keyboard.take_return()
    }
}

impl Drop for NativeView {
    fn drop(&mut self) {
        self.return_keyboard();
    }
}
