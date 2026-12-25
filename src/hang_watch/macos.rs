//! macOS: when the run loop sleeps and wakes, and a sample of the window
//! thread's stack for the first line about a hang.
//!
//! Rune's event-loop hook reports the event loop's wakes and sleeps, but
//! not those of a run loop the system runs inside one of the app's
//! handlers, as a modal dialog's: the event loop under Rune hears nothing
//! while a handler runs. So the run loop is also observed here directly,
//! with CoreFoundation, which the event loop already links.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::mpsc;
use std::time::Duration;

use super::Part;

type CFIndex = isize;
type CFOptionFlags = usize;
type Observer = *mut c_void;
type Callout = extern "C" fn(Observer, CFOptionFlags, *mut c_void);

/// `kCFRunLoopBeforeWaiting` and `kCFRunLoopAfterWaiting`.
pub(super) const BEFORE_WAITING: CFOptionFlags = 1 << 5;
pub(super) const AFTER_WAITING: CFOptionFlags = 1 << 6;

#[link(name = "CoreFoundation", kind = "framework")]
#[allow(non_upper_case_globals, non_snake_case)]
unsafe extern "C" {
    static kCFRunLoopCommonModes: *const c_void;
    fn CFRunLoopGetMain() -> *mut c_void;
    fn CFRunLoopObserverCreate(
        allocator: *const c_void,
        activities: CFOptionFlags,
        repeats: u8,
        order: CFIndex,
        callout: Callout,
        context: *mut c_void,
    ) -> Observer;
    fn CFRunLoopAddObserver(run_loop: *mut c_void, observer: Observer, mode: *const c_void);
}

/// Calls `callout` on `run_loop`'s thread at each of `activity`, in every
/// common mode, so also while a window is resized or a menu is open. Among
/// observers of one activity, a lower `order` runs first, and of the same
/// order the one added first.
///
/// # Safety
///
/// `run_loop` is a live run loop; the observer is added for the rest of the
/// process.
pub(super) unsafe fn observe(
    run_loop: *mut c_void,
    activity: CFOptionFlags,
    order: CFIndex,
    callout: Callout,
) {
    // SAFETY: an observer with no context; the run loop keeps it, and the
    // reference Create returns is never given back, so it lives as long as
    // the process.
    unsafe {
        let observer = CFRunLoopObserverCreate(
            std::ptr::null(),
            activity,
            1,
            order,
            callout,
            std::ptr::null_mut(),
        );
        if !observer.is_null() {
            CFRunLoopAddObserver(run_loop, observer, kCFRunLoopCommonModes);
        }
    }
}

pub(super) extern "C" fn woke(_: Observer, _: CFOptionFlags, _: *mut c_void) {
    super::run_loop(Part::Outside);
}

pub(super) extern "C" fn sleeps(_: Observer, _: CFOptionFlags, _: *mut c_void) {
    super::run_loop(Part::Waiting);
}

/// Hears the main run loop wake, before the event loop's own observer of it
/// (added later, at the same first order) does its work.
pub(super) fn watch_waking() {
    // SAFETY: the main run loop lives as long as the process.
    unsafe { observe(CFRunLoopGetMain(), AFTER_WAITING, CFIndex::MIN, woke) }
}

/// Hears the main run loop go to sleep, after the event loop's own observer
/// of it (added earlier, at the same last order) has done its work.
pub(super) fn watch_sleeping() {
    // SAFETY: the main run loop lives as long as the process.
    unsafe { observe(CFRunLoopGetMain(), BEFORE_WAITING, CFIndex::MAX, sleeps) }
}

type Thread = u32;

