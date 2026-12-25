//! The service the app keeps: the scheduler behind a lock, and a thread for
//! each request that runs.

use crate::{
    DEADLINE, Demand, MAX_DOCUMENT_BYTES, Outcome, Pending, Refused, launch,
    schedule::{self, Admitted, Ended, JobId, Scheduler, ViewerId},
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::Duration,
};

type Wake = Arc<dyn Fn() + Send + Sync>;

/// Runs the renderer for every PDF preview in the app. Keep one per app:
/// the limit on renderers running at once holds per service.
///
/// Dropping it cancels all work: running renderers are killed and reaped
/// in the background, and viewers still held get nothing more.
pub struct Service {
    shared: Arc<Shared>,
}

/// One preview's link to the [`Service`]. Dropping it cancels everything it
/// asked for.
pub struct Viewer {
    shared: Arc<Shared>,
    id: ViewerId,
}

struct Shared {
    state: Mutex<State>,
    /// The renderer program, or none when the app can't tell where it is.
    program: Option<PathBuf>,
    deadline: Duration,
}

struct State {
    scheduler: Scheduler,
    /// How to tell each running request's thread to stop.
    stops: HashMap<JobId, mpsc::Sender<launch::Event>>,
    wakes: HashMap<ViewerId, Wake>,
    closed: bool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        // A panic elsewhere while holding the lock leaves the state as it
        // was between two whole changes, so it is safe to go on with.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The renderer's file name.
const RENDERER: &str = if cfg!(windows) {
    "alfonso-desktop-pdf.exe"
} else {
    "alfonso-desktop-pdf"
};

impl Default for Service {
    fn default() -> Self {
        Self::new()
    }
}

impl Service {
    /// The service for this app, running the renderer installed with it:
    /// in the app bundle's `Contents/Helpers` on macOS, otherwise beside
    /// the app's own program ([`alfonso_own_files`]). When it isn't there, every request ends as
    /// [`Outcome::Unavailable`].
    pub fn new() -> Self {
        Self::start(alfonso_own_files::installed("Helpers", RENDERER), DEADLINE)
    }

    /// A service running `program` as the renderer, with `deadline` for
    /// each run, for tests.
    #[cfg(feature = "test-support")]
    pub fn with_renderer(program: impl Into<PathBuf>, deadline: Duration) -> Self {
        Self::start(Some(program.into()), deadline)
    }

    fn start(program: Option<PathBuf>, deadline: Duration) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(State {
                    scheduler: Scheduler::default(),
                    stops: HashMap::new(),
                    wakes: HashMap::new(),
                    closed: false,
                }),
                program,
                deadline,
            }),
        }
    }

    /// A new viewer. `wake` is called, from another thread, whenever the
    /// viewer gets a result while it had none waiting; the app then calls
    /// [`Viewer::take`].
    ///
    /// `wake` is also called once when the last page request the viewer
    /// cancelled for its open document has ended, so its rows are free,
    /// and nothing else it asked for is on its way to wake it. That call
    /// hands over nothing: the cancelled request's image is dropped. It
    /// tells the app to plan the viewer's pages again with the rows now
    /// free, since [`Viewer::pending`] no longer lists them. There is no
    /// such call after [`Viewer::clear`], after the viewer is dropped or
    /// shown another document, or for a document whose renderer couldn't
    /// start. Cancelling requests that were only waiting to run frees
    /// their rows at once, so [`Viewer::pending`] shows that straight
    /// after [`Viewer::demand`] and no call follows.
    pub fn viewer(&self, wake: impl Fn() + Send + Sync + 'static) -> Viewer {
        let mut state = self.shared.lock();
        let id = state.scheduler.add_viewer();
        state.wakes.insert(id, Arc::new(wake));
        Viewer {
            shared: self.shared.clone(),
            id,
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        state.closed = true;
        let cancelled = state.scheduler.clear_all();
        stop(&state, &cancelled);
    }
}

