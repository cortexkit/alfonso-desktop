//! Stage budget rows and rules in the Spending Tracker's dedicated draft
//! (`settings::key()`). Its other settings have a separate draft.
//!
//! A row is written as one object at `settings::object(scope)`, built from
//! what this computer's user settings hold there plus only the periods the
//! person changed. Its other members stay exactly as they are and an
//! inherited default is not copied. The three named maps marked as shared
//! use the separate whole-map rules in [`super::named_maps`].
//!
//! A row whose schema marks its daily and its monthly limit as shared one
//! by one (see [`shared_periods`]) is never written whole: each period the
//! person changes is its own edit at that period's path, so a local daily
//! limit leaves the shared monthly one shared, and the other way round.

use serde_json::{Map, Value};

use super::base::{BASE_UNREAD, Base};
use super::{Scope, Span, day_start::Zones, money, named_maps, settings};
use crate::panes::settings::editing::{allowed_field, join, known_field, validate};
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{Edit, EditAction, Field, FieldKind, Level, Schema, ShowPair};

/// Why a change wasn't added, when the settings give no reason of their own.
pub const NOT_ADDED: &str = "This change couldn\u{2019}t be added. Check the value.";

/// The two choices of what happens at a limit, as the setting holds them.
pub const AT_LIMIT_CHOICES: [&str; 2] = ["refuse", "card"];

/// The two choices of what paid work under a limit does while this computer
/// can't sync with the others, as the setting holds them.
pub const WHEN_UNREACHABLE_CHOICES: [&str; 2] = ["keep_going", "stop"];

/// The periods of one row the person changed. Each changed period holds its
/// new limit in cents, or none for an empty field: no limit, or on an
/// Alfonso's row, the limit for every Alfonso. A period left as saved holds
/// nothing, so it follows whatever the settings hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub day: Option<Option<u64>>,
    pub month: Option<Option<u64>>,
}

impl Changes {
    /// The periods where `typed` differs from the `saved` limits.
    pub fn between(saved: (Option<u64>, Option<u64>), typed: (Option<u64>, Option<u64>)) -> Self {
        Self {
            day: (typed.0 != saved.0).then_some(typed.0),
            month: (typed.1 != saved.1).then_some(typed.1),
        }
    }

    pub fn is_empty(self) -> bool {
        self.day.is_none() && self.month.is_none()
    }

    /// `limits` with these changes made.
    pub fn over(self, limits: (Option<u64>, Option<u64>)) -> (Option<u64>, Option<u64>) {
        (self.day.unwrap_or(limits.0), self.month.unwrap_or(limits.1))
    }

    /// How many periods changed.
    pub fn count(self) -> usize {
        usize::from(self.day.is_some()) + usize::from(self.month.is_some())
    }
}

/// The accepted settings and declared schema an edit is made against; none
/// while either isn't read.
fn reads(state: &SettingsState) -> Option<(&ShowPair, &Schema)> {
    let key = settings::key();
    let pair = state.show_pairs.get(&key)?;
    let schema = state.schemas.get(&key.module_id)?.as_ref().ok()?;
    Some((pair, schema))
}

fn base<'a>(pair: &'a ShowPair, schema: &'a Schema) -> Base<'a> {
    Base::Read {
        show: &pair.shown,
        schema: Some(schema),
    }
}

/// A row's saved limits, the day's and the month's in cents, which an edit
/// starts from: none while the settings aren't read.
pub fn saved_limits(state: &SettingsState, scope: &Scope) -> Option<(Option<u64>, Option<u64>)> {
    let (pair, schema) = reads(state)?;
    base(pair, schema).limits(scope)
}

/// A rule's saved word as written, none when none is in effect. None outside
/// while the settings aren't read.
pub fn saved_word(state: &SettingsState, path: &str) -> Option<Option<String>> {
    let (pair, schema) = reads(state)?;
    Some(base(pair, schema).word(path)?.map(str::to_owned))
}

