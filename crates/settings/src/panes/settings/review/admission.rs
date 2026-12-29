//! Whether a plan Subconscious made is the plan for the edits the person
//! reviewed. The plan's digest names Subconscious's own canonical plan, not
//! the request it answered, so before a plan can be approved the app checks
//! three things against what it read when the review began: that the plan
//! writes the one settings file the draft's level owns, that every row it
//! shows is an effect those edits have, and that every edit that changes
//! something shows up. The same check runs when the plan arrives and again
//! whenever the card is drawn or pressed, against the settings as read now.
//! "Everywhere" is the scope of the person's own settings file
//! (`Level::User`), which every project reads unless a workspace or project
//! file of its own says otherwise.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{
    ChangedField, DraftKey, DraftPart, Edit, EditAction, JsonType, Level, PlanView, Schema, Show,
    ShowPair,
};

use super::super::editing::{Draft, covers, known_field, personal};
use super::super::levels::{Membership, PersonalProof, Reads, RegistryState, Status};
use super::super::words;
use super::effects::{self, Effects, Part};
use crate::panes::spending::media::{self, record::Record as MediaRecord};
use crate::panes::spending::named_maps::{Category, Intents, Refusal};

/// What the review began from: the pair of reads its plan is checked
/// against and which read that was, the rows the edits predict there
/// (worked out once, here), the registry membership at the time, the
/// module's projects as the settings watch listed them, and the module's
/// generation and schema digest as the watch announced them.
pub struct Evidence {
    pair: ShowPair,
    read: u64,
    effects: Option<Effects>,
    membership: Membership,
    watched: BTreeMap<String, Option<String>>,
    announced: Option<(Option<u64>, Option<String>)>,
    named: Option<Box<Intents>>,
    personal: Option<PersonalProof>,
}

impl Evidence {
    /// The evidence for reviewing `edits` in `key`'s draft; None unless its
    /// pair of reads is the current one.
    pub fn of(
        state: &SettingsState,
        reads: &Reads,
        key: &DraftKey,
        edits: &[Edit],
    ) -> Option<Self> {
        let pair = reads.pair(state, key)?.clone();
        let effects = state
            .schemas
            .get(&key.module_id)
            .and_then(|schema| schema.as_ref().ok())
            .and_then(|schema| effects::of(schema, &key.level, edits, &pair));
        Some(Self {
            read: reads.ready_id(key)?,
            effects,
            pair,
            membership: reads.membership().clone(),
            watched: watched(state, &key.module_id),
            announced: announced(state, &key.module_id)
                .map(|(generation, digest)| (generation, digest.map(str::to_owned))),
            named: state.drafts.get(key).and_then(|draft| {
                let intents = draft.named_map_intents();
                (!intents.is_empty()).then(|| Box::new(intents.clone()))
            }),
            personal: reads.personal_draft_proof(state, key),
        })
    }

    /// The pair of reads the review began from.
    pub(super) fn pair(&self) -> &ShowPair {
        &self.pair
    }

    pub(super) fn named(&self) -> Option<&Intents> {
        self.named.as_deref()
    }

    pub(super) fn personal_changed(
        &self,
        state: &SettingsState,
        reads: &Reads,
        key: &DraftKey,
    ) -> bool {
        self.personal
            .as_ref()
            .is_some_and(|proof| reads.personal_draft_proof(state, key).as_ref() != Some(proof))
    }

    pub(super) fn matches_named(&self, draft: &Draft) -> bool {
        let current = draft.named_map_intents();
        self.named().map_or_else(
            || current.is_empty(),
            |was| was.same_draft(current) && was == current,
        )
    }

    /// The same evidence for `edits` in place of the reviewed ones: the
    /// rows they predict are worked out again against the same read, and
    /// everything else the review froze stays as it was.
    pub(super) fn for_edits(&self, schema: &Schema, level: &Level, edits: &[Edit]) -> Self {
        Self {
            pair: self.pair.clone(),
            read: self.read,
            effects: effects::of(schema, level, edits, &self.pair),
            membership: self.membership.clone(),
            watched: self.watched.clone(),
            announced: self.announced.clone(),
            named: self.named.clone(),
            personal: self.personal.clone(),
        }
    }
}

/// Each project the settings watch lists a row of `module` for, with the
/// workspace it names.
fn watched(state: &SettingsState, module: &str) -> BTreeMap<String, Option<String>> {
    state
        .modules
        .as_ref()
        .and_then(|modules| modules.as_ref().ok())
        .into_iter()
        .flat_map(|modules| &modules.projects)
        .filter(|row| row.module_id == module)
        .filter_map(|row| Some((row.project_id.clone()?, row.workspace_id.clone())))
        .collect()
}

/// The workspace the settings watch names for `project`'s row of `module`,
/// if it lists one.
fn watched_row<'a>(
    state: &'a SettingsState,
    module: &str,
    project: &str,
) -> Option<Option<&'a str>> {
    state
        .modules
        .as_ref()?
        .as_ref()
        .ok()?
        .projects
        .iter()
        .find(|row| row.module_id == module && row.project_id.as_deref() == Some(project))
        .map(|row| row.workspace_id.as_deref())
}

/// The outcome of checking a plan against the edits it was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The plan is the one for these edits.
    Admitted,
    /// It is, and the module refused part of it: the card shows why.
    Refused,
    /// The settings are being read again; nothing shows until they arrive.
    Pending,
    /// The settings the edits were checked against changed.
    Changed,
    /// The plan changes something other than the edits.
    Mismatch,
    /// Some of what the plan does can't be checked against the edits.
    Unverified,
    /// Every edit asks the level to keep what it already holds.
    NothingChanges,
}

