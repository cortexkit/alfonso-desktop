//! Whole-map budget edits for categories that the settings schema marks as
//! shared. One local map replaces the shared map; its rows don't merge.

use std::collections::BTreeMap;
use std::ops::Bound;
use std::sync::Arc;

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::base::BASE_UNREAD;
use super::draft::{Changes, NOT_ADDED};
use super::editors::Ticket;
use super::{Scope, money, settings};
use crate::panes::settings::editing::{allowed_field, covers, join, known_field, validate};
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{EditAction, Field, FieldKind, Level, Schema, Show, ShowPair};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    Project,
    Alfonso,
    SignIn,
}

impl Category {
    pub const ALL: [Self; 3] = [Self::Project, Self::Alfonso, Self::SignIn];

    pub fn path(self) -> &'static str {
        match self {
            Self::Project => "/spend_limits/project",
            Self::Alfonso => "/spend_limits/alfonso",
            Self::SignIn => "/spend_limits/sign_in",
        }
    }

    pub fn at(path: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|category| category.path() == path)
    }

    pub fn row(scope: &Scope) -> Option<(Self, &str)> {
        match scope {
            Scope::Project(id) => Some((Self::Project, id)),
            Scope::Alfonso(id) => Some((Self::Alfonso, id)),
            Scope::SignIn(id) => Some((Self::SignIn, id)),
            Scope::EveryAlfonso | Scope::Overall => None,
        }
    }

    pub fn marked(self, schema: &Schema) -> bool {
        schema.module_id == settings::MODULE
            && known_field(schema, self.path()).is_some_and(|field| {
                field.pointer == self.path()
                    && field.annotations.get("x-ck-fleet") == Some(&Value::Bool(true))
            })
    }

    fn field(self, schema: &Schema) -> Result<&Field, Refusal> {
        if !self.marked(schema) {
            return Err(Refusal::Unmarked);
        }
        allowed_field(schema, &Level::User, self.path())
            .filter(|field| field.kind == FieldKind::Object)
            .ok_or(Refusal::NotRepresentable)
    }

    /// Evidence for a shared list, including evidence that there is no list.
    /// The caller checks read freshness before using a pair for review.
    pub fn shared_preview<'a>(
        self,
        schema: &Schema,
        pair: &'a ShowPair,
    ) -> Result<Option<&'a Value>, Refusal> {
        let field = self.field(schema)?;
        if pair.above.module_id != pair.shown.module_id
            || pair.shown.module_id != schema.module_id
            || pair.above.base_generation != pair.shown.base_generation
        {
            return Err(Refusal::ChangedRead);
        }
        let local = local(self, pair)?;
        if pair.above.through.as_deref() != Some("fleet") {
            return Err(Refusal::PreviewUnavailable);
        }
        let shared = map_in(self, &pair.above.effective)?;
        let shown = map_in(self, &pair.shown.effective)?;
        for value in [local, shared].into_iter().flatten() {
            check_map(self, schema, field, value).map_err(|_| Refusal::Malformed)?;
        }
        let path = self.path();
        let upper_sources = map_sources(&pair.above, path);
        let complete_upper = match shared {
            None => upper_sources.clone().next().is_none(),
            Some(shared) => upper_sources.clone().next().is_some_and(|(_, source)| {
                matches!(source.as_str(), "default" | "fleet")
                    && has_exact_sources(&pair.above, path, shared, source)
            }),
        };
        let matches = match local {
            None => shown == shared && upper_sources.eq(map_sources(&pair.shown, path)),
            Some(local) => shown == Some(local) && self.local_source(pair, local)?,
        };
        if !complete_upper || !matches {
            return Err(Refusal::ContradictoryRead);
        }
        Ok(shared)
    }

    fn local_source(self, pair: &ShowPair, local: &Value) -> Result<bool, Refusal> {
        // A nonempty default can fill leaves, so we only accept a read that
        // proves this map has no default limits. An empty default doesn't
        // supply any leaves or turn a present user map into an absent one.
        let mut defaults = pair
            .shown
            .layers
            .iter()
            .filter(|layer| layer.layer == "default");
        let default = defaults.next().ok_or(Refusal::PreviewUnavailable)?;
        if defaults.next().is_some()
            || map_in(self, &default.document)?
                .is_some_and(|value| !value.as_object().is_some_and(Map::is_empty))
        {
            return Err(Refusal::PreviewUnavailable);
        }
        Ok(has_exact_sources(&pair.shown, self.path(), local, "user"))
    }
}

