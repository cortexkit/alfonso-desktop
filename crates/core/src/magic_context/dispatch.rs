//! Write controls use the daemon's command list, preview and run protocol.
//! The window supplies what is shown, sends returned requests, and applies
//! the fresh reads; dispatch never changes a row or a count.

use std::time::{Duration, Instant};

use serde_json::Value;

use super::commands::{MAX_MEMORY_IDS, MODULE};
use crate::{
    gate::{Gate, Press},
    hold::{Holds, TICK, Tick},
    panes::command_sheet::bound_operation,
    wire::{
        Op,
        commands::{
            self, AppPreviewRequest, AppRunRequest, AttemptState, Commands, Confirmation, Failure,
            ListReply, ListRequest, Preview, PreviewRead, RunReply, Subject,
        },
        context::{SessionRef, WatchChange, Watched},
        memories::{self, Level, Owner},
    },
};

/// A read's exact arguments and the owner or chat that can invalidate it.
/// The same request can be mounted in several places but need only run once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountedRead {
    pub op: Op,
    pub params: Value,
    pub owner: Option<Owner>,
    pub session: Option<SessionRef>,
    /// The paired computer the read goes to, named by the app with the
    /// link it goes over, or none for this computer: the same read of two
    /// computers is two reads.
    pub place: Option<String>,
}

impl MountedRead {
    pub fn from_read<T: serde::de::DeserializeOwned>(
        read: &memories::Read<T>,
        owner: Owner,
        session: Option<SessionRef>,
    ) -> Self {
        Self {
            op: read.op(),
            params: read.params().clone(),
            owner: Some(owner),
            session,
            place: None,
        }
    }

    fn for_owner(&self, level: &Level, owner: &str) -> bool {
        self.owner.as_ref().is_some_and(|held| {
            &held.level == level
                && held
                    .owner
                    .as_deref()
                    .or_else(|| (*level == Level::Global).then_some("self"))
                    == Some(owner)
        })
    }

    fn for_project(&self, project: &str) -> bool {
        self.for_owner(&Level::Project, project)
    }

    fn session_changed(&self, watched: &Watched) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| watched.sessions.contains(session))
    }

    fn matches(&self, change: &WatchChange) -> bool {
        match change {
            WatchChange::Memories { level, owner } => {
                self.for_owner(level, owner)
                    && matches!(
                        self.op,
                        Op::McMemoriesStats
                            | Op::McMemoriesPage
                            | Op::McMemoriesGet
                            | Op::McMemoriesFit
                            | Op::McObservationsPage
                            | Op::McFactsPage
                    )
            }
            WatchChange::Dreamer { project } => {
                self.for_project(project)
                    && matches!(
                        self.op,
                        Op::McDreamerStatus | Op::McDreamerRuns | Op::McDreamerRun
                    )
            }
            WatchChange::Notes { project, session } => {
                self.for_project(project)
                    && (self.op == Op::McSessionsPage
                        || (self.op == Op::McNotesPage
                            && session
                                .as_ref()
                                .is_none_or(|session| self.session.as_ref() == Some(session))))
            }
            WatchChange::Changes(watched) => {
                self.op == Op::McContextStates && self.session_changed(watched)
            }
            WatchChange::Resync(watched) => {
                self.session_changed(watched)
                    || (watched.global == Some(true) && self.for_owner(&Level::Global, "self"))
                    || watched
                        .projects
                        .iter()
                        .flatten()
                        .any(|id| self.for_project(id))
                    || watched
                        .workspaces
                        .iter()
                        .flatten()
                        .any(|id| self.for_owner(&Level::Workspace, id))
            }
            WatchChange::Other => false,
        }
    }
}

/// The reads behind the rows, tabs and columns the window is showing now.
#[derive(Default)]
pub struct MountedReads(pub Vec<MountedRead>);

impl MountedReads {
    /// Select only mounted reads, once per distinct operation and arguments.
    pub fn for_hint(&self, change: &WatchChange) -> Vec<MountedRead> {
        self.select(|read| read.matches(change))
    }

    fn select(&self, matches: impl Fn(&MountedRead) -> bool) -> Vec<MountedRead> {
        let mut selected: Vec<MountedRead> = Vec::new();
        for read in self.0.iter().filter(|read| matches(read)) {
            if !selected
                .iter()
                .any(|old| old.op == read.op && old.params == read.params)
            {
                selected.push(read.clone());
            }
        }
        selected
    }
}

/// The visible item or pick that identifies a command list. Several controls
/// can share the list, but a new item, pick or owner gets a fresh list read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Memory {
        subject: Subject,
        ids: Vec<u64>,
    },
    Observation(u64),
    Task {
        project: String,
        task: String,
    },
    Run {
        project: String,
        id: u64,
    },
    Chat {
        project: String,
        session: SessionRef,
        /// The paired computer the chat's commands go to, named by the app
        /// with the link they go over, or none for this computer. A new
        /// link is a new target, so a control shown before it never runs
        /// over it, and the gate's operation names it.
        place: Option<String>,
    },
}

impl Target {
    fn subject(&self) -> Subject {
        match self {
            Self::Memory { subject, .. } => subject.clone(),
            Self::Observation(_) => Subject::Computer {},
            Self::Task { project, .. } | Self::Run { project, .. } | Self::Chat { project, .. } => {
                Subject::Project {
                    project_id: project.clone(),
                }
            }
        }
    }

    fn hint(&self) -> Option<WatchChange> {
        Some(match self {
            Self::Memory { .. } | Self::Observation(_) => {
                let (level, owner) = match self.subject() {
                    Subject::Computer {} => (Level::Global, "self".into()),
                    Subject::Project { project_id } => (Level::Project, project_id),
                    Subject::Workspace { workspace_id } => (Level::Workspace, workspace_id),
                    _ => return None,
                };
                WatchChange::Memories { level, owner }
            }
            Self::Task { project, .. } | Self::Run { project, .. } => WatchChange::Dreamer {
                project: project.clone(),
            },
            Self::Chat {
                project, session, ..
            } => WatchChange::Notes {
                project: project.clone(),
                session: Some(session.clone()),
            },
        })
    }

