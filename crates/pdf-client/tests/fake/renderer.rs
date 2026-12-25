//! A stand-in for the PDF renderer, `alfonso-desktop-pdf`, for this crate's
//! tests. Like the real one it takes no arguments, reads nothing from its
//! environment, reads one request from standard input and writes at most
//! one reply to standard output. What it replies, and how, comes from the
//! file `fake-script` in its current folder: the client starts the renderer
//! in the renderer's own folder, and each test puts a copy of this program
//! and a script in a folder of its own.
//!
//! Each line of the script is `DOCUMENT OPERATION ACTION...`. DOCUMENT
//! matches the request's document up to its first newline, OPERATION is `m`
//! for a measure request or the page number of a render request, and `*`
//! matches anything. The first matching line's actions run once the request
//! has been read. Actions on lines that start with `@start` run first,
//! before any of the request is read.
//!
//! Actions, run in order:
//!
//! - `sleep MS`, `hang` (sleep for ever), `exit N`, `abort` (killed by a
//!   signal on Unix, an abnormal end on Windows).
//! - `measure WxH...`: prepares a measure reply with those page sizes.
//! - `render COUNT HEIGHT`: prepares a white image of the requested page, at
//!   the requested width, for a COUNT-page document.
//! - `render-as COUNT PAGE WIDTH HEIGHT`: the same with every field given.
//! - `version N`, `length N`, `cut N`, `extra`, `clear`: changes the
//!   prepared reply's version or stated length, cuts it to N bytes, adds a
//!   byte after it, or makes its last pixel transparent.
//! - `send`: writes the prepared reply. One still unsent at the end is sent
//!   then, before exiting with status 0.
//! - `close`: closes standard output.
//! - `log WORD`: adds `WORD DOCUMENT OPERATION` to the file `log`.
//! - `alive`: holds a lock on a file named for this process until it ends,
//!   and adds `live N` to `log`, N being how many stand-ins hold one now.
//! - `wait`: waits for the test to unlock the file `release`.
//! - `report`: writes what it was started with to the file `report`.
//! - `stderr WORD`: writes WORD to standard error.
//!
//! Whatever the script says, the stand-in adds `start PID` to the file
//! `trace` as it begins, and `end PID WHY CODE` as it returns from `main`,
//! or `end PID panic`. A test whose renderer failed early can then tell a
//! scripted exit, a missing script, an unreadable request and a panic
//! apart. The client never shows a renderer's exit status, so the stand-in
//! reports its own. A stand-in that never got as far as `main`, or
//! couldn't open `trace`, adds nothing.

use alfonso_pdf_wire::{Job, Measure, PageSize, Render, Request, Rotation};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    process::ExitCode,
    str::SplitWhitespace,
    thread,
    time::Duration,
};

/// Exit statuses for a run the script didn't plan for.
const NO_SCRIPT: u8 = 90;
const BAD_REQUEST: u8 = 91;
const BAD_SCRIPT: u8 = 92;

struct Context {
    document: String,
    operation: String,
    page: u32,
    width: u32,
}

#[derive(Default)]
struct Fake {
    reply: Option<Vec<u8>>,
    /// Files held open until the process ends.
    held: Vec<File>,
}

fn main() -> ExitCode {
    let pid = std::process::id();
    trace(&format!("start {pid}"));
    let quiet = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        trace(&format!("end {pid} panic"));
        quiet(info);
    }));
    let (why, code) = serve();
    trace(&format!("end {pid} {why} {code}"));
    ExitCode::from(code)
}

