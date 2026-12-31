//! The app's connections to the desktop's bus on Linux, made by a program of
//! their own.
//!
//! The app switches its dumps off first thing (`src/linux_startup.rs`), so
//! that no other program of the person can read its memory. From then on its
//! files under `/proc` belong to root. The desktop's portal, which shows file
//! pickers and tells the light or dark look and the text size, opens one of
//! those files to see who is asking, can't, and refuses the app.
//!
//! So a small program with nothing to protect connects to the bus and passes
//! the connected socket to the app. The bus notes who called `connect`, and
//! names that program to the portal ever after. It stays for as long as the
//! app does, because the portal looks at it when the first call comes.
//!
//! Another program of the same person could take the helper over and answer in
//! the portal's place. It could do that without the helper as well: the bus
//! and the portal run as the same person and are no better protected.
#![cfg(target_os = "linux")]

use std::ffi::{OsStr, OsString};
use std::io::{self, IoSlice, IoSliceMut, Read as _, Write as _};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd as _, OwnedFd};
use std::os::linux::net::SocketAddrExt as _;
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::unix::net::{SocketAddr, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags, recvmsg, sendmsg,
};

/// The program's file, beside the app's own.
const PROGRAM: &str = "alfonso-desktop-bus";
/// Says where the bus is.
const ADDRESS: &str = "DBUS_SESSION_BUS_ADDRESS";
/// The folder the bus has its socket in where the address isn't set.
const RUNTIME: &str = "XDG_RUNTIME_DIR";

/// What passes between the two: the app sends one byte for each connection it
/// wants, and gets one back, `MADE` with the socket or `NOT_MADE` without.
const WANTED: u8 = b'c';
const MADE: u8 = b'y';
const NOT_MADE: u8 = b'n';

/// The helper answers at once, unless the bus itself hangs.
const PATIENCE: Duration = Duration::from_secs(5);

// ---- The app's side

/// The helper this app runs, once a connection was wanted.
static RUNNING: Mutex<Option<Helper>> = Mutex::new(None);

/// A new connection to the desktop's bus. Starts the helper if none runs, or
/// a new one in place of one that has ended.
pub fn connect() -> io::Result<UnixStream> {
    let mut running = RUNNING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(helper) = running.as_mut()
        && let Ok(answer) = helper.connect()
    {
        return answer.ok_or_else(no_bus);
    }
    let program = alfonso_own_files::installed("Helpers", PROGRAM).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "the app doesn’t know the folder it is installed in",
        )
    })?;
    let vars = [ADDRESS, RUNTIME]
        .into_iter()
        .filter_map(|name| Some((OsString::from(name), std::env::var_os(name)?)));
    let mut helper = Helper::start(&program, vars)?;
    let answer = helper.connect()?;
    *running = Some(helper);
    answer.ok_or_else(no_bus)
}

fn no_bus() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        "this desktop has no session bus the helper can reach",
    )
}

/// The running program and the app's end of the socket between them.
pub struct Helper {
    app: UnixStream,
    child: Child,
}

impl Helper {
    /// Starts `program` with these variables and no others.
    pub fn start(
        program: &Path,
        vars: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> io::Result<Self> {
        let (app, theirs) = UnixStream::pair()?;
        app.set_read_timeout(Some(PATIENCE))?;
        app.set_write_timeout(Some(PATIENCE))?;
        let child = Command::new(program)
            .env_clear()
            .envs(vars)
            .current_dir("/")
            .stdin(Stdio::from(OwnedFd::from(theirs)))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| {
                io::Error::new(error.kind(), format!("{}: {error}", program.display()))
            })?;
        Ok(Self { app, child })
    }

