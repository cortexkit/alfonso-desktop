//! Finding the chat message that sent a notice, a page at a time.

use crate::wire::transcript::{Key, Part, Placement, Readable, State, Transcripts};

/// A notice's time bounds reads of older pages. It doesn't establish that
/// the step containing the `say` has been saved yet.
#[derive(Debug, PartialEq, Eq)]
pub struct Target {
    pub session: Key,
    pub call_key: String,
    pub notice_ms: i64,
}

/// What to do next to reach a [`Target`] in the chat shown.
#[derive(Debug, PartialEq, Eq)]
pub enum Next<'a> {
    /// A read is under way, or the chat isn't held yet.
    Wait,
    /// Read the chat's next older page.
    ReadOlder,
    /// Stop paging back and watch for the message among new arrivals.
    Follow,
    /// The message holding the call, and the call's part in it.
    Found {
        message: &'a str,
        part: usize,
        order: Option<u64>,
    },
    /// The chat or a page needed for the search couldn't be read.
    Unavailable,
    /// The notice came from another of the Alfonso's chats.
    EarlierChat,
}

impl Target {
    /// Full history gives a contiguous search even when the chat displays
    /// only conversation. When the Simple history is also on screen, it can
    /// save a read, but its sparse rows cannot bound the full-history search.
    pub fn next<'a>(
        &self,
        shown: &Key,
        transcripts: &'a Transcripts,
        shows_simple: bool,
    ) -> Next<'a> {
        if *shown != self.session {
            return Next::EarlierChat;
        }
        if transcripts.is_not_readable(shown) {
            return Next::Unavailable;
        }
        let Some(chat) = transcripts.of(shown) else {
            return Next::Wait;
        };
        for message in chat
            .messages
            .iter()
            .chain(chat.simple.messages.iter().filter(|_| shows_simple))
        {
            if let Some(part) = message.parts.iter().position(|part| {
                matches!(part, Part::Message(say) if say.call_key.as_deref() == Some(self.call_key.as_str()))
            }) {
                let order = message.order_of(part).filter(|_| message.placement() == Placement::Ordered);
                return Next::Found { message: &message.message_id, part, order };
            }
        }
        if matches!(chat.readable, Readable::NotReadable | Readable::Unsupported)
            || matches!(chat.state, State::Failed(_))
        {
            return Next::Unavailable;
        }
        if chat.reading_older
            || chat.simple.reading
            || matches!(
                chat.state,
                State::Idle | State::Loading | State::Unlocking(_)
            )
        {
            return Next::Wait;
        }
        // The idle signal and even a later reply can beat the step that
        // produced the notice. The time bound stops paging, not following.
        if chat
            .messages
            .first()
            .and_then(|m| m.created_at_ms)
            .is_some_and(|at| at < self.notice_ms)
            || chat.older.is_none()
            || matches!(chat.state, State::Empty(_))
        {
            return Next::Follow;
        }
        if chat.older_error.is_some() {
            return Next::Unavailable;
        }
        if transcripts.older_request(shown).is_some() {
            Next::ReadOlder
        } else {
            Next::Wait
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::transcript::{Before, Transcript, page};

    fn target() -> Target {
        Target {
            session: ("broca".into(), "release".into()),
            call_key: "ck_say".into(),
            notice_ms: 1_707_000,
        }
    }

    fn ready() -> Transcript {
        let mut chat = Transcript::default();
        chat.state = State::Live;
        chat.readable = Readable::Ready;
        chat.older = Some(Before::Ordinal(1707));
        chat
    }

    #[test]
    fn reveal_pages_until_the_call_arrives_even_at_the_time_bound() {
        let target = target();
        let key = &target.session;
        let mut held = Transcripts::default();
        assert_eq!(target.next(key, &held, false), Next::Wait);
        let mut chat = ready();
        let mut recorded =
            page(fixture_bytes!("phone-reader-simple-v5/01-newest-page.json")).unwrap();
        let say = recorded.messages.remove(2);
        assert_eq!(say.created_at_ms, Some(target.notice_ms));
        let mut same_time = say.clone();
        same_time.message_id = "same-time".into();
        same_time.ordinal = Some(1708);
        same_time.parts.clear();
        chat.messages.push(same_time);
        held.hold_for_test(key.clone(), chat);
        assert_eq!(target.next(key, &held, false), Next::ReadOlder);
        let asked = held.older_request(key).unwrap();
        held.begin_older(key);
        assert_eq!(target.next(key, &held, false), Next::Wait);
        let mut before_say = say.clone();
        before_say.message_id = "before-say".into();
        before_say.ordinal = Some(1706);
        before_say.created_at_ms = Some(1_706_000);
        before_say.parts.clear();
        recorded.messages = vec![before_say, say];
        held.apply_older(key, &asked, Ok(recorded));
        // The reply includes messages older than the notice. Look for the call
        // before applying the time bound, or an entire page could be skipped.
        assert_eq!(
            target.next(key, &held, false),
            Next::Found {
                message: "m1707",
                part: 0,
                order: None
            }
        );
        let other = (key.0.clone(), "other".into());
        assert_eq!(target.next(&other, &held, false), Next::EarlierChat);
    }

    #[test]
    fn reveal_follows_without_reading_past_the_notice() {
        let target = target();
        let key = &target.session;
        let mut held = Transcripts::default();
        let mut chat = ready();
        chat.messages = page(fixture_bytes!(
            "phone-reader-simple-v5/03-older-to-the-start.json"
        ))
        .unwrap()
        .messages;
        held.hold_for_test(key.clone(), chat);
        assert!(held.older_request(key).is_some());
        assert_eq!(target.next(key, &held, false), Next::Follow);
    }

    #[test]
    fn reveal_does_not_retry_a_failed_page_or_read_past_the_start() {
        let target = target();
        let key = &target.session;
        let mut held = Transcripts::default();
        held.hold_for_test(key.clone(), ready());
        let asked = held.older_request(key).unwrap();
        held.begin_older(key);
        held.apply_older(key, &asked, Err("Page unavailable".into()));
        assert_eq!(target.next(key, &held, false), Next::Unavailable);

        let mut chat = ready();
        chat.older = None;
        held.hold_for_test(key.clone(), chat);
        assert_eq!(target.next(key, &held, false), Next::Follow);
    }
}