    fn accepts(&self, params: &AppPreviewRequest) -> bool {
        if params.module != MODULE || params.subject != self.subject() {
            return false;
        }
        let id = |key| params.args.get(key).and_then(Value::as_u64);
        let text = |key| params.args.get(key).and_then(Value::as_str);
        let ids = || text("ids").and_then(parse_ids);
        match self {
            Self::Memory {
                subject,
                ids: shown,
            } => {
                let Some(verb) = memory_verb(subject, &params.id) else {
                    return false;
                };
                match verb {
                    "edit" | "undo" => shown.len() == 1 && id("id") == shown.first().copied(),
                    "restore" => shown.len() == 1 && ids().as_ref() == Some(shown),
                    "archive" | "delete" => ids().as_ref() == Some(shown),
                    _ => false,
                }
            }
            Self::Observation(shown) => match params.id.as_str() {
                "observation_promote" => id("id") == Some(*shown),
                "observation_dismiss" => ids().as_deref() == Some(&[*shown]),
                _ => false,
            },
            Self::Task { task, .. } => params.id == "dreamer_run_now" && text("task") == Some(task),
            Self::Run { id: shown, .. } => {
                params.id == "dreamer_undo_run" && id("run_id") == Some(*shown)
            }
            Self::Chat { .. } => match params.id.as_str() {
                "note_edit" => id("id").is_some_and(|id| id > 0),
                "note_dismiss" | "note_delete" => ids().is_some_and(|ids| ids.len() == 1),
                _ => false,
            },
        }
    }
}

fn parse_ids(value: &str) -> Option<Vec<u64>> {
    let mut ids = Vec::new();
    for id in value.split(',') {
        let id = id.parse::<u64>().ok().filter(|id| *id != 0)?;
        if ids.len() == MAX_MEMORY_IDS || ids.contains(&id) {
            return None;
        }
        ids.push(id);
    }
    Some(ids)
}

fn memory_verb<'a>(subject: &Subject, id: &'a str) -> Option<&'a str> {
    id.strip_prefix(match subject {
        Subject::Computer {} => "global_memory_",
        Subject::Project { .. } => "project_memory_",
        Subject::Workspace { .. } => "workspace_memory_",
        Subject::Agent { .. } => "agent_memory_",
        _ => return None,
    })
}

/// A pending `commands.list` read bound to the target that requested it.
pub struct ListRead {
    pub request: ListRequest,
    generation: u64,
}

/// Reads started by a visibility change or a reply. Neither variant can write.
pub enum CommandRead {
    List(ListRead),
    Preview(PreviewRead),
}

/// The gesture the listed effects require for an inline command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Press,
    Hold,
}

pub const HOLD: Duration = crate::hold::DURATION;

/// The ready preview the control actually showed. Input must use this value,
/// not look up a newer preview when an old handler is invoked.
#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    target: Target,
    params: AppPreviewRequest,
    number: u64,
    uses: u64,
    version: String,
    pub step: Step,
}

struct Visible {
    params: AppPreviewRequest,
    number: Option<u64>,
    pending: bool,
    uses: u64,
    words: Option<&'static str>,
}

struct PendingRun {
    id: String,
    target: Target,
    control: Control,
}

/// Command state for a presented target, such as a memory column or a pick
/// bar. Keep it through outstanding run replies even if the target is hidden.
/// The window shares its one `Gate` and `Holds` across these targets.
#[derive(Default)]
pub struct Dispatch {
    commands: Commands,
    target: Option<Target>,
    visible: Vec<Visible>,
    generation: u64,
    listing: bool,
    runs: Vec<PendingRun>,
}

impl Dispatch {
    /// Reconcile visible controls with what was shown before. Pass no target
    /// when the surface is hidden so late replies won't ready it again.
    pub fn show(
        &mut self,
        target: Option<Target>,
        controls: impl IntoIterator<Item = AppPreviewRequest>,
        now: Instant,
    ) -> Vec<CommandRead> {
        let changed = self.target != target;
        if changed {
            self.generation += 1;
            self.visible.clear();
            self.commands.previews.clear();
            if let Some(target) = &target {
                let subject = target.subject();
                self.commands.lists.retain(|list| list.subject == subject);
            } else {
                self.commands.lists.clear();
            }
            self.target = target;
        }
        let Some(target) = &self.target else {
            self.listing = false;
            return Vec::new();
        };

        let mut previous = std::mem::take(&mut self.visible);
        for params in controls.into_iter().filter(|params| target.accepts(params)) {
            if self.visible.iter().any(|control| control.params == params) {
                continue;
            }
            let control = if let Some(at) = previous.iter().position(|old| old.params == params) {
                previous.swap_remove(at)
            } else {
                Visible {
                    params,
                    number: None,
                    pending: false,
                    uses: 0,
                    words: None,
                }
            };
            self.visible.push(control);
        }
        self.commands
            .previews
            .retain(|held| self.visible.iter().any(|c| c.params == held.params));

        if changed {
            let request = ListRequest::new(target.subject());
            self.commands.begin_list(&request);
            self.listing = true;
            return vec![CommandRead::List(ListRead {
                request,
                generation: self.generation,
            })];
        }
        self.new_previews(now)
    }

    pub fn apply_list(
        &mut self,
        read: ListRead,
        result: Result<ListReply, Failure>,
        now: Instant,
    ) -> Vec<CommandRead> {
        if !self.listing || self.generation != read.generation {
            return Vec::new();
        }
        self.listing = false;
        self.commands.apply_list(&read.request, result, now);
        self.new_previews(now)
    }

    fn new_previews(&mut self, now: Instant) -> Vec<CommandRead> {
        if self.listing {
            return Vec::new();
        }
        let mut reads = Vec::new();
        for visible in &mut self.visible {
            if visible.number.is_none()
                && self
                    .commands
                    .listed_command(&visible.params)
                    .is_some_and(|command| visible.params.check(command).is_ok())
            {
                reads.push(CommandRead::Preview(Self::begin_preview(
                    &mut self.commands,
                    visible,
                    now,
                )));
            }
        }
        reads
    }