impl Verdict {
    /// Whether the card may show the plan, with Approve unless the module
    /// refused it.
    pub(super) fn shows(self) -> bool {
        matches!(self, Self::Admitted | Self::Refused)
    }

    /// What the page says once the plan is set aside; None while it shows
    /// or waits for a read.
    pub(super) fn notice(self) -> Option<&'static str> {
        match self {
            Self::Admitted | Self::Refused | Self::Pending => None,
            Self::Changed => Some(words::PLAN_BASE_CHANGED),
            Self::Mismatch => Some(words::PLAN_MISMATCH),
            Self::Unverified => Some(words::PLAN_UNVERIFIED),
            Self::NothingChanges => Some(words::NOTHING_WOULD_CHANGE),
        }
    }
}

/// What a review froze when it began.
pub struct Request<'a> {
    pub key: &'a DraftKey,
    pub generation: u64,
    pub edits: &'a [Edit],
    /// The media rule changes the person confirmed in Budgets' draft.
    pub media: Option<&'a MediaRecord>,
    pub evidence: &'a Evidence,
}

/// Whether the settings a review began from still stand, whatever plan it
/// gets: the level's read (at and around the edited paths, in both its
/// halves, value and source), the module's generation and schema as the
/// settings watch announces them, the registry membership in force, and
/// the registry and the watch agreeing about the projects the level
/// reaches. Err says why not, Pending while the level is being read again.
pub(super) fn fresh(
    request: &Request<'_>,
    state: &SettingsState,
    reads: &Reads,
) -> Result<(), Verdict> {
    let key = request.key;
    let frozen = request.evidence;
    if matches!(key.part, DraftPart::PersonalProject(_)) {
        let now = reads
            .personal_draft_proof(state, key)
            .ok_or(Verdict::Unverified)?;
        if frozen.personal.as_ref() != Some(&now) {
            return Err(Verdict::Changed);
        }
    }
    match reads.status(key) {
        Status::Ready => {}
        Status::Reading => return Err(Verdict::Pending),
        Status::Failed => return Err(Verdict::Unverified),
        Status::GenerationMismatch | Status::WorkspaceMismatch => return Err(Verdict::Changed),
    }
    if matches!(key.part, DraftPart::PersonalProject(_)) && reads.personal_read(key).is_none() {
        return Err(Verdict::Unverified);
    }
    let pair = reads.pair(state, key).ok_or(Verdict::Pending)?;
    let announced_now = announced(state, &key.module_id);
    let announced_then = frozen
        .announced
        .as_ref()
        .map(|(generation, digest)| (*generation, digest.as_deref()));
    // A first registry listing that lands after the review began is no
    // change: the review takes it as the membership in force.
    let listed_then = frozen.membership.registry_read;
    if announced_now != announced_then
        || (listed_then > 0 && reads.membership().registry_read != listed_then)
        || [&pair.shown, &pair.above]
            .iter()
            .any(|show| show.base_generation != request.generation)
    {
        return Err(Verdict::Changed);
    }
    // Only a read that landed since the review began can differ, even at
    // the same generation; the same read is the same settings.
    if reads.ready_id(key) != Some(frozen.read) {
        let schema = state
            .schemas
            .get(&key.module_id)
            .and_then(|schema| schema.as_ref().ok());
        let same = match (&frozen.effects, schema) {
            (Some(effects), Some(schema)) => {
                effects.same_facts(schema, request.edits, &frozen.pair, pair)
            }
            _ => frozen.pair == *pair,
        };
        if !same || (frozen.named.is_some() && pair.above != frozen.pair.above) {
            return Err(Verdict::Changed);
        }
    }
    if let Some(named) = frozen.named() {
        let schema = state
            .schemas
            .get(&key.module_id)
            .and_then(|schema| schema.as_ref().ok())
            .ok_or(Verdict::Changed)?;
        named_edits_fit(pair, schema, request.edits, Some(named))?;
    }
    // A period shared on its own must still read as one the page could
    // change as reviewed, whatever read has landed since.
    if key.part == DraftPart::SpendLimits
        && let Some(schema) = state
            .schemas
            .get(&key.module_id)
            .and_then(|schema| schema.as_ref().ok())
        && periods_fit(pair, schema, request.edits).is_err()
    {
        return Err(Verdict::Changed);
    }
    // The registry and the module's watch must not disagree about a
    // project the level reaches, neither as they stood when the review
    // began nor as they stand now: either way no plan of this review can
    // be checked.
    let listing = membership(frozen, reads);
    let then = frozen
        .watched
        .iter()
        .map(|(project, workspace)| (project.as_str(), workspace.as_deref()));
    let level = match &key.part {
        DraftPart::PersonalProject(id) => &Level::Project(id.clone()),
        _ => &key.level,
    };
    if contradicted(level, listing, then)
        || contradicted(level, listing, watch_rows(state, &key.module_id))
    {
        return Err(Verdict::Unverified);
    }
    Ok(())
}

/// The module's generation and schema digest as its own row of the
/// settings watch announces them.
pub fn announced<'a>(
    state: &'a SettingsState,
    module: &str,
) -> Option<(Option<u64>, Option<&'a str>)> {
    let row = state
        .modules
        .as_ref()?
        .as_ref()
        .ok()?
        .modules
        .iter()
        .find(|row| row.module_id == module)?;
    Some((row.approved_generation, row.schema_digest.as_deref()))
}

