//! How a preview reaches a PDF renderer: the app's own client, which runs
//! the renderer program installed beside the app, or the scripted renderer
//! that sample scenes and window tests install in its place.
//!
//! Both work alike from the preview's side. A preview takes one viewer,
//! states all it wants now with [`Viewer::demand`], collects what arrived
//! with [`Viewer::take`] once its wake has been called, and lets go of
//! everything with [`Viewer::clear`].

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use alfonso_pdf_client::{Demand, Measure, Outcome, Page, PageSize, Pending, Refused, Render};

/// Called, from any thread, when a viewer has something to collect.
pub(crate) type Wake = Arc<dyn Fn() + Send + Sync>;

/// Something that draws PDFs for the app's previews.
pub(crate) trait Renderer {
    /// A new viewer, whose `wake` is called whenever it has something new
    /// to collect, or the rows a cancelled page held have been let go.
    fn viewer(&self, wake: Wake) -> Box<dyn Viewer>;
}

/// One preview's link to a [`Renderer`]. Dropping it cancels everything it
/// asked for.
pub(crate) trait Viewer {
    /// Makes `demand`, for `document`, all this viewer wants from now on.
    fn demand(&self, document: &Arc<Vec<u8>>, demand: Demand) -> Result<(), Refused>;
    /// Drops everything this viewer asked for.
    fn clear(&self);
    /// The results waiting, oldest first.
    fn take(&self) -> Vec<Outcome>;
    /// The page requests still holding rows.
    fn pending(&self) -> Vec<Pending>;
}

impl Renderer for alfonso_pdf_client::Service {
    fn viewer(&self, wake: Wake) -> Box<dyn Viewer> {
        Box::new(alfonso_pdf_client::Service::viewer(self, move || wake()))
    }
}

impl Viewer for alfonso_pdf_client::Viewer {
    fn demand(&self, document: &Arc<Vec<u8>>, demand: Demand) -> Result<(), Refused> {
        alfonso_pdf_client::Viewer::demand(self, document, demand)
    }

    fn clear(&self) {
        alfonso_pdf_client::Viewer::clear(self);
    }

    fn take(&self) -> Vec<Outcome> {
        alfonso_pdf_client::Viewer::take(self)
    }

    fn pending(&self) -> Vec<Pending> {
        alfonso_pdf_client::Viewer::pending(self)
    }
}

/// How the scripted renderer answers.
#[derive(Clone, Debug)]
pub(crate) enum Script {
    /// A document with pages of these oriented sizes in points. Pages
    /// listed in `broken` can't be drawn.
    Pages {
        sizes: Vec<(f32, f32)>,
        broken: BTreeSet<usize>,
    },
    /// The page sizes can't be read.
    Damaged,
    /// The renderer won't start.
    Missing,
}

/// A stand-in renderer for sample scenes and window tests. It never starts
/// a program: it answers from its [`Script`], drawing each page as white
/// paper with marks that tell its corners and its number apart. With
/// `prompt`, a request is answered while it is made; otherwise requests
/// wait until a test answers them, as a real renderer's answers arrive
/// later from another thread.
#[derive(Clone)]
pub(crate) struct Scripted(Arc<Mutex<Stage>>);

struct Stage {
    script: Script,
    prompt: bool,
    seats: Vec<Arc<Mutex<Seat>>>,
    /// Every demand made, by viewer, in order: for tests.
    #[cfg(test)]
    demands: Vec<(usize, Demand)>,
}