    fn begin_preview(commands: &mut Commands, visible: &mut Visible, now: Instant) -> PreviewRead {
        let read = commands.visible_preview_read(&visible.params);
        commands.begin_preview(&read, now);
        visible.number = Some(read.number);
        visible.pending = true;
        read
    }

    pub fn apply_preview(&mut self, read: &PreviewRead, result: Result<Preview, Failure>) {
        let Some(visible) = self
            .visible
            .iter_mut()
            .find(|c| c.params == read.params && c.number == Some(read.number) && c.pending)
        else {
            return;
        };
        visible.pending = false;
        self.commands.apply_preview(read, result);
    }

    /// The last good list remains available when a new read is refused.
    pub fn list(&self) -> Option<&ListReply> {
        self.commands
            .list(&self.target.as_ref()?.subject())?
            .reply
            .as_ref()
    }

    pub fn list_words(&self) -> Option<&'static str> {
        Some(
            self.commands
                .list(&self.target.as_ref()?.subject())?
                .failed
                .as_ref()?
                .words(),
        )
    }

    /// A preview or run refusal is shown beside this control, not between
    /// rows of otherwise still-current data.
    pub fn words(&self, params: &AppPreviewRequest) -> Option<&'static str> {
        let visible = self.visible.iter().find(|c| &c.params == params)?;
        self.commands
            .preview(params)
            .and_then(|preview| preview.failed.as_ref().map(Failure::words))
            .or(visible.words)
    }

    pub fn control(&self, params: &AppPreviewRequest) -> Option<Control> {
        let visible = self
            .visible
            .iter()
            .find(|c| &c.params == params && !c.pending)?;
        if self.commands.preview(params)?.failed.is_some() {
            return None;
        }
        let listed = self.commands.listed_command(params)?;
        let delete = params.id == "note_delete"
            || memory_verb(&params.subject, &params.id) == Some("delete");
        let step = match commands::confirmation(listed) {
            Confirmation::Press if !delete => Step::Press,
            // These deletes ask for the hold itself, not another confirmation.
            // Do not admit a wider effect merely because the id names a delete.
            Confirmation::HoldThenConfirm if delete && listed.effects == ["destroys"] => Step::Hold,
            _ => return None,
        };
        Some(Control {
            target: self.target.clone()?,
            version: self.commands.runnable(params)?.version.clone(),
            params: params.clone(),
            number: visible.number?,
            uses: visible.uses,
            step,
        })
    }

    fn still_shown(&self, shown: &Control) -> bool {
        self.control(&shown.params).as_ref() == Some(shown)
    }

    /// Return one run only for a gated press on the exact current control.
    pub fn press(
        &mut self,
        shown: &Control,
        press: Press,
        gate: &mut Gate,
        now: Instant,
    ) -> Option<AppRunRequest> {
        if shown.step != Step::Press || !self.still_shown(shown) {
            return None;
        }
        let request = self.commands.run_request(&shown.params)?;
        gate.press(&self.operation(&request), press, now).ok()?;
        self.start_run(shown, request)
    }

    /// Begin the single window hold on the exact preview the person saw.
    pub fn begin_hold(
        &self,
        shown: &Control,
        key: &str,
        press: Press,
        holds: &mut Holds,
        gate: &mut Gate,
        now: Instant,
    ) -> Option<CommandHold> {
        if shown.step != Step::Hold || press == Press::Refused || !self.still_shown(shown) {
            return None;
        }
        let request = self.commands.run_request(&shown.params)?;
        let number = holds.start(key, self.operation(&request), press, HOLD, gate, now)?;
        Some(CommandHold {
            number,
            shown: shown.clone(),
            next_tick: now + TICK,
        })
    }

    /// Advance the hold from its timer. Release calls `Holds::let_go`.
    /// A completed hold consumes its authorization and needs no dialog.
    pub fn tick_hold(
        &mut self,
        hold: &mut CommandHold,
        holds: &mut Holds,
        gate: &mut Gate,
        now: Instant,
    ) -> HoldTick {
        if now < hold.next_tick {
            return HoldTick::Running;
        }
        hold.next_tick += TICK;
        let still_shown = !gate.looks_only() && self.still_shown(&hold.shown);
        match holds.tick(hold.number) {
            Tick::Running if still_shown => HoldTick::Running,
            Tick::Running => {
                holds.let_go();
                HoldTick::Gone
            }
            Tick::Finished(finished) if still_shown => {
                if !finished.finish(gate, now) {
                    return HoldTick::Gone;
                }
                self.commands
                    .run_request(&hold.shown.params)
                    .and_then(|request| self.start_run(&hold.shown, request))
                    .map_or(HoldTick::Gone, |request| HoldTick::Run(Box::new(request)))
            }
            _ => HoldTick::Gone,
        }
    }

    /// What a press on `request` asks the gate for: the run, and for a
    /// chat whose commands go to a paired computer, that computer and link.
    fn operation(&self, request: &AppRunRequest) -> crate::gate::Operation {
        let mut operation = bound_operation(request, false);
        if let Some(Target::Chat {
            place: Some(place), ..
        }) = &self.target
        {
            operation.target = format!("{place} {}", operation.target);
        }
        operation
    }

    fn start_run(&mut self, shown: &Control, request: AppRunRequest) -> Option<AppRunRequest> {
        let target = self.target.clone()?;
        let visible = self.visible.iter_mut().find(|c| c.params == shown.params)?;
        visible.uses += 1;
        visible.words = None;
        self.commands.begin_run(&request);
        self.runs.push(PendingRun {
            id: request.request_id.clone(),
            target,
            control: shown.clone(),
        });
        Some(request)
    }

    /// Apply a single answer. Only a stale run starts a command read here;
    /// the request for any subsequent run must come from new input.
    pub fn apply_run(
        &mut self,
        id: &str,
        result: Result<RunReply, Failure>,
        mounted: &MountedReads,
        now: Instant,
    ) -> RunUpdate {
        let Some(at) = self.runs.iter().position(|run| run.id == id) else {
            return RunUpdate::default();
        };
        let run = self.runs.swap_remove(at);
        let params = &run.control.params;
        let visible = self
            .visible
            .iter_mut()
            .find(|c| c.params == *params && c.number == Some(run.control.number));
        self.commands
            .apply_inline_run(id, visible.as_ref().map(|_| params), result);

        let mut update = RunUpdate::default();
        // A refused or stale note command may race a change to the notes list.
        // Check the open chat again even when the command didn't apply.
        if let Target::Chat { .. } = &run.target
            && let Some(hint) = run.target.hint()
        {
            update.rereads = mounted.for_hint(&hint);
        }
        let state = self.commands.attempt(id).map(|a| &a.state);
        let words = match state {
            // Nothing ran: read the preview again so the next press runs it.
            Some(AttemptState::Stale | AttemptState::NotReady) => {
                let outcome = if matches!(state, Some(AttemptState::Stale)) {
                    "preview_stale"
                } else {
                    "not_ready"
                };
                if let Some(visible) = visible {
                    visible.words = Some(commands::outcome_words(outcome));
                    update.preview = Some(Self::begin_preview(&mut self.commands, visible, now));
                }
                self.commands
                    .attempts
                    .retain(|attempt| attempt.request.request_id != id);
                return update;
            }
            Some(AttemptState::Refused { failure, .. }) => {
                update.column = failure.code().and_then(|code| run.missing(code));
                Some(failure.words())
            }
            Some(AttemptState::Answered(reply)) => {
                update.rereads = run
                    .target
                    .hint()
                    .map_or_else(Vec::new, |hint| mounted.for_hint(&hint));
                if reply.outcome == "applied" {
                    update.column = run.deleted_memory();
                    None
                } else if reply.outcome == "started" {
                    None
                } else {
                    update.column = run.missing(&reply.outcome);
                    Some(commands::refusal_words(&reply.outcome))
                }
            }
            _ => return update,
        };
        if let Some(visible) = visible {
            visible.words = words;
        }
        // Keep unknown outcomes: a new request id could apply the same change
        // again. Settled attempts need not outlive their controls' messages.
        self.commands.attempts.retain(|attempt| {
            attempt.request.request_id != id
                || matches!(
                    attempt.state,
                    AttemptState::Refused {
                        try_again: true,
                        ..
                    }
                )
        });
        update
    }
}

