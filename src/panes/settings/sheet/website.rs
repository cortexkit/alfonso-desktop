//! The Add sheet of Automations' list of websites it may reach without
//! asking the person first: a setting whose sheet has words of its own
//! (`Own::Website`).
//!
//! The sheet is the generic sheet for a new list item, said in the
//! website's own words. Which texts are websites is core's rule for that
//! list (`editing::entry_rules`, with the host check in `editing::host`),
//! which judges the sheet's Add and every item typed on the page alike;
//! nothing here judges a host.

use alfonso_core::panes::settings::editing::complete_add::{self, Opener, Place};
use alfonso_core::panes::settings::editing::entry_rules::{self, EntryRule};
use alfonso_core::panes::settings::forms;
use alfonso_core::wire::settings::{DraftKey, Schema};

use super::Words;

/// The control that opens the sheet.
const OPEN: &str = "Add a website…";
const HEADING: &str = "Add a website";
/// The label of the one field.
const LABEL: &str = "Website name";
/// The faint example in the empty field.
const EXAMPLE: &str = "api.example.com";
const HELPER: &str = "Use the exact host name, without https:// or a path.";
const EFFECT: &str =
    "After you apply this change, automations can reach this website without asking you first.";
const ADD: &str = "Add website";

/// The website sheet's words, where an Add at `place` in `key`'s draft is
/// a new website: the list is the one core keeps the host rule for, still
/// a list of plain text this level may add to. None anywhere else, where
/// the generic words, or a chooser of the setting's own, apply.
pub(super) fn words(schema: &Schema, key: &DraftKey, place: Place<'_>) -> Option<Words> {
    let Place::List(list) = place else {
        return None;
    };
    let website = complete_add::opener(schema, key, list) == Opener::List(forms::Scalar::Text)
        && entry_rules::rule_at(schema, key, list) == Some(EntryRule::Host);
    website.then(|| Words {
        open: OPEN,
        heading: HEADING.into(),
        // The heading says what is added; no setting's title stands under it.
        subtitle: None,
        primary: ADD,
        label: Some(LABEL),
        example: Some(EXAMPLE),
        helper: Some(HELPER),
        effect: Some(EFFECT),
    })
}