/// The one check every plan passes before it can be approved, the budget
/// limits' plans and those AI Model Routing's own page asks for included.
pub fn admit(
    request: &Request<'_>,
    plan: &PlanView,
    state: &SettingsState,
    reads: &Reads,
) -> Verdict {
    let key = request.key;
    // A plan that leaves out a part that doesn't run, or says nothing is
    // left to approve, is a capture of changed files rather than the plan
    // of these edits: it never makes exactly what was reviewed.
    if plan.nothing_to_approve || !plan.waiting_modules.is_empty() {
        return Verdict::Mismatch;
    }
    let Some(schema) = state
        .schemas
        .get(&key.module_id)
        .and_then(|schema| schema.as_ref().ok())
    else {
        return Verdict::Unverified;
    };
    if request.edits.iter().any(|edit| !belongs(key, schema, edit)) {
        return Verdict::Mismatch;
    }
    let frozen = request.evidence;
    if key.part == DraftPart::SpendLimits
        && let Err(verdict) = budget_edits_fit(
            &frozen.pair,
            schema,
            request.edits,
            request.media,
            frozen.named(),
        )
    {
        return verdict;
    }
    let refused = !plan.can_apply();
    // The read the edits are checked against must be the one at the base
    // generation the plan was asked for; without it nothing can be checked.
    if [&frozen.pair.shown, &frozen.pair.above]
        .iter()
        .any(|show| show.base_generation != request.generation)
    {
        return if refused {
            Verdict::Refused
        } else {
            Verdict::Unverified
        };
    }
    if let Err(verdict) = fresh(request, state, reads) {
        return verdict;
    }
    let Some(effects) = &frozen.effects else {
        return Verdict::Unverified;
    };
    let named = named_projects(plan);
    // A watch that names a project of the plan differently, or no longer
    // names it, voids the check.
    if named.iter().any(|project| {
        frozen.watched.get(*project).map(Option::as_deref)
            != watched_row(state, &key.module_id, project)
    }) {
        return Verdict::Changed;
    }
    let listing = membership(frozen, reads);
    if listing.is_none() && !named.is_empty() && !matches!(key.level, Level::Project(_)) {
        // The projects can't be checked until the registry has listed
        // them once.
        return if reads.registry_state() == RegistryState::Reading {
            Verdict::Pending
        } else {
            Verdict::Unverified
        };
    }
    let unlisted = BTreeMap::new();
    let check = Check {
        request,
        schema,
        state,
        reads,
        members: listing.unwrap_or(&unlisted),
        effects,
    };
    let mut worst = if writes_only_its_file(key, &plan.raw, refused) {
        Outcome::Match
    } else {
        Outcome::Mismatch
    };
    let found = check.rows(&plan.fields, &mut worst);
    worst = worst.max(check.affected(&plan.raw));
    match worst {
        Outcome::Mismatch => return Verdict::Mismatch,
        _ if refused => return Verdict::Refused,
        Outcome::Unverified => return Verdict::Unverified,
        Outcome::Match => {}
    }
    if plan.fields.is_empty() && effects.rows.is_empty() {
        return Verdict::NothingChanges;
    }
    if check.complete(&found) {
        Verdict::Admitted
    } else {
        Verdict::Unverified
    }
}

/// The registry membership the review checks projects against: the one
/// in force when it began, or, if no listing had succeeded by then, the
/// first one since. None while no listing has succeeded.
fn membership<'a>(
    frozen: &'a Evidence,
    reads: &'a Reads,
) -> Option<&'a BTreeMap<String, Option<String>>> {
    [&frozen.membership, reads.membership()]
        .into_iter()
        .find(|membership| membership.registry_read > 0)
        .map(|membership| &membership.projects)
}

/// Whether the registry's listing and the module's settings watch disagree
/// about a project the level reaches: they name it in different
/// workspaces, or the watch names a project a successful listing doesn't
/// have. Everywhere reaches every project, a workspace each project either
/// one places in it, and a project itself. Without a successful listing
/// there is nothing to disagree with, and a project the watch doesn't list
/// proves nothing: it lists only projects with settings of their own.
fn contradicted<'a>(
    level: &Level,
    listing: Option<&BTreeMap<String, Option<String>>>,
    watched: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
) -> bool {
    let Some(listing) = listing else {
        return false;
    };
    watched.into_iter().any(|(project, by_watch)| {
        let by_registry = listing.get(project).map(Option::as_deref);
        let clash = match by_registry {
            None => true,
            Some(by_registry) => {
                matches!((by_registry, by_watch), (Some(one), Some(other)) if one != other)
            }
        };
        clash
            && match level {
                Level::User => true,
                Level::Workspace(id) => {
                    by_registry == Some(Some(id.as_str())) || by_watch == Some(id.as_str())
                }
                Level::Project(id) => project == id,
            }
    })
}

pub(in crate::panes::settings) fn personal_contradicted(
    state: &SettingsState,
    module: &str,
    project: &str,
    listing: &BTreeMap<String, Option<String>>,
) -> bool {
    contradicted(
        &Level::Project(project.to_owned()),
        Some(listing),
        watch_rows(state, module),
    )
}

pub(in crate::panes::settings) fn personal_clashes(
    state: &SettingsState,
    listing: &BTreeMap<String, Option<String>>,
) -> BTreeSet<(String, String)> {
    state
        .modules
        .as_ref()
        .and_then(|modules| modules.as_ref().ok())
        .into_iter()
        .flat_map(|modules| &modules.projects)
        .filter_map(|row| {
            let id = row.project_id.as_ref()?;
            contradicted(
                &Level::Project(id.clone()),
                Some(listing),
                [(id.as_str(), row.workspace_id.as_deref())],
            )
            .then(|| (row.module_id.clone(), id.clone()))
        })
        .collect()
}