pub struct CommandHold {
    number: u64,
    shown: Control,
    next_tick: Instant,
}

pub enum HoldTick {
    Running,
    Gone,
    Run(Box<AppRunRequest>),
}

/// Only local selection state can change before the new data reads answer.
#[derive(Default)]
pub struct RunUpdate {
    pub preview: Option<PreviewRead>,
    pub rereads: Vec<MountedRead>,
    pub column: Option<ColumnChange>,
}

/// Ids from different owners or types must not close each other's columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenItem {
    Memory {
        subject: Subject,
        id: u64,
    },
    Note {
        project: String,
        session: SessionRef,
        id: u64,
    },
    Run {
        project: String,
        id: u64,
    },
}

pub enum ColumnChange {
    Missing(OpenItem),
    DeletedMemories { subject: Subject, ids: Vec<u64> },
}

impl OpenItem {
    /// Match a not-found read for the item it actually read, not whatever
    /// happens to be open when the reply is delivered.
    pub fn read_refused(&self, failure: &memories::Failure) -> Option<ColumnChange> {
        use memories::RefusalKind;
        let memories::Failure::Refused { kind, .. } = failure else {
            return None;
        };
        let code = match kind {
            RefusalKind::MemoryNotFound => "memory_not_found",
            RefusalKind::RunNotFound => "run_not_found",
            RefusalKind::Other(code) => code,
            _ => return None,
        };
        self.missing(code)
    }

    fn missing(&self, code: &str) -> Option<ColumnChange> {
        let expected = match self {
            Self::Memory { .. } => "memory_not_found",
            Self::Note { .. } => "note_not_found",
            Self::Run { .. } => "run_not_found",
        };
        (code == expected || code == "not_found").then(|| ColumnChange::Missing(self.clone()))
    }
}

impl ColumnChange {
    /// Close the affected column without discarding a newer or different one.
    pub fn close(&self, open: &mut Option<OpenItem>) -> bool {
        let Some(item) = open else { return false };
        let matches = match (self, &*item) {
            (Self::Missing(missing), item) => missing == item,
            (
                Self::DeletedMemories { subject, ids },
                OpenItem::Memory {
                    subject: open_subject,
                    id,
                },
            ) => subject == open_subject && ids.contains(id),
            _ => false,
        };
        if matches {
            *open = None;
        }
        matches
    }

    /// A named missing item leaves the pick; a bulk reply does not invent a
    /// list of which ids changed before the reads answer.
    pub fn removes_from_pick(&self, item: &OpenItem) -> bool {
        matches!(self, Self::Missing(missing) if missing == item)
    }
}

impl PendingRun {
    fn missing(&self, code: &str) -> Option<ColumnChange> {
        let args = &self.control.params.args;
        let id = || {
            args.get("id").and_then(Value::as_u64).or_else(|| {
                let ids = parse_ids(args.get("ids")?.as_str()?)?;
                (ids.len() == 1).then_some(ids[0])
            })
        };
        match &self.target {
            Target::Memory { subject, ids } if ids.len() == 1 => OpenItem::Memory {
                subject: subject.clone(),
                id: ids[0],
            }
            .missing(code),
            Target::Chat {
                project, session, ..
            } => OpenItem::Note {
                project: project.clone(),
                session: session.clone(),
                id: id()?,
            }
            .missing(code),
            Target::Run { project, id } => OpenItem::Run {
                project: project.clone(),
                id: *id,
            }
            .missing(code),
            _ => None,
        }
    }