/// Follows the script for one request. Returns why the stand-in is ending,
/// in a word, and its exit status.
fn serve() -> (&'static str, u8) {
    let Ok(script) = fs::read_to_string("fake-script") else {
        return ("no-script", NO_SCRIPT);
    };
    let mut fake = Fake::default();
    let before = Context {
        document: "?".into(),
        operation: "?".into(),
        page: 0,
        width: 0,
    };
    for actions in script.lines().filter_map(|l| l.strip_prefix("@start ")) {
        if let Some(ended) = fake.act(actions, &before) {
            return ended;
        }
    }
    let Ok(request) = Request::read_from(&mut io::stdin().lock()) else {
        return ("bad-request", BAD_REQUEST);
    };
    let name = request.document().split(|b| *b == b'\n').next();
    let document = String::from_utf8_lossy(name.unwrap_or_default()).into_owned();
    let context = match request.job() {
        Job::Measure => Context {
            document,
            operation: "m".into(),
            page: 0,
            width: 0,
        },
        Job::Render { page, width } => Context {
            document,
            operation: page.to_string(),
            page,
            width,
        },
    };
    let chosen = script
        .lines()
        .filter(|line| !line.starts_with('@'))
        .find_map(|line| {
            let mut words = line.splitn(3, ' ');
            let (document, operation) = (words.next()?, words.next()?);
            let matches = (document == "*" || document == context.document)
                && (operation == "*" || operation == context.operation);
            matches.then(|| words.next().unwrap_or(""))
        });
    let Some(actions) = chosen else {
        return ("unmatched", BAD_SCRIPT);
    };
    if let Some(ended) = fake.act(actions, &context) {
        return ended;
    }
    fake.send();
    ("done", 0)
}

fn number(words: &mut SplitWhitespace<'_>) -> u32 {
    words.next().and_then(|w| w.parse().ok()).unwrap_or(0)
}

impl Fake {
    /// Runs `actions`. Returns why the program ends, and its exit status,
    /// when one of them ends it.
    fn act(&mut self, actions: &str, context: &Context) -> Option<(&'static str, u8)> {
        let mut words = actions.split_whitespace();
        while let Some(word) = words.next() {
            match word {
                "sleep" => thread::sleep(Duration::from_millis(number(&mut words).into())),
                "hang" => loop {
                    thread::sleep(Duration::from_secs(3600));
                },
                "exit" => return Some(("scripted", number(&mut words) as u8)),
                "abort" => {
                    trace(&format!("end {} abort", std::process::id()));
                    std::process::abort()
                }
                "measure" => {
                    let mut pages = Vec::new();
                    let mut sizes = words.clone();
                    while let Some((width, height)) = sizes.next().and_then(|w| w.split_once('x')) {
                        let (Ok(width), Ok(height)) = (width.parse(), height.parse()) else {
                            break;
                        };
                        let Ok(page) = PageSize::new(width, height, Rotation::None) else {
                            return Some(("bad-script", BAD_SCRIPT));
                        };
                        pages.push(page);
                        words.next();
                    }
                    let Ok(measure) = Measure::new(pages) else {
                        return Some(("bad-script", BAD_SCRIPT));
                    };
                    self.reply = Some(measure.encode());
                }
                "render" | "render-as" => {
                    let count = number(&mut words);
                    let (page, width) = if word == "render" {
                        (context.page, context.width)
                    } else {
                        (number(&mut words), number(&mut words))
                    };
                    let height = number(&mut words);
                    let Some(reply) = image(count, page, width, height) else {
                        return Some(("bad-script", BAD_SCRIPT));
                    };
                    self.reply = Some(reply);
                }
                "version" => {
                    let version = number(&mut words) as u16;
                    self.edit(|reply| reply[4..6].copy_from_slice(&version.to_le_bytes()));
                }
                "length" => {
                    let length = number(&mut words);
                    self.edit(|reply| reply[8..12].copy_from_slice(&length.to_le_bytes()));
                }
                "cut" => {
                    let length = number(&mut words) as usize;
                    self.edit(|reply| reply.truncate(length));
                }
                "extra" => self.edit(|reply| reply.push(0)),
                "clear" => self.edit(|reply| {
                    if let Some(alpha) = reply.last_mut() {
                        *alpha = 0;
                    }
                }),
                "send" => self.send(),
                "close" => close_output(),
                "log" => log(&format!(
                    "{} {} {}",
                    words.next().unwrap_or(""),
                    context.document,
                    context.operation
                )),
                "alive" => self.alive(),
                "wait" => {
                    let release = File::open("release").expect("the test's release file");
                    release
                        .lock_shared()
                        .expect("wait for the test to release this renderer");
                }
                "report" => report(),
                "stderr" => eprintln!("{}", words.next().unwrap_or("")),
                _ => return Some(("bad-script", BAD_SCRIPT)),
            }
        }
        None
    }

