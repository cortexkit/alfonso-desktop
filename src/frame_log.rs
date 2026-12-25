//! CPU elapsed time for a window redraw, not the time until a frame is visible on the display.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use rune::{FrameStage, FrameStageEvent, StageBoundary};

#[derive(Default)]
struct Frames {
    stack: Vec<Frame>,
    last_log: Option<Instant>,
    omitted: u64,
}

struct Frame {
    started: Instant,
    poll: Duration,
    build: Duration,
    view_started: Option<Instant>,
}

thread_local! {
    // Both Rune's stage callback and the app's poll run on the window thread.
    // A redraw can enter another redraw synchronously. Keep their timings separate.
    static FRAMES: RefCell<Frames> = const { RefCell::new(Frames {
        stack: Vec::new(), last_log: None, omitted: 0,
    }) };
}

pub(crate) fn stage(event: &FrameStageEvent) {
    // Every stage, in a frame or not, also tells the hang watch where the
    // window thread is.
    crate::hang_watch::stage(event);
    if event.seq().is_none() || !matches!(event.stage(), FrameStage::Redraw | FrameStage::View) {
        return;
    }
    FRAMES.with_borrow_mut(|frames| match (event.stage(), event.boundary()) {
        (FrameStage::Redraw, StageBoundary::Begin) => frames.stack.push(Frame {
            started: event.at(),
            poll: Duration::ZERO,
            build: Duration::ZERO,
            view_started: None,
        }),
        (FrameStage::Redraw, StageBoundary::End) => frames.finish(event),
        (FrameStage::View, StageBoundary::Begin) => {
            if let Some(frame) = frames.stack.last_mut() {
                frame.view_started = Some(event.at());
            }
        }
        (FrameStage::View, StageBoundary::End) => {
            if let Some(frame) = frames.stack.last_mut()
                && let Some(started) = frame.view_started.take()
            {
                frame.build += event.at().saturating_duration_since(started);
            }
        }
        _ => {}
    });
}

impl Frames {
    fn finish(&mut self, event: &FrameStageEvent) {
        let Some(frame) = self.stack.pop() else {
            return;
        };
        let at = event.at();
        let total = at.saturating_duration_since(frame.started);
        if total < Duration::from_millis(250) {
            return;
        }
        if self
            .last_log
            .is_some_and(|last| at.saturating_duration_since(last) < Duration::from_secs(1))
        {
            self.omitted = self.omitted.saturating_add(1);
            return;
        }
        self.last_log = Some(at);
        let rest = total.saturating_sub(frame.poll + frame.build);
        alfonso_core::log_line!(
            "frame: {} took {} ms (poll {} ms, build {} ms, the rest {} ms; {} slow frames omitted)",
            event.window().unwrap_or("main"),
            total.as_millis(),
            frame.poll.as_millis(),
            frame.build.as_millis(),
            rest.as_millis(),
            std::mem::take(&mut self.omitted),
        );
    }
}

pub(crate) fn poll(run: impl FnOnce() -> bool) -> bool {
    let active = FRAMES.with_borrow(|frames| !frames.stack.is_empty());
    let started = active.then(Instant::now);
    let changed = run();
    if let Some(started) = started {
        let elapsed = started.elapsed();
        FRAMES.with_borrow_mut(|frames| {
            if let Some(frame) = frames.stack.last_mut() {
                frame.poll += elapsed;
            }
        });
    }
    changed
}
