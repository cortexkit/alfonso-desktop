//! What a settings card says in words of each setting it changes: the
//! setting's title and its two values as the module's own page says them, and
//! whether the change loosens or tightens a protection.
//!
//! The words are for reading only. An approval signs the plan, so nothing
//! here decides whether a card can be approved. They are part of the card all
//! the same: once they change, a press made on the earlier ones no longer
//! answers the card.

use serde_json::Value;

use crate::wire::settings::{ChangedField, authors::Writers, safety::Direction};

/// One changed setting in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub module_name: String,
    pub title: String,
    pub from: String,
    pub to: String,
}

/// What the card says of one change; nothing where it says nothing, or where
/// what it says can't be told to be about that change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub words: Option<Words>,
    pub direction: Option<Direction>,
    /// About the file, not proof of who changed this particular value.
    pub writers: Option<Writers>,
}

/// What `card` says of each of `changes`, its plan's, in their order; empty
/// for a card without words.
pub(crate) fn read(card: &Value, changes: &[ChangedField]) -> Vec<Said> {
    let rows = |name: &str| card.get(name).and_then(Value::as_array);
    let (texts, directions) = (rows("fieldTexts"), rows("fieldDirections"));
    let writers = (card["kind"] == super::KIND)
        .then(|| rows("changedBy"))
        .flatten();
    if texts.is_none() && directions.is_none() && writers.is_none() {
        return Vec::new();
    }
    changes
        .iter()
        .map(|change| {
            // Two changes that go by one name can't be told apart, and
            // neither can their words.
            if changes.iter().filter(|other| same(other, change)).count() != 1 {
                return Said::default();
            }
            Said {
                words: of(texts, change).and_then(words),
                direction: of(directions, change)
                    .and_then(|row| row.get("direction")?.as_str())
                    .map(Direction::of),
                writers: of(writers, change).and_then(Writers::from_card),
            }
        })
        .collect()
}

fn same(one: &ChangedField, other: &ChangedField) -> bool {
    (&one.module_id, &one.path, &one.project_id)
        == (&other.module_id, &other.path, &other.project_id)
}

/// The one row of `rows` that names `change`. Where a row stands in its list
/// says nothing: words beside another change than their own would have the
/// person approve something they weren't told.
fn of<'a>(rows: Option<&'a Vec<Value>>, change: &ChangedField) -> Option<&'a Value> {
    let mut found = rows?.iter().filter(|row| {
        let text = |name: &str| row.get(name).and_then(Value::as_str);
        let project = match row.get("project_id") {
            None | Some(Value::Null) => change.project_id.is_none(),
            Some(project) => {
                project.as_str().is_some() && project.as_str() == change.project_id.as_deref()
            }
        };
        project
            && text("module_id") == Some(&change.module_id)
            && text("path") == Some(&change.path)
    });
    let only = found.next()?;
    found.next().is_none().then_some(only)
}

/// The words of `row`, when each of them is something a person can read. An
/// empty side of the change would leave the arrow pointing at nothing, so
/// such a change is shown by its values instead.
fn words(row: &Value) -> Option<Words> {
    let line = |name: &str| {
        row.get(name)
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty() && text.chars().all(crate::visible_text::shows))
            .map(str::to_owned)
    };
    Some(Words {
        module_name: line("module_name")?,
        title: line("title")?,
        from: line("from")?,
        to: line("to")?,
    })
}