/// What the draft holds at exactly `path`, none when it holds nothing there.
/// A change that breaks a rule for now counts too: it is still the draft's,
/// waiting outside the plan.
pub fn entry(state: &SettingsState, path: &str) -> Option<EditAction> {
    state.drafts.get(&settings::key())?.change_at(path).cloned()
}

/// A rule's word as the draft would leave it: the person's held choice, else
/// the saved one. None outside while the settings aren't read.
pub fn rule_word(state: &SettingsState, path: &str) -> Option<Option<String>> {
    let (pair, schema) = reads(state)?;
    Some(match entry(state, path) {
        Some(EditAction::Set(value)) => value.as_str().map(str::to_owned),
        // Taken out of the user settings, the rule falls back to the module's
        // own default.
        Some(EditAction::Remove) => pair
            .above
            .value_at(path)
            .or_else(|| known_field(schema, path)?.default.as_ref())
            .and_then(Value::as_str)
            .map(str::to_owned),
        None => base(pair, schema).word(path)?.map(str::to_owned),
    })
}

/// Whether the module's declared schema lets this computer's user settings
/// take both `choices` at `path`. A setting it doesn't declare, or declares
/// without those choices, takes no edit.
pub fn supported(schema: &Schema, path: &str, choices: [&str; 2]) -> bool {
    allowed_field(schema, &Level::User, path).is_some_and(|field| {
        choices.iter().all(|choice| {
            let value = Value::from(*choice);
            field.choices.contains(&value) && validate(field, &value, path).is_none()
        })
    })
}

/// Whether the rules at `path` can be edited here, by the settings read.
pub fn rule_supported(state: &SettingsState, path: &str, choices: [&str; 2]) -> bool {
    reads(state).is_some_and(|(_, schema)| supported(schema, path, choices))
}

/// What this computer's user settings hold at `path` in the accepted read:
/// the user layer's document there, or, for a read that lists no user
/// layer, each member of the value there that the read says comes from
/// the user settings. A whole-object write starts from this, so it keeps
/// every member the user settings hold.
pub fn saved_user(pair: &ShowPair, path: &str) -> Option<Value> {
    if let Some(document) = Level::User.document(&pair.shown) {
        return document.pointer(path).cloned();
    }
    let from_user = |at: &str| {
        let inside = format!("{at}/");
        pair.shown
            .sources
            .iter()
            .any(|(source, layer)| layer == "user" && (source == at || source.starts_with(&inside)))
    };
    match pair.shown.value_at(path)? {
        Value::Object(members) => {
            let held: Map<String, Value> = members
                .iter()
                .filter(|(name, _)| from_user(&join(path, name)))
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect();
            (!held.is_empty()).then_some(Value::Object(held))
        }
        value => from_user(path).then(|| value.clone()),
    }
}

/// The edit that makes `changes` to a row: its object as the user settings
/// hold it with only those periods changed, a removal once nothing is left
/// in it, or none when there is nothing to write. Refused, in words for the
/// person, when the row's saved value isn't an object, whose members a
/// whole-object write would lose, or when a period to empty is one the user
/// settings only inherit, which no user edit can take out.
pub fn row_action(
    pair: &ShowPair,
    scope: &Scope,
    changes: Changes,
) -> Result<Option<EditAction>, &'static str> {
    if changes.is_empty() {
        return Ok(None);
    }
    let path = settings::object(scope);
    let saved = saved_user(pair, &path);
    let mut members = match &saved {
        None => Map::new(),
        Some(Value::Object(members)) => members.clone(),
        Some(_) => return Err(NOT_ADDED),
    };
    for (name, change) in [
        (settings::DAY, changes.day),
        (settings::MONTH, changes.month),
    ] {
        match change {
            None => {}
            Some(Some(cents)) => {
                members.insert(name.into(), money::usd(cents));
            }
            Some(None) => {
                if pair.above.value_at(&format!("{path}/{name}")).is_some() {
                    return Err(NOT_ADDED);
                }
                // The other members keep their order, as the file has them.
                members.shift_remove(name);
            }
        }
    }
    Ok(if !members.is_empty() {
        Some(EditAction::Set(Value::Object(members)))
    } else {
        saved.map(|_| EditAction::Remove)
    })
}

