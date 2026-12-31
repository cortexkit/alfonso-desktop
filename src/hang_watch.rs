//! Says in the log where the window thread is stuck when it stops answering.
//!
//! The slow-frame line (`frame_log.rs`) is written when a frame finishes, so
//! a frame that never finishes leaves nothing behind. Here the window thread
//! notes which part of its work it has entered, and when, with one atomic
//! store. The watchdog reads that word once a second and samples the window
//! thread's CPU clock while it is active. A part that has lasted 5 s is
//! written to the log, again at 15 s and 60 s, and once more with the whole
//! time when the window thread moves on (`watch.rs`). A stuck poll can also
//! report how many arrivals it took from each producer. The watching thread
//! never touches the app's state or the window.
//!
//! The parts come from Rune's event loop (`App::on_event_loop`: when it
//! wakes, when it goes to sleep, and each event it handles, by kind), from
//! Rune's frame stages (`App::on_frame_stage`, which `frame_log::stage`
//! passes on), from the app's own poll and key and focus handlers, and on
//! macOS also from the run loop's own sleeps and wakes. A frame's stages
//! nest inside the redraw event that runs it. The time between a wake and
//! the next sleep outside any event is timed too; once the loop has gone to
//! sleep, the thread is resting, and that is never a hang.

use std::cell::RefCell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rune::{
    EventLoopActivity, EventLoopEvent, FrameStage, FrameStageEvent, LoopEventKind, StageBoundary,
};

mod cpu;
#[cfg(target_os = "macos")]
mod macos;
mod watch;

/// A part of the window thread's work, as the log names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Part {
    /// Waiting for the system to hand over an event: the event loop went to
    /// sleep and hasn't woken since. Until anything has said whether it
    /// sleeps, all time outside the parts below counts as this. Never timed.
    Waiting,
    /// Between the event loop waking and its next sleep, in none of the
    /// events or parts below: the loop's own work around its events.
    Outside,
    /// Inside a frame but in none of Rune's stages below: its pacing and
    /// bookkeeping.
    Frame,
    DisplayLink,
    Acquire,
    /// Rune's runtime step outside the stages nested in it: the queued input
    /// and the handlers it runs.
    Runtime,
    /// The app's poll (`windows::poll`), outside its arrivals.
    Poll,
    /// Taking what the data threads sent (`Live::take_at`).
    Arrivals,
    View,
    Commit,
    Layout,
    Text,
    Glyphs,
    Paint,
    Apply,
    Upload,
    Encode,
    Submit,
    Present,
    TextWarm,
    FontFallback,
    /// A stage a newer Rune names that this list doesn't know.
    OtherStage,
    /// The app's key handlers (`on_key_capture`, `on_key`).
    Key,
    /// The app's handler for a window becoming active or not.
    Focus,
    /// The event loop's events, as Rune's event-loop hook names their kinds
    /// (`LoopEventKind`). Rune doesn't say which window an event is for.
    EventResize,
    EventScale,
    EventKey,
    EventPointer,
    /// A window's redraw event, outside the frame it runs (`Part::Frame`
    /// and the stages inside it).
    EventRedraw,
    /// Any other window event: focus, move, close, dropped files.
    EventWindow,
    EventDisplays,
    /// A wake sent to the event loop: the app's, a timer's, a request from
    /// another thread.
    EventWake,
    /// A kind of event a newer Rune names that this list doesn't know.
    EventOther,
}

/// Every part, in the order of its number in the record.
const PARTS: [Part; 33] = [
    Part::Waiting,
    Part::Outside,
    Part::Frame,
    Part::DisplayLink,
    Part::Acquire,
    Part::Runtime,
    Part::Poll,
    Part::Arrivals,
    Part::View,
    Part::Commit,
    Part::Layout,
    Part::Text,
    Part::Glyphs,
    Part::Paint,
    Part::Apply,
    Part::Upload,
    Part::Encode,
    Part::Submit,
    Part::Present,
    Part::TextWarm,
    Part::FontFallback,
    Part::OtherStage,
    Part::Key,
    Part::Focus,
    Part::EventResize,
    Part::EventScale,
    Part::EventKey,
    Part::EventPointer,
    Part::EventRedraw,
    Part::EventWindow,
    Part::EventDisplays,
    Part::EventWake,
    Part::EventOther,
];

