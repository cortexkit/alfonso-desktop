//! The section of an ability that takes one typed text instead of picks
//! from a list, such as the email address whose mail it reads. What is
//! typed is held as that section's pick, so it goes the way of every pick:
//! it is a change of the draft, waits for Save, and is sent in the grant
//! with the digest of the choices it was typed over.

use std::borrow::Cow;

use super::{Abilities, Ability, Choices, Refusal, picked_text};
use crate::wire::ability_access::SourceState;
use crate::wire::card_picks::{InputKind, Section, Selections};

/// What an empty field for an address shows, as an example.
pub const PLACEHOLDER: &str = "name@example.com";

/// What stands under a row for a section that is typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Field(Field),
    /// It takes a kind of text this app doesn't know: there is no field, and
    /// this says what the person can do.
    Unknown(&'static str),
}

/// The field for a typed text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// What stands in it: the text as the person typed it, or the saved one.
    pub text: String,
    /// The service's line about what the text is for.
    pub hint: Option<String>,
    /// The most bytes it takes.
    pub max_bytes: Option<usize>,
    /// Why the last Save didn't take the text, until the person types.
    pub refused: Option<String>,
    /// Why nothing arrives now for the saved text, when the service says.
    pub source: Option<String>,
    /// Whether it takes typing: not while its ability's call is on its way.
    pub editable: bool,
}

/// What stands under a row for the typed section `list`, holding what
/// `picked` has for it; nothing for a list to pick from.
pub(super) fn entry(list: &Section, picked: &Selections, editable: bool) -> Option<Entry> {
    let input = list.input.as_ref()?;
    Some(match input.kind {
        InputKind::Email => Entry::Field(Field {
            text: picked_text(picked, &list.key).to_owned(),
            hint: input.hint.clone(),
            max_bytes: input.max_bytes,
            refused: None,
            source: None,
            editable,
        }),
        InputKind::Other => Entry::Unknown(crate::panes::card_picks::UPDATE_TO_CHANGE),
    })
}

/// Whether `refusal` is about the typed address, so its words belong under
/// the field.
pub(super) fn about_the_address(refusal: &Refusal) -> bool {
    matches!(refusal, Refusal::AddressInvalid | Refusal::AddressTaken(_))
}

/// The computer whose apps an ability reads, by the name this app knows for
/// it: this computer, `here`, or the paired one the Fonso is on.
pub(super) fn source_computer<'a>(
    here: Option<&'a str>,
    paired: Option<Option<&'a str>>,
) -> &'a str {
    let (name, unnamed) = match paired {
        Some(there) => (there, "that computer"),
        None => (here, "this computer"),
    };
    name.filter(|name| !name.trim().is_empty())
        .unwrap_or(unnamed)
}

/// That the Fonso called `name` already has the address.
pub(super) fn taken_by(name: &str) -> String {
    format!("{name} already gets the mail for this address.")
}

/// Why nothing arrives now for an ability that is on, on the computer
/// called `at`.
pub(super) fn source_words(state: SourceState, at: &str) -> String {
    match state {
        SourceState::NotRunning => {
            format!("Mail isn\u{2019}t open on {at}. New mail arrives once it is.")
        }
        SourceState::NotPermitted => format!(
            "Alfonso isn\u{2019}t allowed to control Mail on {at}, so new mail doesn\u{2019}t \
             arrive."
        ),
    }
}

impl Abilities {
    /// What stands in the field for the section `key` of `id` over its
    /// `choices`; `None` when it takes no typing now: the section isn't
    /// typed, or [`Self::editable`] says no.
    pub fn typed<'a>(
        &'a self,
        read: &[Ability],
        id: &str,
        choices: &'a Choices,
        key: &str,
    ) -> Option<Cow<'a, str>> {
        let ability = self.editable(read, id)?;
        types(choices, key)?;
        Some(match self.picked(ability, choices) {
            Cow::Borrowed(picked) => Cow::Borrowed(picked_text(picked, key)),
            Cow::Owned(picked) => Cow::Owned(picked_text(&picked, key).to_owned()),
        })
    }

    /// Takes `text` as typed into the section `key` of `id`, as much of it
    /// as the section takes. Says whether the draft changed: nothing does
    /// where [`Self::typed`] says the field takes no typing.
    pub fn enter(
        &mut self,
        read: &[Ability],
        id: &str,
        choices: &Choices,
        key: &str,
        text: &str,
    ) -> bool {
        let (Some(ability), Some(list)) = (self.editable(read, id), types(choices, key)) else {
            return false;
        };
        let text = list.input.as_ref().map_or("", |input| input.fitting(text));
        let mut picked = self.picked(ability, choices).into_owned();
        if picked_text(&picked, key) == text {
            return false;
        }
        self.staging(ability);
        if text.is_empty() {
            picked.remove(key);
        } else {
            picked.insert(key.to_owned(), vec![text.to_owned()]);
        }
        self.picks.insert(id.to_owned(), picked);
        self.refused.remove(id);
        true
    }
}

/// The section `key` of `choices`, if this app has a field for it.
fn types<'a>(choices: &'a Choices, key: &str) -> Option<&'a Section> {
    choices.sections.iter().find(|list| {
        list.key == key
            && list
                .input
                .as_ref()
                .is_some_and(|input| input.kind == InputKind::Email)
    })
}