unsafe extern "C" {
    fn pthread_self() -> *mut c_void;
    fn pthread_mach_thread_np(thread: *mut c_void) -> Thread;
    fn pthread_get_stackaddr_np(thread: *mut c_void) -> *mut c_void;
    fn pthread_get_stacksize_np(thread: *mut c_void) -> usize;
    fn thread_suspend(thread: Thread) -> c_int;
    fn thread_resume(thread: Thread) -> c_int;
    fn thread_get_state(thread: Thread, flavor: c_int, state: *mut u32, count: *mut u32) -> c_int;
    fn thread_info(thread: Thread, flavor: c_int, info: *mut c_int, count: *mut u32) -> c_int;
    fn dladdr(address: *const c_void, info: *mut DlInfo) -> c_int;
}

pub(super) struct ThreadClock(Thread);

impl ThreadClock {
    pub(super) fn this_thread() -> Option<Self> {
        // SAFETY: the Mach port names the calling thread, which stays alive
        // for the lifetime of the watchdog.
        let thread = unsafe { pthread_mach_thread_np(pthread_self()) };
        (thread != 0).then_some(Self(thread))
    }

    pub(super) fn read(&self) -> Option<Duration> {
        const THREAD_BASIC_INFO: c_int = 3;
        // thread_basic_info has ten integer words. Its first four are
        // user seconds/microseconds and system seconds/microseconds.
        let mut info = [0; 10];
        let mut count = info.len() as u32;
        // SAFETY: the output buffer holds THREAD_BASIC_INFO_COUNT words.
        let status =
            unsafe { thread_info(self.0, THREAD_BASIC_INFO, info.as_mut_ptr(), &mut count) };
        if status != 0 || count < 4 {
            return None;
        }
        let seconds = u64::try_from(info[0]).ok()? + u64::try_from(info[2]).ok()?;
        let micros = u64::try_from(info[1]).ok()? + u64::try_from(info[3]).ok()?;
        Some(Duration::from_secs(seconds) + Duration::from_micros(micros))
    }
}

#[repr(C)]
struct DlInfo {
    file: *const c_char,
    base: *mut c_void,
    symbol: *const c_char,
    symbol_at: *mut c_void,
}

#[cfg(target_arch = "aarch64")]
mod arch {
    /// `ARM_THREAD_STATE64`.
    pub(super) const FLAVOR: i32 = 6;

    // Every field is here for the layout the kernel writes; not all are read.
    #[repr(C)]
    #[derive(Default)]
    #[allow(dead_code)]
    pub(super) struct State {
        x: [u64; 29],
        fp: u64,
        lr: u64,
        sp: u64,
        pc: u64,
        cpsr: u32,
        flags: u32,
    }

    impl State {
        pub(super) fn pc(&self) -> usize {
            self.pc as usize
        }
        pub(super) fn fp(&self) -> usize {
            self.fp as usize
        }
        pub(super) fn sp(&self) -> usize {
            self.sp as usize
        }
        /// Where the innermost function returns to, when it hasn't saved
        /// that in a frame record yet, as in a system call.
        pub(super) fn link(&self) -> Option<usize> {
            (self.lr != 0).then_some(strip(self.lr as usize))
        }
    }

    /// The system's own code signs the return addresses it saves, in bits
    /// above the 47 a user address on macOS uses.
    pub(super) fn strip(address: usize) -> usize {
        address & 0x0000_7fff_ffff_ffff
    }
}

#[cfg(target_arch = "x86_64")]
mod arch {
    /// `x86_THREAD_STATE64`.
    pub(super) const FLAVOR: i32 = 4;

    /// rax, rbx, rcx, rdx, rdi, rsi, rbp, rsp, r8 to r15, rip, rflags, cs,
    /// fs, gs.
    #[repr(C)]
    #[derive(Default)]
    pub(super) struct State {
        registers: [u64; 21],
    }

    impl State {
        pub(super) fn pc(&self) -> usize {
            self.registers[16] as usize
        }
        pub(super) fn fp(&self) -> usize {
            self.registers[6] as usize
        }
        pub(super) fn sp(&self) -> usize {
            self.registers[7] as usize
        }
        pub(super) fn link(&self) -> Option<usize> {
            None
        }
    }

