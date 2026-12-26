use std::{collections::HashMap, future::poll_fn};

use alfonso_launcher::notify;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use zbus::{
    Connection, MatchRule, Message, MessageStream, export::futures_core::Stream as _,
    message::Type, zvariant::Value,
};

use super::{APP_NAME, Click, Post};
use crate::source::Live;

/// Shows one notification for a program that can't start or has already quit.
/// The setup program (Alfonso Setup) is no part of the regular app, so its
/// notification goes out under its own name.
pub(crate) use alfonso_launcher::post_and_wait as post_startup_failure;

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const DEFAULT_ACTION: &str = "default";

/// What the app asks of the desktop's notification service.
pub(super) enum Request {
    Post(Post),
    /// Takes the notifications with this key away again.
    Remove(String),
}

/// The notifications still in the desktop's list. Each is named by the program
/// that ran the service and the number it gave, because a service that was
/// started again may give the same number to another app's notification.
#[derive(Default)]
struct Posted(HashMap<(Option<String>, u32), Shown>);

struct Shown {
    key: String,
    run: String,
    /// The desktop's permission to bring a window forward, which comes just
    /// before the press it belongs to.
    token: Option<String>,
}

pub(super) fn start(
    live: &Live,
    click: impl Fn(Click) + Send + Sync + 'static,
) -> UnboundedSender<Request> {
    let (send, mut requests) = mpsc::unbounded_channel();
    live.launch(async move {
        while let Some(first) = requests.recv().await {
            // With no connection nothing is known that could be taken away.
            if matches!(first, Request::Remove(_)) {
                continue;
            }
            let ended = match Connection::session().await {
                Ok(bus) => serve(&bus, first, &mut requests, &click).await,
                Err(error) => Err(error),
            };
            if let Err(error) = ended {
                alfonso_core::log_line!(
                    "notifications: the desktop notification service could not be reached: {error}"
                );
            }
        }
    });
    send
}

/// Carries out `first` and every request after it on `bus`, and hands each
/// press on one of the notifications to `click`.
async fn serve(
    bus: &Connection,
    first: Request,
    requests: &mut UnboundedReceiver<Request>,
    click: &impl Fn(Click),
) -> zbus::Result<()> {
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(SERVICE)?
        .path(PATH)?
        .build();
    // Listen before the first post. A click racing the reply then waits in
    // the stream until we know the id the server assigned.
    let mut signals = MessageStream::for_match_rule(rule, bus, None).await?;
    let mut posted = Posted::default();
    carry_out(bus, first, &mut posted).await;
    loop {
        tokio::select! {
            message = poll_fn(|cx| std::pin::Pin::new(&mut signals).poll_next(cx)) => {
                let Some(message) = message else { return Ok(()) };
                if let Some(response) = posted.clicked(&message?) {
                    click(response);
                }
            }
            next = requests.recv() => {
                let Some(next) = next else { return Ok(()) };
                carry_out(bus, next, &mut posted).await;
            }
        }
    }
}

async fn carry_out(bus: &Connection, request: Request, posted: &mut Posted) {
    match request {
        Request::Post(next) => {
            // A second one about the same item takes the place of the first,
            // whose press would open nothing anymore.
            close(bus, &next.key, posted).await;
            post(bus, next, posted).await;
        }
        Request::Remove(key) => close(bus, &key, posted).await,
    }
}

async fn post(bus: &Connection, post: Post, posted: &mut Posted) {
    let mut hints = HashMap::from([("suppress-sound", Value::Bool(true))]);
    if let Some(path) = &post.picture {
        // The hint names a local file by URI, not by a theme icon name.
        let mut uri = String::from("file://");
        for &byte in path.as_os_str().as_encoded_bytes() {
            if byte.is_ascii_alphanumeric()
                || matches!(byte, b'/' | b'-' | b'.' | b'_' | b'~' | b'&')
            {
                uri.push(char::from(byte));
            } else {
                use std::fmt::Write as _;
                let _ = write!(uri, "%{byte:02X}");
            }
        }
        hints.insert("image-path", Value::from(uri));
    }
    let result = notify(
        bus,
        APP_NAME,
        &post.title,
        &post.body,
        &[DEFAULT_ACTION, DEFAULT_ACTION],
        hints,
    )
    .await;
    match result {
        Ok(reply) => {
            if let Ok(id) = reply.body().deserialize::<u32>() {
                let owner = reply.header().sender().map(ToString::to_string);
                posted.0.insert(
                    (owner, id),
                    Shown {
                        key: post.key,
                        run: post.run,
                        token: None,
                    },
                );
            }
        }
        Err(error) => alfonso_core::log_line!(
            "notifications: the desktop did not show the notification: {error}"
        ),
    }
}

/// Takes every notification with this key out of the desktop's list. A service
/// that has gone took its own along, so its refusal needs no word.
async fn close(bus: &Connection, key: &str, posted: &mut Posted) {
    let gone: Vec<_> = posted
        .0
        .extract_if(|_, shown| shown.key == key)
        .map(|(name, _)| name)
        .collect();
    for (owner, id) in gone {
        let _ = bus
            .call_method(
                owner.as_deref(),
                PATH,
                Some(SERVICE),
                "CloseNotification",
                &(id,),
            )
            .await;
    }
}

impl Posted {
    /// The press `message` tells of, if it is one on a notification of ours.
    fn clicked(&mut self, message: &Message) -> Option<Click> {
        let header = message.header();
        let owner = header.sender().map(ToString::to_string);
        let body = message.body();
        match header.member()?.as_str() {
            "ActivationToken" => {
                let (id, token) = body.deserialize::<(u32, String)>().ok()?;
                self.0.get_mut(&(owner, id))?.token = Some(token);
                None
            }
            "ActionInvoked" => {
                let (id, action) = body.deserialize::<(u32, &str)>().ok()?;
                let shown = (action == DEFAULT_ACTION)
                    .then(|| self.0.remove(&(owner, id)))
                    .flatten()?;
                Some(Click {
                    key: shown.key,
                    run: shown.run,
                    token: shown.token,
                })
            }
            "NotificationClosed" => {
                let (id, _) = body.deserialize::<(u32, u32)>().ok()?;
                self.0.remove(&(owner, id));
                None
            }
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "linux_tests.rs"]
mod tests;
