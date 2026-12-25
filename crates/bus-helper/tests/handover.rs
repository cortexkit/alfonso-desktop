//! The real program over its socket, with a stand-in for the desktop's bus.
#![cfg(target_os = "linux")]

use std::io::{Read as _, Write as _};
use std::os::unix::fs::MetadataExt as _;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::time::{Duration, Instant};

use alfonso_bus_helper::Helper;
use rustix::net::sockopt::socket_peercred;
use rustix::process::{DumpableBehavior, getuid, set_dumpable_behavior};

fn helper(bus: &Path) -> Helper {
    let address = format!("unix:path={}", bus.display());
    let vars = [("DBUS_SESSION_BUS_ADDRESS".into(), address.into())];
    Helper::start(Path::new(env!("CARGO_BIN_EXE_alfonso-desktop-bus")), vars).unwrap()
}

/// Who owns the file the portal opens to see who is asking.
fn owner(process: u32) -> u32 {
    std::fs::symlink_metadata(format!("/proc/{process}/root"))
        .unwrap()
        .uid()
}

/// The portal's own check, step by step: the bus says which process connected,
/// and that process's files are the person's own, though the app's aren't.
#[test]
fn the_bus_takes_the_helper_for_the_caller_and_the_app_talks_over_it() {
    set_dumpable_behavior(DumpableBehavior::NotDumpable).unwrap();
    let person = getuid().as_raw();
    let app = std::process::id();
    assert_eq!(owner(app), 0, "the app's own files belong to root");

    let folder = tempfile::tempdir().unwrap();
    let bus = folder.path().join("bus");
    let listener = UnixListener::bind(&bus).unwrap();
    let mut helper = helper(&bus);
    for _ in 0..2 {
        let mut ours = helper.connect().unwrap().expect("the bus is there");
        let (mut theirs, _) = listener.accept().unwrap();
        let caller = socket_peercred(&theirs).unwrap().pid.as_raw_nonzero().get() as u32;
        assert_eq!(caller, helper.id());
        assert_ne!(caller, app);
        assert_eq!(owner(caller), person);

        ours.write_all(b"hello").unwrap();
        let mut heard = [0; 5];
        theirs.read_exact(&mut heard).unwrap();
        assert_eq!(&heard, b"hello");
        // Only the app holds the connection: once it closes it, it is closed.
        drop(ours);
        theirs
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        assert_eq!(theirs.read(&mut heard).unwrap(), 0);
    }
}

#[test]
fn a_bus_that_is_not_there_yet_is_found_later() {
    let folder = tempfile::tempdir().unwrap();
    let bus = folder.path().join("bus");
    let mut helper = helper(&bus);
    assert!(helper.connect().unwrap().is_none());
    let _listener = UnixListener::bind(&bus).unwrap();
    assert!(helper.connect().unwrap().is_some());
}

/// However the app ends, the system closes its end of the socket.
#[test]
fn the_helper_ends_with_the_app() {
    let (app, theirs) = std::os::unix::net::UnixStream::pair().unwrap();
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_alfonso-desktop-bus"))
        .stdin(std::process::Stdio::from(std::os::fd::OwnedFd::from(
            theirs,
        )))
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(child.try_wait().unwrap().is_none(), "it waits for the app");
    drop(app);
    let until = Instant::now() + Duration::from_secs(20);
    while child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < until, "it outlived the app");
        std::thread::sleep(Duration::from_millis(5));
    }
}
