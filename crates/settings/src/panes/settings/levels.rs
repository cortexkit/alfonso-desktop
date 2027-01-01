//! Workspace anchors and the two reads a level needs before it can plan.

use std::collections::{BTreeMap, BTreeSet};

use crate::panes::settings::state::SettingsState;
use crate::wire::projects::Project;
use crate::wire::settings::{DraftKey, Level, Show, ShowPair};

use super::words;

/// A workspace reads through the opening project if it belongs there, or the
/// first project the registry lists there with an id. It never writes to that project.
pub fn workspace_anchor<'a>(
    workspace: &str,
    opened_from: Option<&str>,
    projects: &'a [Project],
) -> Option<&'a str> {
    if workspace.is_empty() {
        return None;
    }
    let mut anchors = projects
        .iter()
        .filter(|project| project.workspace_id.as_deref() == Some(workspace))
        .filter_map(Project::id);
    let first = anchors.next()?;
    if opened_from == Some(first) {
        return Some(first);
    }
    anchors.find(|id| Some(*id) == opened_from).or(Some(first))
}

/// The request parameters for one half of a level's read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShowTarget {
    pub project_id: Option<String>,
    pub through: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    Shown,
    Above,
}

/// Identifies both requests. Only answers to the latest read for a draft key
/// can affect that key; switching pages cannot redirect a late answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    key: DraftKey,
    id: u64,
    registry_read: u64,
    shown: ShowTarget,
    above: ShowTarget,
}

impl Read {
    pub fn key(&self) -> &DraftKey {
        &self.key
    }

    pub fn target(&self, half: Half) -> &ShowTarget {
        match half {
            Half::Shown => &self.shown,
            Half::Above => &self.above,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Reading,
    Failed,
    WorkspaceMismatch,
    GenerationMismatch,
    Ready,
}

impl Status {
    /// Once the read is over without a pair, offer Read again even if
    /// the page still has values from one half or from an earlier read.
    pub fn retry_reason(self) -> Option<&'static str> {
        match self {
            Self::Failed => Some(crate::wire::settings::lifecycle::UNREADABLE),
            Self::WorkspaceMismatch => Some(words::WORKSPACE_FAILED),
            Self::GenerationMismatch => Some(words::SAVED_CHANGED),
            Self::Reading | Self::Ready => None,
        }
    }
}

struct PageRead {
    read: Read,
    /// The retry notice and value sources to draw until the new pair settles.
    previous_failure: Option<(Status, bool)>,
    shown_received: bool,
    above: Option<Show>,
    latest_shown: Option<Show>,
    above_generation: Option<u64>,
    failed: bool,
    workspace_mismatch: bool,
    /// Each half that answered with settings older than those already
    /// held: the answer is never used, but no other answer to that half of
    /// this read will come.
    shown_outdated: bool,
    above_outdated: bool,
}

impl PageRead {
    fn status(&self) -> Status {
        if self.workspace_mismatch {
            Status::WorkspaceMismatch
        } else if self.failed {
            Status::Failed
        } else if self.outdated() {
            // Its halves can't make a pair at one generation, as when they
            // answer at different ones.
            Status::GenerationMismatch
        } else if self.shown_received
            && let (Some(shown), Some(above)) = (&self.latest_shown, &self.above)
        {
            if shown.base_generation == above.base_generation {
                Status::Ready
            } else {
                Status::GenerationMismatch
            }
        } else {
            Status::Reading
        }
    }

    fn displayed(&self) -> (Status, bool) {
        let status = self.status();
        if status == Status::Reading {
            self.previous_failure
                .unwrap_or((status, self.shown_received))
        } else {
            (status, self.shown_received)
        }
    }

    /// Whether both halves have answered and one of them only with older
    /// settings, so this read is over without a pair to use: the page can
    /// be read again rather than waiting for an answer that won't come.
    fn outdated(&self) -> bool {
        (self.shown_outdated || self.above_outdated)
            && (self.shown_received || self.shown_outdated)
            && (self.above.is_some() || self.above_outdated)
    }
}

/// Read availability is separate from cached values: a failed or outstanding
/// upper read keeps the last values on screen but cannot authorize a preview or plan.
#[derive(Default)]
pub struct Reads {
    last_id: u64,
    pages: BTreeMap<DraftKey, PageRead>,
    rejected_registry: BTreeMap<String, u64>,
    membership: Membership,
    registry: RegistryState,
    personal: personal::Live,
}

mod personal;
pub(super) use personal::PageFacts;
pub(super) use personal::PersonalBinding;
pub use personal::PersonalProof;

/// Each project the registry lists, with the workspace it names for it, and
/// the registry reply (`registry_read`) that first listed exactly these; 0
/// until a listing has succeeded. A review checks the projects a plan names
/// against this, and a later listing that differs voids that check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Membership {
    pub(super) registry_read: u64,
    pub(super) projects: BTreeMap<String, Option<String>>,
}

