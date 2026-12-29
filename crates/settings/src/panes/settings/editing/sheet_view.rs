//! What an Add sheet reads while it draws, and the words it says.
//!
//! The sheet fills a new list item, map entry or table row in away from
//! the draft and stages it only on Add ([`super::complete_add`]). While the
//! person types, it asks the same checks the Add asks, here without
//! touching the draft: another invalid entry the new one would be written
//! with, and a name the map won't take. With no draft these read the saved
//! settings and never start one.

use super::complete_add::{Place, Reading, Refused, row_columns};
use super::{field_allows, forms, split};
use crate::panes::settings::models::kinds::takes_level;
use crate::panes::settings::state::SettingsState;
use crate::panes::settings::{label_of, words};
use crate::wire::settings::{DraftKey, Field, FieldKind, Level};

/// The control that opens the generic sheet.
pub const OPEN: &str = "Add item…";
/// The generic sheet's heading; the setting's title stands under it.
pub const HEADING: &str = "Add item";
/// The generic sheet's primary button.
pub const ADD: &str = "Add";
/// The button that closes a sheet and adds nothing.
pub const CANCEL: &str = "Cancel";
/// The label of a map's new value whose declaration has no title.
pub const VALUE: &str = "Value";
/// The faint words in an empty number field.
pub const ENTER_NUMBER: &str = "Enter a number";
pub use crate::panes::settings::words::{CHOOSE, NAME};

impl SettingsState {
    /// Why an Add at `place` in `key`'s draft can't go ahead now: another
    /// invalid item of the same list, or another invalid field of the
    /// entry the new value would be written into. Reads the draft only, and
    /// never starts one, so a sheet may ask while it draws; the Add itself
    /// asks the same ([`super::DraftForms::add_blocked`]).
    pub fn add_blocked(&self, key: &DraftKey, place: Place<'_>) -> Option<Refused> {
        self.reading(key)?.add_blocked(place)
    }

    /// Why `name` can't name a new key of the map, or a new row of the
    /// table, at `place` in `key`'s draft: blank, a field of its own,
    /// already there, or not a name the map takes, with the words the Add
    /// would refuse it with. None for a list, and for a name the Add takes.
    pub fn name_refusal(&self, key: &DraftKey, place: Place<'_>, name: &str) -> Option<Refused> {
        let reading = self.reading(key)?;
        match place {
            Place::List(_) => None,
            Place::Map(map) => reading.new_name(map, name).err(),
            Place::Table(columns) => {
                let taking = match row_columns(reading.schema, key, columns) {
                    Ok(taking) => taking,
                    Err(why) => return Some(why),
                };
                reading.row_name(columns, name).err().or_else(|| {
                    taking
                        .iter()
                        .find_map(|column| reading.new_name(column, name).err())
                })
            }
        }
    }

    fn reading<'a>(&'a self, key: &'a DraftKey) -> Option<Reading<'a>> {
        Some(Reading {
            key,
            pair: self.show_pairs.get(key)?,
            schema: self.schemas.get(&key.module_id)?.as_ref().ok()?,
            draft: self.drafts.get(key),
        })
    }
}

/// The label of the field a new list item is typed in: the item's own
/// title, else the list's. It is only ever a label; no noun is made of it.
pub fn item_label(list: &Field) -> String {
    list.items
        .as_deref()
        .and_then(|item| item.title.clone())
        .unwrap_or_else(|| label_of(list))
}

/// The label of a map's new value: its declared title, else [`VALUE`].
pub fn value_label(value: &Field) -> String {
    value.title.clone().unwrap_or_else(|| VALUE.into())
}

/// The words under a sheet's fields: what the new item's own declaration
/// says of it, where that says something the field's label and the
/// setting's title don't, else what the setting says of itself.
pub fn helper(setting: &Field, item: Option<&Field>, label: &str) -> Option<String> {
    let title = label_of(setting);
    let said = |words: &str| {
        let words = words.trim();
        !words.is_empty()
            && !words.eq_ignore_ascii_case(label.trim())
            && !words.eq_ignore_ascii_case(title.trim())
    };
    item.and_then(|item| item.description.as_deref())
        .filter(|words| said(words))
        .or_else(|| {
            setting
                .description
                .as_deref()
                .filter(|words| !words.trim().is_empty())
        })
        .map(str::to_owned)
}