fn map_sources<'a>(
    show: &'a Show,
    path: &'a str,
) -> impl Iterator<Item = (&'a String, &'a String)> + Clone {
    show.sources
        .range::<str, _>((Bound::Included(path), Bound::Unbounded))
        .take_while(move |(key, _)| key.starts_with(path))
        .filter(move |(key, _)| covers(path, key))
}

/// A whole map has one layer for every leaf, including empty objects. Count
/// the expected leaves as well so a source for an absent member fails too.
fn has_exact_sources(show: &Show, path: &str, value: &Value, source: &str) -> bool {
    fn count(show: &Show, path: &str, value: &Value, source: &str) -> Option<usize> {
        match value {
            Value::Object(object) if !object.is_empty() => {
                object.iter().try_fold(0, |total, (name, value)| {
                    Some(total + count(show, &join(path, name), value, source)?)
                })
            }
            _ => (show.source_of(path) == Some(source)).then_some(1),
        }
    }
    count(show, path, value, source)
        .is_some_and(|expected| map_sources(show, path).count() == expected)
}

/// A path that would replace or edit part of a marked budget map.
pub fn overlaps(schema: &Schema, path: &str) -> bool {
    Category::ALL.into_iter().any(|category| {
        category.marked(schema) && (covers(category.path(), path) || covers(path, category.path()))
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    UnsupportedUnit,
    Unmarked,
    Unread,
    Malformed,
    NotRepresentable,
    NoLocalMap,
    Stale,
    ConflictingRestore,
    UnrecordedEdit,
    PreviewUnavailable,
    ChangedRead,
    ContradictoryRead,
}

impl Refusal {
    pub fn words(self) -> &'static str {
        match self {
            Self::Unread => BASE_UNREAD,
            Self::Stale | Self::ChangedRead => crate::panes::settings::words::PLAN_BASE_CHANGED,
            _ => NOT_ADDED,
        }
    }
}

type Limits = (Option<u64>, Option<u64>);

/// The user file is the only evidence for a local map. If it is known and
/// does not hold a map, the shown effective list is the tentative copy base.
struct Base<'a> {
    local: Option<&'a Value>,
    list: Option<&'a Value>,
}

impl<'a> Base<'a> {
    fn tentative(category: Category, schema: &Schema, pair: &'a ShowPair) -> Result<Self, Refusal> {
        match category.shared_preview(schema, pair) {
            Ok(_) => Self::read(category, schema, pair),
            Err(Refusal::PreviewUnavailable) if legacy(pair) => Self::read(category, schema, pair),
            Err(why) => Err(why),
        }
    }

    fn read(category: Category, schema: &Schema, pair: &'a ShowPair) -> Result<Self, Refusal> {
        let field = category.field(schema)?;
        let local = local(category, pair)?;
        let list = match local {
            Some(_) => local,
            None => map_in(category, &pair.shown.effective)?,
        };
        if let Some(list) = list {
            check_map(category, schema, field, list).map_err(|_| Refusal::Malformed)?;
        }
        Ok(Self { local, list })
    }

    fn seed(&self, id: &str) -> Limits {
        self.list
            .and_then(|list| list.get(id))
            .map_or((None, None), settings::limits_of)
    }
}

fn legacy(pair: &ShowPair) -> bool {
    matches!(pair.above.through.as_deref(), None | Some("default"))
}

fn local(category: Category, pair: &ShowPair) -> Result<Option<&Value>, Refusal> {
    let document = Level::User.document(&pair.shown).ok_or(Refusal::Unread)?;
    map_in(category, document)
}

fn map_in(category: Category, document: &Value) -> Result<Option<&Value>, Refusal> {
    if !document.is_object()
        || document
            .get("spend_limits")
            .is_some_and(|root| !root.is_object())
    {
        return Err(Refusal::Malformed);
    }
    Ok(document.pointer(category.path()))
}