    pub(super) fn strip(address: usize) -> usize {
        address
    }
}

/// How many return addresses a sample keeps.
const MOST_FRAMES: usize = 64;

/// One sample of a thread's return addresses, innermost first.
pub(super) struct Frames {
    at: [usize; MOST_FRAMES],
    len: usize,
}

impl Frames {
    fn push(&mut self, address: usize) {
        if let Some(slot) = self.at.get_mut(self.len) {
            *slot = address;
            self.len += 1;
        }
    }

    pub(super) fn as_slice(&self) -> &[usize] {
        &self.at[..self.len]
    }
}

/// A thread whose stack can be sampled from another thread.
pub(super) struct Sampler {
    thread: Thread,
    /// The lowest and highest addresses of its stack.
    low: usize,
    high: usize,
}

impl Sampler {
    /// The thread this runs on.
    pub(super) fn this_thread() -> Sampler {
        // SAFETY: plain questions about the calling thread, which lives as
        // long as the sampler is used: the window thread is the process's
        // main thread.
        unsafe {
            let me = pthread_self();
            let high = pthread_get_stackaddr_np(me) as usize;
            Sampler {
                thread: pthread_mach_thread_np(me),
                low: high.saturating_sub(pthread_get_stacksize_np(me)),
                high,
            }
        }
    }

    /// The thread's return addresses, read while it is held still for a few
    /// microseconds. `still` runs while it is held and says whether the
    /// thread is still in the part being reported; it must not allocate or
    /// take a lock, nor may anything else here, as the held thread may own
    /// the allocator's lock.
    pub(super) fn sample(&self, still: impl Fn() -> bool) -> Option<Frames> {
        let mut state = arch::State::default();
        let mut count = (size_of::<arch::State>() / size_of::<u32>()) as u32;
        // SAFETY: the thread is the window thread, alive for the process; it
        // is resumed below on every path once suspended.
        if unsafe { thread_suspend(self.thread) } != 0 {
            return None;
        }
        // SAFETY: `state` has room for `count` words of this flavor.
        let read = unsafe {
            thread_get_state(
                self.thread,
                arch::FLAVOR,
                (&raw mut state).cast(),
                &raw mut count,
            )
        } == 0;
        let frames = (read && still()).then(|| self.walk(&state));
        // SAFETY: suspended above.
        unsafe { thread_resume(self.thread) };
        frames
    }

    /// Follows the held thread's frame records from its frame pointer. Each
    /// record is two words, the caller's record and the return address, and
    /// every one read lies between the thread's stack pointer and the top of
    /// its stack, which is mapped.
    fn walk(&self, state: &arch::State) -> Frames {
        let mut frames = Frames {
            at: [0; MOST_FRAMES],
            len: 0,
        };
        frames.push(arch::strip(state.pc()));
        let link = state.link();
        if let Some(link) = link {
            frames.push(link);
        }
        let low = self.low.max(state.sp());
        let word = size_of::<usize>();
        let mut record = state.fp();
        let mut first = true;
        while frames.len < MOST_FRAMES {
            if record < low
                || !record.is_multiple_of(word)
                || record > self.high.saturating_sub(2 * word)
            {
                break;
            }
            // SAFETY: checked just above to lie inside the held thread's
            // stack, above its stack pointer.
            let (caller, returns) = unsafe {
                (
                    (record as *const usize).read_volatile(),
                    ((record + word) as *const usize).read_volatile(),
                )
            };
            if returns == 0 {
                break;
            }
            let returns = arch::strip(returns);
            // The innermost record may hold the same return address as the
            // link register already gave.
            if !(first && link == Some(returns)) {
                frames.push(returns);
            }
            first = false;
            if caller <= record {
                break;
            }
            record = caller;
        }
        frames
    }
}