    fn deleted_memory(&self) -> Option<ColumnChange> {
        let Target::Memory { subject, ids } = &self.target else {
            return None;
        };
        if memory_verb(subject, &self.control.params.id) != Some("delete") {
            return None;
        }
        Some(ColumnChange::DeletedMemories {
            subject: subject.clone(),
            ids: ids.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const V1: &str = "desktop-version-one";
    const V2: &str = "desktop-version-two";
    const DESCRIBE: &str = fixture!("mc-user-commands-samples-v4/describe.json");

    #[derive(Default)]
    struct Recording {
        dispatch: Dispatch,
        sent: Vec<(Op, Value)>,
    }

    impl Recording {
        fn record(&mut self, reads: Vec<CommandRead>) -> Vec<CommandRead> {
            for read in &reads {
                self.sent.push(match read {
                    CommandRead::List(list) => (Op::OccipitalCommandsList, json!(list.request)),
                    CommandRead::Preview(preview) => {
                        (Op::OccipitalCommandsPreview, json!(preview.params))
                    }
                });
            }
            reads
        }

        fn show(
            &mut self,
            target: Target,
            params: &[AppPreviewRequest],
            now: Instant,
        ) -> Vec<CommandRead> {
            let reads = self
                .dispatch
                .show(Some(target), params.iter().cloned(), now);
            self.record(reads)
        }

        fn preview(
            &mut self,
            target: Target,
            params: &AppPreviewRequest,
            now: Instant,
        ) -> PreviewRead {
            let CommandRead::List(list) =
                only(self.show(target, std::slice::from_ref(params), now))
            else {
                panic!("a new target must list before previewing")
            };
            let reads = self
                .dispatch
                .apply_list(list, Ok(listed(&[params.id.as_str()])), now);
            let CommandRead::Preview(preview) = only(self.record(reads)) else {
                panic!("a listed control must get one preview")
            };
            preview
        }

        fn ready(&mut self, target: Target, params: &AppPreviewRequest, now: Instant) -> Control {
            let read = self.preview(target, params, now);
            self.dispatch
                .apply_preview(&read, Ok(Preview::new(V1, true)));
            self.dispatch.control(params).unwrap()
        }

        fn press(&mut self, shown: &Control, gate: &mut Gate, now: Instant) -> Option<String> {
            let run = self.dispatch.press(shown, Press::Direct, gate, now)?;
            Some(self.run(run))
        }

        fn run(&mut self, run: AppRunRequest) -> String {
            self.sent.push((Op::OccipitalCommandsRun, json!(run)));
            run.request_id
        }

        fn count(&self, op: Op) -> usize {
            self.sent.iter().filter(|(sent, _)| *sent == op).count()
        }
    }

    fn only<T>(items: Vec<T>) -> T {
        assert_eq!(items.len(), 1);
        items.into_iter().next().unwrap()
    }

    fn listed(ids: &[&str]) -> ListReply {
        let all: Value = serde_json::from_str(DESCRIBE).unwrap();
        let commands: Vec<Value> = ids
            .iter()
            .map(|id| {
                let command = all["commands"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|cmd| cmd["id"] == *id)
                    .unwrap();
                json!({"module":"magic-context","command":command})
            })
            .collect();
        serde_json::from_value(json!({"commands":commands})).unwrap()
    }

    fn project(id: &str) -> Subject {
        Subject::Project {
            project_id: id.into(),
        }
    }

    fn memory(subject: &Subject, ids: &[u64]) -> Target {
        Target::Memory {
            subject: subject.clone(),
            ids: ids.to_vec(),
        }
    }

    fn chat(project: &str, session: &str) -> Target {
        Target::Chat {
            project: project.into(),
            session: session_ref(session),
            place: None,
        }
    }

    fn session_ref(session: &str) -> SessionRef {
        SessionRef {
            harness: "opencode2".into(),
            runner: "thalamus-harness".into(),
            session: session.into(),
        }
    }

    fn reply(body: &str) -> Result<RunReply, Failure> {
        commands::decode(format!(r#"{{"result":{body}}}"#).as_bytes())
    }

    fn assert_run(wire: &Value, id: &str, subject: Value, args: Value, version: &str) {
        assert_eq!(wire["module"], "magic-context");
        assert_eq!(wire["id"], id);
        assert_eq!(wire["subject"], subject);
        assert_eq!(wire["args"], args);
        assert_eq!(wire["preview_version"], version);
        assert!(!wire["request_id"].as_str().unwrap().is_empty());
    }

    #[test]
    fn a_bulk_press_binds_the_whole_pick_and_stale_reads_one_new_preview() {
        let now = Instant::now();
        let subject = project("pj-one");
        let target = memory(&subject, &[7, 4, 9]);
        let params = Commands::memory_archive(&subject, &[7, 4, 9]).unwrap();
        let mut r = Recording::default();
        let mut gate = Gate::settled(now);
        let shown = r.ready(target.clone(), &params, now);
        assert_eq!(shown.step, Step::Press);
        assert!(
            r.show(target.clone(), std::slice::from_ref(&params), now)
                .is_empty()
        );
        assert_eq!(
            r.sent[0],
            (
                Op::OccipitalCommandsList,
                json!({"subject":{"kind":"project","project_id":"pj-one"}})
            )
        );
        assert_eq!(
            r.sent[1],
            (
                Op::OccipitalCommandsPreview,
                json!({
                    "module":"magic-context", "id":"project_memory_archive",
                    "subject":{"kind":"project","project_id":"pj-one"}, "args":{"ids":"7,4,9"}
                })
            )
        );
        let id = r.press(&shown, &mut gate, now).unwrap();
        assert!(r.press(&shown, &mut gate, now).is_none());
        assert_run(
            &r.sent[2].1,
            "project_memory_archive",
            json!({"kind":"project","project_id":"pj-one"}),
            json!({"ids":"7,4,9"}),
            V1,
        );

        let stale = fixture!("mc-user-commands-samples-v4/preview-stale.json");
        let mounted = MountedReads::default();
        let update = r.dispatch.apply_run(&id, reply(stale), &mounted, now);
        assert!(update.rereads.is_empty());
        let preview = update
            .preview
            .expect("a stale run reads exactly one new preview");
        assert_eq!(preview.params, params);
        r.record(vec![CommandRead::Preview(preview.clone())]);
        assert_eq!(
            r.dispatch.words(&params),
            Some("This changed since you saw it. Check the new numbers and run it again.")
        );
        assert!(
            r.dispatch
                .apply_run(&id, reply(stale), &mounted, now)
                .preview
                .is_none()
        );
        assert!(
            r.show(target, std::slice::from_ref(&params), now)
                .is_empty()
        );
        assert!(r.press(&shown, &mut gate, now).is_none());
        r.dispatch
            .apply_preview(&preview, Ok(Preview::new(V2, true)));
        assert!(r.press(&shown, &mut gate, now).is_none());
        assert_eq!(r.count(Op::OccipitalCommandsPreview), 2);
        assert_eq!(r.count(Op::OccipitalCommandsRun), 1);

        let refreshed = r.dispatch.control(&params).unwrap();
        let next = r.press(&refreshed, &mut gate, now).unwrap();
        assert_ne!(id, next);
        assert_run(
            &r.sent[4].1,
            "project_memory_archive",
            json!({"kind":"project","project_id":"pj-one"}),
            json!({"ids":"7,4,9"}),
            V2,
        );
    }

    #[test]
    fn a_delete_hold_runs_once_at_the_deadline_without_a_confirm_step() {
        let subject = project("pj-one");
        for (target, params, ids) in [
            (
                memory(&subject, &[31, 27]),
                Commands::memory_delete(&subject, &[31, 27]).unwrap(),
                "31,27",
            ),
            (
                chat("pj-one", "chat-1"),
                Commands::note_delete("pj-one", 31).unwrap(),
                "31",
            ),
        ] {
            let now = Instant::now();
            let mut r = Recording::default();
            let mut gate = Gate::settled(now);
            let mut holds = Holds::default();
            let control = r.ready(target, &params, now);
            assert_eq!(
                commands::confirmation(&listed(&[&params.id]).commands[0].command),
                Confirmation::HoldThenConfirm
            );
            assert_eq!(control.step, Step::Hold);
            assert!(r.press(&control, &mut gate, now).is_none());
            let mut hold = r
                .dispatch
                .begin_hold(
                    &control,
                    "delete",
                    Press::Direct,
                    &mut holds,
                    &mut gate,
                    now,
                )
                .unwrap();
            for tick in 1..30 {
                assert!(matches!(
                    r.dispatch
                        .tick_hold(&mut hold, &mut holds, &mut gate, now + TICK * tick),
                    HoldTick::Running
                ));
            }
            assert!(matches!(
                r.dispatch.tick_hold(
                    &mut hold,
                    &mut holds,
                    &mut gate,
                    now + HOLD - Duration::from_millis(1)
                ),
                HoldTick::Running
            ));
            assert_eq!(r.count(Op::OccipitalCommandsRun), 0);
            let HoldTick::Run(run) =
                r.dispatch
                    .tick_hold(&mut hold, &mut holds, &mut gate, now + HOLD)
            else {
                panic!("a full delete hold must yield a run, not another confirmation")
            };
            let id = r.run(*run);
            assert_run(
                &r.sent[2].1,
                &params.id,
                json!({"kind":"project","project_id":"pj-one"}),
                json!({"ids":ids}),
                V1,
            );
            assert!(matches!(
                r.dispatch
                    .tick_hold(&mut hold, &mut holds, &mut gate, now + HOLD + TICK),
                HoldTick::Gone
            ));
            assert_eq!(r.count(Op::OccipitalCommandsRun), 1);

            let now = now + HOLD + TICK;
            let stale = fixture!("mc-user-commands-samples-v4/preview-stale.json");
            let update = r
                .dispatch
                .apply_run(&id, reply(stale), &MountedReads::default(), now);
            let preview = update.preview.unwrap();
            r.dispatch
                .apply_preview(&preview, Ok(Preview::new(V2, true)));
            assert!(
                r.dispatch
                    .begin_hold(
                        &control,
                        "delete",
                        Press::Direct,
                        &mut holds,
                        &mut gate,
                        now
                    )
                    .is_none()
            );
            assert_eq!(r.count(Op::OccipitalCommandsRun), 1);

            let control = r.dispatch.control(&params).unwrap();
            let mut fresh = r
                .dispatch
                .begin_hold(
                    &control,
                    "delete",
                    Press::Direct,
                    &mut holds,
                    &mut gate,
                    now,
                )
                .unwrap();
            for tick in 1..30 {
                assert!(matches!(
                    r.dispatch
                        .tick_hold(&mut fresh, &mut holds, &mut gate, now + TICK * tick),
                    HoldTick::Running
                ));
            }
            let HoldTick::Run(run) =
                r.dispatch
                    .tick_hold(&mut fresh, &mut holds, &mut gate, now + HOLD)
            else {
                panic!("the refreshed delete needs its own full hold")
            };
            assert_ne!(r.run(*run), id);
            assert_run(
                &r.sent.last().unwrap().1,
                &params.id,
                json!({"kind":"project","project_id":"pj-one"}),
                json!({"ids":ids}),
                V2,
            );
        }
    }

    #[test]
    fn cancelled_holds_late_previews_and_look_only_input_do_not_run() {
        let now = Instant::now();
        let subject = project("pj-one");
        let target = memory(&subject, &[4, 7]);
        let params = Commands::memory_delete(&subject, &[4, 7]).unwrap();
        let mut r = Recording::default();
        let mut gate = Gate::settled(now);
        let mut holds = Holds::default();
        let old = r.preview(target.clone(), &params, now);
        for (other, ids) in [
            (subject.clone(), vec![7, 4]),
            (project("pj-two"), vec![4, 7]),
        ] {
            let updated = Commands::memory_delete(&other, &ids).unwrap();
            let new = r.preview(memory(&other, &ids), &updated, now);
            r.dispatch.apply_preview(&old, Ok(Preview::new(V1, true)));
            assert!(r.dispatch.control(&params).is_none());
            assert!(r.dispatch.control(&updated).is_none());
            r.dispatch.apply_preview(&new, Ok(Preview::new(V2, true)));
            assert!(r.dispatch.control(&updated).is_some());
        }
        let shown = r.ready(target.clone(), &params, now);
        let mut hold = r
            .dispatch
            .begin_hold(&shown, "delete", Press::Direct, &mut holds, &mut gate, now)
            .unwrap();
        holds.let_go();
        assert!(matches!(
            r.dispatch
                .tick_hold(&mut hold, &mut holds, &mut gate, now + HOLD),
            HoldTick::Gone
        ));

        let mut hold = r
            .dispatch
            .begin_hold(&shown, "delete", Press::Direct, &mut holds, &mut gate, now)
            .unwrap();
        r.dispatch.show(None, [], now);
        assert!(matches!(
            r.dispatch
                .tick_hold(&mut hold, &mut holds, &mut gate, now + HOLD),
            HoldTick::Gone
        ));
        let shown = r.ready(target, &params, now);
        gate.look_only();
        assert!(gate.looks_only());
        assert!(
            r.dispatch
                .begin_hold(&shown, "delete", Press::Direct, &mut holds, &mut gate, now)
                .is_none()
        );
        let params = Commands::memory_edit(&subject, 4, Some("new"), None, None).unwrap();
        let shown = r.ready(memory(&subject, &[4]), &params, now);
        assert!(r.press(&shown, &mut gate, now).is_none());
        assert_eq!(r.count(Op::OccipitalCommandsRun), 0);
    }

    #[test]
    fn the_list_and_preview_decide_whether_run_now_is_offered() {
        let now = Instant::now();
        let mut r = Recording::default();
        let target = Target::Task {
            project: "pj-one".into(),
            task: "classify-memories".into(),
        };
        let params = Commands::dreamer_run_now("pj-one", "classify-memories");
        let CommandRead::List(read) =
            only(r.show(target.clone(), std::slice::from_ref(&params), now))
        else {
            panic!()
        };
        assert!(r.dispatch.apply_list(read, Ok(listed(&[])), now).is_empty());
        assert!(r.dispatch.control(&params).is_none());

        r.dispatch.show(None, [], now);
        let read = r.preview(target.clone(), &params, now);
        r.dispatch.apply_preview(&read, Ok(Preview::new(V1, false)));
        assert!(r.dispatch.control(&params).is_none());

        r.dispatch.show(None, [], now);
        let CommandRead::List(read) =
            only(r.show(target.clone(), std::slice::from_ref(&params), now))
        else {
            panic!()
        };
        let mut changed = listed(&["dreamer_run_now"]);
        changed.commands[0].command.effects = vec!["widen".into()];
        let CommandRead::Preview(read) = only(r.dispatch.apply_list(read, Ok(changed), now)) else {
            panic!()
        };
        r.dispatch.apply_preview(&read, Ok(Preview::new(V1, true)));
        assert!(
            r.dispatch.control(&params).is_none(),
            "a new effect must not inherit the old press step"
        );

        r.dispatch.show(None, [], now);
        let CommandRead::List(read) = only(r.show(target.clone(), &[], now)) else {
            panic!()
        };
        assert!(
            r.dispatch
                .apply_list(read, Ok(listed(&["dreamer_run_now"])), now)
                .is_empty()
        );
        let CommandRead::Preview(read) =
            only(r.show(target.clone(), std::slice::from_ref(&params), now))
        else {
            panic!()
        };
        r.dispatch.apply_preview(&read, Ok(Preview::new(V1, true)));
        assert_eq!(r.dispatch.control(&params).unwrap().step, Step::Press);
        assert!(
            r.show(target, std::slice::from_ref(&params), now)
                .is_empty()
        );
    }

    fn owner(project: &str) -> Owner {
        Owner {
            level: Level::Project,
            owner: Some(project.into()),
        }
    }

    fn selected(reads: &[MountedRead]) -> Vec<(Op, Value)> {
        reads
            .iter()
            .map(|read| (read.op, read.params.clone()))
            .collect()
    }

    #[test]
    fn answered_runs_share_the_mounted_owner_hint_selector() {
        let now = Instant::now();
        let subject = project("pj-one");
        let owner1 = owner("pj-one");
        let owner2 = owner("pj-two");
        let stats = MountedRead::from_read(&memories::stats(owner1.clone()), owner1.clone(), None);
        let list_only = MountedReads(vec![
            stats.clone(),
            MountedRead::from_read(&memories::stats(owner2.clone()), owner2, None),
            stats.clone(),
        ]);
        let mut mounted = MountedReads(list_only.0.clone());
        let live = memories::MemoryFilter {
            status: Some("live".into()),
            ..Default::default()
        };
        mounted.0.extend([
            MountedRead::from_read(
                &memories::page(owner1.clone(), live, Default::default()),
                owner1.clone(),
                None,
            ),
            MountedRead::from_read(&memories::get(7), owner1.clone(), None),
            MountedRead::from_read(&memories::dreamer_status("pj-one"), owner1.clone(), None),
            MountedRead::from_read(
                &memories::dreamer_runs("pj-one", None, Default::default()),
                owner1.clone(),
                None,
            ),
            MountedRead::from_read(&memories::dreamer_run(5), owner1.clone(), None),
            MountedRead::from_read(
                &memories::sessions("pj-one", Default::default(), Default::default()),
                owner1.clone(),
                None,
            ),
        ]);
        for id in ["chat-1", "chat-2"] {
            let session = session_ref(id);
            let filter = memories::NoteFilter {
                session: Some(session.clone()),
                ..Default::default()
            };
            mounted.0.push(MountedRead::from_read(
                &memories::notes("pj-one", filter, Default::default()),
                owner1.clone(),
                Some(session),
            ));
        }
        let hint = WatchChange::Memories {
            level: Level::Project,
            owner: "pj-one".into(),
        };
        let stats_call = (
            Op::McMemoriesStats,
            json!({"level":"project","owner":"pj-one"}),
        );
        let mut gate = Gate::settled(now);
        for (shown, expected) in [
            (&list_only, vec![stats_call.clone()]),
            (
                &mounted,
                vec![
                    stats_call,
                    (
                        Op::McMemoriesPage,
                        json!({"level":"project","owner":"pj-one","status":"live"}),
                    ),
                    (Op::McMemoriesGet, json!({"id":7})),
                ],
            ),
        ] {
            let params = Commands::memory_edit(&subject, 7, Some("new"), None, None).unwrap();
            let mut r = Recording::default();
            let control = r.ready(memory(&subject, &[7]), &params, now);
            let id = r.press(&control, &mut gate, now).unwrap();
            let update = r.dispatch.apply_run(
                &id,
                reply(fixture!(
                    "mc-user-commands-samples-v4/project-memory-edit-run.json"
                )),
                shown,
                now,
            );
            assert_eq!(selected(&update.rereads), expected);
            assert_eq!(update.rereads, shown.for_hint(&hint));
            assert!(update.preview.is_none() && update.column.is_none());
        }

        let mut r = Recording::default();
        let params = Commands::note_dismiss("pj-one", 7).unwrap();
        let control = r.ready(chat("pj-one", "chat-1"), &params, now);
        let id = r.press(&control, &mut gate, now).unwrap();
        let update = r.dispatch.apply_run(
            &id,
            reply(fixture!(
                "mc-user-commands-samples-v4/note-dismiss-run.json"
            )),
            &mounted,
            now,
        );
        assert_eq!(
            selected(&update.rereads),
            vec![
                (Op::McSessionsPage, json!({"project":"pj-one"})),
                (
                    Op::McNotesPage,
                    json!({"project":"pj-one","session":{"harness":"opencode2","runner":"thalamus-harness","session":"chat-1"}})
                ),
            ]
        );

        let mut r = Recording::default();
        let control = r.ready(
            Target::Run {
                project: "pj-one".into(),
                id: 5,
            },
            &Commands::dreamer_undo_run("pj-one", 5).unwrap(),
            now,
        );
        let id = r.press(&control, &mut gate, now).unwrap();
        let update = r.dispatch.apply_run(
            &id,
            reply(fixture!(
                "mc-user-commands-samples-v4/dreamer-undo-run-run.json"
            )),
            &mounted,
            now,
        );
        assert_eq!(
            selected(&update.rereads),
            vec![
                (Op::McDreamerStatus, json!({"project":"pj-one"})),
                (Op::McDreamerRuns, json!({"project":"pj-one"})),
                (Op::McDreamerRun, json!({"id":5})),
            ]
        );
        assert!(
            list_only
                .for_hint(&WatchChange::Dreamer {
                    project: "pj-one".into()
                })
                .is_empty()
        );
        assert!(
            mounted
                .for_hint(&WatchChange::Memories {
                    level: Level::Project,
                    owner: "not-shown".into()
                })
                .is_empty()
        );
    }

    #[test]
    fn a_refusal_uses_its_code_without_replacing_the_good_list_or_preview() {
        let now = Instant::now();
        let subject = project("pj-one");
        let params = Commands::memory_archive(&subject, &[4, 7]).unwrap();
        let mut r = Recording::default();
        let mut gate = Gate::settled(now);
        let target = memory(&subject, &[4, 7]);
        let shown = r.ready(target.clone(), &params, now);
        let id = r.press(&shown, &mut gate, now).unwrap();
        let refusal = fixture!("mc-user-commands-samples-v4/not-in-subject.json");
        let update = r.dispatch.apply_run(
            &id,
            commands::decode(refusal.as_bytes()),
            &MountedReads::default(),
            now,
        );
        assert_eq!(r.dispatch.words(&params), Some("It refused what was sent."));
        assert!(update.rereads.is_empty() && update.preview.is_none() && update.column.is_none());
        assert_eq!(
            r.dispatch.list().unwrap().commands[0].command.id,
            "project_memory_archive"
        );
        assert_eq!(r.dispatch.control(&params).unwrap().version, V1);
        assert!(r.press(&shown, &mut gate, now).is_none());
        assert!(
            r.show(target, std::slice::from_ref(&params), now)
                .is_empty()
        );
        assert_eq!(r.count(Op::OccipitalCommandsRun), 1);
    }

    #[test]
    fn not_found_closes_and_unpicks_only_the_named_item() {
        let subject = project("pj-one");
        let memory_item = OpenItem::Memory {
            subject: subject.clone(),
            id: 5,
        };
        let note = OpenItem::Note {
            project: "pj-one".into(),
            session: session_ref("chat-1"),
            id: 5,
        };
        let run = OpenItem::Run {
            project: "pj-one".into(),
            id: 5,
        };
        for (item, code) in [
            (&memory_item, "memory_not_found"),
            (&note, "note_not_found"),
            (&run, "run_not_found"),
        ] {
            let update = item
                .read_refused(&memories::Failure::refusal(code, "module words"))
                .unwrap();
            let mut open = Some(item.clone());
            let mut pick = vec![memory_item.clone(), note.clone(), run.clone()];
            assert!(update.close(&mut open));
            assert_eq!(open, None);
            pick.retain(|picked| !update.removes_from_pick(picked));
            assert_eq!(pick.len(), 2);
            assert!(!pick.contains(item));
            for other in pick {
                assert!(!update.close(&mut Some(other)));
            }
        }

        let now = Instant::now();
        let mut r = Recording::default();
        let params = Commands::memory_delete(&subject, &[4, 5]).unwrap();
        let shown = r.ready(memory(&subject, &[4, 5]), &params, now);
        let mut gate = Gate::settled(now);
        let mut holds = Holds::default();
        let mut hold = r
            .dispatch
            .begin_hold(&shown, "delete", Press::Direct, &mut holds, &mut gate, now)
            .unwrap();
        for tick in 1..30 {
            assert!(matches!(
                r.dispatch
                    .tick_hold(&mut hold, &mut holds, &mut gate, now + TICK * tick),
                HoldTick::Running
            ));
        }
        let HoldTick::Run(run) = r
            .dispatch
            .tick_hold(&mut hold, &mut holds, &mut gate, now + HOLD)
        else {
            panic!()
        };
        let id = r.run(*run);
        let update = r.dispatch.apply_run(
            &id,
            reply(fixture!(
                "mc-user-commands-samples-v4/project-memory-delete-run.json"
            )),
            &MountedReads::default(),
            now + HOLD,
        );
        let changed = update.column.expect("an answered delete closes its memory");
        assert!(changed.close(&mut Some(memory_item)));
        assert!(!changed.close(&mut Some(note)));
        assert!(!changed.close(&mut Some(OpenItem::Memory {
            subject: project("pj-two"),
            id: 5
        })));
    }
}
