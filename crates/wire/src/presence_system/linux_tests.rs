use std::os::unix::net::UnixStream;

use zbus::{Guid, zvariant::ObjectPath};

use super::*;
use crate::wire::presence::{Report, Seen, State};

const LOGIN: &str = "/org/freedesktop/login1/session/_32";
/// 24 December 2026, in seconds since the epoch.
const NOW: Duration = Duration::from_secs(1_798_070_400);

struct User;

#[zbus::interface(name = "org.freedesktop.login1.User")]
impl User {
    #[zbus(property)]
    fn display(&self) -> (String, ObjectPath<'static>) {
        ("2".into(), ObjectPath::from_static_str_unchecked(LOGIN))
    }
}

/// A login as logind describes it.
#[derive(Clone, Copy)]
struct Described {
    kind: &'static str,
    locked: bool,
    /// How long ago the desktop set the idle hint.
    idle: Option<Duration>,
}

const IN_USE: Described = Described {
    kind: "wayland",
    locked: false,
    idle: None,
};

#[zbus::interface(name = "org.freedesktop.login1.Session")]
impl Described {
    #[zbus(property, name = "Type")]
    fn kind(&self) -> String {
        self.kind.into()
    }

    #[zbus(property)]
    fn locked_hint(&self) -> bool {
        self.locked
    }

    #[zbus(property)]
    fn idle_hint(&self) -> bool {
        self.idle.is_some()
    }

    #[zbus(property)]
    fn idle_since_hint(&self) -> u64 {
        self.idle
            .map_or(0, |ago| u64::try_from((NOW - ago).as_micros()).unwrap())
    }
}

struct Locker(bool);

#[zbus::interface(name = "org.freedesktop.ScreenSaver")]
impl Locker {
    fn get_active(&self) -> bool {
        self.0
    }
}

/// Both buses of a computer in one connection, whose other end answers as
/// logind does and, where there is one, as the screen locker.
fn computer(login: Option<Described>, locker: Option<bool>) -> (Connection, Connection) {
    let (asks, answers) = UnixStream::pair().unwrap();
    std::thread::scope(|scope| {
        let answers = scope.spawn(move || {
            // Something is always served, for only then does this end refuse
            // what it hasn't got, as a bus does.
            let mut served = Builder::async_io_unix_stream(answers)
                .server(Guid::generate())
                .unwrap()
                .p2p()
                .serve_at("/elsewhere", User)
                .unwrap();
            if let Some(login) = login {
                served = served.serve_at(USER, User).unwrap();
                served = served.serve_at(LOGIN, login).unwrap();
            }
            if let Some(locker) = locker {
                served = served.serve_at(LOCKER_PATH, Locker(locker)).unwrap();
            }
            served.build().unwrap()
        });
        let asks = Builder::async_io_unix_stream(asks).p2p().build().unwrap();
        (asks, answers.join().unwrap())
    })
}

/// What the app would report of that computer with its window in front.
fn state(login: Option<Described>, locker: Option<bool>) -> State {
    let (bus, _answers) = computer(login, locker);
    let kept = Mutex::new(Some(bus));
    let again = || -> zbus::Result<Builder<'static>> { panic!("the bus was let go") };
    let hint = on(&kept, again, |bus| Login::of_the_desktop(bus)?.locked());
    let locked = locked(hint, || on(&kept, again, locker_has_it));
    let idle_for = on(&kept, again, |bus| {
        Login::of_the_desktop(bus)?.idle_for(NOW)
    });
    Report::of(&Seen {
        locked,
        idle_for: idle_for.flatten(),
        frontmost: true,
        ..Seen::default()
    })
    .state
}

#[test]
fn a_linux_desktop_reports_a_locked_screen_and_a_person_who_is_away() {
    let minutes = |count: u64| Some(Duration::from_secs(60 * count));
    for (login, locker, expected) in [
        (IN_USE, None, State::Active),
        (IN_USE, Some(false), State::Active),
        (
            Described {
                locked: true,
                ..IN_USE
            },
            None,
            State::Locked,
        ),
        // Older versions of KDE Plasma set no hint.
        (IN_USE, Some(true), State::Locked),
        (
            Described {
                idle: minutes(1),
                ..IN_USE
            },
            None,
            State::Active,
        ),
        (
            Described {
                idle: minutes(3),
                ..IN_USE
            },
            None,
            State::Idle,
        ),
        (
            Described {
                kind: "x11",
                idle: minutes(3),
                ..IN_USE
            },
            None,
            State::Idle,
        ),
        // The text console was left alone, not the desktop started there.
        (
            Described {
                kind: "tty",
                idle: minutes(3),
                ..IN_USE
            },
            None,
            State::Active,
        ),
    ] {
        assert_eq!(
            state(Some(login), locker),
            expected,
            "{}, locked: {}, idle: {:?}, locker: {locker:?}",
            login.kind,
            login.locked,
            login.idle
        );
    }
}

#[test]
fn a_computer_without_logind_says_nothing_of_the_person() {
    // The bus is there and logind isn't, and then no bus at all.
    assert_eq!(state(None, None), State::Active);
    let nothing = || Err(zbus::Error::InterfaceNotFound);
    assert_eq!(on(&Mutex::new(None), nothing, |_| Ok(true)), None);
    assert_eq!(locked(None, || panic!("the locker was asked")), None);
}