/// The module's project rows as the settings watch lists them now: each
/// project with the workspace the watch names. Nothing is copied.
fn watch_rows<'a>(
    state: &'a SettingsState,
    module: &'a str,
) -> impl Iterator<Item = (&'a str, Option<&'a str>)> {
    state
        .modules
        .as_ref()
        .and_then(|modules| modules.as_ref().ok())
        .into_iter()
        .flat_map(|modules| &modules.projects)
        .filter(move |row| row.module_id == module)
        .filter_map(|row| Some((row.project_id.as_deref()?, row.workspace_id.as_deref())))
}

/// An edit belongs to the draft when it is for the draft's module, writes
/// the draft's own level, and is an edit the draft's page may make.
pub fn belongs(key: &DraftKey, schema: &Schema, edit: &Edit) -> bool {
    let (workspace, project) = match &key.level {
        Level::User => (None, None),
        Level::Workspace(id) => (Some(id.as_str()), None),
        Level::Project(id) => (None, Some(id.as_str())),
    };
    edit.module_id == key.module_id
        && edit.layer == key.level.layer()
        && edit.workspace_id.as_deref() == workspace
        && edit.project_id.as_deref() == project
        && part_allows(key, schema, &edit.path, &edit.action)
}

/// Whether the page that holds `key`'s draft may make an edit. The budget
/// limits' draft (Budgets in Analytics) writes only in the Spending
/// Tracker's user settings, and there only a limit's whole object, one of
/// the two rules with a choice the page offers, the whole list of media
/// rules, or one of the three named maps the schema marks as shared lists.
/// A local edit replaces such a list whole. It never sets a time zone for
/// this computer alone, and only takes one out. The Spending
/// Tracker's own page and Settings search never write under
/// `/spend_limits`, which Budgets alone edits.
pub(in crate::panes::settings) fn part_allows(
    key: &DraftKey,
    schema: &Schema,
    path: &str,
    action: &EditAction,
) -> bool {
    use crate::panes::spending::draft::{AT_LIMIT_CHOICES, WHEN_UNREACHABLE_CHOICES};
    use crate::panes::spending::{day_start, settings as limits};
    if !personal::owns_path(key, schema, path) {
        return false;
    }
    match &key.part {
        DraftPart::Module => key.module_id != limits::MODULE || !covers(limits::ROOT, path),
        DraftPart::PersonalProject(_) => true,
        DraftPart::SpendLimits => {
            let choices = match path {
                limits::AT_LIMIT => Some(AT_LIMIT_CHOICES),
                limits::WHEN_UNREACHABLE => Some(WHEN_UNREACHABLE_CHOICES),
                _ => None,
            };
            let allowed = match (choices, action) {
                (Some(choices), EditAction::Set(Value::String(word))) => {
                    choices.contains(&word.as_str())
                }
                (Some(_), _) => false,
                (None, EditAction::Set(Value::Array(_))) => path == media::PATH,
                (None, EditAction::Remove) if path == limits::TIME_ZONE => {
                    day_start::shareable(schema)
                }
                // One period of a row whose periods are shared one by one is
                // written on its own: an amount, or taken out.
                (None, EditAction::Set(Value::Number(_)) | EditAction::Remove)
                    if shared_period(schema, path) =>
                {
                    true
                }
                (None, EditAction::Set(Value::Object(_)) | EditAction::Remove) => {
                    limits::scope_of(path).is_some_and(|scope| limits::object(&scope) == path)
                        || is_named_map(schema, path)
                }
                (None, EditAction::Set(_)) => false,
            };
            key.module_id == limits::MODULE && key.level == Level::User && allowed
        }
    }
}

pub(super) fn is_named_map(schema: &Schema, path: &str) -> bool {
    Category::at(path).is_some_and(|category| category.marked(schema))
}

/// Whether `path` is one period of a row the schema shares period by
/// period ([`draft::shared_periods`]).
///
/// [`draft::shared_periods`]: crate::panes::spending::draft::shared_periods
fn shared_period(schema: &Schema, path: &str) -> bool {
    use crate::panes::spending::draft;
    draft::period_of(path)
        .is_some_and(|(scope, _)| draft::shared_periods(schema, &scope) == Ok(true))
}

/// Whether every edit to a period of a row shared period by period is one
/// the page makes against `pair` ([`draft::period_action_fits`]), and the
/// only edit at that period, its row's object or anything enclosing them.
/// A read of such a period that isn't consistent can't be checked.
///
/// [`draft::period_action_fits`]: crate::panes::spending::draft::period_action_fits
fn periods_fit(pair: &ShowPair, schema: &Schema, edits: &[Edit]) -> Result<(), Verdict> {
    use crate::panes::spending::draft;
    for edit in edits
        .iter()
        .filter(|edit| shared_period(schema, &edit.path))
    {
        let (scope, span) = draft::period_of(&edit.path).expect("a shared period");
        if edits
            .iter()
            .filter(|other| covers(&other.path, &edit.path) || covers(&edit.path, &other.path))
            .count()
            != 1
        {
            return Err(Verdict::Mismatch);
        }
        match draft::period_action_fits(pair, schema, &scope, span, &edit.action) {
            Ok(true) => {}
            Ok(false) => return Err(Verdict::Mismatch),
            Err(_) => return Err(Verdict::Unverified),
        }
    }
    Ok(())
}