/// The edit that makes the person's `wanted` changes to a row against the
/// settings read now, and the changes left once any equal to the saved
/// value drop out. Refused when the settings aren't read.
pub(super) fn row_change(
    state: &SettingsState,
    scope: &Scope,
    wanted: Changes,
) -> Result<(Option<EditAction>, Changes), String> {
    let (pair, schema) = reads(state).ok_or(BASE_UNREAD)?;
    // A row with a shared period is never written as one object: that would
    // copy the other, shared period into this computer's settings.
    if named_maps::Category::row(scope).is_some_and(|(category, _)| category.marked(schema))
        || shared_periods(schema, scope) != Ok(false)
    {
        return Err(NOT_ADDED.into());
    }
    let saved = base(pair, schema).limits(scope).ok_or(BASE_UNREAD)?;
    let changes = Changes::between(saved, wanted.over(saved));
    Ok((row_action(pair, scope, changes)?, changes))
}

/// Whether one path holds an issue about another: the same setting, one
/// inside the other.
fn related(a: &str, b: &str) -> bool {
    let inside = |outer: &str, inner: &str| {
        inner
            .strip_prefix(outer)
            .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
    };
    inside(a, b) || inside(b, a)
}

/// Stages each edit at its path, or where the edit is none takes back what
/// the draft holds there, all of them or none: when one is refused, breaks a
/// rule or isn't held as asked, the draft goes back to exactly what it was
/// and the first reason comes back in words. Says whether the draft
/// changed.
pub fn stage_all(
    state: &mut SettingsState,
    edits: &[(String, Option<EditAction>)],
) -> Result<bool, String> {
    let key = settings::key();
    let Some((pair, _)) = reads(state) else {
        return Err(BASE_UNREAD.into());
    };
    // What the draft holds at each path afterwards. Setting the value already
    // in force, or taking out what the user settings don't hold, is no
    // change, as the draft itself treats it.
    let expected: Vec<Option<EditAction>> = edits
        .iter()
        .map(|(path, action)| {
            action.clone().filter(|action| match action {
                EditAction::Set(value) => pair.shown.value_at(path) != Some(value),
                EditAction::Remove => Level::User
                    .document(&pair.shown)
                    .and_then(|document| document.pointer(path))
                    .is_some(),
            })
        })
        .collect();
    let before = state.drafts.get(&key).cloned();
    let staged = stage_each(state, edits, &expected);
    if staged.is_err() {
        match before.clone() {
            Some(draft) => state.drafts.insert(key.clone(), draft),
            None => state.drafts.remove(&key),
        };
    } else if state.drafts.get(&key).is_some_and(|draft| draft.is_empty()) {
        state.drafts.remove(&key);
    }
    staged.map(|()| state.drafts.get(&key) != before.as_ref())
}

fn stage_each(
    state: &mut SettingsState,
    edits: &[(String, Option<EditAction>)],
    expected: &[Option<EditAction>],
) -> Result<(), String> {
    let key = settings::key();
    let mut forms = state
        .draft_forms(&key)
        .ok_or_else(|| BASE_UNREAD.to_owned())?;
    for ((path, action), expected) in edits.iter().zip(expected) {
        let issues = forms.draft().issues().clone();
        match action {
            Some(action) => {
                if !forms.stage(path, action.clone()) {
                    return Err(NOT_ADDED.into());
                }
            }
            None => forms.revert(path),
        }
        // The draft keeps a candidate that breaks a rule, out of the plan,
        // with its reason as an issue.
        let draft = forms.draft();
        if let Some((_, issue)) = draft
            .issues()
            .iter()
            .find(|(at, issue)| related(at, path) && issues.get(*at) != Some(*issue))
        {
            return Err(issue.reason.clone());
        }
        let held = draft
            .held()
            .iter()
            .find(|edit| edit.path == *path)
            .map(|edit| &edit.action);
        if held != expected.as_ref() {
            return Err(NOT_ADDED.into());
        }
    }
    Ok(())
}