    fn edit(&mut self, change: impl FnOnce(&mut Vec<u8>)) {
        if let Some(reply) = &mut self.reply {
            change(reply);
        }
    }

    fn send(&mut self) {
        if let Some(reply) = self.reply.take() {
            let mut out = io::stdout().lock();
            // The client may have stopped reading; it says what that means.
            let _ = out.write_all(&reply).and_then(|()| out.flush());
        }
    }

    fn alive(&mut self) {
        let mine = format!("alive-{}", std::process::id());
        let Ok(file) = File::create(&mine) else {
            return;
        };
        if file.lock().is_err() {
            return;
        }
        // Every other stand-in still running holds the lock on its own file;
        // one that has ended holds none. Each file is probed with a shared
        // lock, which another stand-in probing the same file at the same
        // moment doesn't block, so only an owner's lock counts.
        let others = fs::read_dir(".")
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                name.starts_with("alive-") && name != mine
            })
            .filter(|entry| {
                File::open(entry.path())
                    .is_ok_and(|f| matches!(f.try_lock_shared(), Err(fs::TryLockError::WouldBlock)))
            })
            .count();
        log(&format!("live {}", others + 1));
        self.held.push(file);
    }
}

/// A white image of `page` of a `count`-page document, or none when the
/// script asks for one the wire can't carry.
fn image(count: u32, page: u32, width: u32, height: u32) -> Option<Vec<u8>> {
    let bytes = usize::try_from(u64::from(width) * u64::from(height) * 4).ok()?;
    Render::new(count, page, width, height, vec![255; bytes])
        .ok()
        .map(|render| render.encode())
}

fn log(line: &str) {
    append("log", line);
}

/// Adds `line` to `trace`. The file is closed again at once, so the
/// listing of open files that `report` writes never sees it.
fn trace(line: &str) {
    append("trace", line);
}

fn append(file: &str, line: &str) {
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(file) {
        let _ = file.write_all(format!("{line}\n").as_bytes());
    }
}

/// Closes standard output, so the client sees its end while this program
/// goes on running.
fn close_output() {
    let _ = io::stdout().flush();
    #[cfg(unix)]
    {
        use std::os::fd::{AsRawFd as _, FromRawFd as _};
        let fd = io::stdout().as_raw_fd();
        // SAFETY: standard output is open, and nothing writes to it again.
        drop(unsafe { File::from_raw_fd(fd) });
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _};
        let handle = io::stdout().as_raw_handle();
        // SAFETY: standard output is open, and nothing writes to it again.
        drop(unsafe { File::from_raw_handle(handle) });
    }
}

/// Writes to `report`: the open file descriptors (Unix), the number of
/// arguments, every environment variable, the current folder, what the
/// three standard streams are, and on Windows whether there is a console
/// window and whether the handles named in the file `unrelated` are open.
fn report() {
    let mut out = String::new();
    // Listed first, before this program opens anything else. The listing
    // itself holds the next free descriptor while it reads.
    #[cfg(unix)]
    {
        let folder = if cfg!(target_os = "linux") {
            "/proc/self/fd"
        } else {
            "/dev/fd"
        };
        let mut fds: Vec<u32> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .collect();
        fds.sort_unstable();
        let fds: Vec<String> = fds.iter().map(u32::to_string).collect();
        out.push_str(&format!("fds {}\n", fds.join(",")));
    }
    out.push_str(&format!("args {}\n", std::env::args_os().count() - 1));
    for (name, value) in std::env::vars_os() {
        out.push_str(&format!(
            "env {}={}\n",
            name.to_string_lossy(),
            value.to_string_lossy()
        ));
    }
    if let Ok(folder) = std::env::current_dir() {
        out.push_str(&format!("cwd {}\n", folder.display()));
    }
    streams::describe(&mut out);
    let _ = fs::write("report", out);
}

