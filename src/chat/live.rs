//! The two rows' worth of a chat that need more than its list: a message still in
//! the outbox, and chat pages saved in a folder. The words that rows and the
//! dialogs opened from them share are `alfonso-chat`'s, passed on here.

use alfonso_core::model::written_at;
use alfonso_core::wire::outbox;
#[cfg(any(test, feature = "tooling"))]
use serde_json::Value;

pub use alfonso_chat::rows::ending::{ended_note, ending_line, run_ending, stored_failed};
use alfonso_chat::words::quoting;

use super::items::{Action, Does, FilePicture, Item, MessageFile, Sending, SendingKind, User};

/// A message the person sent, as the chat shows it at its end until its list has
/// it: their words, how the message stands, and what they can do about it.
/// `behind` is the turn the message waits for, and whether its runner has to come
/// back first. `name` is who it goes to, and `computers` the names of the
/// computers the words can give. `now` is when the person reads it, in epoch
/// milliseconds: a time on another day (when a chat that is ending is deleted) is
/// given with its day.
///
/// The item's id is the message's own, which a press on a choice names.
/// With `away`, the Fonso is held on another computer, read from there or
/// waiting for that computer's link: the choices that would send to this
/// computer (Send now, Send again) are left out.
pub fn outgoing(
    sent: &outbox::Sent,
    behind: (Option<&outbox::Behind>, Option<&'static str>),
    name: &str,
    computers: outbox::Computers<'_, Option<&str>>,
    away: bool,
    now: i64,
    display: &crate::scene_clock::Clock,
) -> Item {
    let zone = display.zone();
    let standing = outbox::standing_behind(
        sent,
        behind,
        name,
        outbox::Computers {
            moved_to: || computers.moved_to,
            serving: computers.serving,
        },
        |at| written_at(at, now, zone),
        (now, || display.now()),
        zone,
    );
    bubble(sent, standing, away, now, zone)
}

/// The person's bubble of a message that stands like this.
fn bubble(
    sent: &outbox::Sent,
    standing: outbox::Standing,
    away: bool,
    now: i64,
    zone: alfonso_core::clock::Zone,
) -> Item {
    let kind = match standing.tone {
        outbox::Tone::Quiet => SendingKind::Floating,
        outbox::Tone::Warn => SendingKind::Unconfirmed,
        outbox::Tone::Temporary => SendingKind::TemporaryRefusal,
        outbox::Tone::Danger => SendingKind::Failed,
    };
    let does = |choice: outbox::Choice| {
        use outbox::Choice;
        Some(match choice {
            Choice::SendNow | Choice::TryNow | Choice::TryAgain if away => return None,
            Choice::SendNow => Does::SendNow,
            Choice::TryNow | Choice::TryAgain => Does::TryAgain,
            Choice::CallDoctor => Does::CallDoctor,
            Choice::Edit => Does::Edit,
            Choice::Delete => Does::Delete,
            Choice::Discard => Does::Discard,
        })
    };
    let actions = standing
        .choices()
        .filter_map(|choice| {
            Some(Action {
                label: choice.label().into(),
                does: Some(does(choice)?),
            })
        })
        .collect();
    let press = standing.press.and_then(does);
    let (quote, text) = quoting(&sent.text);
    Item::User(User {
        id: sent.id.clone(),
        text,
        quote,
        changed_by: Vec::new(),
        about: None,
        photos: 0,
        files: sent
            .files
            .iter()
            .enumerate()
            .map(|(at, file)| MessageFile {
                name: file.name.clone(),
                mime: Some(file.mime.clone()),
                bytes: sent
                    .missing(at)
                    .is_none()
                    .then_some(file.bytes.len() as u64),
                picture: alfonso_core::panes::chat_files::is_picture(&file.mime)
                    .then(|| FilePicture::Held(super::files::picture_key(file))),
                width: None,
                height: None,
                stored_chat: None,
                sha256: None,
            })
            .collect(),
        sending: Some(Sending {
            kind,
            text: standing.line,
            reason: standing.reason,
            actions,
            tip: press.and(standing.tip),
            press,
        }),
        time: written_at(sent.at, now, zone),
    })
}

/// The messages of the chat pages saved in `folder` as one page, oldest first. Each
/// file is one reply to a read of a chat's page, as Occipital sent it.
#[cfg(any(test, feature = "tooling"))]
pub fn recorded(folder: &std::path::Path) -> Result<Value, String> {
    let said = |what: &dyn std::fmt::Display| format!("{}: {what}", folder.display());
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .map_err(|e| said(&e))?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    let mut messages = Vec::new();
    for file in files {
        let bytes = std::fs::read(&file).map_err(|e| said(&e))?;
        let mut page: Value =
            serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", file.display()))?;
        if let Some(result) = page.get_mut("result") {
            page = result.take();
        }
        let rows = page.get_mut("messages").and_then(Value::as_array_mut);
        messages.append(rows.ok_or_else(|| format!("{}: no messages", file.display()))?);
    }
    // The pages may be saved newest first. A message's ordinal is its
    // place in the chat. A chat with any message that has none is left in
    // the order its pages were saved in.
    let ordinal = |message: &Value| message["ordinal"].as_u64();
    if messages.iter().all(|message| ordinal(message).is_some()) {
        messages.sort_by_key(ordinal);
    }
    messages.dedup_by(|a, b| a["messageId"] == b["messageId"]);
    if messages.is_empty() {
        return Err(said(&"no saved chat pages"));
    }
    Ok(serde_json::json!({"messages": messages}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the chat shows under a message of the person's that stands as
    /// `state`: the line's kind and words, the reason line, and the choices
    /// by what each does, in the order they are drawn.
    fn stands(state: outbox::SendState) -> (SendingKind, String, Option<String>, Vec<Does>) {
        let sent = outbox::Sent::for_test("Is the release ready?", state);
        let Item::User(user) = outgoing(
            &sent,
            (None, None),
            "Mira",
            outbox::Computers {
                moved_to: None,
                serving: None,
            },
            false,
            0,
            &crate::scene_clock::Clock::new(true, || 0),
        ) else {
            panic!("a message of the person's is theirs");
        };
        assert_eq!(user.id, sent.id, "a press on a choice names the message");
        let sending = user.sending.expect("it is not in the chat yet");
        let does = sending.actions.iter().filter_map(|action| action.does);
        (sending.kind, sending.text, sending.reason, does.collect())
    }

    /// The line of a message that may have arrived sends it again on a
    /// press, as its Send again does, with the warning as its tooltip;
    /// for an Alfonso held on another computer it does nothing, as Send
    /// again isn't offered there.
    #[test]
    fn the_line_of_a_message_that_may_have_arrived_presses_send_again_only_here() {
        let sent = outbox::Sent::for_test(
            "Is the release ready?",
            outbox::SendState::Unknown("no answer came back".into()),
        );
        let line = |away| {
            let Item::User(user) = outgoing(
                &sent,
                (None, None),
                "Mira",
                outbox::Computers {
                    moved_to: None,
                    serving: None,
                },
                away,
                0,
                &crate::scene_clock::Clock::new(true, || 0),
            ) else {
                panic!("a message of the person's is theirs");
            };
            let sending = user.sending.expect("it is not in the chat yet");
            (sending.press, sending.tip)
        };
        assert_eq!(
            line(false),
            (
                Some(Does::TryAgain),
                Some(alfonso_core::wire::unsent::POSTS_TWICE.into())
            )
        );
        assert_eq!(line(true), (None, None));
    }

    // The words and the choices are the data layer's. What is decided here
    // is only which look each standing gets, that every choice offered is
    // drawn with what it does, and the order they stand in.
    #[test]
    fn a_message_not_delivered_shows_how_it_stands_and_what_can_be_done() {
        use outbox::SendState;
        let (kind, line, reason, does) = stands(SendState::Sending);
        assert_eq!(
            (kind, line.as_str()),
            (SendingKind::Floating, "Sending\u{2026}")
        );
        assert_eq!((reason, does), (None, Vec::new()));

        // Refused for a reason waiting won't change: it couldn't be sent,
        // says why, and its words can be taken back or put away.
        let (kind, line, reason, does) = stands(SendState::NotSent("no link".into()));
        assert_eq!(
            (kind, line.as_str()),
            (SendingKind::Failed, "Couldn\u{2019}t be sent")
        );
        assert_eq!(reason.as_deref(), Some("No link."));
        assert_eq!(does, [Does::Edit, Does::Delete]);

        let (kind, line, _, does) = stands(SendState::Unconfirmed);
        assert_eq!(
            (kind, line.as_str()),
            (SendingKind::Unconfirmed, "May not have arrived")
        );
        assert_eq!(does, [Does::Delete]);

        // A message held by a move has its own status, but can still be
        // edited or removed before the next attempt.
        let (kind, line, reason, does) = stands(SendState::DeferredByMove);
        assert_eq!(
            (kind, line.as_str()),
            (
                SendingKind::TemporaryRefusal,
                "Mira is moving. Your message goes out once the move is done."
            )
        );
        assert_eq!(reason, None);
        assert_eq!(does, [Does::Edit, Does::Delete]);

        // One held while the agent's runner restarts looks like one on its
        // way, and offers nothing: the host sends it itself.
        let (kind, line, reason, does) = stands(SendState::Held);
        assert_eq!(
            (kind, line.as_str()),
            (SendingKind::Floating, "Sending\u{2026}")
        );
        assert_eq!((reason, does), (None, Vec::new()));

        // One the host gave up on was never delivered.
        let (kind, line, reason, does) = stands(SendState::RunnerUnavailable);
        assert_eq!(
            (kind, line.as_str()),
            (SendingKind::Failed, "Didn\u{2019}t reach Mira")
        );
        assert_eq!(
            reason.as_deref(),
            Some("Mira was restarting and didn\u{2019}t come back in time.")
        );
        assert_eq!(does, [Does::TryAgain, Does::Edit, Does::Delete]);

        // One sent to a chat that is being deleted can't be tried again:
        // the chat takes no new messages. Its words can still be taken back.
        let (kind, line, reason, does) = stands(SendState::Released(None));
        assert_eq!(
            (kind, line.as_str()),
            (SendingKind::Failed, "Couldn\u{2019}t be sent")
        );
        assert_eq!(
            reason.as_deref(),
            Some("This chat is ending. It takes no new messages.")
        );
        assert_eq!(does, [Does::Edit, Does::Delete]);

        let (_, _, _, does) = stands(SendState::HostRefused(None));
        assert_eq!(does, [Does::CallDoctor, Does::Edit, Does::Delete]);
    }
}