impl Part {
    /// Where the log line says the window thread is, after how long it has
    /// been there: "in layout", "outside any event, …".
    pub(crate) fn name(self) -> &'static str {
        match self {
            Part::Waiting => "while waiting for events",
            Part::Outside => "outside any event, between wake and sleep",
            Part::Frame => "in a frame, between Rune’s stages",
            Part::DisplayLink => "in asking the display link when to draw",
            Part::Acquire => "in taking a surface to draw into",
            Part::Runtime => "in the frame’s input and its handlers",
            Part::Poll => "in the app’s poll",
            Part::Arrivals => "in taking what the data threads sent",
            Part::View => "in building the view",
            Part::Commit => "in committing the built view",
            Part::Layout => "in layout",
            Part::Text => "in shaping text",
            Part::Glyphs => "in drawing glyphs into the atlas",
            Part::Paint => "in painting",
            Part::Apply => "in applying layout, scroll and focus",
            Part::Upload => "in uploading to the GPU",
            Part::Encode => "in encoding draw commands",
            Part::Submit => "in submitting to the GPU",
            Part::Present => "in presenting to the display",
            Part::TextWarm => "in preparing text",
            Part::FontFallback => "in looking up a fallback font",
            Part::OtherStage => "in another of Rune’s stages",
            Part::Key => "in the app’s key handler",
            Part::Focus => "in the app’s focus handler",
            Part::EventResize => "in a resize",
            Part::EventScale => "in a scale change",
            Part::EventKey => "in a key event",
            Part::EventPointer => "in a pointer event",
            Part::EventRedraw => "in a redraw event, outside its frame",
            Part::EventWindow => "in a window event",
            Part::EventDisplays => "in a display change",
            Part::EventWake => "in a wake sent to the event loop",
            Part::EventOther => "in another kind of event",
        }
    }

    /// Whether a long stay in this part is a hang. Waiting for events is rest.
    fn timed(self) -> bool {
        self != Part::Waiting
    }

    /// The part Rune's frame stage `stage` is.
    fn of(stage: FrameStage) -> Part {
        match stage {
            FrameStage::Redraw => Part::Frame,
            FrameStage::DisplayLink => Part::DisplayLink,
            FrameStage::Acquire => Part::Acquire,
            FrameStage::Runtime => Part::Runtime,
            FrameStage::View => Part::View,
            FrameStage::Commit => Part::Commit,
            FrameStage::Layout => Part::Layout,
            FrameStage::Text => Part::Text,
            FrameStage::GlyphAtlas => Part::Glyphs,
            FrameStage::Paint => Part::Paint,
            FrameStage::Apply => Part::Apply,
            FrameStage::Upload => Part::Upload,
            FrameStage::Encode => Part::Encode,
            FrameStage::Submit => Part::Submit,
            FrameStage::Present => Part::Present,
            FrameStage::TextWarm => Part::TextWarm,
            FrameStage::SystemFontFallback => Part::FontFallback,
            _ => Part::OtherStage,
        }
    }

    /// The part an event of Rune's kind `kind` is.
    fn of_event(kind: LoopEventKind) -> Part {
        match kind {
            LoopEventKind::Resize => Part::EventResize,
            LoopEventKind::ScaleChange => Part::EventScale,
            LoopEventKind::Key => Part::EventKey,
            LoopEventKind::Pointer => Part::EventPointer,
            LoopEventKind::Redraw => Part::EventRedraw,
            LoopEventKind::Window => Part::EventWindow,
            LoopEventKind::Displays => Part::EventDisplays,
            LoopEventKind::User => Part::EventWake,
            _ => Part::EventOther,
        }
    }
}

/// The number the record gives the main window. A window opened beside it
/// is numbered as its key (`state::window::shared_key`) numbers it, from 2.
const MAIN_WINDOW: u16 = u16::MAX;

/// The number the record gives the window with Rune's key `key`; no key is
/// the main window, as in the app's hooks. 0 is a part outside any window,
/// or a key this doesn't know.
fn window_number(key: Option<&str>) -> u16 {
    match key {
        None => MAIN_WINDOW,
        Some(key) if key == crate::state::window::MAIN => MAIN_WINDOW,
        Some(key) => key
            .strip_prefix("window-")
            .and_then(|number| number.parse().ok())
            .filter(|&number| number != MAIN_WINDOW)
            .unwrap_or(0),
    }
}

/// How the log names the window numbered `number`: by Rune's key, as the
/// slow-frame line does.
fn window_name(number: u16) -> String {
    match number {
        0 => "window thread".to_owned(),
        MAIN_WINDOW => crate::state::window::MAIN.to_owned(),
        number => crate::state::window::shared_key(u64::from(number)),
    }
}

/// How many low bits of the record hold the time a part was entered, in
/// milliseconds after the board's anchor: 34 years.
const SINCE_BITS: u32 = 40;
const SINCE_MASK: u64 = (1 << SINCE_BITS) - 1;

