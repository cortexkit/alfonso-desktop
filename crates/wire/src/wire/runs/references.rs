//! The exact chat and message references Spending Tracker records for a
//! run and for each of its calls: the chat the run's messages are stored
//! in, the run's opening entry, its first reply, and the reply each call
//! stored. Older replies leave every one of them out.
//!
//! Each reference is read on its own. One that is missing is absent; one
//! given in a shape this app can't read is kept as unreadable, with the
//! reason naming the member, and never counts as absent, so whatever reads
//! it can refuse to stand anything else in for it. Neither ever makes the
//! run or the call around it unreadable.

use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// One reference as the service gave it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reference<T> {
    /// Not given, or given as null.
    #[default]
    Absent,
    Given(T),
    /// Given in a shape this app can't read. The words name the member,
    /// never its contents.
    Unreadable(&'static str),
}

impl Reference<String> {
    pub fn as_deref(&self) -> Reference<&str> {
        match self {
            Reference::Absent => Reference::Absent,
            Reference::Given(id) => Reference::Given(id),
            Reference::Unreadable(why) => Reference::Unreadable(why),
        }
    }
}

/// A chat by the store that keeps it and its session there. The store is
/// the one the messages are in, which can differ from the program that
/// paid for the calls: OpenCode 2's chats bill as OpenCode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredChat {
    pub harness: String,
    pub session: String,
}

/// A message id: a string with something in it.
fn message(value: Option<Value>, why: &'static str) -> Reference<String> {
    match value {
        None => Reference::Absent,
        Some(Value::String(id)) if !id.is_empty() => Reference::Given(id),
        Some(_) => Reference::Unreadable(why),
    }
}

/// A locator's `start_mid`: the entry the run opened with, which can be
/// the prompt rather than a reply.
pub(crate) fn start_mid<'de, D: Deserializer<'de>>(d: D) -> Result<Reference<String>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    Ok(message(value, "a start_mid that isn’t a message id"))
}

/// A locator's `first_reply_mid`: the first reply the run's model wrote.
pub(crate) fn first_reply_mid<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Reference<String>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    Ok(message(value, "a first_reply_mid that isn’t a message id"))
}

/// A call's `reply_mid`: the reply the call stored.
pub(crate) fn reply_mid<'de, D: Deserializer<'de>>(d: D) -> Result<Reference<String>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    Ok(message(value, "a reply_mid that isn’t a message id"))
}

/// A locator's `chat`: an object naming both the store and the session,
/// each a string with something in it.
pub(crate) fn chat<'de, D: Deserializer<'de>>(d: D) -> Result<Reference<StoredChat>, D::Error> {
    let Some(value) = Option::<Value>::deserialize(d)? else {
        return Ok(Reference::Absent);
    };
    let Value::Object(chat) = value else {
        return Ok(Reference::Unreadable("a chat that isn’t an object"));
    };
    let named = |member: &str| match chat.get(member) {
        Some(Value::String(name)) if !name.is_empty() => Some(name.clone()),
        _ => None,
    };
    Ok(match (named("harness"), named("session")) {
        (Some(harness), Some(session)) => Reference::Given(StoredChat { harness, session }),
        (None, _) => Reference::Unreadable("a chat without a harness"),
        (Some(_), None) => Reference::Unreadable("a chat without a session"),
    })
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;
    use serde_json::json;

    use super::{Reference, StoredChat};

    #[derive(Deserialize)]
    struct Holder {
        #[serde(default, deserialize_with = "super::chat")]
        chat: Reference<StoredChat>,
        #[serde(default, deserialize_with = "super::start_mid")]
        start_mid: Reference<String>,
    }

    fn read(value: serde_json::Value) -> Holder {
        serde_json::from_value(value).expect("a reference never makes its holder unreadable")
    }

    #[test]
    fn each_reference_is_absent_given_or_unreadable_for_its_own_reason() {
        let absent = read(json!({}));
        assert_eq!(absent.chat, Reference::Absent);
        assert_eq!(absent.start_mid, Reference::Absent);
        let null = read(json!({"chat": null, "start_mid": null}));
        assert_eq!(null.chat, Reference::Absent);
        assert_eq!(null.start_mid, Reference::Absent);
        let given = read(json!({"chat": {"harness": "pi", "session": "s"}, "start_mid": "m"}));
        assert_eq!(
            given.chat,
            Reference::Given(StoredChat {
                harness: "pi".into(),
                session: "s".into()
            })
        );
        assert_eq!(given.start_mid, Reference::Given("m".into()));
        for (chat, why) in [
            (json!("pi"), "a chat that isn’t an object"),
            (json!({"session": "s"}), "a chat without a harness"),
            (
                json!({"harness": "", "session": "s"}),
                "a chat without a harness",
            ),
            (
                json!({"harness": "pi", "session": 5}),
                "a chat without a session",
            ),
        ] {
            assert_eq!(
                read(json!({ "chat": chat })).chat,
                Reference::Unreadable(why)
            );
        }
        for start in [json!(""), json!(7), json!(["m"])] {
            assert_eq!(
                read(json!({ "start_mid": start })).start_mid,
                Reference::Unreadable("a start_mid that isn’t a message id")
            );
        }
    }
}