/// Whether one of Budgets' edits is one its page would make against the
/// accepted settings `pair` and the module's declared `schema`. A rule
/// must be set to one of its two choices, and only where the schema takes
/// both. A limit's object may change only its two periods from what this
/// computer's user settings hold there, each to an exact amount: every
/// other member stays exactly as it is, a period the user settings don't
/// hold stays absent unless it is the one changed, and a period they only
/// inherit is never taken out. The object is rebuilt as the page builds it
/// ([`draft::row_action`]) and must be the edit exactly, so an object that
/// adds, changes or drops any other member, or a removal that would drop
/// one, is refused.
pub(super) fn budget_edit_fits(pair: &ShowPair, schema: &Schema, edit: &Edit) -> bool {
    use crate::panes::spending::draft::{
        self, AT_LIMIT_CHOICES, Changes, WHEN_UNREACHABLE_CHOICES,
    };
    use crate::panes::spending::{day_start, money, settings as limits};
    let path = edit.path.as_str();
    let choices = match path {
        limits::AT_LIMIT => Some(AT_LIMIT_CHOICES),
        limits::WHEN_UNREACHABLE => Some(WHEN_UNREACHABLE_CHOICES),
        _ => None,
    };
    if let Some(choices) = choices {
        return matches!(
            &edit.action,
            EditAction::Set(Value::String(word)) if choices.contains(&word.as_str())
        ) && draft::supported(schema, path, choices);
    }
    if path == limits::TIME_ZONE {
        return edit.action == EditAction::Remove && day_start::leaves_shared(pair, schema);
    }
    let Some(scope) = limits::scope_of(path).filter(|scope| limits::object(scope) == path) else {
        return false;
    };
    let saved = draft::saved_user(pair, path);
    let wanted = match &edit.action {
        EditAction::Set(Value::Object(members)) => Some(members),
        EditAction::Set(_) => return false,
        EditAction::Remove => None,
    };
    let mut changes = Changes::default();
    for (name, change) in [
        (limits::DAY, &mut changes.day),
        (limits::MONTH, &mut changes.month),
    ] {
        let before = saved.as_ref().and_then(|value| value.get(name));
        let after = wanted.and_then(|members| members.get(name));
        if before == after {
            continue;
        }
        let cents = match after {
            None => None,
            Some(value) => match money::cents_of_usd(value) {
                Some(cents) => Some(cents),
                None => return false,
            },
        };
        *change = Some(cents);
    }
    draft::row_action(pair, &scope, changes) == Ok(Some(edit.action.clone()))
}

/// Whether all of Budgets' `edits` are ones its page would make against
/// the accepted settings `pair` and the declared `schema`: each limit's
/// object and rule as [`budget_edit_fits`] checks it, and the list of media
/// rules exactly the saved list with the changes in `media`, the record
/// Done kept of what the person confirmed. The list is never checked by
/// comparing it with the saved one.
pub(super) fn budget_edits_fit(
    pair: &ShowPair,
    schema: &Schema,
    edits: &[Edit],
    media: Option<&MediaRecord>,
    named: Option<&Intents>,
) -> Result<(), Verdict> {
    use crate::panes::spending::settings as limits;
    named_edits_fit(pair, schema, edits, named)?;
    periods_fit(pair, schema, edits)?;
    for edit in edits {
        if effects::in_marked_map(schema, &edit.path) || shared_period(schema, &edit.path) {
            continue;
        }
        // A setting that may be shared by all computers can still have a
        // value of this computer's own, which then counts here in place of
        // the shared one. Only the settings that Budgets writes whole are
        // taken so. An object around shared members, or a part of a shared
        // value, isn't one of them: the plan couldn't be checked for it.
        let whole = [
            limits::AT_LIMIT,
            limits::WHEN_UNREACHABLE,
            limits::TIME_ZONE,
            media::PATH,
        ]
        .contains(&edit.path.as_str());
        let around_shared = known_field(schema, &edit.path).is_some_and(has_shared_member);
        let inside_shared = edit
            .path
            .match_indices('/')
            .skip(1)
            .any(|(cut, _)| known_field(schema, &edit.path[..cut]).is_some_and(marked));
        if around_shared && !whole || inside_shared {
            return Err(Verdict::Unverified);
        }
        if edit.path != media::PATH && !budget_edit_fits(pair, schema, edit) {
            return Err(Verdict::Mismatch);
        }
    }
    if !media::record::draft_fits(pair, schema, edits, media) {
        return Err(Verdict::Mismatch);
    }
    Ok(())
}

fn marked(field: &crate::wire::settings::Field) -> bool {
    field.annotations.get("x-ck-fleet") == Some(&Value::Bool(true))
}

fn has_shared_member(field: &crate::wire::settings::Field) -> bool {
    marked(field) || field.children.iter().any(has_shared_member)
}

fn named_edits_fit(
    pair: &ShowPair,
    schema: &Schema,
    edits: &[Edit],
    named: Option<&Intents>,
) -> Result<(), Verdict> {
    for category in Category::ALL {
        let intent = named.and_then(|named| named.get(category));
        if !category.marked(schema) {
            if intent.is_some() {
                return Err(Verdict::Mismatch);
            }
            continue;
        }
        let path = category.path();
        let mut related = edits
            .iter()
            .filter(|edit| covers(path, &edit.path) || covers(&edit.path, path));
        let (edit, intent) = match (related.next(), intent) {
            (None, None) => continue,
            (Some(edit), Some(intent)) if edit.path == path && related.next().is_none() => {
                (edit, intent)
            }
            _ => return Err(Verdict::Mismatch),
        };
        if !intent.belongs(category, schema) {
            return Err(Verdict::Changed);
        }
        category
            .shared_preview(schema, pair)
            .map_err(named_refusal)?;
        if !intent
            .matches_action(schema, pair, &edit.action)
            .map_err(named_refusal)?
        {
            return Err(Verdict::Mismatch);
        }
    }
    Ok(())
}