/// Puts back what the draft held at `path` before an editor wrote there, as
/// it was, without checking it again. Says whether the draft changed.
pub(super) fn put_back(state: &mut SettingsState, path: &str, held: Option<EditAction>) -> bool {
    let key = settings::key();
    let before = state.drafts.get(&key).cloned();
    let Some(mut forms) = state.draft_forms(&key) else {
        return false;
    };
    match held {
        Some(action) => {
            forms.stage(path, action);
        }
        None => forms.revert(path),
    }
    if state.drafts.get(&key).is_some_and(|draft| draft.is_empty()) {
        state.drafts.remove(&key);
    }
    state.drafts.get(&key) != before.as_ref()
}

/// Whether two of a row's saved amounts are the same: as written, or the
/// same number of cents however they are written.
fn same_amount(a: Option<&Value>, b: Option<&Value>) -> bool {
    a == b
        || matches!(
            (a.and_then(money::cents_of_usd), b.and_then(money::cents_of_usd)),
            (Some(a), Some(b)) if a == b
        )
}

/// Count a held edit without an editor record by comparing it to the saved
/// user settings. Each changed period counts once, including a return to the
/// default. A rule counts as one change.
pub(super) fn held_count(state: &SettingsState, edit: &Edit) -> usize {
    let row =
        settings::changed_scope(edit).is_some_and(|scope| settings::object(&scope) == edit.path);
    if !row {
        return 1;
    }
    let saved = state
        .show_pairs
        .get(&settings::key())
        .and_then(|pair| Level::User.document(&pair.shown))
        .and_then(|document| document.pointer(&edit.path));
    let new = match &edit.action {
        EditAction::Set(value) => Some(value),
        EditAction::Remove => None,
    };
    let periods = [settings::DAY, settings::MONTH]
        .into_iter()
        .filter(|name| {
            !same_amount(
                saved.and_then(|value| value.get(*name)),
                new.and_then(|value| value.get(*name)),
            )
        })
        .count();
    // A row's write that leaves both periods as saved still changes the row.
    periods.max(1)
}

// Rows whose two periods are shared one by one.

/// The two rows whose periods the schema can share one by one: the overall
/// row and the row for every Alfonso. The named maps have their own rules.
const PERIOD_ROWS: [Scope; 2] = [Scope::Overall, Scope::EveryAlfonso];

fn period_name(span: Span) -> &'static str {
    match span {
        Span::Day => settings::DAY,
        Span::Month => settings::MONTH,
    }
}

/// The settings path of one period's limit in a row's object.
pub fn period_path(scope: &Scope, span: Span) -> String {
    join(&settings::object(scope), period_name(span))
}

/// The row and period whose limit `path` is exactly, for the two rows whose
/// periods can be shared one by one.
pub fn period_of(path: &str) -> Option<(Scope, Span)> {
    PERIOD_ROWS.into_iter().find_map(|scope| {
        [Span::Day, Span::Month]
            .into_iter()
            .find(|span| period_path(&scope, *span) == path)
            .map(|span| (scope.clone(), span))
    })
}

/// Whether the settings schema marks this field as shared between this
/// person's computers.
pub(super) fn marked(field: &Field) -> bool {
    field.annotations.get("x-ck-fleet") == Some(&Value::Bool(true))
}

fn shares(field: &Field) -> bool {
    marked(field) || field.children.iter().any(shares)
}

