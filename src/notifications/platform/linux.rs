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

type Posted = HashMap<(String, u32), Click>;

pub(super) fn start(
    live: &Live,
    click: impl Fn(Click) + Send + Sync + 'static,
) -> UnboundedSender<Post> {
    let (send, mut posts) = mpsc::unbounded_channel();
    live.launch(async move {
        while let Some(first) = posts.recv().await {
            if let Err(error) = listen(first, &mut posts, &click).await {
                alfonso_core::log_line!(
                    "notifications: the desktop notification service could not be reached: {error}"
                );
            }
        }
    });
    send
}

async fn listen(
    first: Post,
    posts: &mut UnboundedReceiver<Post>,
    click: &impl Fn(Click),
) -> zbus::Result<()> {
    let bus = Connection::session().await?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(SERVICE)?
        .path(PATH)?
        .build();
    // Listen before the first post. A click racing the reply then waits in
    // the stream until we know the id the server assigned.
    let mut signals = MessageStream::for_match_rule(rule, &bus, None).await?;
    let mut posted = Posted::new();
    post(&bus, first, &mut posted).await;
    loop {
        tokio::select! {
            message = poll_fn(|cx| std::pin::Pin::new(&mut signals).poll_next(cx)) => {
                let Some(message) = message else { return Ok(()) };
                if let Some(response) = clicked(&message?, &mut posted) {
                    click(response);
                }
            }
            next = posts.recv() => {
                let Some(next) = next else { return Ok(()) };
                post(&bus, next, &mut posted).await;
            }
        }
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
            // Bind each id to the owner that issued it. A restarted service
            // may reuse the same number for another app's notification.
            if let (Some(owner), Ok(id)) =
                (reply.header().sender(), reply.body().deserialize::<u32>())
            {
                posted.insert(
                    (owner.to_string(), id),
                    Click {
                        key: post.key,
                        run: post.run,
                    },
                );
            }
        }
        Err(error) => alfonso_core::log_line!(
            "notifications: the desktop did not show the notification: {error}"
        ),
    }
}

fn clicked(message: &Message, posted: &mut Posted) -> Option<Click> {
    let header = message.header();
    let owner = header.sender()?.to_string();
    match header.member()?.as_str() {
        "ActionInvoked" => {
            let body = message.body();
            let (id, action) = body.deserialize::<(u32, &str)>().ok()?;
            (action == DEFAULT_ACTION)
                .then(|| posted.remove(&(owner, id)))
                .flatten()
        }
        "NotificationClosed" => {
            let (id, _) = message.body().deserialize::<(u32, u32)>().ok()?;
            posted.remove(&(owner, id));
            None
        }
        _ => None,
    }
}