fn check_map(
    category: Category,
    schema: &Schema,
    field: &Field,
    value: &Value,
) -> Result<(), Refusal> {
    let rows = value.as_object().ok_or(Refusal::NotRepresentable)?;
    for (id, row) in rows {
        let row_path = join(category.path(), id);
        if id.is_empty() || allowed_field(schema, &Level::User, &row_path).is_none() {
            return Err(Refusal::NotRepresentable);
        }
        for (period, amount) in row.as_object().ok_or(Refusal::NotRepresentable)? {
            if !matches!(period.as_str(), settings::DAY | settings::MONTH)
                || !amount
                    .as_f64()
                    .is_some_and(|amount| amount.is_finite() && amount >= 0.)
                || allowed_field(schema, &Level::User, &join(&row_path, period)).is_none()
            {
                return Err(Refusal::NotRepresentable);
            }
        }
    }
    if validate(field, value, category.path()).is_some() {
        return Err(Refusal::NotRepresentable);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    SharedCopy,
    LocalEdit,
    Restore,
}

/// The user's operation, not a diff of the held map. Only changed periods
/// are recorded, so replay can leave every other JSON number untouched.
#[derive(Clone, Debug, PartialEq)]
pub struct Intent {
    category: Category,
    schema_digest: String,
    kind: Kind,
    starting_user: Option<Arc<Value>>,
    starting_local: Option<[u8; 32]>,
    rows: Vec<(String, Changes)>,
    blocked: Option<Refusal>,
    replay_base: Option<[u8; 32]>,
    touched_periods: usize,
    restore_count: usize,
}

impl Intent {
    fn new(category: Category, schema: &Schema, base: &Base<'_>, kind: Kind) -> Self {
        Self {
            category,
            schema_digest: schema.schema_digest.clone(),
            kind,
            starting_user: base.local.cloned().map(Arc::new),
            starting_local: fingerprint(base.local),
            rows: Vec::new(),
            blocked: None,
            replay_base: fingerprint(base.list),
            touched_periods: 0,
            restore_count: 1,
        }
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn starting_user(&self) -> Option<&Value> {
        self.starting_user.as_deref()
    }

    pub fn is_stale(&self) -> bool {
        self.blocked == Some(Refusal::Stale)
    }

    pub fn blocked(&self) -> Option<Refusal> {
        self.blocked
    }

    pub(super) fn count(&self, has_current_pair: bool) -> usize {
        if self.kind == Kind::Restore {
            if !has_current_pair || self.blocked.is_some() {
                1
            } else {
                self.restore_count
            }
        } else {
            self.touched_periods
        }
    }

    pub fn rows(&self) -> &[(String, Changes)] {
        &self.rows
    }

    pub fn row_changes(&self, id: &str) -> Changes {
        self.rows
            .iter()
            .find(|(row, _)| row == id)
            .map_or_else(Changes::default, |(_, changes)| *changes)
    }

    fn write_row(&mut self, id: &str, changes: Changes) {
        self.touched_periods += changes.count();
        if let Some(index) = self.rows.iter().position(|(row, _)| row == id) {
            self.touched_periods -= self.rows[index].1.count();
            if changes.is_empty() {
                self.rows.remove(index);
            } else {
                self.rows[index].1 = changes;
            }
        } else if !changes.is_empty() {
            self.rows.push((id.into(), changes));
        }
    }

    fn check_base(&self, schema: &Schema, pair: &ShowPair) -> Result<(), Refusal> {
        if self.is_stale()
            || self.schema_digest != schema.schema_digest
            || fingerprint(local(self.category, pair)?) != self.starting_local
        {
            return Err(Refusal::Stale);
        }
        Ok(())
    }

    pub fn belongs(&self, category: Category, schema: &Schema) -> bool {
        self.category == category
            && self.schema_digest == schema.schema_digest
            && category.marked(schema)
    }

    /// What this intent writes against the given pair. The review must still
    /// confirm the settings service gave a fresh, matching read of shared budgets.
    pub fn action(&self, schema: &Schema, pair: &ShowPair) -> Result<EditAction, Refusal> {
        self.check_base(schema, pair)?;
        let base = Base::tentative(self.category, schema, pair)?;
        self.action_on(schema, &base)
    }

    /// Admission requires the staged map, including the order of its untouched
    /// members, to be exactly what replay of the recorded periods writes.
    pub(crate) fn matches_action(
        &self,
        schema: &Schema,
        pair: &ShowPair,
        held: &EditAction,
    ) -> Result<bool, Refusal> {
        if let Some(why) = self.blocked {
            return Err(why);
        }
        Ok(match (self.action(schema, pair)?, held) {
            (EditAction::Set(expected), EditAction::Set(held)) => serde_json::to_vec(&expected)
                .is_ok_and(|expected| serde_json::to_vec(held).is_ok_and(|held| expected == held)),
            (EditAction::Remove, EditAction::Remove) => true,
            _ => false,
        })
    }

    pub fn refresh(&mut self, schema: &Schema, pair: &ShowPair) -> Option<EditAction> {
        let result = self.replay(schema, pair);
        self.blocked = result.as_ref().err().copied();
        result.ok().flatten()
    }

    fn replay(&mut self, schema: &Schema, pair: &ShowPair) -> Result<Option<EditAction>, Refusal> {
        self.check_base(schema, pair)?;
        if self.kind == Kind::Restore {
            self.update_restore_count(schema, pair);
            return match self.category.shared_preview(schema, pair) {
                Ok(_) => Ok(None),
                Err(Refusal::PreviewUnavailable) if legacy(pair) => Ok(None),
                Err(why) => Err(why),
            };
        }
        let base = Base::tentative(self.category, schema, pair)?;
        let fresh = fingerprint(base.list);
        // An unreadable map's row intent can be undone without touching its
        // payload. Even the same saved map needs replay when reads recover.
        if self.blocked.is_none() && fresh == self.replay_base {
            return Ok(None);
        }
        let action = self.action_on(schema, &base)?;
        self.replay_base = fresh;
        Ok(Some(action))
    }

    fn update_restore_count(&mut self, schema: &Schema, pair: &ShowPair) {
        self.restore_count = self
            .category
            .shared_preview(schema, pair)
            .map_or(1, |shared| {
                super::review::named::changed_periods(self.starting_user(), shared).max(1)
            });
    }

    fn action_on(&self, schema: &Schema, base: &Base<'_>) -> Result<EditAction, Refusal> {
        if self.kind == Kind::Restore {
            return Ok(EditAction::Remove);
        }
        let mut rows = base
            .list
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for (id, changes) in &self.rows {
            let path = join(self.category.path(), id);
            // A new row needs a declared key even if all its limits are being cleared.
            if id.is_empty() || allowed_field(schema, &Level::User, &path).is_none() {
                return Err(Refusal::NotRepresentable);
            }
            let row = rows
                .entry(id.clone())
                .or_insert_with(|| Value::Object(Map::new()))
                .as_object_mut()
                .ok_or(Refusal::Malformed)?;
            for (period, change) in [
                (settings::DAY, changes.day),
                (settings::MONTH, changes.month),
            ] {
                if change.is_some()
                    && allowed_field(schema, &Level::User, &join(&path, period)).is_none()
                {
                    return Err(Refusal::NotRepresentable);
                }
                match change {
                    Some(Some(cents)) if cents <= money::MAX_CENTS => {
                        row.insert(period.into(), money::usd(cents));
                    }
                    Some(Some(_)) => return Err(Refusal::NotRepresentable),
                    Some(None) => {
                        row.shift_remove(period);
                    }
                    None => {}
                }
            }
            if row.is_empty() {
                rows.shift_remove(id);
            }
        }
        let value = Value::Object(rows);
        check_map(self.category, schema, self.category.field(schema)?, &value)?;
        Ok(EditAction::Set(value))
    }
}

fn fingerprint(value: Option<&Value>) -> Option<[u8; 32]> {
    // Serialize the map as written: Value equality does not check member order.
    value.map(|value| Sha256::digest(value.to_string()).into())
}

/// A checked change and its intent travel together to the draft. The draft
/// cannot obtain a named-map edit from a whole-map payload alone.
pub struct Candidate {
    intent: Intent,
    action: EditAction,
}

impl Candidate {
    pub fn into_parts(self) -> (Intent, EditAction) {
        (self.intent, self.action)
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Intents {
    identity: Identity,
    records: BTreeMap<Category, Intent>,
    revisions: BTreeMap<Category, Revisions>,
}

impl PartialEq for Intents {
    fn eq(&self, other: &Self) -> bool {
        // The incarnation distinguishes editor tickets, not draft contents.
        self.records == other.records && self.revisions == other.revisions
    }
}

#[derive(Clone, Debug, Default)]
struct Identity(Arc<()>);

impl PartialEq for Identity {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Revisions {
    category: u64,
    rows: BTreeMap<String, u64>,
}

impl Intents {
    pub(crate) fn same_draft(&self, other: &Self) -> bool {
        self.identity == other.identity
    }

    pub fn get(&self, category: Category) -> Option<&Intent> {
        self.records.get(&category)
    }

    pub fn get_mut(&mut self, category: Category) -> Option<&mut Intent> {
        self.records.get_mut(&category)
    }

    pub fn replace(&mut self, category: Category, intent: Option<Intent>) -> Option<Intent> {
        match intent {
            Some(intent) => self.records.insert(category, intent),
            None => self.records.remove(&category),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub fn write(&mut self, category: Category, row: Option<&str>, intent: Option<Intent>) {
        self.replace(category, intent);
        self.advance(category, row);
    }

    pub fn advance(&mut self, category: Category, row: Option<&str>) {
        let revision = self.revisions.entry(category).or_default();
        if let Some(row) = row {
            *revision.rows.entry(row.into()).or_default() += 1;
        } else {
            revision.category += 1;
            revision.rows.clear();
        }
    }

    pub(crate) fn clear_under(&mut self, path: &str) {
        for category in Category::ALL {
            if covers(path, category.path()) && self.records.contains_key(&category) {
                self.write(category, None, None);
            }
        }
    }

    fn revision(&self, category: Category, row: &str) -> (u64, u64) {
        self.revisions.get(&category).map_or((0, 0), |revision| {
            (
                revision.category,
                revision.rows.get(row).copied().unwrap_or_default(),
            )
        })
    }
}

/// The row, local base and draft incarnation an editor found at opening.
/// The editor must also check that the calling window owns the live ticket.
#[derive(Clone, Debug, PartialEq)]
pub struct RowProof {
    ticket: Ticket,
    category: Category,
    row: String,
    schema_digest: String,
    local: Option<[u8; 32]>,
    draft: Option<Identity>,
    revision: (u64, u64),
    opened: [Option<Value>; 2],
}

impl RowProof {
    fn matches(&self, scope: &Scope, ticket: Ticket) -> bool {
        ticket == self.ticket && Category::row(scope) == Some((self.category, self.row.as_str()))
    }

    /// Dropping an edit compares with the saved amount at opening, not with
    /// a shared value that happened to catch up with what the person typed.
    /// An exact fractional limit is not equal to its rounded field label.
    pub(super) fn wanted(&self, mut changes: Changes) -> Changes {
        let same = |change: Option<Option<u64>>, opened: &Option<Value>| match change {
            Some(Some(cents)) => {
                opened.as_ref().and_then(Value::as_f64) == Some(cents as f64 / 100.)
            }
            Some(None) => opened.is_none(),
            None => false,
        };
        if same(changes.day, &self.opened[0]) {
            changes.day = None;
        }
        if same(changes.month, &self.opened[1]) {
            changes.month = None;
        }
        changes
    }

    /// Cheap polling check; checking the saved map itself is reserved for
    /// actions, while an accepted read marks any affected intent stale.
    pub(super) fn invalidated(&self, state: &SettingsState) -> bool {
        if state.schemas.get(settings::MODULE).is_some_and(|schema| {
            schema
                .as_ref()
                .is_ok_and(|schema| schema.schema_digest != self.schema_digest)
        }) {
            return true;
        }
        let draft = state.drafts.get(&settings::key());
        let intents = draft.map(|draft| draft.named_map_intents());
        self.draft
            .as_ref()
            .is_some_and(|identity| intents.is_none_or(|intents| *identity != intents.identity))
            || self.revision
                != intents.map_or((0, 0), |intents| intents.revision(self.category, &self.row))
            || intents
                .and_then(|intents| intents.get(self.category))
                .is_some_and(|intent| intent.is_stale() || intent.kind() == Kind::Restore)
    }

    fn bind(&mut self, intents: Option<&Intents>) {
        self.draft = intents.map(|intents| intents.identity.clone());
        self.revision =
            intents.map_or((0, 0), |intents| intents.revision(self.category, &self.row));
    }

    pub fn check(
        &self,
        state: &SettingsState,
        scope: &Scope,
        ticket: Ticket,
    ) -> Result<(), Refusal> {
        if !self.matches(scope, ticket) {
            return Err(Refusal::Stale);
        }
        let (schema, pair) = reads(state)?;
        let (intents, record) = held(state, self.category)?;
        if self.schema_digest != schema.schema_digest
            || self.local != fingerprint(local(self.category, pair)?)
            || self
                .draft
                .as_ref()
                .is_some_and(|identity| intents.is_none_or(|intents| *identity != intents.identity))
        {
            return Err(Refusal::Stale);
        }
        check_row_record(record, schema, pair)?;
        if self.revision
            != intents.map_or((0, 0), |intents| intents.revision(self.category, &self.row))
        {
            return Err(Refusal::Stale);
        }
        Ok(())
    }
}

fn reads(state: &SettingsState) -> Result<(&Schema, &ShowPair), Refusal> {
    let key = settings::key();
    let schema = state
        .schemas
        .get(&key.module_id)
        .and_then(|schema| schema.as_ref().ok())
        .ok_or(Refusal::Unread)?;
    let pair = state.show_pairs.get(&key).ok_or(Refusal::Unread)?;
    Ok((schema, pair))
}

fn held(
    state: &SettingsState,
    category: Category,
) -> Result<(Option<&Intents>, Option<&Intent>), Refusal> {
    let Some(draft) = state.drafts.get(&settings::key()) else {
        return Ok((None, None));
    };
    let intents = draft.named_map_intents();
    let record = intents.get(category);
    if draft.change_at(category.path()).is_some() != record.is_some() {
        return Err(Refusal::UnrecordedEdit);
    }
    Ok((Some(intents), record))
}

fn check_row_record(
    record: Option<&Intent>,
    schema: &Schema,
    pair: &ShowPair,
) -> Result<(), Refusal> {
    if let Some(record) = record {
        record.check_base(schema, pair)?;
        if record.kind == Kind::Restore {
            return Err(Refusal::ConflictingRestore);
        }
    }
    Ok(())
}

/// Seed a row from the actual local map, or from the shown shared map only
/// when the User document proves there is no local map.
pub fn seed(state: &SettingsState, scope: &Scope) -> Result<Limits, Refusal> {
    let (category, id) = Category::row(scope).ok_or(Refusal::UnsupportedUnit)?;
    let (schema, pair) = reads(state)?;
    Ok(Base::read(category, schema, pair)?.seed(id))
}

pub(super) fn marked_row<'a>(
    state: &SettingsState,
    scope: &'a Scope,
) -> Option<(Category, &'a str)> {
    let (category, id) = Category::row(scope)?;
    let schema = state.schemas.get(settings::MODULE)?.as_ref().ok()?;
    category.marked(schema).then_some((category, id))
}

/// A field shows only its row; validation of the whole list happens when
/// opening or staging an editor, not on every draw.
pub(super) fn shown_seed(state: &SettingsState, category: Category, id: &str) -> Option<Limits> {
    let (_, pair) = reads(state).ok()?;
    let list = local(category, pair)
        .ok()?
        .or_else(|| pair.shown.value_at(category.path()));
    Some(
        list.and_then(|list| list.get(id))
            .map_or((None, None), settings::limits_of),
    )
}

pub fn open_row(state: &SettingsState, scope: &Scope, ticket: Ticket) -> Result<RowProof, Refusal> {
    let (category, id) = Category::row(scope).ok_or(Refusal::UnsupportedUnit)?;
    let (schema, pair) = reads(state)?;
    let base = Base::tentative(category, schema, pair)?;
    let (intents, record) = held(state, category)?;
    check_row_record(record, schema, pair)?;
    let mut proof = RowProof {
        ticket,
        category,
        row: id.into(),
        schema_digest: schema.schema_digest.clone(),
        local: fingerprint(base.local),
        draft: None,
        revision: (0, 0),
        opened: [settings::DAY, settings::MONTH]
            .map(|period| base.list.and_then(|map| map.get(id)?.get(period)).cloned()),
    };
    proof.bind(intents);
    Ok(proof)
}

/// Replace the recorded periods for one row. An empty record undoes the row
/// edit; a nonempty one stays explicit even if the amounts now happen to match.
pub fn stage_row(
    state: &mut SettingsState,
    scope: &Scope,
    ticket: Ticket,
    proof: &mut RowProof,
    changes: Changes,
) -> Result<bool, Refusal> {
    proof.check(state, scope, ticket)?;
    let (schema, pair) = reads(state)?;
    let base = Base::tentative(proof.category, schema, pair)?;
    let (_, record) = held(state, proof.category)?;
    if record.map_or_else(Changes::default, |record| record.row_changes(&proof.row)) == changes {
        return Ok(false);
    }
    let mut intent = record.cloned().unwrap_or_else(|| {
        let kind = if base.local.is_some() {
            Kind::LocalEdit
        } else {
            Kind::SharedCopy
        };
        Intent::new(proof.category, schema, &base, kind)
    });
    intent.blocked = None;
    intent.replay_base = fingerprint(base.list);
    intent.write_row(&proof.row, changes);
    let candidate = if intent.rows.is_empty() {
        None
    } else {
        let action = intent.action_on(schema, &base)?;
        Some(Candidate { intent, action })
    };
    state.stage_named_map(proof.category, Some(&proof.row), candidate)?;
    proof.bind(
        state
            .drafts
            .get(&settings::key())
            .map(|draft| draft.named_map_intents()),
    );
    Ok(true)
}

/// Undo the editor's last write without a readable user map. The old payload
/// cannot be held: the next accepted read will check the original local base
/// and replay the surviving rows, or mark them stale if the base changed.
pub(super) fn restore_unread_row(
    state: &mut SettingsState,
    scope: &Scope,
    ticket: Ticket,
    proof: &RowProof,
    snapshot: Changes,
) -> Result<bool, Refusal> {
    if !proof.matches(scope, ticket) || proof.invalidated(state) {
        return Err(Refusal::Stale);
    }
    let category = proof.category;
    let (_, record) = held(state, category)?;
    let Some(record) = record else {
        return Ok(false);
    };
    if record.row_changes(&proof.row) == snapshot {
        return Ok(false);
    }
    let schema = state
        .schemas
        .get(settings::MODULE)
        .and_then(|schema| schema.as_ref().ok())
        .ok_or(Refusal::Unread)?;
    if proof.draft.is_none()
        || !record.belongs(category, schema)
        || record.starting_local != proof.local
    {
        return Err(Refusal::Stale);
    }
    let mut record = record.clone();
    record.write_row(&proof.row, snapshot);
    record.blocked = Some(Refusal::Unread);
    let key = settings::key();
    let draft = state
        .drafts
        .get_mut(&key)
        .expect("the draft with the checked row");
    let keep = !record.rows().is_empty();
    draft.withhold_named_map(category, &proof.row, keep.then_some(record));
    if draft.is_empty() {
        state.drafts.remove(&key);
    }
    Ok(true)
}

/// Return an existing local map to sharing. Unlike clearing limits, this
/// removes the category itself, not a row or an empty list of limits.
pub fn stage_restore(state: &mut SettingsState, path: &str) -> Result<bool, Refusal> {
    let category = Category::at(path).ok_or(Refusal::UnsupportedUnit)?;
    let (schema, pair) = reads(state)?;
    let base = Base::tentative(category, schema, pair)?;
    if base.local.is_none() {
        return Err(Refusal::NoLocalMap);
    }
    let (_, record) = held(state, category)?;
    if record.is_some_and(|record| {
        record.kind == Kind::Restore && record.check_base(schema, pair).is_ok()
    }) {
        return Ok(false);
    }
    let mut intent = Intent::new(category, schema, &base, Kind::Restore);
    intent.update_restore_count(schema, pair);
    let candidate = Candidate {
        intent,
        action: EditAction::Remove,
    };
    state.stage_named_map(category, None, Some(candidate))?;
    Ok(true)
}