fn named_refusal(why: Refusal) -> Verdict {
    match why {
        Refusal::ChangedRead | Refusal::Stale => Verdict::Changed,
        Refusal::UnrecordedEdit | Refusal::UnsupportedUnit | Refusal::Unmarked => Verdict::Mismatch,
        _ => Verdict::Unverified,
    }
}

/// The projects a plan names: those its rows are for and those it says it
/// affects.
fn named_projects(plan: &PlanView) -> BTreeSet<&str> {
    plan.fields
        .iter()
        .filter_map(|row| row.project_id.as_deref())
        .chain(
            affected(&plan.raw)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        )
        .collect()
}

fn affected(raw: &Value) -> Option<&Vec<Value>> {
    raw.pointer("/plan/changeset/affected_projects")?.as_array()
}

/// A scoped edit still includes an explicit, empty list of user files.
/// An absent or unreadable list is not proof that no user file changes.
fn user_writes(raw: &Value) -> Option<&[Value]> {
    raw.pointer("/plan/changeset/apply_plan/edit_plan/write_back")?
        .as_array()
        .map(Vec::as_slice)
}

/// Whether the plan writes exactly the settings file of the draft's level,
/// as Subconscious's published members of `changeset.apply_plan` name it:
/// for Everywhere, one `edit_plan.write_back` entry for the module, with
/// each member published for it, and no workspace or project file; for a
/// workspace or a project, one `project_file_approvals` entry that writes
/// that layer's file of the module and no Everywhere file. A file's path is
/// never read for an id. An early refusal can omit the entire edit plan.
fn writes_only_its_file(key: &DraftKey, raw: &Value, refused: bool) -> bool {
    let apply_plan = raw.pointer("/plan/changeset/apply_plan");
    let user_files = match user_writes(raw) {
        Some(files) => files,
        None if refused && apply_plan.and_then(|p| p.get("edit_plan")).is_none() => &[],
        None => return false,
    };
    let scoped_files = match apply_plan.and_then(|p| p.get("project_file_approvals")) {
        None | Some(Value::Null) => &[][..],
        Some(Value::Array(files)) => files.as_slice(),
        Some(_) => return false,
    };
    let (files, others) = match &key.level {
        Level::User => (user_files, scoped_files),
        Level::Workspace(_) | Level::Project(_) => (scoped_files, user_files),
    };
    let wanted = if refused { 0..=1 } else { 1..=1 };
    others.is_empty()
        && wanted.contains(&files.len())
        && files.iter().all(|file| match &key.level {
            Level::User => user_file(&key.module_id, file),
            level => scoped_target(&key.module_id, level, file),
        })
}

/// A `write_back` entry for the module's own user file, with every member
/// Subconscious publishes for one: the module, the file's path, the state
/// the file must still be in, and the digest of what the apply writes.
fn user_file(module: &str, file: &Value) -> bool {
    let text = |name: &str| file.get(name).and_then(Value::as_str);
    text("module_id") == Some(module)
        && text("path").is_some()
        && text("candidate_digest").is_some()
        && file
            .get("expected")
            .is_some_and(|expected| !expected.is_null())
}

/// A workspace or project file entry writes (never adopts) the module's
/// file of exactly that layer and that workspace or project.
fn scoped_target(module: &str, level: &Level, file: &Value) -> bool {
    let text = |pointer: &str| file.pointer(pointer).and_then(Value::as_str);
    let absent = |pointer: &str| file.pointer(pointer).is_none_or(Value::is_null);
    text("/operation") == Some("write")
        && text("/target/module") == Some(module)
        && text("/target/layer") == Some(level.layer())
        && match level {
            Level::Workspace(id) => {
                text("/target/workspace_id") == Some(id) && absent("/target/project_id")
            }
            Level::Project(id) => {
                text("/target/project_id") == Some(id) && absent("/target/workspace_id")
            }
            Level::User => false,
        }
}

/// Only give back plans recognisable as edits. A file capture has no
/// edit plan and adopts scoped files instead of writing them.
pub(super) fn not_an_edit(plan: &PlanView) -> bool {
    if user_writes(&plan.raw).is_none() {
        return true;
    }
    match plan
        .raw
        .pointer("/plan/changeset/apply_plan/project_file_approvals")
    {
        None | Some(Value::Null) => false,
        Some(Value::Array(files)) => files
            .iter()
            .any(|file| file.get("operation").and_then(Value::as_str) != Some("write")),
        Some(_) => true,
    }
}

/// How well a part of the plan matches, worst last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Outcome {
    Match,
    Unverified,
    Mismatch,
}

/// Whose view a row is of, as the draft's level sees it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    /// The view the shown read is of: everywhere's own for an Everywhere
    /// edit, the project's own for a project edit.
    Shown,
    /// A project that reads the edited file without being the read: one in
    /// the edited workspace, or any registered project for an Everywhere
    /// edit. A closer setting of its own can hide an effect there.
    Reader,
    /// A project outside what the edit can be checked for.
    Outside,
    /// A view the edited level can't change.
    Wrong,
}

