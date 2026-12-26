//! What an update brought to one setting, as its row says it: the service's
//! own sentence under the row, a quiet tag beside a new setting's title, and
//! the one button a note offers.

use serde_json::Value;

use crate::wire::settings::approval::{Note, NoteKind};
use crate::wire::settings::{DraftKey, DraftPart, Level};

/// Switched off: their words and their place on a row aren't decided yet.
const SHOWN: bool = false;

/// Whether rows show them: [`SHOWN`], and always in tests and in a scene, a
/// window drawn for a picture.
pub fn notes_on(scene: bool) -> bool {
    SHOWN || scene || cfg!(any(test, feature = "test-support"))
}

/// The notes of one row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowNotes {
    /// "New in 1.4.0", beside the title.
    pub tag: Option<String>,
    /// The sentences under the row, in the service's order.
    pub lines: Vec<RowNote>,
}

impl RowNotes {
    pub fn is_empty(&self) -> bool {
        self.tag.is_none() && self.lines.is_empty()
    }

    /// Whether a line says that the row's line in the settings file waits.
    pub fn waits(&self) -> bool {
        self.lines.iter().any(|line| line.offers == Use::Review)
    }
}

/// One sentence under a row, and what its button does.
#[derive(Clone, Debug, PartialEq)]
pub struct RowNote {
    pub message: String,
    pub offers: Use,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Use {
    Nothing,
    /// Puts this value in the page's draft, as if typed.
    Value(Value),
    /// Opens the review of the changed settings file.
    Review,
}

/// The notes `key`'s page shows on the row at `path`. They are about the
/// person's own settings, so a workspace's and a project's page show none.
pub fn row_notes(notes: &[Note], key: &DraftKey, path: &str) -> RowNotes {
    let mut row = RowNotes::default();
    if key.level != Level::User || key.part != DraftPart::Module {
        return row;
    }
    for note in notes.iter().filter(|note| note.path == path) {
        let offers = match note.kind() {
            NoteKind::New => {
                row.tag = Some(match &note.version {
                    Some(version) => format!("New in {version}"),
                    None => "New".to_owned(),
                });
                continue;
            }
            NoteKind::Kept => note.suggested.clone().map_or(Use::Nothing, Use::Value),
            NoteKind::Waiting => Use::Review,
            NoteKind::Replaced | NoteKind::Other => Use::Nothing,
        };
        row.lines.push(RowNote {
            message: note.message.clone(),
            offers,
        });
    }
    row
}

/// The longest word a button names.
const LONGEST_WORD: usize = 24;

/// What the button that takes `suggested` says: the value itself while it is
/// one word or a number, as the sentence beside it names it.
pub fn use_label(suggested: &Value) -> String {
    let named = match suggested {
        Value::Number(number) => Some(number.to_string()),
        Value::String(word)
            if !word.is_empty()
                && word.chars().count() <= LONGEST_WORD
                && !word.chars().any(|c| c.is_whitespace() || c.is_control()) =>
        {
            Some(word.clone())
        }
        _ => None,
    };
    named.map_or_else(
        || "Use the suggested value".to_owned(),
        |value| format!("Use {value}"),
    )
}
