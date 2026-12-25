//! Keeping an open Add form from acting on a setting that changed under it.
//!
//! An Add form fills in a new list item, map entry or table row away from
//! the draft, and stages it only when the person presses Add. Until then
//! another window, a fresh read or a new schema can change the setting the
//! form was opened on, and can even change it back. A draft keeps no
//! revision to compare, and a key's round moves only when a draft is
//! discarded or applied, so comparing values at Add can't see a change
//! that was undone. Instead each open form registers here the parts of the
//! draft it depends on, its watched units, and every change to a draft
//! compares the edit records at those units before and after. A
//! difference latches the form stale for good: its Add does nothing, and
//! the person closes it and opens it again over what holds now.

use std::collections::BTreeMap;

use super::complete_add::{Add, Opener, Place, opener, row_columns};
use super::{Change, Draft, DraftIssue, Target, allowed_field, covers, outermost_list};
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{DraftKey, Edit, Field, Schema, ShowPair};

/// What an Add form says once the setting it was opened on has changed:
/// it does nothing more, and opening it again starts over.
pub const CHANGED: &str = "This setting changed. Close this form and open it again.";

/// One open Add form, as the drafts' watchers know it. A number is never
/// given to a second form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SheetId(u64);

#[derive(Debug)]
struct Sheet {
    key: DraftKey,
    /// The edits whose records the form depends on: the edit an Add would
    /// be folded into, or each table column's, as they were when it opened.
    units: Vec<String>,
    stale: bool,
}

/// Every Add form open in any window, with what each one watches.
#[derive(Debug, Default)]
pub struct Sheets {
    next: u64,
    open: BTreeMap<SheetId, Sheet>,
}

/// One record a draft keeps at or around a watched unit.
#[derive(Debug, PartialEq)]
enum Record {
    Change(Change),
    Held(Edit),
    Text(String, String),
    Json(String, String),
    Pending(String),
    Issue(String, DraftIssue),
}

/// The records each live form of one key watched, taken before a change
/// to that key's draft.
pub struct Before {
    key: DraftKey,
    seen: Vec<(SheetId, Vec<Record>)>,
}

impl Sheets {
    /// Registers a form on `key`'s draft that depends on the edits at
    /// `units`.
    pub fn open(&mut self, key: DraftKey, units: Vec<String>) -> SheetId {
        self.next += 1;
        let id = SheetId(self.next);
        self.open.insert(
            id,
            Sheet {
                key,
                units,
                stale: false,
            },
        );
        id
    }

    /// Forgets the form `id`, however it went.
    pub fn close(&mut self, id: SheetId) {
        self.open.remove(&id);
    }

    /// Whether the form `id` may no longer add: something it watches
    /// changed since it opened, or it is no longer open.
    pub fn stale(&self, id: SheetId) -> bool {
        self.open.get(&id).is_none_or(|sheet| sheet.stale)
    }

    /// How many forms are open, in every window.
    pub fn len(&self) -> usize {
        self.open.len()
    }

    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// What each live form of `key` watches in `draft`, before a change.
    /// With no form open on the key this copies nothing.
    pub fn before(&self, key: &DraftKey, draft: Option<&Draft>) -> Before {
        Before {
            key: key.clone(),
            seen: self
                .open
                .iter()
                .filter(|(_, sheet)| !sheet.stale && sheet.key == *key)
                .map(|(id, sheet)| (*id, records(draft, &sheet.units)))
                .collect(),
        }
    }

    /// Latches each form whose watched records in `draft`, the key's draft
    /// after the change, differ from `before`.
    pub fn after(&mut self, before: Before, draft: Option<&Draft>) {
        for (id, was) in before.seen {
            if let Some(sheet) = self.open.get_mut(&id)
                && sheet.key == before.key
                && records(draft, &sheet.units) != was
            {
                sheet.stale = true;
            }
        }
    }

    /// Latches every form on `key`'s draft.
    pub(crate) fn latch_key(&mut self, key: &DraftKey) {
        self.latch(|sheet| sheet.key == *key);
    }

    /// Latches every form on any of `module`'s drafts.
    pub(crate) fn latch_module(&mut self, module: &str) {
        self.latch(|sheet| sheet.key.module_id == module);
    }

    fn latch(&mut self, which: impl Fn(&Sheet) -> bool) {
        for sheet in self.open.values_mut().filter(|sheet| which(sheet)) {
            sheet.stale = true;
        }
    }