/// Where the project registry's first successful listing stands. Once one
/// has succeeded it stays the one in force, whatever later reads do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RegistryState {
    /// Not asked for yet.
    #[default]
    Unread,
    /// Asked for and not answered.
    Reading,
    /// The last ask failed.
    Failed,
    /// A listing has succeeded.
    Listed,
}

impl Reads {
    /// Take a successful registry listing. The first one always counts;
    /// after it, only a newer reply that lists different projects or
    /// workspaces replaces the membership, so reading the same registry
    /// again leaves a review's check standing.
    pub fn listed(&mut self, projects: &[Project], registry_read: u64) {
        if registry_read <= self.membership.registry_read {
            return;
        }
        self.registry = RegistryState::Listed;
        let listed: BTreeMap<_, _> = projects
            .iter()
            .filter_map(|project| Some((project.id()?.to_owned(), project.workspace_id.clone())))
            .collect();
        if self.membership.registry_read == 0 || listed != self.membership.projects {
            self.membership = Membership {
                registry_read,
                projects: listed,
            };
        }
    }

    /// The registry was asked for. Until the first listing succeeds, a
    /// plan that names projects waits for it.
    pub fn registry_asked(&mut self) {
        if self.registry != RegistryState::Listed {
            self.registry = RegistryState::Reading;
        }
    }

    /// Asking for the registry failed. Before any listing has succeeded, a
    /// plan that names projects can't be checked.
    pub fn registry_failed(&mut self) {
        if self.registry != RegistryState::Listed {
            self.registry = RegistryState::Failed;
        }
    }

    pub fn registry_state(&self) -> RegistryState {
        self.registry
    }

    /// The registry membership as last listed.
    pub(super) fn membership(&self) -> &Membership {
        &self.membership
    }

    /// Whether `read` is its level's latest read.
    pub fn latest(&self, read: &Read) -> bool {
        self.pages
            .get(&read.key)
            .is_some_and(|page| page.read == *read)
    }

    /// Begin both halves of a read. `registry_read` identifies the last successful
    /// listing, advancing only on a new registry reply, not on a page switch.
    pub fn begin(
        &mut self,
        key: DraftKey,
        opened_from: Option<&str>,
        projects: &[Project],
        registry_read: u64,
    ) -> Option<Read> {
        self.listed(projects, registry_read);
        let (project_id, through, above) = match &key.level {
            // Removing a local edit can reveal a shared value. The daemon
            // returns defaults here for settings that have no shared value.
            Level::User => (None, None, "fleet"),
            Level::Workspace(workspace) => {
                if self
                    .rejected_registry
                    .get(workspace)
                    .is_some_and(|rejected| registry_read <= *rejected)
                {
                    return None;
                }
                let anchor = workspace_anchor(workspace, opened_from, projects)?;
                (Some(anchor.to_owned()), Some("workspace"), "user")
            }
            Level::Project(project) if !project.is_empty() => {
                (Some(project.clone()), None, "workspace")
            }
            Level::Project(_) => return None,
        };
        self.last_id += 1;
        let read = Read {
            key: key.clone(),
            id: self.last_id,
            registry_read,
            shown: ShowTarget {
                project_id: project_id.clone(),
                through,
            },
            above: ShowTarget {
                project_id,
                through: Some(above),
            },
        };
        let old = self.pages.remove(&key);
        let previous_failure = old.as_ref().and_then(|page| {
            let failure = page.displayed();
            failure.0.retry_reason().map(|_| failure)
        });
        let (latest_shown, above_generation) = old
            .map(|page| (page.latest_shown, page.above_generation))
            .unwrap_or_default();
        self.pages.insert(
            key,
            PageRead {
                read: read.clone(),
                previous_failure,
                shown_received: false,
                above: None,
                latest_shown,
                above_generation,
                failed: false,
                workspace_mismatch: false,
                shown_outdated: false,
                above_outdated: false,
            },
        );
        Some(read)
    }