/// Whether the declared schema shares a row's two periods one by one.
/// Ok(true) when it marks both the daily and the monthly limit as shared
/// (`x-ck-fleet`), each an optional number (`x-ck-required` false) with no
/// default of its own, and marks nothing else in the row or around it.
/// Ok(false) when it marks neither period: the row is written whole, as it
/// always was. Any other marking, such as one period alone, the row or an
/// enclosing group marked as well, or a period declared as something else,
/// is one this app can't edit, refused in words for the person. Rows other
/// than the overall one and the one for every Alfonso are always Ok(false).
pub fn shared_periods(schema: &Schema, scope: &Scope) -> Result<bool, &'static str> {
    if !PERIOD_ROWS.contains(scope) {
        return Ok(false);
    }
    let path = settings::object(scope);
    let leaves = [Span::Day, Span::Month].map(|span| period_path(scope, span));
    let fields = leaves.each_ref().map(|leaf| known_field(schema, leaf));
    if !fields.iter().flatten().any(|field| marked(field)) {
        return Ok(false);
    }
    let period = |leaf: &String, field: Option<&Field>| {
        field.is_some_and(|field| {
            field.pointer == *leaf
                && marked(field)
                && field.annotations.get("x-ck-required") == Some(&Value::Bool(false))
                && field.default.is_none()
                && matches!(field.kind, FieldKind::Number | FieldKind::Integer)
                && field.children.is_empty()
                && allowed_field(schema, &Level::User, leaf).is_some()
        })
    };
    let row = known_field(schema, &path).is_some_and(|row| {
        row.pointer == path
            && row.kind == FieldKind::Object
            && row.default.is_none()
            && !marked(row)
            && row
                .children
                .iter()
                .all(|child| leaves.contains(&child.pointer) || !shares(child))
    });
    let enclosing = path
        .match_indices('/')
        .skip(1)
        .all(|(cut, _)| known_field(schema, &path[..cut]).is_none_or(|field| !marked(field)));
    let exact = schema.module_id == settings::MODULE
        && row
        && enclosing
        && leaves
            .iter()
            .zip(fields)
            .all(|(leaf, field)| period(leaf, field));
    if exact { Ok(true) } else { Err(NOT_ADDED) }
}

/// Whether the settings read now share `scope`'s periods one by one.
pub fn split_row(state: &SettingsState, scope: &Scope) -> bool {
    reads(state).is_some_and(|(_, schema)| shared_periods(schema, scope) == Ok(true))
}

/// One period of a row whose periods are shared one by one, as the
/// accepted read shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Period<'a> {
    /// The amount this computer's user settings hold for the period.
    pub local: Option<&'a Value>,
    /// The amount the period takes when the user settings hold none: the
    /// one the shared settings give, as the read through them shows it.
    pub shared: Option<&'a Value>,
}