/// The bounds a number field keeps, as the words beside it say them,
/// apart from its faint [`ENTER_NUMBER`]. None for a field with none.
pub fn number_help(field: &Field) -> Option<String> {
    if !matches!(field.kind, FieldKind::Integer | FieldKind::Number) {
        return None;
    }
    use super::super::units::{bound, help_bound};
    let grouped = |n: f64| bound(field, n);
    let lower = |n: &f64| help_bound(*n, true);
    let upper = |n: &f64| help_bound(*n, false);
    let said: Vec<String> = [
        field
            .minimum
            .filter(lower)
            .map(|n| words::minimum(grouped(n))),
        field
            .exclusive_minimum
            .filter(lower)
            .map(|n| words::exclusive_minimum(grouped(n))),
        field
            .maximum
            .filter(upper)
            .map(|n| words::maximum(grouped(n))),
        field
            .exclusive_maximum
            .filter(upper)
            .map(|n| words::exclusive_maximum(grouped(n))),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!said.is_empty()).then(|| said.join(" "))
}

/// One field a new object entry's sheet draws.
#[derive(Clone, Debug, PartialEq)]
pub struct Member<'a> {
    /// Its pointer inside the entry, such as `/size` or `/limits/rpm`.
    pub at: String,
    pub field: &'a Field,
    pub control: forms::Scalar,
}

/// The fields a new entry of the object `entry` shows on its sheet, in
/// the schema's order, the fields of an object inside it included: each
/// plain value this level may set. A field that needs a chooser (a file
/// or folder, a model, a sign-in, JSON) or is a list or map of its own is
/// set on the entry once it is added, never on the sheet. A model that can
/// have a thinking level is typed there.
pub fn entry_members<'a>(entry: &'a Field, level: &Level) -> Vec<Member<'a>> {
    let mut found = Vec::new();
    members_into(entry, level, "", &mut found);
    found
}