/// Names return addresses on a thread of its own, so the watching thread
/// can give up on it: naming takes the dynamic loader's lock, which a window
/// thread stuck loading a library holds.
pub(super) struct Namer {
    ask: mpsc::Sender<Vec<usize>>,
    answer: mpsc::Receiver<String>,
    /// Whether a naming has gone unanswered, so none is asked again.
    stuck: bool,
}

/// How long a hang line waits for the names of its stack's frames.
const NAMES_WAIT: Duration = Duration::from_secs(1);

impl Namer {
    pub(super) fn start() -> Option<Namer> {
        let (ask, asked) = mpsc::channel::<Vec<usize>>();
        let (answered, answer) = mpsc::channel();
        std::thread::Builder::new()
            .name("hang watch names".to_owned())
            .spawn(move || {
                for frames in asked {
                    if answered.send(names(&frames)).is_err() {
                        return;
                    }
                }
            })
            .ok()?;
        Some(Namer {
            ask,
            answer,
            stuck: false,
        })
    }

    /// `frames`, each named by its library, its offset there, and the
    /// nearest symbol the library exports; bare addresses when the names
    /// take longer than [`NAMES_WAIT`].
    pub(super) fn name(&mut self, frames: &[usize]) -> String {
        if !self.stuck && self.ask.send(frames.to_vec()).is_ok() {
            match self.answer.recv_timeout(NAMES_WAIT) {
                Ok(names) => return names,
                Err(_) => self.stuck = true,
            }
        }
        bare(frames)
    }
}

/// Each address in hexadecimal, for when no names come.
fn bare(frames: &[usize]) -> String {
    let bare: Vec<String> = frames.iter().map(|at| format!("{at:#x}")).collect();
    bare.join(", ")
}

/// Each address as `library+offset symbol`. A return address points just
/// past its call, so all but the innermost are looked up one byte back, in
/// the calling function.
pub(super) fn names(frames: &[usize]) -> String {
    let named: Vec<String> = frames
        .iter()
        .enumerate()
        .map(|(index, &at)| {
            let look = if index == 0 { at } else { at.saturating_sub(1) };
            let mut info = DlInfo {
                file: std::ptr::null(),
                base: std::ptr::null_mut(),
                symbol: std::ptr::null(),
                symbol_at: std::ptr::null_mut(),
            };
            // SAFETY: dladdr only reads the loader's tables and fills `info`.
            if unsafe { dladdr(look as *const c_void, &raw mut info) } == 0 || info.file.is_null() {
                return format!("{at:#x}");
            }
            // SAFETY: dladdr gave a NUL-terminated path the loader keeps.
            let file = unsafe { CStr::from_ptr(info.file) }.to_string_lossy();
            let library = file.rsplit('/').next().unwrap_or(&file);
            let mut name = format!("{library}+{:#x}", at.saturating_sub(info.base as usize));
            if !info.symbol.is_null() {
                // SAFETY: as the path above.
                let symbol = unsafe { CStr::from_ptr(info.symbol) }.to_string_lossy();
                name.push(' ');
                name.push_str(&symbol);
            }
            name
        })
        .collect();
    named.join(", ")
}

/// The window thread's stack, as the first line about a hang gives it.
pub(super) struct Stacks {
    sampler: Sampler,
    namer: Option<Namer>,
}

impl Stacks {
    /// Stacks of the thread this runs on.
    pub(super) fn of_this_thread() -> Stacks {
        Stacks {
            sampler: Sampler::this_thread(),
            namer: Namer::start(),
        }
    }

    /// The thread's stack, named, if `still` holds while it is sampled.
    pub(super) fn sample(&mut self, still: impl Fn() -> bool) -> Option<String> {
        let frames = self.sampler.sample(still)?;
        Some(match &mut self.namer {
            Some(namer) => namer.name(frames.as_slice()),
            // Naming here could wait on the loader's lock for good.
            None => bare(frames.as_slice()),
        })
    }
}