/// One period of a row shared one by one as `pair` reads it, once the read
/// is consistent: both halves read this module at one generation, the
/// upper half through the shared settings; every amount is exact; a local
/// amount is the user settings' own, shown with the user as its source;
/// without one, the period shows exactly the shared amount with its
/// source; a shared amount comes from the shared settings, never from a
/// default; and nothing attributes the row's object as a whole while it has
/// members. Refused, in words for the person, otherwise.
pub fn period<'a>(
    pair: &'a ShowPair,
    schema: &Schema,
    scope: &Scope,
    span: Span,
) -> Result<Period<'a>, &'static str> {
    if shared_periods(schema, scope) != Ok(true) {
        return Err(NOT_ADDED);
    }
    let (shown, above) = (&pair.shown, &pair.above);
    let object = settings::object(scope);
    let leaf = period_path(scope, span);
    let whole_source = |show: &crate::wire::settings::Show| {
        show.source_of(&object).is_some()
            && !show
                .value_at(&object)
                .and_then(Value::as_object)
                .is_some_and(Map::is_empty)
    };
    let read = shown.module_id == schema.module_id
        && above.module_id == schema.module_id
        && shown.project_id.is_none()
        && above.project_id.is_none()
        && shown.base_generation == above.base_generation
        && above.through.as_deref() == Some("fleet")
        && !whole_source(shown)
        && !whole_source(above)
        && shown.default_of(&leaf).is_none()
        && above.default_of(&leaf).is_none();
    if !read {
        return Err(NOT_ADDED);
    }
    let local = Level::User
        .document(shown)
        .and_then(|document| document.pointer(&leaf));
    let shared = above.value_at(&leaf);
    let exact = |value: Option<&Value>| {
        value.is_none_or(|value| value.is_number() && money::cents_of_usd(value).is_some())
    };
    let upper = match shared {
        Some(_) => above.source_of(&leaf) == Some("fleet"),
        None => above.source_of(&leaf).is_none(),
    };
    let shows = match local {
        Some(local) => {
            shown.value_at(&leaf) == Some(local) && shown.source_of(&leaf) == Some("user")
        }
        None => shown.value_at(&leaf) == shared && shown.source_of(&leaf) == above.source_of(&leaf),
    };
    if exact(local) && exact(shared) && upper && shows {
        Ok(Period { local, shared })
    } else {
        Err(NOT_ADDED)
    }
}

/// Whether `action` at one period of a row shared one by one is a change
/// the page makes against `pair`: an amount written exactly as the page
/// writes it, which the schema takes and which differs from the period's
/// limit now, or the removal of an amount this computer's user settings
/// hold. Refused, in words for the person, when the read of that period
/// isn't consistent ([`period`]).
pub fn period_action_fits(
    pair: &ShowPair,
    schema: &Schema,
    scope: &Scope,
    span: Span,
    action: &EditAction,
) -> Result<bool, &'static str> {
    let period = period(pair, schema, scope, span)?;
    let leaf = period_path(scope, span);
    Ok(match action {
        EditAction::Set(value) => {
            let cents = money::cents_of_usd(value);
            value.is_number()
                && cents.is_some_and(|cents| money::usd(cents) == *value)
                && cents != pair.shown.value_at(&leaf).and_then(money::cents_of_usd)
                && allowed_field(schema, &Level::User, &leaf)
                    .is_some_and(|field| validate(field, value, &leaf).is_none())
        }
        EditAction::Remove => period.local.is_some(),
    })
}

/// The edits that make the typed periods of a row shared one by one, each
/// at its own period's path and never at the row's object. A period not
/// typed is left exactly as the draft holds it, so the other period stays
/// shared or local as it is. An amount equal to the period's limit now
/// takes back what the draft holds there; any other amount sets it in this
/// computer's settings. An emptied period takes out the local amount only
/// when nothing shared would take its place: emptying is never Use shared,
/// which is its own explicit action ([`use_shared`]). Refused when the read
/// isn't consistent or the draft holds a change to the row's whole object.
pub(super) fn period_edits(
    state: &SettingsState,
    scope: &Scope,
    typed: [Option<Option<u64>>; 2],
) -> Result<Vec<(String, Option<EditAction>)>, String> {
    let (pair, schema) = reads(state).ok_or(BASE_UNREAD)?;
    if entry(state, &settings::object(scope)).is_some() {
        return Err(NOT_ADDED.into());
    }
    let mut edits = Vec::new();
    for (span, typed) in [Span::Day, Span::Month].into_iter().zip(typed) {
        let Some(wanted) = typed else {
            continue;
        };
        let period = period(pair, schema, scope, span)?;
        let leaf = period_path(scope, span);
        let now = pair.shown.value_at(&leaf).and_then(money::cents_of_usd);
        let action = match wanted {
            _ if wanted == now => None,
            Some(cents) => Some(EditAction::Set(money::usd(cents))),
            None if period.shared.is_none() && period.local.is_some() => Some(EditAction::Remove),
            None => return Err(NOT_ADDED.into()),
        };
        edits.push((leaf, action));
    }
    Ok(edits)
}