#[derive(PartialEq, Eq)]
enum EmptyMapSide {
    Old,
    New,
}

struct Check<'a> {
    request: &'a Request<'a>,
    schema: &'a Schema,
    state: &'a SettingsState,
    reads: &'a Reads,
    members: &'a BTreeMap<String, Option<String>>,
    effects: &'a Effects,
}

impl Check<'_> {
    fn view(&self, project: Option<&str>) -> View {
        match (&self.request.key.level, project) {
            (Level::User, None) => View::Shown,
            (Level::User, Some(project)) if self.members.contains_key(project) => View::Reader,
            (Level::Workspace(workspace), Some(project))
                if self.members.get(project).and_then(Option::as_deref)
                    == Some(workspace.as_str()) =>
            {
                View::Reader
            }
            (Level::Project(id), Some(project)) if project == id => View::Shown,
            (Level::Workspace(_) | Level::Project(_), None) => View::Wrong,
            (_, Some(_)) => View::Outside,
        }
    }

    /// `project`'s own read of the module, where the app holds a current
    /// one at the plan's generation. Nothing is read for this.
    fn project_read(&self, project: &str) -> Option<&ShowPair> {
        let key = DraftKey::new(
            self.request.key.module_id.clone(),
            Level::Project(project.to_owned()),
        );
        let pair = self.reads.pair(self.state, &key)?;
        (pair.shown.base_generation == self.request.generation).then_some(pair)
    }

    /// Check each row, and return the paths matched in the shown view and
    /// the paths matched in any view the edit reaches.
    fn rows<'r>(&self, rows: &'r [ChangedField], worst: &mut Outcome) -> Found<'r> {
        let mut seen = BTreeSet::new();
        let mut found = Found {
            shown: BTreeSet::new(),
            anywhere: BTreeSet::new(),
        };
        for row in rows {
            let outcome = if row.module_id != self.request.key.module_id
                || !seen.insert((row.project_id.as_deref(), row.path.as_str()))
            {
                Outcome::Mismatch
            } else {
                self.row(row)
            };
            if outcome == Outcome::Match {
                if self.view(row.project_id.as_deref()) == View::Shown {
                    found.shown.insert(row.path.as_str());
                }
                found.anywhere.insert(row.path.as_str());
            }
            *worst = (*worst).max(outcome);
        }
        found
    }

    fn row(&self, row: &ChangedField) -> Outcome {
        let project = row.project_id.as_deref();
        let view = self.view(project);
        match view {
            View::Wrong => return Outcome::Mismatch,
            View::Outside => return Outcome::Unverified,
            View::Shown | View::Reader => {}
        }
        let Some(want) = self.effects.rows.get(&row.path) else {
            // A project's own closer settings can give an enclosing object
            // a row the shown read doesn't predict; anything else is a row
            // the edits don't make.
            return if view == View::Reader && self.effects.encloses_edit(&row.path) {
                Outcome::Unverified
            } else {
                Outcome::Mismatch
            };
        };
        let nullable = nullable(self.schema, &row.path);
        let container = want.part == Part::Container;
        let shared_map = effects::in_marked_map(self.schema, &row.path);
        // An empty map or row is itself a leaf, even when its other side
        // has members and the plan needs a container row to show the change.
        let leaf_source = |side: Option<&Value>| {
            !container
                || (shared_map
                    && side
                        .and_then(Value::as_object)
                        .is_some_and(|v| v.is_empty()))
        };
        let empty_map = self.empty_map_source(view, row, want);
        let mut outcome = side(
            &row.old,
            row.old_source.as_deref(),
            want.old.as_ref(),
            if empty_map == Some(EmptyMapSide::Old) {
                Some("default")
            } else {
                want.old_source.as_deref()
            },
            leaf_source(want.old.as_ref()),
            nullable,
        )
        .max(side(
            &row.new,
            row.new_source.as_deref(),
            want.new.as_ref(),
            if empty_map == Some(EmptyMapSide::New) {
                Some("default")
            } else {
                want.new_source.as_deref()
            },
            leaf_source(want.new.as_ref()),
            nullable,
        ));
        // Container sources must name only layers the view has.
        if container
            && !(in_view(project, row.old_source.as_deref(), shared_map)
                && in_view(project, row.new_source.as_deref(), shared_map))
        {
            outcome = Outcome::Mismatch;
        }
        if view == View::Reader {
            // A project whose own read the app holds shows what that
            // project had; a row saying otherwise contradicts it.
            if let Some(own) = project.and_then(|id| self.project_read(id))
                && side(
                    &row.old,
                    row.old_source.as_deref(),
                    own.shown.value_at(&row.path),
                    own.shown.source_of(&row.path),
                    leaf_source(own.shown.value_at(&row.path)),
                    nullable,
                ) == Outcome::Mismatch
            {
                return Outcome::Mismatch;
            }
            // Without one, a project's closer settings can give its
            // objects other members than the shown read predicts.
            if outcome == Outcome::Mismatch && container {
                return Outcome::Unverified;
            }
        }
        outcome
    }

    /// The service labels an empty local list `default` in the plan's map
    /// row, even though its settings read labels that same list `user`.
    /// Only the empty side of an exact whole-list edit has that convention.
    fn empty_map_source(
        &self,
        view: View,
        row: &ChangedField,
        want: &effects::Row,
    ) -> Option<EmptyMapSide> {
        if view != View::Shown
            || self.request.key.part != DraftPart::SpendLimits
            || !is_named_map(self.schema, &row.path)
            || want.part != Part::Container
        {
            return None;
        }
        // Admission already checked the intent, values and uniform leaf
        // sources in the matched read. The populated side must name its
        // actual layer, not merely a layer the view can have.
        let edit = self
            .request
            .edits
            .iter()
            .find(|edit| edit.path == row.path)?;
        let pair = self.request.evidence.pair();
        let empty = |expected: &Option<Value>,
                     got: &Option<Value>,
                     source: Option<&str>,
                     reported: Option<&str>| {
            source == Some("user")
                && reported == Some("default")
                && expected
                    .as_ref()
                    .and_then(Value::as_object)
                    .is_some_and(|map| map.is_empty())
                && expected == got
        };
        let populated =
            |expected: &Option<Value>, got: &Option<Value>, show: &Show, source: Option<&str>| {
                expected
                    .as_ref()
                    .and_then(Value::as_object)
                    .is_some_and(|map| !map.is_empty())
                    && expected == got
                    && source.is_some()
                    && source == effects::first_leaf_source(show, &row.path)
            };
        match &edit.action {
            EditAction::Set(Value::Object(map))
                if map.is_empty()
                    && empty(
                        &want.new,
                        &row.new,
                        want.new_source.as_deref(),
                        row.new_source.as_deref(),
                    )
                    && populated(&want.old, &row.old, &pair.shown, row.old_source.as_deref()) =>
            {
                Some(EmptyMapSide::New)
            }
            EditAction::Remove
                if empty(
                    &want.old,
                    &row.old,
                    want.old_source.as_deref(),
                    row.old_source.as_deref(),
                ) && populated(&want.new, &row.new, &pair.above, row.new_source.as_deref()) =>
            {
                Some(EmptyMapSide::Old)
            }
            _ => None,
        }
    }

    /// Every project the plan says it affects must be one the edit can be
    /// checked for, and named once.
    fn affected(&self, raw: &Value) -> Outcome {
        let Some(projects) = raw.pointer("/plan/changeset/affected_projects") else {
            return Outcome::Match;
        };
        let Some(projects) = projects.as_array() else {
            return if projects.is_null() {
                Outcome::Match
            } else {
                Outcome::Unverified
            };
        };
        let mut named = BTreeSet::new();
        projects
            .iter()
            .map(|project| match project.as_str() {
                Some(id) if !named.insert(id) => Outcome::Mismatch,
                Some(id) => match self.view(Some(id)) {
                    View::Shown | View::Reader => Outcome::Match,
                    _ => Outcome::Unverified,
                },
                None => Outcome::Unverified,
            })
            .max()
            .unwrap_or(Outcome::Match)
    }

    /// Whether the rows prove every edit. The shown view of an Everywhere
    /// or project edit has no closer level that could hide an effect, so
    /// each predicted row must be there. A workspace's readers may each hide
    /// an effect behind their own setting, so every leaf the edits
    /// themselves change needs some reader showing it; which reader doesn't
    /// matter, and a default a new entry takes, or an object's own row,
    /// never stands in for one.
    fn complete(&self, found: &Found<'_>) -> bool {
        let rows = &self.effects.rows;
        match &self.request.key.level {
            Level::User | Level::Project(_) => {
                rows.keys().all(|path| found.shown.contains(path.as_str()))
            }
            Level::Workspace(_) => rows
                .iter()
                .filter(|(_, row)| row.part == Part::Edited)
                .all(|(path, _)| found.anywhere.contains(path.as_str())),
        }
    }
}