/// One part the window thread entered, as one word: the window in the top
/// 16 bits, the part's number in the next 8, and when it was entered in the
/// rest. One word, so the watching thread never reads a part with another
/// part's time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    window: u16,
    part: Part,
    since_ms: u64,
}

impl Entry {
    fn pack(self) -> u64 {
        (u64::from(self.window) << 48)
            | (u64::from(self.part as u8) << SINCE_BITS)
            | (self.since_ms & SINCE_MASK)
    }

    fn unpack(word: u64) -> Entry {
        let part = PARTS
            .get(((word >> SINCE_BITS) & 0xff) as usize)
            .copied()
            .unwrap_or(Part::Waiting);
        Entry {
            window: (word >> 48) as u16,
            part,
            since_ms: word & SINCE_MASK,
        }
    }
}

/// Where the window thread writes its part, and the instant every time in
/// it counts from.
struct Board {
    word: AtomicU64,
    anchor: Instant,
    #[cfg(any(feature = "tooling", test))]
    arrivals: crate::poll_log::HangArrivals,
}

impl Board {
    fn new(anchor: Instant) -> Board {
        Board {
            word: AtomicU64::new(
                Entry {
                    window: 0,
                    part: Part::Waiting,
                    since_ms: 0,
                }
                .pack(),
            ),
            anchor,
            #[cfg(any(feature = "tooling", test))]
            arrivals: crate::poll_log::HangArrivals::default(),
        }
    }

    /// Milliseconds from the anchor to `at`.
    fn ms(&self, at: Instant) -> u64 {
        u64::try_from(at.saturating_duration_since(self.anchor).as_millis()).unwrap_or(u64::MAX)
    }
}

static BOARD: OnceLock<Board> = OnceLock::new();

/// How many parts can be open inside each other. Rune's events and stages
/// nest a few deep (a redraw event, its frame, the frame's runtime step,
/// layout, text); a deeper nesting is counted, not kept, and the part
/// outside it is named meanwhile.
const DEPTH: usize = 32;

/// Whether the event loop is resting, as Rune's event-loop hook, and on
/// macOS the run loop's own observers, last said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Loop {
    /// Nothing has said yet: the time outside every part counts as rest.
    Unknown,
    /// Woke, and hasn't gone to sleep since.
    Awake,
    /// Went to sleep with this many parts open. A loop the system runs
    /// inside an event (a modal dialog's, or Windows' while a window is
    /// dragged by its frame) sleeps with that event still open. The thread
    /// rests whenever it is back at this depth; once a part open at the
    /// sleep has ended, that inner loop is over, and the thread is busy in
    /// the loop around it.
    Asleep(usize),
}

/// The parts open on the window thread, innermost last.
struct Track {
    /// The board this thread writes to: only the watched window thread has one.
    board: Option<&'static Board>,
    parts: [(Part, u16); DEPTH],
    open: usize,
    event_loop: Loop,
    /// Whether the macOS run loop's sleeps are observed (from the first
    /// frame), so its wakes are written: until then a wake it reports
    /// could not be followed by a sleep that puts the thread to rest again.
    loop_watched: bool,
    /// The last activity Rune's event-loop hook reported, and when. Every
    /// window's hook hears the whole loop, so with several windows open
    /// each activity comes once per window, one call straight after the
    /// other with the same time; it is taken once.
    last_loop: Option<(EventLoopActivity, Instant)>,
}

thread_local! {
    static TRACK: RefCell<Track> = const {
        RefCell::new(Track {
            board: None,
            parts: [(Part::Waiting, 0); DEPTH],
            open: 0,
            event_loop: Loop::Unknown,
            loop_watched: false,
            last_loop: None,
        })
    };
}

/// The app has quit, and the window thread may still wait for a while for the
/// last thing it does. Nothing is drawn any more, so that wait is no hang.
/// Call it on the window thread, from the event loop's last call.
pub(crate) fn rest() {
    with_track(|track, board| track.sleep(board, Instant::now()));
}