    /// The helper's process id.
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Asks for one connection. None when there is no bus to connect to, and
    /// an error when the helper itself doesn't answer.
    pub fn connect(&mut self) -> io::Result<Option<UnixStream>> {
        (&self.app).write_all(&[WANTED])?;
        let mut byte = [0];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut sockets = RecvAncillaryBuffer::new(&mut space);
        let got = rustix::io::retry_on_intr(|| {
            recvmsg(
                &self.app,
                &mut [IoSliceMut::new(&mut byte)],
                &mut sockets,
                RecvFlags::CMSG_CLOEXEC,
            )
        })?;
        if got.bytes == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let socket = sockets.drain().find_map(|message| match message {
            RecvAncillaryMessage::ScmRights(mut sockets) => sockets.next(),
            _ => None,
        });
        match (byte[0], socket) {
            (MADE, Some(socket)) => Ok(Some(UnixStream::from(socket))),
            (NOT_MADE, None) => Ok(None),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }
}

impl Drop for Helper {
    /// It ends by itself once the app's end is closed. This one is dropped
    /// because it failed, so it isn't waited for.
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

// ---- The helper's side

/// Makes a connection for each one the app wants, until the app is gone.
pub fn serve(app: &UnixStream) {
    let mut wanted = [0];
    while matches!((&*app).read_exact(&mut wanted), Ok(()) if wanted[0] == WANTED) {
        let bus = connect_to(
            std::env::var_os(ADDRESS).as_deref(),
            std::env::var_os(RUNTIME).as_deref(),
        );
        // The app has its own copy once this is sent, and this one closes.
        if send(app, bus.ok().as_ref()).is_err() {
            return;
        }
    }
}

fn send(app: &UnixStream, bus: Option<&UnixStream>) -> io::Result<()> {
    let sockets = bus.map(|bus| [bus.as_fd()]);
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut message = SendAncillaryBuffer::new(&mut space);
    if let Some(sockets) = &sockets {
        assert!(message.push(SendAncillaryMessage::ScmRights(sockets)));
    }
    let byte = [if bus.is_some() { MADE } else { NOT_MADE }];
    rustix::io::retry_on_intr(|| {
        sendmsg(
            app,
            &[IoSlice::new(&byte)],
            &mut message,
            SendFlags::NOSIGNAL,
        )
    })?;
    Ok(())
}

/// Connects to the first place of `address` that answers, or to the socket
/// systemd gives a session's bus when there is no address.
fn connect_to(address: Option<&OsStr>, runtime: Option<&OsStr>) -> io::Result<UnixStream> {
    let places = match address {
        Some(address) if !address.is_empty() => places(address.as_bytes()),
        _ => {
            let folder = runtime.filter(|folder| !folder.is_empty()).map_or_else(
                || PathBuf::from(format!("/run/user/{}", rustix::process::getuid().as_raw())),
                PathBuf::from,
            );
            vec![Place::Path(folder.join("bus"))]
        }
    };
    let mut last = io::Error::from(io::ErrorKind::NotFound);
    for place in places {
        let made = match place {
            Place::Path(path) => UnixStream::connect(path),
            Place::Abstract(name) => {
                SocketAddr::from_abstract_name(name).and_then(|at| UnixStream::connect_addr(&at))
            }
        };
        match made {
            Ok(bus) => return Ok(bus),
            Err(error) => last = error,
        }
    }
    Err(last)
}

#[derive(Debug, PartialEq, Eq)]
enum Place {
    Path(PathBuf),
    Abstract(Vec<u8>),
}

/// The sockets a D-Bus address names, in its order, such as
/// `unix:path=/run/user/1000/bus,guid=…;unix:abstract=…`. A desktop's bus is
/// never anything else than a socket on this computer, so every other kind of
/// address is left out.
fn places(address: &[u8]) -> Vec<Place> {
    address
        .split(|byte| *byte == b';')
        .filter_map(|one| one.strip_prefix(b"unix:"))
        .filter_map(|keys| {
            keys.split(|byte| *byte == b',').find_map(|pair| {
                let at = pair.iter().position(|byte| *byte == b'=')?;
                let value = unescaped(&pair[at + 1..])?;
                match &pair[..at] {
                    b"path" => Some(Place::Path(OsString::from_vec(value).into())),
                    b"abstract" => Some(Place::Abstract(value)),
                    _ => None,
                }
            })
        })
        .collect()
}

/// A value of an address without its `%2f` escapes. None if one is broken.
fn unescaped(value: &[u8]) -> Option<Vec<u8>> {
    let mut plain = Vec::with_capacity(value.len());
    let mut rest = value;
    while let Some((byte, after)) = rest.split_first() {
        if *byte != b'%' {
            plain.push(*byte);
            rest = after;
            continue;
        }
        let digits = std::str::from_utf8(after.get(..2)?).ok()?;
        plain.push(u8::from_str_radix(digits, 16).ok()?);
        rest = &after[2..];
    }
    Some(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_names_its_sockets_in_order_and_nothing_else() {
        let read = |address: &str| places(address.as_bytes());
        assert_eq!(
            read("unix:path=/run/user/1000/bus,guid=0123"),
            [Place::Path("/run/user/1000/bus".into())]
        );
        assert_eq!(
            read("tcp:host=localhost;unix:guid=01,abstract=/tmp/dbus-1;unix:path=/tmp/a%20b"),
            [
                Place::Abstract(b"/tmp/dbus-1".to_vec()),
                Place::Path("/tmp/a b".into()),
            ]
        );
        for nothing in [
            "",
            "autolaunch:",
            "unixexec:path=/bin/true",
            "unix:tmpdir=/tmp",
            "unix:path=/a%2",
        ] {
            assert!(read(nothing).is_empty(), "{nothing}");
        }
    }
}