#[cfg(unix)]
mod streams {
    use std::{
        fs::{self, File},
        io,
        os::{
            fd::{AsFd, BorrowedFd},
            unix::fs::{FileTypeExt as _, MetadataExt as _},
        },
    };

    fn kind(fd: BorrowedFd<'_>) -> &'static str {
        let Ok(meta) = fd
            .try_clone_to_owned()
            .map(File::from)
            .and_then(|file| file.metadata())
        else {
            return "closed";
        };
        let null = fs::metadata("/dev/null");
        if meta.file_type().is_fifo() {
            "pipe"
        } else if null.is_ok_and(|null| null.dev() == meta.dev() && null.ino() == meta.ino()) {
            "null"
        } else {
            "other"
        }
    }

    pub(super) fn describe(out: &mut String) {
        out.push_str(&format!("stdin {}\n", kind(io::stdin().as_fd())));
        out.push_str(&format!("stdout {}\n", kind(io::stdout().as_fd())));
        out.push_str(&format!("stderr {}\n", kind(io::stderr().as_fd())));
    }
}

#[cfg(windows)]
mod streams {
    use std::{ffi::c_void, fs};

    type Handle = *mut c_void;
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    const FILE_TYPE_CHAR: u32 = 2;
    const FILE_TYPE_PIPE: u32 = 3;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> Handle;
        fn GetFileType(handle: Handle) -> u32;
        fn GetConsoleWindow() -> Handle;
        fn GetHandleInformation(handle: Handle, flags: *mut u32) -> i32;
    }

    fn kind(which: u32) -> &'static str {
        // SAFETY: both calls only read the process's handle table.
        match unsafe { GetFileType(GetStdHandle(which)) } {
            FILE_TYPE_PIPE => "pipe",
            // With no console, a character device as a standard stream is
            // the NUL device.
            FILE_TYPE_CHAR => "null",
            _ => "other",
        }
    }

    pub(super) fn describe(out: &mut String) {
        out.push_str(&format!("stdin {}\n", kind(STD_INPUT_HANDLE)));
        out.push_str(&format!("stdout {}\n", kind(STD_OUTPUT_HANDLE)));
        out.push_str(&format!("stderr {}\n", kind(STD_ERROR_HANDLE)));
        // SAFETY: reads which console window, if any, the process has.
        let window = unsafe { GetConsoleWindow() };
        out.push_str(&format!(
            "console {}\n",
            if window.is_null() { "none" } else { "window" }
        ));
        // SAFETY: as above.
        let standard: Vec<Handle> = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE]
            .into_iter()
            .map(|which| unsafe { GetStdHandle(which) })
            .collect();
        let named = fs::read_to_string("unrelated").unwrap_or_default();
        for value in named
            .split_whitespace()
            .filter_map(|v| v.parse::<usize>().ok())
        {
            let handle = value as Handle;
            let mut flags = 0;
            // SAFETY: only asks whether the value names an open handle here;
            // nothing is done with it.
            let open = unsafe { GetHandleInformation(handle, &mut flags) } != 0
                && unsafe { GetFileType(handle) } == FILE_TYPE_PIPE
                && !standard.contains(&handle);
            out.push_str(&format!(
                "unrelated {value} {}\n",
                if open { "open" } else { "closed" }
            ));
        }
    }
}
