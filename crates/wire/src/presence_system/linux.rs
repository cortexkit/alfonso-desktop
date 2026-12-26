//! What a Linux desktop says of the person: whether the screen is locked, and
//! whether they have left the computer alone for a while.
//!
//! systemd-logind keeps the logins of the computer, and the desktop sets both
//! as hints on the login it runs in: `LockedHint`, and `IdleHint` with the
//! time since when. They are the same under X11 and Wayland. Older versions of
//! KDE Plasma lock the screen without the hint, so where it isn't set the
//! desktop's screen locker is asked as well. A desktop that sets no idle hint
//! never reports the person as away, and neither does a computer without
//! logind, whose screen counts as neither locked nor unlocked.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zbus::{
    blocking::{Connection, Proxy, connection::Builder},
    proxy::MethodFlags,
    zvariant::{OwnedObjectPath, Value},
};

const LOGIND: &str = "org.freedesktop.login1";
/// The user the asking program belongs to, so it names the right one also when
/// the app was started by a service, which is in no login.
const USER: &str = "/org/freedesktop/login1/user/self";
const USER_INTERFACE: &str = "org.freedesktop.login1.User";
const LOGIN_INTERFACE: &str = "org.freedesktop.login1.Session";
const LOCKER: &str = "org.freedesktop.ScreenSaver";
const LOCKER_PATH: &str = "/org/freedesktop/ScreenSaver";

/// A bus answers at once or something is wrong with it. The next look asks
/// again.
const TIMEOUT: Duration = Duration::from_secs(2);

/// The two buses, each kept open from one look to the next while it answers.
static SYSTEM: Mutex<Option<Connection>> = Mutex::new(None);
static DESKTOP: Mutex<Option<Connection>> = Mutex::new(None);

/// Whether the screen is locked.
pub fn screen_locked() -> Option<bool> {
    let hint = on(&SYSTEM, Builder::system, |bus| {
        Login::of_the_desktop(bus)?.locked()
    });
    locked(hint, || on(&DESKTOP, Builder::session, locker_has_it))
}

/// How long the desktop has called the person away, and zero while it doesn't.
pub fn idle_for() -> Option<Duration> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    on(&SYSTEM, Builder::system, |bus| {
        Login::of_the_desktop(bus)?.idle_for(now)
    })
    .flatten()
}

/// Asks on the bus held in `kept`, or on a new one from `open`. A refusal is an
/// answer; after any other failure the bus is let go.
fn on<T>(
    kept: &Mutex<Option<Connection>>,
    open: impl FnOnce() -> zbus::Result<Builder<'static>>,
    ask: impl FnOnce(&Connection) -> zbus::Result<T>,
) -> Option<T> {
    let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.is_none() {
        *kept = Some(open().ok()?.method_timeout(TIMEOUT).build().ok()?);
    }
    match ask(kept.as_ref()?) {
        Ok(answer) => Some(answer),
        Err(zbus::Error::MethodError(..)) => None,
        Err(_) => {
            *kept = None;
            None
        }
    }
}

/// Whether the screen is locked by the login's hint, or else by the locker,
/// which is asked only where a hint that isn't set could mean that this
/// desktop doesn't set it.
fn locked(hint: Option<bool>, locker: impl FnOnce() -> Option<bool>) -> Option<bool> {
    Some(hint? || locker().unwrap_or(false))
}

/// Whether the desktop's screen locker says that it has locked the screen. No
/// locker is started for the question.
fn locker_has_it(bus: &Connection) -> zbus::Result<bool> {
    let locker = Proxy::new(bus, LOCKER, LOCKER_PATH, LOCKER)?;
    let active = locker.call_with_flags("GetActive", MethodFlags::NoAutoStart.into(), &())?;
    Ok(active.unwrap_or(false))
}

/// The login the person's desktop runs in.
struct Login<'a> {
    bus: &'a Connection,
    path: OwnedObjectPath,
}

impl<'a> Login<'a> {
    fn of_the_desktop(bus: &'a Connection) -> zbus::Result<Self> {
        let (_, path): (String, OwnedObjectPath) = property(bus, USER, USER_INTERFACE, "Display")?;
        Ok(Self { bus, path })
    }

    fn property<T>(&self, name: &str) -> zbus::Result<T>
    where
        T: for<'v> TryFrom<Value<'v>, Error = zbus::zvariant::Error>,
    {
        property(self.bus, self.path.as_str(), LOGIN_INTERFACE, name)
    }

    fn locked(&self) -> zbus::Result<bool> {
        self.property("LockedHint")
    }

    /// How long the hint is set, at `now` since the epoch. In a login without
    /// graphics logind goes by the keys pressed in the text console, which says
    /// nothing of a desktop that was started from there.
    fn idle_for(&self, now: Duration) -> zbus::Result<Option<Duration>> {
        let kind: String = self.property("Type")?;
        if !matches!(kind.as_str(), "x11" | "wayland" | "mir") {
            return Ok(None);
        }
        if !self.property::<bool>("IdleHint")? {
            return Ok(Some(Duration::ZERO));
        }
        let since = Duration::from_micros(self.property("IdleSinceHint")?);
        Ok(Some(now.saturating_sub(since)))
    }
}

/// One property of one of logind's objects, read fresh.
fn property<T>(bus: &Connection, path: &str, interface: &str, name: &str) -> zbus::Result<T>
where
    T: for<'v> TryFrom<Value<'v>, Error = zbus::zvariant::Error>,
{
    let reply = bus.call_method(
        Some(LOGIND),
        path,
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &(interface, name),
    )?;
    let body = reply.body();
    Ok(body.deserialize::<Value>()?.downcast()?)
}

#[cfg(test)]
#[path = "linux_tests.rs"]
mod tests;
