//! The app's PDF renderer, shared by every PDF preview in every window, and
//! the window waker its answers wake.
//!
//! The renderer is the app's own client (`alfonso_pdf_client::Service`),
//! made the first time a preview needs one: it runs the renderer program
//! installed beside the app, at most two at once across the app. Sample
//! scenes and window tests install the scripted renderer in its place
//! (`crate::panes::pdf::transport::Scripted`); nothing else can.
//!
//! A preview's answers arrive on other threads. Each wakes the main window
//! through Rune's waker, the way every thread of the app does; that window's
//! poll reports the wake ([`Pdf::take_woken`]), so Rune gives every open
//! window a frame, and the window showing the preview takes what arrived in
//! its own poll. No timer and no live daemon link is needed for that.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use rune::Waker;

use crate::panes::pdf::transport::{Renderer, Viewer, Wake};

#[derive(Default)]
pub(crate) struct Pdf {
    renderer: Option<Box<dyn Renderer>>,
    /// Rune's waker for the app's own threads, from setup.
    waker: Option<Waker>,
    /// Set by any viewer's wake until a poll reports it.
    woken: Arc<AtomicBool>,
}

impl Pdf {
    /// Takes the waker Rune gives the app at setup.
    pub(crate) fn start(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    /// Puts the scripted renderer of a sample scene or a window test in
    /// place of the app's own, before any preview takes a viewer.
    pub(crate) fn install(&mut self, renderer: impl Renderer + 'static) {
        self.renderer = Some(Box::new(renderer));
    }

    /// A viewer for one preview. Its wake sets `flag`, which that preview's
    /// poll reads, and wakes the app.
    pub(crate) fn viewer(&mut self, flag: Arc<AtomicBool>) -> Box<dyn Viewer> {
        let woken = self.woken.clone();
        let waker = self.waker.clone();
        let wake: Wake = Arc::new(move || {
            flag.store(true, Ordering::Release);
            woken.store(true, Ordering::Release);
            if let Some(wake) = &waker {
                wake();
            }
        });
        self.renderer
            .get_or_insert_with(|| Box::new(alfonso_pdf_client::Service::new()))
            .viewer(wake)
    }

    /// Has the app polled again, for a preview whose draw found something
    /// to ask the renderer for. Reads start from the poll, never a draw.
    pub(crate) fn wake(&self) {
        if let Some(wake) = &self.waker {
            wake();
        }
    }

    /// Whether any preview was woken since the last call. The poll that
    /// sees it reports a change, which gives the window showing that
    /// preview a frame of its own.
    pub(crate) fn take_woken(&self) -> bool {
        self.woken.swap(false, Ordering::AcqRel)
    }
}
