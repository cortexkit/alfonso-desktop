//! What the ask's fields take when the person mentions a name or quotes a passage.

use crate::drafts::Draft;
use crate::model::AskKind;
use crate::panes::room::mention_picker::Place;

use super::answer;

/// A field in an ask that offers names after `@`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MentionField {
    /// The answer in the person's own words, outside a form.
    OwnWords,
    /// A question to the Alfonso that asked.
    Question,
}

impl MentionField {
    /// The field's name in the ask's drafts.
    pub const fn draft_key(self) -> &'static str {
        match self {
            Self::OwnWords => "answer",
            Self::Question => "question",
        }
    }

    /// The field that takes names, if any, for this draft key.
    pub fn from_draft_key(key: &str) -> Option<Self> {
        [Self::OwnWords, Self::Question]
            .into_iter()
            .find(|field| field.draft_key() == key)
    }

    /// Both fields offer every Alfonso, not just the one that asked.
    pub fn place(self) -> Place<'static> {
        Place::Fleet
    }
}

/// An ordinary, open ask offers Quote in the dialog and thread menus.
pub fn offers_quote(kind: AskKind, closed: bool) -> bool {
    kind == AskKind::Ask && !closed
}

/// Quote can change the next question while the ask can act, also while an
/// earlier one waits above the box.
pub fn takes_quote(kind: AskKind, can_act: bool) -> bool {
    kind == AskKind::Ask && can_act
}

/// A question the person takes back to edit goes into the field with its
/// quotes. Anything written in the box since it was sent follows it.
pub fn restore_question(sent: Draft, later: Draft) -> Draft {
    let mut later_parts = later.quotes.into_iter();
    let mut parts = sent.quotes;
    let text = match later_parts.next() {
        Some(mut first) => {
            first.before = answer::joined(&sent.text, &first.before);
            parts.push(first);
            parts.extend(later_parts);
            later.text
        }
        None => answer::joined(&sent.text, &later.text),
    };
    Draft {
        text,
        quotes: parts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panes::room::quote_box::Quoted;

    #[test]
    fn only_the_asks_question_and_own_words_fields_offer_fleet_mentions() {
        for key in ["answer", "question"] {
            let field = MentionField::from_draft_key(key).unwrap();
            assert_eq!(field.draft_key(), key);
            assert!(matches!(field.place(), Place::Fleet));
        }
        assert!(MentionField::from_draft_key("own/reason").is_none());
        assert!(MentionField::from_draft_key("form/reason").is_none());
    }

    #[test]
    fn an_open_ask_can_offer_a_quote_without_taking_one_yet() {
        assert!(offers_quote(AskKind::Ask, false));
        assert!(!offers_quote(AskKind::Ask, true));
        assert!(!offers_quote(AskKind::Approval, false));
        assert!(takes_quote(AskKind::Ask, true));
        assert!(!takes_quote(AskKind::Ask, false));
        assert!(!takes_quote(AskKind::Approval, true));
    }

    #[test]
    fn a_refused_question_keeps_its_quote_before_any_later_words() {
        let sent = Draft {
            text: "Why?".into(),
            quotes: vec![Quoted::new("First passage", "Opening").unwrap()],
        };
        let later = Draft {
            text: "Also when?".into(),
            quotes: vec![],
        };
        assert_eq!(
            restore_question(sent.clone(), later).text,
            "Why?\n\nAlso when?"
        );
        let later = Draft {
            text: "Also when?".into(),
            quotes: vec![Quoted::new("Second passage", "Another point").unwrap()],
        };
        let restored = restore_question(sent.clone(), later);
        assert_eq!(restored.quotes[0], sent.quotes[0]);
        assert_eq!(restored.quotes[1].before, "Why?\n\nAnother point");
        assert_eq!(restored.text, "Also when?");
    }
}