/// One viewer's requests.
#[derive(Default)]
struct Seat {
    wake: Option<Wake>,
    document: Option<Arc<Vec<u8>>>,
    /// Asked for and not started.
    queued: Vec<Work>,
    /// Started and not finished.
    running: Vec<Work>,
    /// Started, then cancelled: they hold their rows until they end.
    stopping: Vec<Work>,
    /// Finished and not yet taken.
    done: Vec<(Work, Outcome)>,
    /// The renderer couldn't start for this document: nothing more comes.
    ended: bool,
    #[cfg(test)]
    dropped: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Work {
    Measure,
    Render { count: u32, page: Page },
}

impl Work {
    fn pending(self) -> Option<Pending> {
        match self {
            Work::Measure => None,
            Work::Render { page, .. } => Some(Pending {
                page: page.page,
                width: page.width,
                rows: page.rows(),
            }),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Scripted {
    pub(crate) fn new(script: Script, prompt: bool) -> Self {
        Self(Arc::new(Mutex::new(Stage {
            script,
            prompt,
            seats: Vec::new(),
            #[cfg(test)]
            demands: Vec::new(),
        })))
    }

    /// A document of `count` pages of these sizes, taken in turn, answered
    /// at once.
    pub(crate) fn pages(sizes: &[(f32, f32)], count: usize, prompt: bool) -> Self {
        let sizes = (0..count).map(|at| sizes[at % sizes.len()]).collect();
        Self::new(
            Script::Pages {
                sizes,
                broken: BTreeSet::new(),
            },
            prompt,
        )
    }
}

/// What tests drive and read of the scripted renderer.
#[cfg(test)]
impl Scripted {
    /// How many viewers have been taken from it.
    pub(crate) fn viewers(&self) -> usize {
        lock(&self.0).seats.len()
    }

    /// Every demand made so far, with the viewer, counted from zero, that
    /// made it.
    pub(crate) fn demands(&self) -> Vec<(usize, Demand)> {
        lock(&self.0).demands.clone()
    }

    /// Changes how it answers from now on.
    pub(crate) fn set_script(&self, script: Script) {
        lock(&self.0).script = script;
    }

    /// Starts the requests waiting, as a renderer takes them up.
    pub(crate) fn start(&self) {
        for seat in self.seats() {
            let mut seat = lock(&seat);
            let queued = std::mem::take(&mut seat.queued);
            seat.running.extend(queued);
        }
    }

    /// Answers every request asked for and not cancelled, for the pages in
    /// `only` when given and the page sizes in any case, in that order.
    /// Each viewer that gets something is woken once, from another thread.
    pub(crate) fn answer(&self, only: Option<&[u32]>) {
        let script = lock(&self.0).script.clone();
        let mut wakes = Vec::new();
        for seat in self.seats() {
            let mut seat = lock(&seat);
            let had = !seat.done.is_empty();
            let mut work: Vec<Work> = std::mem::take(&mut seat.queued);
            work.append(&mut seat.running);
            let picked = |w: &Work| match (w, only) {
                (Work::Render { page, .. }, Some(only)) => only.contains(&page.page),
                _ => true,
            };
            let (now, later): (Vec<Work>, Vec<Work>) = work.into_iter().partition(picked);
            seat.running = later;
            let mut order = now;
            if let Some(only) = only {
                order.sort_by_key(|w| match w {
                    Work::Measure => 0,
                    Work::Render { page, .. } => {
                        1 + only.iter().position(|p| *p == page.page).unwrap_or(0)
                    }
                });
            }
            let mut answered = false;
            for w in order {
                if seat.ended {
                    break;
                }
                let outcome = answer(&script, w);
                if outcome == Outcome::Unavailable {
                    seat.ended = true;
                    seat.done.clear();
                    seat.queued.clear();
                    let running = std::mem::take(&mut seat.running);
                    seat.stopping.extend(running);
                }
                seat.done.push((w, outcome));
                answered = true;
            }
            if answered
                && !had
                && let Some(wake) = seat.wake.clone()
            {
                wakes.push(wake);
            }
        }
        wake_from_another_thread(wakes);
    }

    /// Lets go of the requests that were cancelled while they ran. A viewer
    /// left with nothing on its way is woken, with nothing to take, so it
    /// can plan with the rows now free.
    pub(crate) fn finish_cancelled(&self) {
        let mut wakes = Vec::new();
        for seat in self.seats() {
            let mut seat = lock(&seat);
            let had = !seat.stopping.is_empty();
            seat.stopping.clear();
            let quiet = seat.queued.is_empty() && seat.running.is_empty() && seat.done.is_empty();
            if had
                && quiet
                && !seat.ended
                && let Some(wake) = seat.wake.clone()
            {
                wakes.push(wake);
            }
        }
        wake_from_another_thread(wakes);
    }

    /// Whether every viewer taken from it has been dropped.
    pub(crate) fn all_dropped(&self) -> bool {
        self.seats().iter().all(|seat| lock(seat).dropped)
    }

    /// The page requests each viewer holds now, by viewer.
    pub(crate) fn pending(&self) -> Vec<Vec<Pending>> {
        self.seats()
            .iter()
            .map(|seat| pending(&lock(seat)))
            .collect()
    }

    fn seats(&self) -> Vec<Arc<Mutex<Seat>>> {
        lock(&self.0).seats.clone()
    }
}

/// Calls `wakes` on a thread of their own, as a renderer's answers arrive,
/// and waits until they have run.
#[cfg(test)]
fn wake_from_another_thread(wakes: Vec<Wake>) {
    if wakes.is_empty() {
        return;
    }
    let woke = std::thread::spawn(move || {
        for wake in wakes {
            wake();
        }
    });
    // The wakes only set flags and ask for a frame, so this never waits
    // long; a panic in one is the test's failure.
    woke.join().expect("a viewer's wake ran");
}

fn pending(seat: &Seat) -> Vec<Pending> {
    seat.queued
        .iter()
        .chain(&seat.running)
        .chain(&seat.stopping)
        .chain(seat.done.iter().map(|(w, _)| w))
        .filter_map(|w| w.pending())
        .collect()
}

/// What the script answers to `work`.
fn answer(script: &Script, work: Work) -> Outcome {
    match (script, work) {
        (Script::Missing, _) => Outcome::Unavailable,
        (Script::Damaged, Work::Measure) => Outcome::FileFailed,
        (Script::Pages { sizes, .. }, Work::Measure) => {
            let pages = sizes
                .iter()
                .filter_map(|&(w, h)| PageSize::new(w, h, alfonso_pdf_client::Rotation::None).ok())
                .collect();
            Measure::new(pages).map_or(Outcome::FileFailed, Outcome::Measured)
        }
        (Script::Pages { broken, .. }, Work::Render { page, .. })
            if broken.contains(&(page.page as usize)) =>
        {
            Outcome::PageFailed {
                page: page.page,
                width: page.width,
            }
        }
        (Script::Pages { .. } | Script::Damaged, Work::Render { count, page }) => {
            let rgba = paper(page.page, page.width, page.height);
            Render::new(count, page.page, page.width, page.height, rgba).map_or(
                Outcome::PageFailed {
                    page: page.page,
                    width: page.width,
                },
                Outcome::Rendered,
            )
        }
    }
}

impl Renderer for Scripted {
    fn viewer(&self, wake: Wake) -> Box<dyn Viewer> {
        let seat = Arc::new(Mutex::new(Seat {
            wake: Some(wake),
            ..Seat::default()
        }));
        let mut stage = lock(&self.0);
        stage.seats.push(seat.clone());
        Box::new(ScriptedViewer {
            stage: self.clone(),
            #[cfg(test)]
            at: stage.seats.len() - 1,
            seat,
        })
    }
}

struct ScriptedViewer {
    stage: Scripted,
    #[cfg(test)]
    at: usize,
    seat: Arc<Mutex<Seat>>,
}

impl Viewer for ScriptedViewer {
    fn demand(&self, document: &Arc<Vec<u8>>, demand: Demand) -> Result<(), Refused> {
        if document.is_empty() {
            return Err(Refused::Document);
        }
        #[cfg(test)]
        lock(&self.stage.0).demands.push((self.at, demand.clone()));
        let (prompt, script) = {
            let stage = lock(&self.stage.0);
            (stage.prompt, stage.script.clone())
        };
        let wanted: Vec<Work> = match demand {
            Demand::Measure => vec![Work::Measure],
            Demand::Pages {
                count,
                visible,
                ahead,
            } => visible
                .into_iter()
                .chain(ahead)
                .map(|page| Work::Render { count, page })
                .collect(),
        };
        let wake = {
            let mut seat = lock(&self.seat);
            let same = seat
                .document
                .as_ref()
                .is_some_and(|held| Arc::ptr_eq(held, document));
            if !same {
                seat.document = Some(document.clone());
                seat.ended = false;
                seat.queued.clear();
                seat.done.clear();
                let running = std::mem::take(&mut seat.running);
                seat.stopping.extend(running);
            }
            if seat.ended {
                return Ok(());
            }
            seat.queued.retain(|w| wanted.contains(w));
            seat.done.retain(|(w, _)| wanted.contains(w));
            let (kept, cancelled): (Vec<Work>, Vec<Work>) = std::mem::take(&mut seat.running)
                .into_iter()
                .partition(|w| wanted.contains(w));
            seat.running = kept;
            seat.stopping.extend(cancelled);
            for w in wanted {
                let held = seat.queued.contains(&w)
                    || seat.running.contains(&w)
                    || seat.done.iter().any(|(d, _)| *d == w);
                if !held {
                    seat.queued.push(w);
                }
            }
            if prompt && !seat.queued.is_empty() {
                let had = !seat.done.is_empty();
                for w in std::mem::take(&mut seat.queued) {
                    let outcome = answer(&script, w);
                    if outcome == Outcome::Unavailable {
                        seat.ended = true;
                        seat.done.clear();
                        seat.done.push((w, outcome));
                        break;
                    }
                    seat.done.push((w, outcome));
                }
                (!had).then(|| seat.wake.clone()).flatten()
            } else {
                None
            }
        };
        if let Some(wake) = wake {
            wake();
        }
        Ok(())
    }

    fn clear(&self) {
        let mut seat = lock(&self.seat);
        seat.document = None;
        seat.queued.clear();
        seat.done.clear();
        seat.ended = false;
        let running = std::mem::take(&mut seat.running);
        seat.stopping.extend(running);
    }

    fn take(&self) -> Vec<Outcome> {
        let mut seat = lock(&self.seat);
        std::mem::take(&mut seat.done)
            .into_iter()
            .map(|(_, outcome)| outcome)
            .collect()
    }

    fn pending(&self) -> Vec<Pending> {
        pending(&lock(&self.seat))
    }
}

impl Drop for ScriptedViewer {
    fn drop(&mut self) {
        let mut seat = lock(&self.seat);
        #[cfg(test)]
        {
            seat.dropped = true;
        }
        seat.wake = None;
        seat.queued.clear();
        seat.done.clear();
        seat.running.clear();
        seat.stopping.clear();
    }
}

/// Opaque white paper `width` by `height` pixels for page `page`, counted
/// from zero, with marks a picture can be checked by: a filled square near
/// the top left corner, a bar along the top near the right, a bar down the
/// left near the bottom and nothing near the bottom right, so a page shown
/// turned or mirrored looks wrong; grey lines standing for text; and, near
/// the foot, the page's number in binary as dark (one) and light (zero)
/// squares, so two pages never look alike.
pub(crate) fn paper(page: u32, width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut rgba = vec![255u8; w * h * 4];
    let mut fill = |left: f32, top: f32, right: f32, bottom: f32, grey: u8| {
        let x0 = ((left * width as f32) as usize).min(w);
        let x1 = ((right * width as f32).ceil() as usize).clamp(x0, w);
        let y0 = ((top * height as f32) as usize).min(h);
        let y1 = ((bottom * height as f32).ceil() as usize).clamp(y0, h);
        for y in y0..y1 {
            for pixel in rgba[(y * w + x0) * 4..(y * w + x1) * 4]
                .as_chunks_mut::<4>()
                .0
            {
                pixel[..3].fill(grey);
            }
        }
    };
    let ink = 40;
    fill(
        0.05,
        0.04,
        0.15,
        0.04 + 0.1 * width as f32 / height as f32,
        ink,
    );
    fill(0.72, 0.04, 0.95, 0.055, ink);
    fill(0.05, 0.8, 0.065, 0.96, ink);
    for line in 0..6 {
        let top = 0.2 + 0.07 * line as f32;
        let right = if line % 3 == 2 { 0.6 } else { 0.9 };
        fill(0.12, top, right, top + 0.02, 180);
    }
    let number = page + 1;
    for bit in 0..12 {
        let left = 0.3 + 0.05 * bit as f32;
        let grey = if number >> (11 - bit) & 1 == 1 {
            ink
        } else {
            215
        };
        fill(left, 0.9, left + 0.035, 0.93, grey);
    }
    rgba
}