/// The shared amount, in cents, that one period of a row shared one by one
/// takes again once its local amount is taken out: the preview the person
/// sees before Use shared changes anything. Only for a period this
/// computer's user settings hold, read consistently, with a shared amount
/// in the read through the shared settings; refused in words otherwise.
pub fn shared_period(
    state: &SettingsState,
    scope: &Scope,
    span: Span,
) -> Result<u64, &'static str> {
    let (pair, schema) = reads(state).ok_or(BASE_UNREAD)?;
    let period = period(pair, schema, scope, span)?;
    match (period.local, period.shared) {
        (Some(_), Some(shared)) => money::cents_of_usd(shared).ok_or(NOT_ADDED),
        _ => Err(NOT_ADDED),
    }
}

/// The edit Use shared makes: one period's local amount taken out of this
/// computer's settings, only while [`shared_period`] still previews the
/// `previewed` amount the person saw. Refused when the preview changed,
/// the period isn't local, or the draft holds a change to the row's whole
/// object.
pub(super) fn use_shared(
    state: &SettingsState,
    scope: &Scope,
    span: Span,
    previewed: u64,
) -> Result<(String, Option<EditAction>), &'static str> {
    if entry(state, &settings::object(scope)).is_some() {
        return Err(NOT_ADDED);
    }
    if shared_period(state, scope, span)? != previewed {
        return Err(crate::panes::settings::words::PLAN_BASE_CHANGED);
    }
    Ok((period_path(scope, span), Some(EditAction::Remove)))
}

/// Takes this computer's own time zone out of its settings, so that the
/// shared one counts here, while the settings still hold the two that the
/// person saw (`shown`). Says whether the draft changed.
pub fn use_shared_zone(state: &mut SettingsState, shown: &Zones) -> Result<bool, String> {
    let (pair, schema) = reads(state).ok_or(BASE_UNREAD)?;
    let held = Zones::read(Some(schema), Some(pair)).ok_or(NOT_ADDED)?;
    if held != *shown || held.own().is_none() {
        return Err(crate::panes::settings::words::PLAN_BASE_CHANGED.into());
    }
    let edit = (settings::TIME_ZONE.to_owned(), Some(EditAction::Remove));
    stage_all(state, &[edit])
}

/// The periods of a row shared one by one that the draft changes, each
/// with the limit it would leave in cents: a held amount, or after a
/// removal, the shared amount (none for no limit). None while the draft
/// changes neither period or the settings aren't read.
pub fn period_changes(state: &SettingsState, scope: &Scope) -> Option<Changes> {
    let (pair, _) = reads(state)?;
    let [day, month] = [Span::Day, Span::Month].map(|span| {
        let leaf = period_path(scope, span);
        Some(match entry(state, &leaf)? {
            EditAction::Set(value) => money::cents_of_usd(&value),
            EditAction::Remove => pair.above.value_at(&leaf).and_then(money::cents_of_usd),
        })
    });
    let changes = Changes { day, month };
    (!changes.is_empty()).then_some(changes)
}

/// Whether the draft holds a change to a period of a row shared one by
/// one that the settings read now no longer take as the page made it: the
/// saved settings or the schema moved under it, and it waits for the
/// person to revise it.
pub(super) fn period_revision(state: &SettingsState, scope: &Scope) -> bool {
    let Some((pair, schema)) = reads(state) else {
        return false;
    };
    [Span::Day, Span::Month].into_iter().any(|span| {
        entry(state, &period_path(scope, span)).is_some_and(|action| {
            period_action_fits(pair, schema, scope, span, &action) != Ok(true)
        })
    })
}

/// The rows whose periods can be shared one by one.
pub(super) fn period_rows() -> [Scope; 2] {
    PERIOD_ROWS
}
