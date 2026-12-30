//! Where the installed `ck` program is, and how the app starts it: from the
//! fixed places CortexKit's setup puts it, never one found on `PATH`, and
//! on Windows with no console window of its own. The setup program (the
//! same build packed with a `ck` of its own, to set CortexKit up) installs
//! CortexKit with that packed one, and on a computer that has CortexKit
//! starts the installed one to add, repair or open Alfonso. Neither ever
//! stands in for the other. Tests never start `ck`: they only start a stand-in
//! program of their own, the way [`command`] and [`spawn`] start `ck`.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use alfonso_core::doctor::inputs::{System, ck_candidates};
use alfonso_core::setup::inputs::Ck;
use alfonso_core::setup::program;
use alfonso_core::stack::{self, Here};

use super::place::{SYSTEM, homes};
use crate::instance::Run;

mod child;
pub(super) use child::{Process, Running};

/// The places the installed `ck` may be, in the order to try them.
fn candidates() -> Vec<String> {
    let (data_home, home) = homes();
    ck_candidates(SYSTEM, data_home.as_deref(), home.as_deref())
}

/// Whether `path` holds something. Only a place that is certainly empty
/// counts as empty: one the app may not look into still counts.
fn holds_something(path: &str) -> bool {
    !matches!(Path::new(path).symlink_metadata(), Err(error) if error.kind() == ErrorKind::NotFound)
}

/// This program's own path with links followed.
fn this_program() -> Option<PathBuf> {
    std::env::current_exe().and_then(std::fs::canonicalize).ok()
}

/// Where the setup program's own `ck` is packed, or nowhere when the
/// program can't tell its own place or stands where the regular app is
/// installed, from where it starts nothing.
fn packed() -> Vec<String> {
    this_program()
        .filter(|_| !misplaced())
        .and_then(|program| program::packed_ck(SYSTEM, program.to_str()?))
        .into_iter()
        .collect()
}

/// Whether this program stands in the folder the regular app is installed
/// in.
fn misplaced() -> bool {
    let (data_home, home) = homes();
    this_program()
        .zip(program::app_folder(
            SYSTEM,
            data_home.as_deref(),
            home.as_deref(),
        ))
        .is_some_and(|(program, folder)| program::stands_in(&program, Path::new(&folder)))
}

/// The `ck` this program has for its own work: the setup program's packed
/// one, or the installed one in the regular app. When none is there, every
/// place looked at.
pub(crate) fn find() -> Result<String, Vec<String>> {
    find_the(if Run::current().is_setup() {
        Ck::Packed
    } else {
        Ck::Installed
    })
}

/// The `ck` that `which` names, and never the other in its place.
pub(crate) fn find_the(which: Ck) -> Result<String, Vec<String>> {
    find_in(match which {
        Ck::Packed => packed(),
        Ck::Installed => candidates(),
    })
}

/// The first place that holds something, or every place when none does.
fn find_in(paths: Vec<String>) -> Result<String, Vec<String>> {
    paths
        .iter()
        .find(|path| holds_something(path))
        .cloned()
        .ok_or(paths)
}

/// The places the daemon's service definition may be
/// ([`stack::service_files`]). These environment reads (HOME and, on Linux,
/// XDG_CONFIG_HOME; USERPROFILE and LOCALAPPDATA on Windows) serve only this
/// hint of whether CortexKit is set up here: the connection to the daemon
/// itself reads no environment variable.
fn service_files() -> Vec<String> {
    let (system, home, settings) = if cfg!(windows) {
        (System::Windows, "USERPROFILE", Some("LOCALAPPDATA"))
    } else if cfg!(target_os = "macos") {
        (System::MacOs, "HOME", None)
    } else {
        (System::Linux, "HOME", Some("XDG_CONFIG_HOME"))
    };
    stack::service_files(
        system,
        std::env::var(home).ok().as_deref(),
        settings
            .and_then(|variable| std::env::var(variable).ok())
            .as_deref(),
    )
}

/// Whether CortexKit looks set up on this computer ([`stack::hint`]), from
/// file checks alone: no process, no network, so the window can ask before
/// its first frame.
pub(crate) fn hint() -> Here {
    let files = service_files();
    let service = (!files.is_empty()).then(|| files.iter().any(|path| holds_something(path)));
    let installed = stack::hint(find_in(candidates()).is_ok(), service);
    if Run::current().is_setup() {
        program::hint(installed, find_in(packed()).is_ok(), misplaced())
    } else {
        installed
    }
}

