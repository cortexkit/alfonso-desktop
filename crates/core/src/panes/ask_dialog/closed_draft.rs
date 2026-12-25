//! What stays of the person's own writing when a question closes: the words
//! they were writing to it, and the pictures beside them. Nobody has read
//! them, and a question can close at any moment, so they stay until the
//! person sends them to the Fonso's own chat or discards them. The closed
//! question itself takes nothing any more.

use crate::drafts::Draft;
use crate::model::{Ask, AskKind};
use crate::panes::room::quote_box::Quoted;

/// Whether `ask` keeps what was written to it once it closed: a plain
/// question, a form included. Approvals, hires and anything that carries a
/// secret forget it, so none of theirs can go into a chat.
pub fn keeps(ask: &Ask) -> bool {
    ask.kind == AskKind::Ask && ask.hire.is_none() && ask.secret.is_none() && ask.vault.is_none()
}

/// What a message box holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Holds {
    /// Words or quotes.
    pub words: bool,
    /// How many pictures, ready or still being prepared.
    pub pictures: usize,
}

impl Holds {
    pub fn is_empty(self) -> bool {
        !self.words && self.pictures == 0
    }
}

/// What the app calls the chat of the Fonso named `name`.
pub fn chat_of(name: &str) -> String {
    format!("{name}\u{2019}s chat")
}

/// That the question closed, and that what the box holds is still there.
pub fn still_here(holds: Holds) -> &'static str {
    match (holds.words, holds.pictures) {
        (true, _) => "This question was closed. Your text is still here.",
        (_, 0) => "This question was closed.",
        (_, 1) => "This question was closed. Your picture is still here.",
        _ => "This question was closed. Your pictures are still here.",
    }
}

/// The line under a box whose question closed: what became of it, and where
/// its button sends it now.
pub fn note(holds: Holds, name: &str) -> String {
    let still = still_here(holds);
    let chat = chat_of(name);
    match (holds.words, holds.pictures) {
        (false, 0) => format!("{still} What you write here goes to {chat}."),
        (false, 2..) => format!("{still} Send them to {chat} instead."),
        _ => format!("{still} Send it to {chat} instead."),
    }
}

/// What a kept box shows while empty, as the chat's own box does.
pub fn placeholder(name: &str) -> String {
    format!("Message {name}")
}

/// The spoken label of the box's send button once the question closed.
pub fn send_label(name: &str) -> String {
    format!("Send to {}", chat_of(name))
}

/// That button's tip, with the keys that send as the person set them.
pub fn send_tip(name: &str, mac: bool, keys: crate::input::Keys) -> String {
    let help = crate::input::send_help(mac, keys);
    let keys = help.strip_prefix("Send").unwrap_or_default();
    format!("{}{keys}", send_label(name))
}

/// The label of the button on a form's kept answers, which stand in no
/// message box.
pub fn send_card_label(name: &str) -> String {
    format!("Send to {name}")
}

/// The line that takes the box's place once its message is on its way.
pub fn sent(name: &str) -> String {
    format!("Sent to {}.", chat_of(name))
}

/// The button beside that line.
pub const OPEN_CHAT: &str = "Open chat";

/// What Discard asks before it drops what the box holds.
pub fn discard_question(holds: Holds) -> &'static str {
    match (holds.words, holds.pictures) {
        (true, 0) => "Discard your text?",
        (true, 1) => "Discard your text and the picture?",
        (true, _) => "Discard your text and the pictures?",
        (false, 1) => "Discard your picture?",
        (false, _) => "Discard your pictures?",
    }
}

/// Marks a closed question that still keeps something of the person's, at
/// the end of its row's second line.
pub const MARK: &str = "Draft";

/// The chat message `draft` becomes: the closed question `question` first,
/// quoted as the chat's box quotes a passage, so the Fonso knows what it is
/// about, then what the person wrote.
pub fn message(question: &str, draft: &Draft) -> String {
    let mut quotes = vec![Quoted {
        before: String::new(),
        quote: question.to_owned(),
    }];
    quotes.extend(draft.quotes.iter().cloned());
    Draft {
        text: draft.text.clone(),
        quotes,
    }
    .message()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holds(words: bool, pictures: usize) -> Holds {
        Holds { words, pictures }
    }

    #[test]
    fn the_line_says_what_is_still_here_and_where_it_goes() {
        assert_eq!(
            note(holds(true, 2), "Clio"),
            "This question was closed. Your text is still here. \
             Send it to Clio\u{2019}s chat instead."
        );
        assert_eq!(
            note(holds(false, 2), "Clio"),
            "This question was closed. Your pictures are still here. \
             Send them to Clio\u{2019}s chat instead."
        );
    }

    #[test]
    fn a_message_quotes_the_question_before_the_words_and_their_own_quotes() {
        let draft = Draft {
            text: "The upper one.".into(),
            quotes: vec![Quoted {
                before: "Which path?".into(),
                quote: "Two paths\nmeet here".into(),
            }],
        };
        assert_eq!(
            message("Print the map?", &draft),
            "> Print the map?\n\nWhich path?\n\n> Two paths\n> meet here\n\nThe upper one."
        );
    }

    /// Approvals, hires and secrets keep nothing that could reach a chat.
    #[test]
    fn only_a_plain_question_keeps_what_was_written() {
        let mut model = crate::model::Model::sample(0);
        let ask = model.asks.iter().find(|ask| keeps(ask)).cloned();
        let mut ask = ask.expect("the sample has a plain question");
        ask.secret = Some(crate::model::Secret::Field {
            label: "Key".into(),
            max_bytes: 64,
        });
        assert!(!keeps(&ask));
        model.asks.retain(|ask| ask.kind == AskKind::Approval);
        assert!(!model.asks.is_empty());
        assert!(!model.asks.iter().any(keeps));
    }
}