    /// Latches each form at `key`'s module and level whose watched units
    /// read otherwise in `new` than in `old`, the pair it replaces: the
    /// effective value, or what the level's own layer holds.
    pub(crate) fn shown_changed(&mut self, key: &DraftKey, old: Option<&ShowPair>, new: &ShowPair) {
        let differs = |unit: &str| {
            old.is_none_or(|old| {
                old.shown.value_at(unit) != new.shown.value_at(unit)
                    || key
                        .level
                        .document(&old.shown)
                        .and_then(|doc| doc.pointer(unit))
                        != key
                            .level
                            .document(&new.shown)
                            .and_then(|doc| doc.pointer(unit))
            })
        };
        self.latch(|sheet| {
            sheet.key.module_id == key.module_id
                && sheet.key.level == key.level
                && sheet.units.iter().any(|unit| differs(unit))
        });
    }
}

/// The records `draft` keeps at, inside or around each of `units`. An
/// issue on an object around a unit is left out: it is worked out from
/// all the object's members, so a change beside the unit can raise or
/// clear it, and an Add refuses one it would newly raise anyway.
fn records(draft: Option<&Draft>, units: &[String]) -> Vec<Record> {
    let Some(draft) = draft else {
        return Vec::new();
    };
    let near = |path: &str| {
        units
            .iter()
            .any(|unit| covers(unit, path) || covers(path, unit))
    };
    let mut found: Vec<Record> = draft
        .changes
        .iter()
        .filter(|change| near(&change.path))
        .cloned()
        .map(Record::Change)
        .collect();
    found.extend(
        draft
            .held
            .iter()
            .filter(|edit| near(&edit.path))
            .cloned()
            .map(Record::Held),
    );
    found.extend(
        draft
            .text
            .iter()
            .filter(|(path, _)| near(path))
            .map(|(path, text)| Record::Text(path.clone(), text.clone())),
    );
    found.extend(
        draft
            .json
            .iter()
            .filter(|(path, _)| near(path))
            .map(|(path, text)| Record::Json(path.clone(), text.clone())),
    );
    found.extend(
        draft
            .pending
            .iter()
            .filter(|path| near(path))
            .cloned()
            .map(Record::Pending),
    );
    found.extend(
        draft
            .issues
            .iter()
            .filter(|(at, _)| units.iter().any(|unit| covers(unit, at)))
            .map(|(at, issue)| Record::Issue(at.clone(), issue.clone())),
    );
    found
}

/// Where an open form adds, kept as it was when the form opened.
#[derive(Clone, Debug, PartialEq)]
enum Spot {
    List(String),
    Map(String),
    /// Every column of the table, as drawn, and the columns a new row
    /// fills ([`row_columns`]).
    Table {
        columns: Vec<String>,
        taking: Vec<String>,
    },
}

/// What an Add form was opened over, pinned as it opened: its control
/// (with the schema and the draft round it was drawn over), where it
/// adds, what the schema declared there, the generation of the shown
/// settings and that of the draft, if there was one. Its Add acts only
/// while all of these still hold ([`SettingsState::add_holds`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Opening {
    id: SheetId,
    target: Target,
    spot: Spot,
    fields: Vec<Field>,
    shown_generation: u64,
    draft_base: Option<u64>,
}

impl Opening {
    pub fn id(&self) -> SheetId {
        self.id
    }

    /// The control that opened the form: the draft's key, the control's
    /// own pointer, and the schema and round it was drawn over.
    pub fn target(&self) -> &Target {
        &self.target
    }

    pub fn key(&self) -> &DraftKey {
        &self.target.key
    }

    /// The settings an Add from the form changes: the list or the map, or
    /// each table column a new row fills.
    pub fn settings(&self) -> Vec<&str> {
        match &self.spot {
            Spot::List(path) | Spot::Map(path) => vec![path.as_str()],
            Spot::Table { taking, .. } => taking.iter().map(String::as_str).collect(),
        }
    }

    /// Whether `add` adds where the form was opened, with a value for
    /// exactly the table columns it pinned.
    pub fn fits(&self, add: &Add<'_>) -> bool {
        match (&self.spot, add) {
            (Spot::List(list), Add::Item { list: at, .. }) => list == at,
            (Spot::Map(map), Add::Key { map: at, .. }) => map == at,
            (
                Spot::Table { columns, taking },
                Add::Row {
                    columns: at,
                    values,
                    ..
                },
            ) => {
                columns.as_slice() == *at
                    && values.len() == taking.len()
                    && taking.iter().all(|column| values.contains_key(column))
            }
            _ => false,
        }
    }
}