/// Whether the regular app is where CortexKit's setup installs it. Only
/// looked at, never opened.
pub(crate) fn app_installed() -> bool {
    let (data_home, home) = homes();
    program::app_place(SYSTEM, data_home.as_deref(), home.as_deref())
        .is_some_and(|path| Path::new(&path).exists())
}

/// On macOS, share the PDF launcher's lock while creating a child so `ck`
/// cannot inherit a pipe before its close-on-exec flag is set. Nothing
/// holds the lock while the command runs.
pub(super) fn spawn(
    command: &mut tokio::process::Command,
) -> std::io::Result<tokio::process::Child> {
    #[cfg(target_os = "macos")]
    return subc_os::child_spawn::tokio_spawn(command);
    #[cfg(not(target_os = "macos"))]
    command.spawn()
}

/// Starts `command` and lets it go: nothing here waits for it or ends it,
/// so it lives on when the app has closed.
pub(super) fn detach(command: &mut tokio::process::Command) -> std::io::Result<()> {
    let command = command.as_std_mut();
    #[cfg(target_os = "macos")]
    let child = subc_os::child_spawn::spawn(command);
    #[cfg(not(target_os = "macos"))]
    let child = command.spawn();
    child.map(drop)
}

/// The largest answer the app reads. `ck`'s are a few kilobytes.
const ANSWER_LIMIT: u64 = 1024 * 1024;

/// Why `ck` was not run.
pub(super) enum NotRun {
    NotFound(Vec<String>),
    CantStart(String),
}

/// Runs `ck` with `args` and reads its whole stdout, up to a limit, and its
/// exit code. `reads` says that the command only reads: it is ended with the
/// app, or when nobody waits for it any more. A command that changes
/// something goes on to its own end.
pub(super) async fn answer(
    args: Vec<String>,
    reads: bool,
) -> Result<(Option<i32>, Vec<u8>), NotRun> {
    let path = find().map_err(NotRun::NotFound)?;
    answer_at(path, args, reads).await
}

/// A version probe and the read that depends on it must use the same path.
pub(super) async fn answer_at(
    path: String,
    args: Vec<String>,
    reads: bool,
) -> Result<(Option<i32>, Vec<u8>), NotRun> {
    let mut command = command(&path, args);
    command.kill_on_drop(reads);
    let Said { code, stdout, .. } = said(command, path).await?;
    Ok((code, stdout))
}

/// What a program printed until it ended, and its exit code.
pub(super) struct Said {
    pub(super) code: Option<i32>,
    pub(super) stdout: Vec<u8>,
    pub(super) stderr: Vec<u8>,
}

/// Runs a command of the installed `ck` that changes something, to its own
/// end, and reads its stderr too. Only for a command whose contract with the
/// app names what it prints there.
#[cfg_attr(test, allow(dead_code))]
pub(super) async fn answer_with_reason(args: Vec<String>) -> Result<Said, NotRun> {
    let path = find_the(Ck::Installed).map_err(NotRun::NotFound)?;
    let mut command = command(&path, args);
    command.stderr(std::process::Stdio::piped());
    said(command, path).await
}

async fn said(mut command: tokio::process::Command, path: String) -> Result<Said, NotRun> {
    use tokio::io::{AsyncRead, AsyncReadExt};
    async fn whole(pipe: Option<impl AsyncRead + Unpin>) -> Vec<u8> {
        let mut read = Vec::new();
        if let Some(pipe) = pipe {
            let _ = pipe.take(ANSWER_LIMIT).read_to_end(&mut read).await;
        }
        read
    }
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped());
    let Ok(mut child) = spawn(&mut command) else {
        return Err(NotRun::CantStart(path));
    };
    // Both at once: a program waits when nobody empties one of its pipes.
    let (stdout, stderr) = tokio::join!(whole(child.stdout.take()), whole(child.stderr.take()));
    let code = child.wait().await.ok().and_then(|status| status.code());
    Ok(Said {
        code,
        stdout,
        stderr,
    })
}

/// A command for the installed `ck` at `path`, with stderr discarded: only
/// one of `ck`'s contracts with the app says anything of it
/// ([`answer_with_reason`]).
pub(crate) fn command(path: &str, args: Vec<String>) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(path);
    command.args(args).stderr(std::process::Stdio::null());
    // Windows' CREATE_NO_WINDOW: a console program started by an app with no
    // console would otherwise open one of its own.
    #[cfg(windows)]
    command.creation_flags(1 << 27);
    command
}