    /// Install one answer. A wrong workspace invalidates the registry anchor;
    /// a subsequent registry read is needed before trying that workspace again.
    pub fn receive(
        &mut self,
        state: &mut SettingsState,
        read: &Read,
        half: Half,
        reply: Option<Show>,
    ) -> bool {
        let Some(page) = self
            .pages
            .get_mut(&read.key)
            .filter(|page| page.read == *read)
        else {
            return false;
        };
        if page.workspace_mismatch
            || match half {
                Half::Shown => page.shown_received || page.shown_outdated,
                Half::Above => page.above.is_some() || page.above_outdated,
            }
        {
            return false;
        }
        let Some(show) = reply else {
            return !std::mem::replace(&mut page.failed, true);
        };
        if let Level::Workspace(workspace) = &read.key.level
            && show.layers.iter().any(|layer| {
                layer.layer == "workspace" && layer.workspace_id.as_ref() != Some(workspace)
            })
        {
            page.workspace_mismatch = true;
            self.rejected_registry
                .entry(workspace.clone())
                .and_modify(|previous| *previous = (*previous).max(read.registry_read))
                .or_insert(read.registry_read);
            return true;
        }
        let target = read.target(half);
        if show.module_id != read.key.module_id
            || show.project_id != target.project_id
            || show.through.as_deref() != target.through
        {
            return !std::mem::replace(&mut page.failed, true);
        }
        let generation = show.base_generation;
        let previous = match half {
            Half::Shown => page.latest_shown.as_ref().map(|show| show.base_generation),
            Half::Above => page.above_generation,
        };
        if previous
            .into_iter()
            .chain(
                state
                    .show_pairs
                    .get(&read.key)
                    .map(|p| p.shown.base_generation),
            )
            .any(|previous| generation < previous)
        {
            // Never used, and still no change to the settings held; but
            // this half has answered.
            match half {
                Half::Shown => page.shown_outdated = true,
                Half::Above => page.above_outdated = true,
            }
            return false;
        }
        match half {
            Half::Shown => {
                page.latest_shown = Some(show);
                page.shown_received = true;
            }
            Half::Above => {
                page.above_generation = Some(generation);
                page.above = Some(show);
            }
        }
        if page.status() == Status::Ready
            && let (Some(shown), Some(above)) = (&page.latest_shown, &page.above)
        {
            state.accept_shows(
                read.key.clone(),
                ShowPair {
                    shown: shown.clone(),
                    above: above.clone(),
                },
            );
        }
        true
    }

    pub fn status(&self, key: &DraftKey) -> Status {
        self.pages
            .get(key)
            .map_or(Status::Reading, PageRead::status)
    }

    /// The last retry notice stays visible while its replacement is read.
    /// Admission still uses [`Self::status`], which reports the active read.
    pub fn displayed_status(&self, key: &DraftKey) -> Status {
        self.pages
            .get(key)
            .map_or(Status::Reading, |page| page.displayed().0)
    }

    /// Whether the values `key`'s page shows are left from an earlier read:
    /// the displayed read failed before the level's own values came back.
    /// Keep the mark until the retry can replace what the page shows.
    pub fn stale(&self, state: &SettingsState, key: &DraftKey) -> bool {
        self.pages.get(key).is_some_and(|page| {
            let (displayed, received) = page.displayed();
            displayed.retry_reason().is_some()
                && !received
                && (page.latest_shown.is_some() || state.show_pairs.contains_key(key))
        })
    }

    pub fn shown<'a>(&'a self, state: &'a SettingsState, key: &DraftKey) -> Option<&'a Show> {
        self.pages
            .get(key)
            .and_then(|page| page.latest_shown.as_ref())
            .or_else(|| state.show_pairs.get(key).map(|pair| &pair.shown))
    }

    /// The pair for the current read, not a held pair from an earlier read.
    pub fn pair<'a>(&self, state: &'a SettingsState, key: &DraftKey) -> Option<&'a ShowPair> {
        self.ready_id(key)?;
        state.show_pairs.get(key)
    }

    pub(super) fn started_id(&self, key: &DraftKey) -> u64 {
        self.pages.get(key).map_or(0, |page| page.read.id)
    }

    pub(super) fn ready_id(&self, key: &DraftKey) -> Option<u64> {
        (self.status(key) == Status::Ready).then(|| self.started_id(key))
    }
}