impl Viewer {
    /// Makes `demand`, for `document`, all this viewer wants from now on.
    /// Requests it no longer names are cancelled and results it no longer
    /// names are dropped. A different `document` (a different allocation,
    /// even of the same bytes) drops everything for the last one.
    ///
    /// Returns at once: the renderer runs on other threads.
    pub fn demand(&self, document: &Arc<Vec<u8>>, demand: Demand) -> Result<(), Refused> {
        if document.is_empty() || document.len() > MAX_DOCUMENT_BYTES {
            return Err(Refused::Document);
        }
        let wanted = schedule::wanted(&demand)?;
        let wakes = {
            let mut state = self.shared.lock();
            if state.closed {
                return Ok(());
            }
            let cancelled = state.scheduler.demand(self.id, document, wanted);
            stop(&state, &cancelled);
            dispatch(&self.shared, &mut state)
        };
        wake_all(wakes);
        Ok(())
    }

    /// Drops everything this viewer asked for, as when its preview is
    /// hidden, and lets go of its document.
    pub fn clear(&self) {
        let wakes = {
            let mut state = self.shared.lock();
            let cancelled = state.scheduler.clear(self.id);
            stop(&state, &cancelled);
            dispatch(&self.shared, &mut state)
        };
        wake_all(wakes);
    }

    /// The results waiting for this viewer, oldest first, all of them for
    /// the document of the latest demand. Taking them lets go of the rows
    /// set aside for them.
    pub fn take(&self) -> Vec<Outcome> {
        let (outcomes, wakes) = {
            let mut state = self.shared.lock();
            let outcomes = state.scheduler.take(self.id);
            let wakes = dispatch(&self.shared, &mut state);
            (outcomes, wakes)
        };
        wake_all(wakes);
        outcomes
    }

    /// The page requests this viewer holds rows for: waiting to run,
    /// running, being stopped, or answered and not yet taken.
    pub fn pending(&self) -> Vec<Pending> {
        self.shared.lock().scheduler.pending(self.id)
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        let mut state = self.shared.lock();
        state.wakes.remove(&self.id);
        let cancelled = state.scheduler.remove_viewer(self.id);
        stop(&state, &cancelled);
    }
}

/// Tells the threads running `cancelled` to stop their renderers.
fn stop(state: &State, cancelled: &[JobId]) {
    for id in cancelled {
        if let Some(stop) = state.stops.get(id) {
            // The thread may have just ended on its own; then there is
            // nothing to stop.
            let _ = stop.send(launch::Event::Cancel);
        }
    }
}

/// Starts a thread for each request that may run now. Returns the wake
/// functions to call once the lock is released.
fn dispatch(shared: &Arc<Shared>, state: &mut State) -> Vec<Wake> {
    let mut wakes = Vec::new();
    if state.closed {
        return wakes;
    }
    while let Some(admitted) = state.scheduler.next() {
        let id = admitted.id;
        let (events, inbox) = mpsc::channel();
        state.stops.insert(id, events.clone());
        let thread_shared = shared.clone();
        let started = thread::Builder::new()
            .name("pdf-renderer".into())
            .spawn(move || run(thread_shared, admitted, events, inbox));
        if started.is_err() {
            state.stops.remove(&id);
            wakes.extend(finish(state, id, Ended::Failed));
        }
    }
    wakes
}

/// Records how request `id` ended, and stops any request that ending
/// cancelled. Returns the wake function to call, if any.
fn finish(state: &mut State, id: JobId, ended: Ended) -> Option<Wake> {
    let viewer = state.scheduler.finish(id, ended);
    let cancelled = state.scheduler.stops();
    stop(state, &cancelled);
    state.wakes.get(&viewer?).cloned()
}

/// Runs one request on its own thread, then records how it ended and
/// starts what may run next.
fn run(
    shared: Arc<Shared>,
    admitted: Admitted,
    events: mpsc::Sender<launch::Event>,
    inbox: mpsc::Receiver<launch::Event>,
) {
    let ended = launch::run(
        shared.program.as_deref(),
        shared.deadline,
        &admitted,
        events,
        &inbox,
    );
    let wakes = {
        let mut state = shared.lock();
        state.stops.remove(&admitted.id);
        let mut wakes: Vec<Wake> = finish(&mut state, admitted.id, ended).into_iter().collect();
        wakes.extend(dispatch(&shared, &mut state));
        wakes
    };
    // The document's bytes are let go before anyone is woken.
    drop(admitted);
    wake_all(wakes);
}

fn wake_all(wakes: Vec<Wake>) {
    for wake in wakes {
        wake();
    }
}