impl SettingsState {
    /// Opens an Add form on `key`'s draft at `place`, from the control at
    /// `control` drawn in `context` ([`super::EditContext`]). None where the
    /// place takes no Add on a form, or its schema or shown settings aren't
    /// read.
    pub fn open_add(
        &mut self,
        context: impl Into<super::EditContext>,
        key: &DraftKey,
        control: &str,
        place: Place<'_>,
    ) -> Option<Opening> {
        if self.sibling_draft_claims(key) {
            return None;
        }
        let schema = self.schemas.get(&key.module_id)?.as_ref().ok()?;
        let pair = self.show_pairs.get(key)?;
        let spot = match place {
            Place::List(list) => matches!(opener(schema, key, list), Opener::List(_))
                .then(|| Spot::List(list.to_owned()))?,
            Place::Map(map) => matches!(
                opener(schema, key, map),
                Opener::Keyed(_) | Opener::Entry(_)
            )
            .then(|| Spot::Map(map.to_owned()))?,
            Place::Table(columns) => Spot::Table {
                columns: columns.to_vec(),
                taking: row_columns(schema, key, columns)
                    .ok()?
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
            },
        };
        let draft = self.drafts.get(key);
        let units = match &spot {
            Spot::List(list) => vec![unit(schema, draft, list, true)],
            Spot::Map(map) => vec![unit(schema, draft, map, false)],
            Spot::Table { taking, .. } => {
                let mut units: Vec<_> = taking
                    .iter()
                    .map(|column| unit(schema, draft, column, false))
                    .collect();
                units.dedup();
                units
            }
        };
        let mut opening = Opening {
            id: SheetId(0),
            target: Target::new(self, context, key, control),
            spot,
            fields: Vec::new(),
            shown_generation: pair.shown.base_generation,
            draft_base: draft.map(Draft::base_generation),
        };
        opening.fields = opening
            .settings()
            .into_iter()
            .map(|path| allowed_field(schema, &key.level, path).cloned())
            .collect::<Option<_>>()?;
        opening.id = self.add_sheets.open(key.clone(), units);
        Some(opening)
    }

    /// Forgets the form `opening` opened: closed, cancelled, added, or its
    /// window gone.
    pub fn close_add(&mut self, opening: &Opening) {
        self.add_sheets.close(opening.id);
    }

    /// Whether the form `opening` opened may still add, as far as the
    /// draft and the reads go; `context` is the control's context now, the
    /// key's round and any evidence revision it binds. It may not
    /// once anything it watches changed, its schema, round, evidence or declaration
    /// changed, the shown settings are of another generation, or the draft
    /// moved to another base. A draft that ended with the round unchanged
    /// is no change: any watched edit it held latched the form as it went.
    /// A draft begun since must start from the generation the form saw.
    pub fn add_holds(&self, opening: &Opening, context: impl Into<super::EditContext>) -> bool {
        let key = opening.key();
        if self.sibling_draft_claims(key) {
            return false;
        }
        let Some(Ok(schema)) = self.schemas.get(&key.module_id) else {
            return false;
        };
        let declared = opening
            .settings()
            .into_iter()
            .zip(&opening.fields)
            .all(|(path, field)| allowed_field(schema, &key.level, path) == Some(field));
        let columns = match &opening.spot {
            Spot::Table { columns, taking } => row_columns(schema, key, columns)
                .is_ok_and(|now| now.iter().copied().eq(taking.iter().map(String::as_str))),
            _ => true,
        };
        let base = match (opening.draft_base, self.drafts.get(key)) {
            (Some(base), Some(draft)) => draft.base_generation() == base,
            (None, Some(draft)) => draft.base_generation() == opening.shown_generation,
            (_, None) => true,
        };
        !self.add_sheets.stale(opening.id)
            && opening.target.holds(self, context)
            && declared
            && columns
            && base
            && self
                .show_pairs
                .get(key)
                .is_some_and(|pair| pair.shown.base_generation == opening.shown_generation)
    }