/// A watch change refreshes the shown level and all drafts for that module,
/// including drafts on pages that are no longer visible.
pub fn refresh_keys(
    state: &SettingsState,
    module: &str,
    shown: Option<&DraftKey>,
) -> BTreeSet<DraftKey> {
    shown
        .into_iter()
        .chain(state.drafts.keys())
        .filter(|key| key.module_id == module)
        .cloned()
        .collect()
}

#[cfg(test)]
pub(super) mod test_data {
    use serde_json::{Value, json};

    use super::*;

    pub fn show(
        read: &Read,
        half: Half,
        generation: u64,
        effective: Value,
        sources: Value,
    ) -> Show {
        let target = read.target(half);
        serde_json::from_value(json!({
            "module_id": read.key().module_id,
            "project_id": target.project_id,
            "through": target.through,
            "base_generation": generation,
            "effective": effective,
            "sources": sources,
            "layers": [],
            "stamped": true
        }))
        .unwrap()
    }

    pub fn layer(
        show: &mut Show,
        name: &str,
        workspace: Option<&str>,
        project: Option<&str>,
        document: Value,
    ) {
        show.layers.push(
            serde_json::from_value(json!({
                "layer": name,
                "workspace_id": workspace,
                "project_id": project,
                "document": document
            }))
            .unwrap(),
        );
    }

    pub fn fixture(name: &str) -> Show {
        let fixture = match name {
            "workspace" => include_str!(
                "../../../../../fixtures/config-settings-v1/project-show-workspace.json"
            ),
            "user" => {
                include_str!("../../../../../fixtures/config-settings-v1/project-show-user.json")
            }
            "project" => {
                include_str!("../../../../../fixtures/config-settings-v1/project-show.json")
            }
            _ => panic!("unknown show fixture: {name}"),
        };
        let mut envelope: Value = serde_json::from_str(fixture).unwrap();
        serde_json::from_value(envelope["reply"].take()).unwrap()
    }

