use std::sync::Arc;

use alfonso_core::{
    panes::details_dialog::mail::Source,
    wire::{self, mail},
};
use subc_client_rs::{SubcConsumer, SubscribeOptions};

use super::{Offer, Offers, Out};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Watch {
    Registry,
    Source(Source),
}

impl Watch {
    pub(super) const ALL: [Self; 3] = [
        Self::Registry,
        Self::Source(Source::Gmail),
        Self::Source(Source::AppleMail),
    ];

    pub(super) fn for_offers(offers: Offers) -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().filter(move |watch| match *watch {
            Self::Registry => offers.registry_watch == Offer::Ready,
            Self::Source(source) => offers.source(source).watch == Offer::Ready,
        })
    }

    fn request(self) -> wire::Request {
        match self {
            // Watching the fleet also covers changes to another Fonso that
            // affect the owner shown in every local picker's address list.
            Self::Registry => mail::Scope::default().watch(),
            Self::Source(source) => mail::source_watch(source.provider()),
        }
    }
}

pub(super) async fn follow(
    consumer: Arc<SubcConsumer>,
    out: Out,
    watch: Watch,
    epoch: u64,
    generation: u64,
) {
    let invalidate = || {
        out.change(move |data| {
            let transport = &mut data.mail.transport;
            if transport.generation == generation {
                transport.notices.insert(watch);
            }
        })
    };
    let mut failures = 0u32;
    while consumer.current_epoch() == epoch {
        let (target, identity, body) = watch.request();
        let stream = consumer
            .subscribe(target, identity, body, SubscribeOptions::default())
            .await;
        if !invalidate() {
            return;
        }
        if let Ok(mut stream) = stream {
            loop {
                let bytes = stream.events().recv().await;
                if bytes.is_none() {
                    let _ = wire::ended(&mut stream).await;
                }
                match notice(epoch, consumer.current_epoch(), bytes.as_deref()) {
                    Notice::Reconnected => return,
                    Notice::Read => {
                        if !invalidate() {
                            return;
                        }
                        if bytes.is_some() {
                            failures = 0;
                        }
                    }
                    Notice::Ignore => {}
                }
                if bytes.is_none() {
                    break;
                }
            }
        }
        failures = failures.saturating_add(1);
        tokio::time::sleep(wire::retry_wait(failures)).await;
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Notice {
    Read,
    Ignore,
    Reconnected,
}

fn notice(epoch: u64, current: u64, bytes: Option<&[u8]>) -> Notice {
    if current != epoch {
        return Notice::Reconnected;
    }
    // An event cannot supply a row; it only asks for another read. A stream
    // ending on the current connection may also have missed an invalidation.
    if bytes.is_none_or(|bytes| {
        type Map = serde_json::Map<String, serde_json::Value>;
        // The two sources, and the register's watch for every Fonso, wrap a
        // notice as a reply. Its watch for one Fonso sends it as it is.
        mail::decode::<Map>(bytes).is_ok()
            || serde_json::from_slice::<Map>(bytes)
                .is_ok_and(|notice| notice.get("kind").is_some_and(|kind| kind.is_string()))
    }) {
        Notice::Read
    } else {
        Notice::Ignore
    }
}

#[cfg(test)]
#[test]
fn mail_watch_notices_end_and_reconnect_are_distinct() {
    assert_eq!(notice(3, 3, Some(br#"{"result":{}}"#)), Notice::Read);
    assert_eq!(notice(3, 3, None), Notice::Read);
    assert_eq!(notice(3, 3, Some(b"{}")), Notice::Ignore);
    assert_eq!(
        notice(3, 3, Some(br#"{"error":{"code":"x","message":"y"}}"#)),
        Notice::Ignore
    );
    for watch in [
        include_str!(
            "../../../../fixtures/mail-assignments-v1-page-all-pretag/assignments-watch-all.json"
        ),
        include_str!(
            "../../../../fixtures/mail-assignments-v1-page-all-pretag/assignments-watch.json"
        ),
    ] {
        let recorded: serde_json::Value = serde_json::from_str(watch).unwrap();
        let notices = recorded["notices"].as_array().unwrap();
        assert_eq!(notices.len(), 2);
        for recorded in notices {
            let bytes = recorded.to_string().into_bytes();
            assert_eq!(notice(3, 3, Some(&bytes)), Notice::Read);
        }
    }
    assert_eq!(notice(3, 4, Some(br#"{"result":{}}"#)), Notice::Reconnected);
    assert_eq!(notice(3, 4, None), Notice::Reconnected);
    assert_eq!(notice(4, 4, Some(br#"{"result":{}}"#)), Notice::Read);
}