    /// Runs `update`, which may change `key`'s draft, and latches each
    /// form on that draft whose watched records it changed, whichever
    /// window or read the change came from.
    pub fn latching<R>(&mut self, key: &DraftKey, update: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.add_sheets.before(key, self.drafts.get(key));
        let claimed = self.drafts.get(key).is_some_and(Draft::claims_page);
        let result = update(self);
        self.add_sheets.after(before, self.drafts.get(key));
        if claimed != self.drafts.get(key).is_some_and(Draft::claims_page)
            && let Some(sibling) = super::personal::sibling(key)
        {
            self.add_sheets.latch_key(&sibling);
        }
        result
    }
}

/// The edit an Add inside `container` would be folded into: an edit the
/// draft already holds around it, else, for a list inside another list's
/// item, the outermost list, else the container itself. This is the same
/// rule the Add itself stages by.
fn unit(schema: &Schema, draft: Option<&Draft>, container: &str, list: bool) -> String {
    draft
        .and_then(|draft| {
            draft
                .changes
                .iter()
                .find(|change| covers(&change.path, container))
        })
        .map(|change| change.path.clone())
        .or_else(|| {
            list.then(|| outermost_list(schema, container))
                .flatten()
                .map(str::to_owned)
        })
        .unwrap_or_else(|| container.to_owned())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::{DraftForms, EditContext, ListEdit, complete_add::Refused};
    use super::*;
    use crate::wire::settings::{EditAction, Level, Show, decode_schema, decode_show};

    const HOSTS: &str = "/flow/box/hosts";

    /// A list beside a required sibling inside an object, a map of
    /// numbers, and an unrelated text.
    fn schema(digest: &str) -> Schema {
        decode_schema(
            &serde_json::to_vec(&json!({
                "module_id": "demo", "schema_digest": digest,
                "schema": {"type": "object", "properties": {
                    "flow": {"type": "object", "properties": {
                        "box": {"type": "object", "required": ["self"], "properties": {
                            "self": {"type": "string", "title": "Self"},
                            "hosts": {"type": "array", "items": {"type": "string"}}
                        }}
                    }},
                    "names": {"type": "object", "additionalProperties": {"type": "integer"}},
                    "other": {"type": "string"}
                }}
            }))
            .unwrap(),
        )
        .unwrap()
    }

    fn show(generation: u64, here: &Value, layers: bool) -> Show {
        let layers = if layers {
            json!([{"layer": "user", "document": here}])
        } else {
            json!([])
        };
        decode_show(
            &serde_json::to_vec(&json!({
                "module_id": "demo", "base_generation": generation, "project_id": null,
                "effective": here, "sources": {}, "layers": layers, "stamped": true
            }))
            .unwrap(),
        )
        .unwrap()
    }

    fn pair(generation: u64, here: Value) -> ShowPair {
        ShowPair {
            shown: show(generation, &here, true),
            above: show(generation, &json!({}), false),
        }
    }

    fn saved() -> Value {
        json!({"flow": {"box": {"self": "me", "hosts": ["a"]}}, "names": {"x": 1}, "other": "o"})
    }

    fn state() -> (SettingsState, DraftKey) {
        let key = DraftKey::new("demo", Level::User);
        let mut state = SettingsState::default();
        crate::panes::settings::state::take_schema(&mut state, "demo".into(), Ok(schema("first")));
        assert!(state.accept_shows(key.clone(), pair(3, saved())));
        (state, key)
    }

    /// A press from another window, as the app makes one: the draft
    /// changed through its form actions, and dropped once it holds nothing.
    fn press<R>(
        state: &mut SettingsState,
        key: &DraftKey,
        update: impl FnOnce(&mut DraftForms<'_>) -> R,
    ) -> R {
        state.latching(key, |state| {
            let mut forms = state.draft_forms(key).unwrap();
            let result = update(&mut forms);
            let empty = forms.draft().is_empty();
            if empty {
                state.drafts.remove(key);
            }
            result
        })
    }

    fn open(state: &mut SettingsState, key: &DraftKey, place: Place<'_>) -> Opening {
        state.open_add(0, key, HOSTS, place).unwrap()
    }

    fn holds(state: &SettingsState, opening: &Opening) -> bool {
        state.add_holds(opening, 0)
    }

    fn item(value: &str) -> Add<'_> {
        Add::Item {
            list: HOSTS,
            value: Some(json!(value)),
        }
    }

    #[test]
    fn a_target_and_an_add_end_when_either_their_round_or_their_evidence_changes() {
        let (mut state, key) = state();
        let drawn = EditContext::bound(4, Some(7));
        let changed = [
            EditContext::bound(5, Some(7)),
            EditContext::bound(4, Some(8)),
            EditContext::bound(4, None),
        ];
        let target = Target::new(&state, drawn, &key, HOSTS);
        assert!(target.holds(&state, drawn));
        for now in changed {
            assert!(!target.holds(&state, now), "{now:?}");
        }
        // A control no evidence binds is bound by its round alone.
        assert_eq!(EditContext::from(4), EditContext::bound(4, None));
        let bare = Target::new(&state, 4, &key, HOSTS);
        assert!(bare.holds(&state, 4) && !bare.holds(&state, 5));
        assert!(!bare.holds(&state, drawn));

        let opening = state
            .open_add(drawn, &key, HOSTS, Place::List(HOSTS))
            .unwrap();
        assert!(state.add_holds(&opening, drawn));
        for now in changed {
            assert!(!state.add_holds(&opening, now), "{now:?}");
        }
    }

    #[test]
    fn a_watched_edit_ends_the_form_even_when_it_is_taken_back() {
        let (mut state, key) = state();
        let typed = open(&mut state, &key, Place::List(HOSTS));
        // Typing in one of its items changes what the form watches.
        press(&mut state, &key, |forms| {
            forms.list_edit(HOSTS, ListEdit::Type(0, "b"))
        });
        assert!(state.add_sheets.stale(typed.id()));
        // Taking it back leaves no draft and the round where it was, and
        // the form stays ended.
        press(&mut state, &key, |forms| forms.revert(HOSTS));
        assert!(!state.drafts.contains_key(&key));
        assert!(!holds(&state, &typed));

        // The same for a change undone and made again while a form is open.
        press(&mut state, &key, |forms| {
            forms.list_edit(HOSTS, ListEdit::Append(json!("c")))
        });
        let undone = open(&mut state, &key, Place::List(HOSTS));
        press(&mut state, &key, |forms| forms.revert(HOSTS));
        press(&mut state, &key, |forms| {
            forms.list_edit(HOSTS, ListEdit::Append(json!("c")))
        });
        assert!(!holds(&state, &undone));
        // An ended form adds nothing; a form opened now does.
        let fresh = open(&mut state, &key, Place::List(HOSTS));
        assert!(holds(&state, &fresh));
        assert!(fresh.fits(&item("d")));
        assert_eq!(
            press(&mut state, &key, |forms| forms.complete_add(item("d"))),
            Ok(format!("{HOSTS}/2"))
        );
        state.close_add(&typed);
        state.close_add(&undone);
        state.close_add(&fresh);
        assert!(state.add_sheets.is_empty(), "closed forms leave nothing");
    }

    #[test]
    fn an_edit_beside_the_list_never_ends_the_form_but_a_set_around_it_does() {
        let (mut state, key) = state();
        let opening = open(&mut state, &key, Place::List(HOSTS));
        // Taking out the list's required sibling gives the object around
        // both an issue, and putting it back clears it: neither is an edit
        // to the list.
        press(&mut state, &key, |forms| {
            forms.stage("/flow/box/self", EditAction::Remove)
        });
        assert!(state.drafts[&key].issues().contains_key("/flow/box"));
        press(&mut state, &key, |forms| forms.revert("/flow/box/self"));
        assert!(!state.drafts.contains_key(&key));
        press(&mut state, &key, |forms| {
            forms.stage("/other", EditAction::Set(json!("p")))
        });
        assert!(holds(&state, &opening));

        // A Set of the whole object replaces the list with it.
        let set = json!({"self": "you", "hosts": ["a"]});
        press(&mut state, &key, |forms| {
            forms.stage("/flow/box", EditAction::Set(set))
        });
        assert!(!holds(&state, &opening));
    }

    #[test]
    fn a_keyed_form_ends_on_any_key_added_and_taken_back_before_a_name() {
        let (mut state, key) = state();
        let opening = open(&mut state, &key, Place::Map("/names"));
        press(&mut state, &key, |forms| {
            forms.stage("/names/y", EditAction::Set(json!(2)))
        });
        press(&mut state, &key, |forms| forms.revert("/names/y"));
        assert!(!state.drafts.contains_key(&key));
        assert!(!holds(&state, &opening));
    }

    #[test]
    fn a_schema_replaced_and_restored_ends_the_form() {
        let (mut state, key) = state();
        let opening = open(&mut state, &key, Place::List(HOSTS));
        assert!(crate::panes::settings::state::take_schema(
            &mut state,
            "demo".into(),
            Ok(schema("second"))
        ));
        assert!(crate::panes::settings::state::take_schema(
            &mut state,
            "demo".into(),
            Ok(schema("first"))
        ));
        // Every pin reads as it did at open: the digest, the round, the
        // declaration and both generations.
        assert!(opening.target().holds(&state, 0));
        assert!(!holds(&state, &opening));
    }

    #[test]
    fn a_read_at_the_same_generation_ends_the_form_only_where_it_watches() {
        let (mut state, key) = state();
        let opening = open(&mut state, &key, Place::List(HOSTS));
        let mut elsewhere = saved();
        elsewhere["other"] = json!("q");
        assert!(state.accept_shows(key.clone(), pair(3, elsewhere.clone())));
        assert!(holds(&state, &opening));
        let mut watched = elsewhere;
        watched["flow"]["box"]["hosts"] = json!(["a", "z"]);
        assert!(state.accept_shows(key.clone(), pair(3, watched)));
        assert!(!state.drafts.contains_key(&key));
        assert!(!holds(&state, &opening));
    }

    #[test]
    fn revising_the_draft_ends_the_form() {
        let (mut state, key) = state();
        press(&mut state, &key, |forms| {
            forms.stage("/other", EditAction::Set(json!("p")))
        });
        let opening = open(&mut state, &key, Place::List(HOSTS));
        assert!(state.revise_draft(&key, 3));
        assert_eq!(state.drafts[&key].base_generation(), 3);
        assert!(!holds(&state, &opening));
    }

    #[test]
    fn a_draft_of_unrelated_edits_that_ends_leaves_the_form_able_to_add() {
        let (mut state, key) = state();
        press(&mut state, &key, |forms| {
            forms.stage("/other", EditAction::Set(json!("p")))
        });
        let opening = open(&mut state, &key, Place::List(HOSTS));
        press(&mut state, &key, |forms| forms.revert("/other"));
        assert!(!state.drafts.contains_key(&key));
        assert!(holds(&state, &opening));
        assert_eq!(
            press(&mut state, &key, |forms| forms.complete_add(item("b"))),
            Ok(format!("{HOSTS}/1"))
        );
        // A refused Add changes nothing the form watches.
        let again = open(&mut state, &key, Place::List(HOSTS));
        let untouched = Add::Item {
            list: HOSTS,
            value: None,
        };
        assert_eq!(
            press(&mut state, &key, |forms| forms.complete_add(untouched)),
            Err(Refused::Incomplete)
        );
        assert!(holds(&state, &again));
        assert!(!again.fits(&Add::Key {
            map: "/names",
            name: "z",
            value: Some(json!(1))
        }));
    }

    #[test]
    fn a_draft_on_an_older_reading_still_adds_but_moving_its_base_ends_the_form() {
        let (mut state, key) = state();
        press(&mut state, &key, |forms| {
            forms.stage("/other", EditAction::Set(json!("p")))
        });
        // The same values read again at a newer generation.
        assert!(state.accept_shows(key.clone(), pair(4, saved())));
        let opening = open(&mut state, &key, Place::List(HOSTS));
        assert!(holds(&state, &opening));
        assert_eq!(
            press(&mut state, &key, |forms| forms.complete_add(item("b"))),
            Ok(format!("{HOSTS}/1"))
        );
        assert_eq!(state.drafts[&key].base_generation(), 3);

        let opening = open(&mut state, &key, Place::List(HOSTS));
        assert!(state.rebase_draft(&key));
        assert!(!holds(&state, &opening));
    }

    #[test]
    fn a_draft_begun_since_must_start_from_the_reading_the_form_saw() {
        let (mut state, key) = state();
        let opening = open(&mut state, &key, Place::List(HOSTS));
        state.drafts.insert(key.clone(), Draft::new(2));
        assert!(!holds(&state, &opening));
        state.drafts.insert(key.clone(), Draft::new(3));
        assert!(holds(&state, &opening));
        // A newer reading of the settings is another generation.
        assert!(state.accept_shows(key.clone(), pair(4, saved())));
        assert!(!holds(&state, &opening));
    }
}