fn members_into<'a>(object: &'a Field, level: &Level, at: &str, found: &mut Vec<Member<'a>>) {
    for child in &object.children {
        if !field_allows(child, level) {
            continue;
        }
        let Some((_, name, _)) = child.pointer.strip_prefix(&object.pointer).and_then(split) else {
            continue;
        };
        let path = super::join(at, &name);
        match forms::form(child, forms::Position::Row) {
            forms::Form::Scalar(forms::Scalar::Model) if takes_level(child) => {
                found.push(Member {
                    at: path,
                    field: child,
                    control: forms::Scalar::Text,
                });
            }
            forms::Form::Scalar(forms::Scalar::Model | forms::Scalar::Path(_)) => {}
            forms::Form::Scalar(control) => found.push(Member {
                at: path,
                field: child,
                control,
            }),
            forms::Form::Object | forms::Form::Switches => {
                members_into(child, level, &path, found);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::complete_add::{Add, Refused};
    use super::super::{AddRefusal, DraftForms, ListEdit};
    use super::*;
    use crate::wire::settings::{EditAction, Schema, ShowPair, decode_schema, decode_show};

    /// A list of short words, a map of numbers whose names start with
    /// `key-`, and a table of two number columns.
    fn schema() -> Schema {
        decode_schema(
            &serde_json::to_vec(&json!({
                "module_id": "demo", "schema_digest": "demo",
                "schema": {"type": "object", "properties": {
                    "words": {"type": "array", "title": "Words",
                        "items": {"type": "string", "maxLength": 3}},
                    "names": {"type": "object", "title": "Names",
                        "patternProperties": {"^key-": {"type": "integer"}}},
                    "rpm": {"type": "object", "title": "Requests", "x-ck-table": "caps",
                        "patternProperties": {"^.+$": {"type": "integer"}}},
                    "tpm": {"type": "object", "title": "Tokens", "x-ck-table": "caps",
                        "patternProperties": {"^.+$": {"type": "integer"}}}
                }}
            }))
            .unwrap(),
        )
        .unwrap()
    }

    fn pair(here: &Value) -> ShowPair {
        let show = |layers: Value, effective: &Value| {
            decode_show(
                &serde_json::to_vec(&json!({
                    "module_id": "demo", "base_generation": 3, "project_id": null,
                    "effective": effective, "sources": {}, "layers": layers, "stamped": true
                }))
                .unwrap(),
            )
            .unwrap()
        };
        ShowPair {
            shown: show(json!([{"layer": "user", "document": here}]), here),
            above: show(json!([]), &json!({})),
        }
    }

    fn state() -> (SettingsState, DraftKey) {
        let key = DraftKey::new("demo", Level::User);
        let mut state = SettingsState::default();
        crate::panes::settings::state::take_schema(&mut state, "demo".into(), Ok(schema()));
        let saved = json!({"words": ["a"], "names": {"key-a": 1}, "rpm": {"x": 1}, "tpm": {}});
        assert!(state.accept_shows(key.clone(), pair(&saved)));
        (state, key)
    }

    fn press<R>(
        state: &mut SettingsState,
        key: &DraftKey,
        update: impl FnOnce(&mut DraftForms<'_>) -> R,
    ) -> R {
        update(&mut state.draft_forms(key).unwrap())
    }

    fn columns() -> Vec<String> {
        vec!["/rpm".into(), "/tpm".into()]
    }

    #[test]
    fn reading_while_drawing_answers_as_the_add_does_and_starts_no_draft() {
        let (mut state, key) = state();
        let columns = columns();
        // With no draft the saved settings answer, and no draft is begun.
        assert_eq!(state.add_blocked(&key, Place::List("/words")), None);
        let names = [
            ("key-a", Some(Refused::Name(AddRefusal::Duplicate))),
            ("  ", Some(Refused::Name(AddRefusal::Empty))),
            (
                "other",
                Some(Refused::Name(AddRefusal::Pattern(words::names_look_like(
                    &["key-a"],
                )))),
            ),
            ("key-b", None),
        ];
        for (name, refused) in &names {
            assert_eq!(
                state.name_refusal(&key, Place::Map("/names"), name),
                *refused,
                "{name:?}"
            );
        }
        assert_eq!(
            state.name_refusal(&key, Place::Table(&columns), "x"),
            Some(Refused::Name(AddRefusal::Duplicate))
        );
        assert_eq!(state.name_refusal(&key, Place::Table(&columns), "y"), None);
        assert!(state.drafts.is_empty(), "reading starts no draft");

        // An invalid item already in the list: the sheet and the Add both
        // say so, and so do the names, the same as before.
        press(&mut state, &key, |forms| {
            forms.list_edit("/words", ListEdit::Type(0, "long"))
        });
        let before = state.drafts.get(&key).cloned();
        let blocked = state.add_blocked(&key, Place::List("/words"));
        assert_eq!(blocked, Some(Refused::OtherListEntry));
        let item = Add::Item {
            list: "/words",
            value: Some(json!("b")),
        };
        assert_eq!(
            press(&mut state, &key, |forms| {
                (
                    forms.add_blocked(Place::List("/words")),
                    forms.complete_add(item),
                )
            }),
            (blocked.clone(), Err(blocked.unwrap()))
        );
        assert_eq!(state.drafts.get(&key).cloned(), before);
        for (name, refused) in names {
            assert_eq!(
                state.name_refusal(&key, Place::Map("/names"), name),
                refused
            );
            let add = Add::Key {
                map: "/names",
                name,
                value: Some(json!(2)),
            };
            let pressed = press(&mut state, &key, |forms| forms.complete_add(add));
            match refused {
                Some(why) => assert_eq!(pressed, Err(why), "{name:?}"),
                None => assert_eq!(pressed, Ok("/names/key-b".into())),
            }
        }
        // The key just added is now a name the map holds.
        assert_eq!(
            state.name_refusal(&key, Place::Map("/names"), "key-b"),
            Some(Refused::Name(AddRefusal::Duplicate))
        );
        assert_eq!(state.add_blocked(&key, Place::Map("/names")), None);
        press(&mut state, &key, |forms| {
            forms.stage("/rpm/y", EditAction::Set(json!(1)))
        });
        assert_eq!(
            state.name_refusal(&key, Place::Table(&columns), "y"),
            Some(Refused::Name(AddRefusal::Duplicate))
        );
    }

    fn field(declaration: Value) -> Field {
        decode_schema(
            &serde_json::to_vec(&json!({
                "module_id": "demo", "schema_digest": "demo",
                "schema": {"type": "object", "properties": {"setting": declaration}}
            }))
            .unwrap(),
        )
        .unwrap()
        .fields
        .remove(0)
    }

    #[test]
    fn labels_and_helpers_follow_what_the_declarations_say() {
        let titled = field(json!({"type": "array", "title": "Hosts",
            "description": "Where automations may go.",
            "items": {"type": "string", "title": "Host", "description": "host"}}));
        assert_eq!(item_label(&titled), "Host");
        // The item's words only repeat its label, so the setting's are used.
        assert_eq!(
            helper(&titled, titled.items.as_deref(), "Host").as_deref(),
            Some("Where automations may go.")
        );
        let untitled = field(json!({"type": "array", "title": "Hosts",
            "items": {"type": "string", "description": "  An exact host name.  "}}));
        assert_eq!(item_label(&untitled), "Hosts");
        assert_eq!(
            helper(&untitled, untitled.items.as_deref(), "Hosts").as_deref(),
            Some("  An exact host name.  ")
        );
        let blank = field(json!({"type": "array", "title": "Hosts",
            "items": {"type": "string", "description": "   "}}));
        assert_eq!(helper(&blank, blank.items.as_deref(), "Hosts"), None);
        let same_as_title = field(json!({"type": "array", "title": "Hosts",
            "description": "Saved hosts.",
            "items": {"type": "string", "title": "Host", "description": "HOSTS"}}));
        assert_eq!(
            helper(&same_as_title, same_as_title.items.as_deref(), "Host").as_deref(),
            Some("Saved hosts.")
        );

        let map = field(json!({"type": "object",
            "additionalProperties": {"type": "integer", "minimum": 0, "maximum": 2000000}}));
        let value = map.additional_properties.as_deref().unwrap();
        assert_eq!(value_label(value), VALUE);
        assert_eq!(
            number_help(value).as_deref(),
            Some("Must be at least 0. Must be at most 2,000,000.")
        );
        assert_eq!(number_help(&field(json!({"type": "integer"}))), None);
        assert_eq!(
            value_label(&field(
                json!({"type": "integer", "title": "Requests per minute"})
            )),
            "Requests per minute"
        );
    }

    #[test]
    fn number_help_hides_json_limits_without_changing_validation() {
        let safe = 9_007_199_254_740_991_i64;
        let bounded = field(json!({"type": "integer", "minimum": 1, "maximum": safe}));
        assert_eq!(
            number_help(&bounded).as_deref(),
            Some("Must be at least 1.")
        );
        assert!(
            super::super::super::validation::validate(&bounded, &json!(safe + 1), "").is_some()
        );

        let bounded =
            field(json!({"type": "number", "exclusiveMinimum": -safe - 1, "maximum": 2.5}));
        assert_eq!(
            number_help(&bounded).as_deref(),
            Some("Must be at most 2.5.")
        );
        let unbounded =
            field(json!({"type": "integer", "minimum": -safe, "exclusiveMaximum": safe + 1}));
        assert_eq!(number_help(&unbounded), None);
    }

    #[test]
    fn an_entry_shows_its_plain_fields_and_leaves_choosers_and_lists_to_the_entry() {
        let entry = field(json!({"type": "object", "properties": {
            "size": {"type": "integer", "title": "Size"},
            "model": {"type": "string", "x-ck-kind": "model_ref"},
            "folder": {"type": "string", "x-ck-kind": "path", "x-ck-path": "folder"},
            "tags": {"type": "array", "items": {"type": "string"}},
            "user_only": {"type": "boolean", "x-ck-layers": ["user"]},
            "project_only": {"type": "boolean", "x-ck-layers": ["project"]},
            "limits": {"type": "object", "properties": {
                "a/b": {"type": "string", "enum": ["x", "y"]}
            }}
        }}));
        let shown: Vec<(String, forms::Scalar)> = entry_members(&entry, &Level::User)
            .into_iter()
            .map(|member| (member.at, member.control))
            .collect();
        assert_eq!(
            shown,
            [
                ("/size".into(), forms::Scalar::Number),
                ("/user_only".into(), forms::Scalar::Switch),
                ("/limits/a~1b".into(), forms::Scalar::Menu),
            ]
        );
    }
}