/// Whether `path` can hold null: an untyped setting can, as can one whose
/// declared types include null. A null there can't tell an absent side
/// from a null value.
fn nullable(schema: &Schema, path: &str) -> bool {
    known_field(schema, path).is_some_and(|field| {
        field
            .declared_types
            .as_ref()
            .is_none_or(|types| types.contains(&JsonType::Null))
    })
}

/// Whether `source` is a level `project`'s view can have: the global view
/// has only the defaults and the person's own settings.
fn in_view(project: Option<&str>, source: Option<&str>, shared_map: bool) -> bool {
    match (project, source) {
        (_, None) | (None, Some("default" | "user")) => true,
        (_, Some("fleet")) => shared_map,
        (None, Some(_)) => false,
        (Some(_), Some(layer)) => matches!(layer, "default" | "user" | "workspace" | "project"),
    }
}

/// The paths of the rows that matched.
struct Found<'r> {
    /// In the shown read's own view.
    shown: BTreeSet<&'r str>,
    /// In any view the edit reaches.
    anywhere: BTreeSet<&'r str>,
}

/// One side of a row against its prediction. A null value is an absent
/// side only where the read had nothing and the row names the default or
/// no source; a null where the read had a value is a mismatch. A kind other
/// than a value, or a null in a setting that can hold null, can't be
/// checked.
fn side(
    value: &Option<Value>,
    source: Option<&str>,
    want: Option<&Value>,
    want_source: Option<&str>,
    sources: bool,
    nullable: bool,
) -> Outcome {
    let Some(value) = value else {
        return Outcome::Unverified;
    };
    if value.is_null() {
        return if nullable || want.is_some_and(Value::is_null) {
            Outcome::Unverified
        } else if want.is_none() && matches!(source, None | Some("default")) {
            Outcome::Match
        } else {
            Outcome::Mismatch
        };
    }
    match want {
        Some(want) if want == value => {
            if !sources {
                Outcome::Match
            } else if want_source.is_none() {
                Outcome::Unverified
            } else if source == want_source {
                Outcome::Match
            } else {
                Outcome::Mismatch
            }
        }
        _ => Outcome::Mismatch,
    }
}