    pub fn registry() -> Vec<Project> {
        serde_json::from_value(json!([
            {"name":"No id", "workspaceId":"W"},
            {"projectId":"", "name":"Empty id", "workspaceId":"W"},
            {"projectId":"Elsewhere", "name":"Other workspace", "workspaceId":"X"},
            {"projectId":"A", "name":"First", "workspaceId":"W"},
            {"projectId":"B", "name":"Second", "workspaceId":"W"}
        ]))
        .unwrap()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::test_data::*;
    use super::*;
    use crate::wire::settings::{EditAction, decode_schema};

    #[test]
    fn workspace_reads_use_the_opening_project_or_the_first_addressable_project() {
        let projects = registry();
        assert_eq!(workspace_anchor("W", Some("B"), &projects), Some("B"));
        assert_eq!(
            workspace_anchor("W", Some("Elsewhere"), &projects),
            Some("A")
        );
        assert_eq!(workspace_anchor("missing", None, &projects), None);
        assert_eq!(workspace_anchor("", None, &projects), None);
        assert_eq!(workspace_anchor("W", None, &projects[..2]), None);

        let key = DraftKey::new("a", Level::Workspace("W".into()));
        let mut state = SettingsState::default();
        state.schemas.insert("a".into(), Ok(decode_schema(br#"{"module_id":"a","schema_digest":"demo","schema":{"properties":{"limit":{"type":"integer"}}}}"#).unwrap()));
        let mut reads = Reads::default();
        let first = reads.begin(key.clone(), None, &projects, 1).unwrap();
        assert_eq!(
            first.target(Half::Shown),
            &ShowTarget {
                project_id: Some("A".into()),
                through: Some("workspace")
            }
        );
        assert_eq!(
            first.target(Half::Above),
            &ShowTarget {
                project_id: Some("A".into()),
                through: Some("user")
            }
        );
        assert!(reads.receive(&mut state, &first, Half::Above, Some(fixture("user"))));
        assert!(reads.receive(&mut state, &first, Half::Shown, Some(fixture("workspace"))));
        assert!(
            state
                .draft_forms(&key)
                .unwrap()
                .stage("/limit", EditAction::Set(json!(7)))
        );

        let everywhere = reads
            .begin(DraftKey::new("a", Level::User), None, &projects, 1)
            .unwrap();
        assert_eq!(
            everywhere.target(Half::Above),
            &ShowTarget {
                project_id: None,
                through: Some("fleet")
            }
        );
        let back = reads.begin(key.clone(), None, &projects, 1).unwrap();
        assert_eq!(back.target(Half::Shown), first.target(Half::Shown));
        assert_eq!(back.target(Half::Above), first.target(Half::Above));
        let edit = &state.drafts[&key].held()[0];
        assert_eq!(edit.workspace_id.as_deref(), Some("W"));
        assert_eq!(edit.project_id, None);
        assert_eq!(edit.action, EditAction::Set(json!(7)));
        assert_eq!(
            refresh_keys(&state, "a", Some(everywhere.key())),
            BTreeSet::from([key, everywhere.key().clone()])
        );
    }

    #[test]
    fn wrong_workspace_is_refused_until_a_new_registry_reply_can_supply_an_anchor() {
        let key = DraftKey::new("a", Level::Workspace("X".into()));
        let mut projects = registry();
        projects.retain(|p| p.id() == Some("A"));
        projects[0].workspace_id = Some("X".into());
        let mut state = SettingsState::default();
        let mut reads = Reads::default();
        let read = reads.begin(key.clone(), None, &projects, 1).unwrap();
        assert!(reads.receive(&mut state, &read, Half::Shown, Some(fixture("workspace"))));
        assert_eq!(reads.status(&key), Status::WorkspaceMismatch);
        assert_eq!(
            reads.status(&key).retry_reason(),
            Some("This workspace couldn’t be read.")
        );
        assert!(reads.shown(&state, &key).is_none());
        assert!(reads.pair(&state, &key).is_none());
        assert!(!state.show_pairs.contains_key(&key));
        assert!(reads.begin(key.clone(), None, &projects, 1).is_none());
        let new_registry = registry();
        let new = reads.begin(key, None, &new_registry, 2).unwrap();
        assert_eq!(
            new.target(Half::Shown).project_id.as_deref(),
            Some("Elsewhere")
        );
    }

    #[test]
    fn a_mismatch_and_failed_upper_read_never_reuse_the_held_pair() {
        let key = DraftKey::new("a", Level::Project("A".into()));
        let mut state = SettingsState::default();
        let mut reads = Reads::default();
        let start = reads.begin(key.clone(), None, &[], 0).unwrap();
        assert!(reads.receive(&mut state, &start, Half::Shown, Some(fixture("project"))));
        assert!(reads.receive(&mut state, &start, Half::Above, Some(fixture("workspace"))));
        assert_eq!(reads.pair(&state, &key).unwrap().shown.base_generation, 3);

        let next = reads.begin(key.clone(), None, &[], 0).unwrap();
        assert!(reads.pair(&state, &key).is_none());
        let mut newer = fixture("project");
        newer.base_generation = 5;
        assert!(reads.receive(&mut state, &next, Half::Shown, Some(newer.clone())));
        assert!(reads.receive(&mut state, &next, Half::Above, Some(fixture("workspace"))));
        assert_eq!(reads.status(&key), Status::GenerationMismatch);
        assert_eq!(reads.shown(&state, &key).unwrap().base_generation, 5);
        assert!(reads.pair(&state, &key).is_none());
        assert_eq!(state.show_pairs[&key].shown.base_generation, 3);

        let failed = reads.begin(key.clone(), None, &[], 0).unwrap();
        assert!(reads.receive(&mut state, &failed, Half::Above, None));
        assert!(reads.receive(&mut state, &failed, Half::Shown, Some(newer)));
        assert_eq!(reads.status(&key), Status::Failed);
        assert!(reads.pair(&state, &key).is_none());

        let back = reads.begin(key.clone(), None, &[], 0).unwrap();
        assert!(!reads.receive(&mut state, &back, Half::Shown, Some(fixture("project"))));
        assert!(!reads.receive(&mut state, &start, Half::Shown, Some(fixture("project"))));
        assert_eq!(reads.shown(&state, &key).unwrap().base_generation, 5);
        assert!(reads.pair(&state, &key).is_none());
    }
}