/// Runs `f` on this thread's track, if this is the watched window thread.
/// A borrow that is already held (never expected: nothing here calls out)
/// or a thread that is ending skips it rather than panicking, since some of
/// these calls come from the system's run loop.
fn with_track<T>(f: impl FnOnce(&mut Track, &'static Board) -> T) -> Option<T> {
    TRACK
        .try_with(|track| {
            let mut track = track.try_borrow_mut().ok()?;
            let board = track.board?;
            Some(f(&mut track, board))
        })
        .ok()
        .flatten()
}

impl Track {
    fn write(board: &Board, window: u16, part: Part, at: Instant) {
        let entry = Entry {
            window,
            part,
            since_ms: board.ms(at),
        };
        board.word.store(entry.pack(), Ordering::Relaxed);
    }

    /// Enters `part` inside whatever is open.
    fn begin(&mut self, board: &Board, part: Part, window: u16, at: Instant) {
        if let Some(slot) = self.parts.get_mut(self.open) {
            *slot = (part, window);
        }
        self.open += 1;
        if self.open <= DEPTH {
            #[cfg(any(feature = "tooling", test))]
            if part == Part::Poll {
                board
                    .arrivals
                    .reset(|| Track::write(board, window, part, at));
                return;
            }
            Track::write(board, window, part, at);
        }
    }

    /// Leaves `part`, and the thread is in what was open around it again,
    /// from `at`. A part that ends without being the innermost one closes
    /// what was left open inside it; one that isn't open changes nothing.
    fn end(&mut self, board: &Board, part: Part, at: Instant) {
        if self.open > DEPTH {
            self.open -= 1;
            self.leave_inner_loop();
            return;
        }
        let Some(at_depth) = self.parts[..self.open]
            .iter()
            .rposition(|&(open, _)| open == part)
        else {
            return;
        };
        self.open = at_depth;
        self.leave_inner_loop();
        let (part, window) = self.here();
        Track::write(board, window, part, at);
    }

    /// A loop that went to sleep inside a part that has now ended ran inside
    /// that part, and is over: the thread is busy in the loop around it.
    fn leave_inner_loop(&mut self) {
        if matches!(self.event_loop, Loop::Asleep(depth) if depth > self.open) {
            self.event_loop = Loop::Awake;
        }
    }

    /// Where the thread is with what is open now: resting if the loop went
    /// to sleep at this depth, else in the innermost open part, else
    /// outside any event if the loop is awake.
    fn here(&self) -> (Part, u16) {
        if self.event_loop == Loop::Asleep(self.open) {
            return (Part::Waiting, 0);
        }
        match self.open.checked_sub(1) {
            Some(inner) => self.parts[inner.min(DEPTH - 1)],
            None if self.event_loop == Loop::Awake => (Part::Outside, 0),
            None => (Part::Waiting, 0),
        }
    }

    /// The event loop woke: busy in what is open, or outside any event.
    fn wake(&mut self, board: &Board, at: Instant) {
        self.event_loop = Loop::Awake;
        let (part, window) = self.here();
        Track::write(board, window, part, at);
    }

    /// The event loop is going to sleep. Resting whatever is open: a loop
    /// that sleeps inside an event, as a modal dialog's does, is resting,
    /// not stuck in that event.
    fn sleep(&mut self, board: &Board, at: Instant) {
        self.event_loop = Loop::Asleep(self.open);
        Track::write(board, 0, Part::Waiting, at);
    }

    /// What Rune's event-loop hook reported: the loop woke or is going to
    /// sleep, or began or ended an event, which opens and closes a part
    /// like the frame stages do.
    fn loop_activity(&mut self, board: &Board, activity: EventLoopActivity, at: Instant) {
        if self.last_loop == Some((activity, at)) {
            return;
        }
        self.last_loop = Some((activity, at));
        match activity {
            EventLoopActivity::Wake => self.wake(board, at),
            EventLoopActivity::Sleep => self.sleep(board, at),
            // Rune doesn't say which window an event is for, so it is the
            // window thread's.
            EventLoopActivity::Begin(kind) => self.begin(board, Part::of_event(kind), 0, at),
            EventLoopActivity::End(kind) => self.end(board, Part::of_event(kind), at),
            _ => {}
        }
    }

    /// The macOS run loop woke (`Part::Outside`) or is going to sleep
    /// (`Part::Waiting`). It also sleeps and wakes in a modal dialog's run
    /// loop inside one of the app's handlers, which Rune's event loop can't
    /// report while that handler runs.
    #[cfg(any(target_os = "macos", test))]
    fn run_loop(&mut self, board: &Board, base: Part, at: Instant) {
        if !self.loop_watched {
            return;
        }
        if base == Part::Waiting {
            self.sleep(board, at);
        } else {
            self.wake(board, at);
        }
    }
}

/// Rune's event-loop hook (`App::on_event_loop`), which every window the
/// app opens registers: the event loop woke, is going to sleep, or began or
/// ended an event.
pub(crate) fn event_loop(event: &EventLoopEvent) {
    loop_activity(event.activity(), event.at());
}

fn loop_activity(activity: EventLoopActivity, at: Instant) {
    with_track(|track, board| track.loop_activity(board, activity, at));
}

/// Counts an inbox handler before it runs, so a handler that stalls is
/// included in the watchdog's report.
#[cfg(any(feature = "tooling", test))]
pub(crate) fn arrival(at: &std::panic::Location<'static>) {
    with_track(|track, board| {
        if track.parts[..track.open.min(DEPTH)]
            .iter()
            .any(|&(part, _)| part == Part::Poll)
        {
            board.arrivals.count(at);
        }
    });
}

/// Rune's frame-stage hook: the window thread enters or leaves one of
/// Rune's stages.
pub(crate) fn stage(event: &FrameStageEvent) {
    let part = Part::of(event.stage());
    let first_frame = with_track(|track, board| match event.boundary() {
        StageBoundary::Begin => {
            track.begin(board, part, window_number(event.window()), event.at());
            let first = part == Part::Frame && !track.loop_watched;
            track.loop_watched |= first;
            first
        }
        StageBoundary::End => {
            track.end(board, part, event.at());
            false
        }
    });
    // The run loop's sleep is watched only from the first frame: by then the
    // event loop has put its own observer in, and this one, added after it,
    // runs after the work the event loop does before sleeping.
    #[cfg(target_os = "macos")]
    if first_frame == Some(true) {
        macos::watch_sleeping();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = first_frame;
}

/// A part of the app's own work that the window thread is in until this is
/// dropped.
#[must_use]
pub(crate) struct Open(Option<Part>);

/// Enters `part` in the window with Rune's key `window`, until the returned
/// guard is dropped. Does nothing on any thread but the watched window
/// thread, as in tests.
pub(crate) fn enter(part: Part, window: Option<&str>) -> Open {
    Open(with_track(|track, board| {
        track.begin(board, part, window_number(window), Instant::now());
        part
    }))
}

impl Drop for Open {
    fn drop(&mut self) {
        if let Some(part) = self.0 {
            with_track(|track, board| track.end(board, part, Instant::now()));
        }
    }
}

/// The macOS run loop woke, or is going to sleep.
#[cfg(target_os = "macos")]
fn run_loop(base: Part) {
    with_track(|track, board| track.run_loop(board, base, Instant::now()));
}

/// How often the watching thread looks.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Starts watching this thread, which must be the window thread, before
/// its event loop starts.
pub(crate) fn start() {
    let board: &'static Board = BOARD.get_or_init(|| Board::new(Instant::now()));
    let ours = TRACK
        .try_with(|track| {
            let mut track = track.borrow_mut();
            let ours = track.board.is_none();
            track.board = Some(board);
            ours
        })
        .unwrap_or(false);
    if !ours {
        return;
    }
    #[cfg(target_os = "macos")]
    let mut stacks = {
        macos::watch_waking();
        macos::Stacks::of_this_thread()
    };
    #[cfg(not(target_os = "macos"))]
    let mut stacks = NoStacks;
    let cpu = cpu::ThreadClock::this_thread();
    let spawned = std::thread::Builder::new()
        .name("hang watch".to_owned())
        .spawn(move || {
            let mut watch = watch::Watch::default();
            loop {
                std::thread::sleep(LOOK_EVERY);
                let word = board.word.load(Ordering::Relaxed);
                let cpu_time = if watch.needs_cpu(word) {
                    cpu.as_ref().and_then(cpu::ThreadClock::read)
                } else {
                    None
                };
                let now_ms = board.ms(Instant::now());
                let wall_ms = chrono::Utc::now().timestamp_millis();
                let still = || board.word.load(Ordering::Relaxed) == word;
                let lines = watch.look(
                    word,
                    now_ms,
                    wall_ms,
                    cpu_time,
                    &mut || stacks.sample(still),
                    &mut || {
                        #[cfg(any(feature = "tooling", test))]
                        {
                            board.arrivals.describe(still)
                        }
                        #[cfg(not(any(feature = "tooling", test)))]
                        {
                            None
                        }
                    },
                );
                for line in lines {
                    alfonso_core::log_line!("{line}");
                }
            }
        });
    if let Err(error) = spawned {
        alfonso_core::log_line!("hang: couldn't start watching the window thread: {error}");
    }
}

/// Linux and Windows give the hang line no stack. Reading another thread's
/// stack there means running a signal handler on it (Linux), which can cut
/// short a slow system call the thread would have finished, or unwinding a
/// suspended thread with the system's unwinder (Windows), which can wait
/// forever on a lock the suspended thread holds.
#[cfg(not(target_os = "macos"))]
struct NoStacks;

#[cfg(not(target_os = "macos"))]
impl NoStacks {
    fn sample(&mut self, _still: impl Fn() -> bool) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests;
