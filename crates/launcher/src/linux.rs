//! Linux has no way to bring another program's window forward that works on
//! every desktop, so the person is always told, by a desktop notification.

use std::{collections::HashMap, time::Duration};

use zbus::{Connection, Message, zvariant::Value};

use crate::OpenCopy;

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const POST_TIMEOUT: Duration = Duration::from_secs(2);

pub(crate) fn bring_forward(_: OpenCopy) -> bool {
    false
}

pub(crate) fn tell(program: &str, title: &str, text: &str) {
    post_and_wait(program, title, text);
}

/// Shows one notification without a window or a connection to the desktop
/// that is already open, for a program that is about to end, and waits for it
/// for two seconds at most. `program` is the name it goes out under.
pub fn post_and_wait(program: &str, title: &str, body: &str) {
    let (program, title, body) = (program.to_owned(), title.to_owned(), body.to_owned());
    bounded_post(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread().build() else {
            return;
        };
        let _ = runtime.block_on(async {
            let bus = Connection::session().await?;
            notify(&bus, &program, &title, &body, &[], HashMap::new()).await
        });
    });
}

fn bounded_post(send: impl FnOnce() + Send + 'static) {
    // The program is about to end. Wait briefly for the bus and the
    // notification server, but don't join a worker that may still be stuck.
    let (done, wait) = std::sync::mpsc::channel();
    if std::thread::Builder::new()
        .spawn(move || {
            send();
            let _ = done.send(());
        })
        .is_ok()
    {
        let _ = wait.recv_timeout(POST_TIMEOUT);
    }
}

/// Asks the desktop's notification service on `bus` to show a notification,
/// and returns the service's reply, which holds the notification's number.
pub async fn notify(
    bus: &Connection,
    program: &str,
    title: &str,
    body: &str,
    actions: &[&str],
    hints: HashMap<&str, Value<'_>>,
) -> zbus::Result<Message> {
    bus.call_method(
        Some(SERVICE),
        PATH,
        Some(SERVICE),
        "Notify",
        &(program, 0u32, "", title, body, actions, hints, -1i32),
    )
    .await
}

#[cfg(test)]
#[test]
fn a_notification_returns_when_bus_does_not_answer() {
    let (attempted, attempt) = std::sync::mpsc::channel();
    let (release, stalled) = std::sync::mpsc::channel::<()>();
    let start = std::time::Instant::now();
    bounded_post(move || {
        let _ = attempted.send(());
        let _ = stalled.recv_timeout(Duration::from_secs(5));
    });
    let elapsed = start.elapsed();
    drop(release);
    assert!(attempt.try_recv().is_ok(), "must attempt the notification");
    assert!(
        elapsed < Duration::from_secs(3),
        "waiting for the session bus took {elapsed:?}, more than the two-second budget"
    );
}
