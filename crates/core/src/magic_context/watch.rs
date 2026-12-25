//! Watch scope and reload rules for the Magic Context reads a window shows.

use serde_json::Value;

use super::dispatch::{MountedRead, MountedReads};
use crate::wire::{
    Op,
    context::{SessionRef, WatchChange, WatchNotice, WatchOwners, watch_params},
    memories::Level,
};

const MAX_WATCHED: usize = 32;

/// What the window shows on this daemon connection, in display order.
#[derive(Default)]
pub struct WatchView<'a> {
    /// Either the You page or a pane showing You.
    pub you_visible: bool,
    pub picked_project: Option<&'a str>,
    pub pane_projects: &'a [String],
    pub visible_projects: &'a [String],
    pub workspaces: &'a [String],
    /// The sessions shown by the window's existing session readers.
    pub existing_sessions: &'a [SessionRef],
}

#[derive(Default)]
struct Scope {
    sessions: Vec<SessionRef>,
    owners: WatchOwners,
}

fn first_distinct<T: PartialEq>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut held = Vec::new();
    for item in items {
        if !held.contains(&item) {
            held.push(item);
            if held.len() == MAX_WATCHED {
                break;
            }
        }
    }
    held
}

fn same_members<T: PartialEq>(a: &[T], b: &[T]) -> bool {
    a.len() == b.len() && a.iter().all(|member| b.contains(member))
}

impl Scope {
    fn for_view(view: &WatchView<'_>) -> Self {
        Self {
            sessions: first_distinct(view.existing_sessions.iter())
                .into_iter()
                .cloned()
                .collect(),
            owners: WatchOwners {
                projects: first_distinct(
                    view.picked_project.into_iter().chain(
                        view.pane_projects
                            .iter()
                            .chain(view.visible_projects)
                            .map(String::as_str),
                    ),
                )
                .into_iter()
                .map(str::to_owned)
                .collect(),
                workspaces: first_distinct(view.workspaces)
                    .into_iter()
                    .cloned()
                    .collect(),
                global: view.you_visible,
            },
        }
    }

    fn empty(&self) -> bool {
        self.sessions.is_empty() && self.owners == WatchOwners::default()
    }

    fn same_members(&self, other: &Self) -> bool {
        self.owners.global == other.owners.global
            && same_members(&self.owners.projects, &other.owners.projects)
            && same_members(&self.owners.workspaces, &other.owners.workspaces)
            && same_members(&self.sessions, &other.sessions)
    }

    fn restrict(&self, mut change: WatchChange) -> Option<WatchChange> {
        match &mut change {
            WatchChange::Resync(watched) | WatchChange::Changes(watched) => {
                watched.sessions.retain(|s| self.sessions.contains(s));
                if let Some(projects) = &mut watched.projects {
                    projects.retain(|id| self.owners.projects.contains(id));
                }
                if let Some(workspaces) = &mut watched.workspaces {
                    workspaces.retain(|id| self.owners.workspaces.contains(id));
                }
                if !self.owners.global {
                    watched.global = None;
                }
            }
            WatchChange::Memories { level, owner } => {
                let watched = match level {
                    Level::Project => self.owners.projects.contains(owner),
                    Level::Workspace => self.owners.workspaces.contains(owner),
                    Level::Global => self.owners.global,
                };
                if !watched {
                    return None;
                }
            }
            WatchChange::Dreamer { project } | WatchChange::Notes { project, .. } => {
                if !self.owners.projects.contains(project) {
                    return None;
                }
            }
            WatchChange::Other => return None,
        }
        Some(change)
    }
}

/// A subscription's generation and the exact `context.watch` arguments.
#[derive(Debug, PartialEq, Eq)]
pub struct Subscription {
    pub generation: u64,
    pub params: Value,
}

/// The source closes its old stream before opening a replacement. It tags
/// each notice with the generation of the stream that sent it.
#[derive(Debug, PartialEq, Eq)]
pub enum WatchAction {
    Start(Subscription),
    Replace(Subscription),
    Stop,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Update {
    pub action: Option<WatchAction>,
    pub reads: Vec<MountedRead>,
}

/// One coordinator per window and daemon connection. The local watch covers
/// the place, its panes and local sessions; paired computers watch their own
/// sessions on their own connections. The source owns the stream and each
/// read's last good value, which is not cleared when a row leaves the scope.
#[derive(Default)]
pub struct Watch {
    scope: Scope,
    cursor: Option<String>,
    generation: u64,
}

impl Watch {
    /// Reconcile the watch with what is shown now. A project row catches up
    /// when admitted to the watch.
    /// In an unchanged view there is no timer and nothing to send.
    pub fn update(&mut self, view: WatchView<'_>, mounted: &MountedReads) -> Update {
        let scope = Scope::for_view(&view);
        let mut reads: Vec<MountedRead> = Vec::new();
        for read in &mounted.0 {
            let Some(owner) = &read.owner else { continue };
            let Some(project) = owner.owner.as_deref() else {
                continue;
            };
            if owner.level != Level::Project {
                continue;
            }
            let due = match read.op {
                Op::McMemoriesStats | Op::McDreamerStatus => {
                    view.visible_projects.iter().any(|id| id == project)
                        && scope.owners.projects.iter().any(|id| id == project)
                        && !self.scope.owners.projects.iter().any(|id| id == project)
                }
                _ => false,
            };
            if due
                && !reads
                    .iter()
                    .any(|old| old.op == read.op && old.params == read.params)
            {
                reads.push(read.clone());
            }
        }

        let action = if self.scope.same_members(&scope) {
            None
        } else {
            self.generation += 1;
            let old = std::mem::replace(&mut self.scope, scope);
            Some(if self.scope.empty() {
                WatchAction::Stop
            } else {
                let subscription = Subscription {
                    generation: self.generation,
                    params: watch_params(
                        &self.scope.sessions,
                        &self.scope.owners,
                        self.cursor.as_deref(),
                    ),
                };
                if old.empty() {
                    WatchAction::Start(subscription)
                } else {
                    WatchAction::Replace(subscription)
                }
            })
        };
        Update { action, reads }
    }

    /// Hints do not carry row data. Reuse the same mounted-read selector as
    /// an answered command, but only for the current subscription's scope.
    pub fn notice(
        &mut self,
        generation: u64,
        notice: WatchNotice,
        mounted: &MountedReads,
    ) -> Vec<MountedRead> {
        if generation != self.generation || self.scope.empty() {
            return Vec::new();
        }
        self.cursor = Some(notice.cursor);
        self.scope
            .restrict(notice.change)
            .map_or_else(Vec::new, |change| mounted.for_hint(&change))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{
        context::watch_notice,
        memories::{self, MemoryFilter, NoteFilter, Owner, Paging},
    };
    use serde_json::json;

    const PROJECT: &str = "pj-sample";
    const OTHER_PROJECT: &str = "pj-other";

    fn project(id: &str) -> Owner {
        Owner {
            level: Level::Project,
            owner: Some(id.into()),
        }
    }

    fn global() -> Owner {
        Owner {
            level: Level::Global,
            owner: None,
        }
    }

    fn session(id: &str) -> SessionRef {
        SessionRef {
            harness: "opencode2".into(),
            runner: "thalamus-harness".into(),
            session: id.into(),
        }
    }

    fn session_args(id: &str) -> Value {
        json!({"harness":"opencode2","runner":"thalamus-harness","session":id})
    }

    fn stats(id: &str) -> MountedRead {
        let owner = project(id);
        MountedRead::from_read(&memories::stats(owner.clone()), owner, None)
    }

    fn status(id: &str) -> MountedRead {
        MountedRead::from_read(&memories::dreamer_status(id), project(id), None)
    }

    fn session_states(id: &str) -> MountedRead {
        MountedRead {
            op: Op::McContextStates,
            params: json!({"session":session(id),"message_ids":["m-1"],"if_version":"v1"}),
            owner: None,
            session: Some(session(id)),
            place: None,
        }
    }

    fn notes(id: &str) -> MountedRead {
        let chat = session(id);
        let filter = NoteFilter {
            session: Some(chat.clone()),
            status: Some("pending".into()),
            ..Default::default()
        };
        MountedRead::from_read(
            &memories::notes(
                PROJECT,
                filter,
                Paging {
                    limit: Some(12),
                    cursor: None,
                },
            ),
            project(PROJECT),
            Some(chat),
        )
    }

    fn calls(reads: Vec<MountedRead>) -> Vec<(Op, Value)> {
        reads
            .into_iter()
            .map(|read| (read.op, read.params))
            .collect()
    }

    fn started(update: Update) -> Subscription {
        let Some(WatchAction::Start(subscription)) = update.action else {
            panic!("expected one new watch, got {:?}", update.action);
        };
        subscription
    }

    fn sample(sample: &str) -> (Value, WatchNotice) {
        let sample: Value = serde_json::from_str(sample).unwrap();
        assert_eq!(sample["request"]["method"], "context.watch");
        let notice = watch_notice(&serde_json::to_vec(&sample["response"]).unwrap()).unwrap();
        (sample["request"]["params"].clone(), notice)
    }

    fn hint(result: Value) -> WatchNotice {
        watch_notice(&serde_json::to_vec(&json!({"result":result})).unwrap()).unwrap()
    }

    #[test]
    fn all_hints_read_only_what_the_picked_project_or_its_left_row_shows() {
        let owner = project(PROJECT);
        let states_call = (
            Op::McContextStates,
            json!({"session":session_args("s"),"message_ids":["m-1"],"if_version":"v1"}),
        );
        let status_call = (Op::McDreamerStatus, json!({"project":"pj-sample"}));
        let stats_call = (
            Op::McMemoriesStats,
            json!({"level":"project","owner":"pj-sample"}),
        );
        let global_stats_call = (Op::McMemoriesStats, json!({"level":"global"}));
        let observations_call = (Op::McObservationsPage, json!({"limit":9}));
        let memory_view_calls = [
            (
                Op::McMemoriesPage,
                json!({"level":"project","owner":"pj-sample","status":"live","category":"work","text":"release","limit":25}),
            ),
            (Op::McMemoriesGet, json!({"id":7})),
        ];
        for picked in [true, false] {
            let rows = [PROJECT.into(), OTHER_PROJECT.into()];
            let existing = [session("s"), session("a-second-chat")];
            let mut watch = Watch::default();
            let mut mounted = MountedReads(vec![
                stats(PROJECT),
                stats(OTHER_PROJECT),
                stats(PROJECT), // The count is also mounted in another surface.
                status(PROJECT),
                status(OTHER_PROJECT),
                session_states("s"),
                session_states("a-second-chat"),
                MountedRead::from_read(&memories::stats(global()), global(), None),
                MountedRead::from_read(
                    &memories::observations(Paging {
                        limit: Some(9),
                        cursor: None,
                    }),
                    global(),
                    None,
                ),
            ]);
            if picked {
                let page = memories::page(
                    owner.clone(),
                    MemoryFilter {
                        status: Some("live".into()),
                        category: Some("work".into()),
                        text: Some("release".into()),
                    },
                    Paging {
                        limit: Some(25),
                        cursor: None,
                    },
                );
                mounted.0.extend([
                    MountedRead::from_read(&page, owner.clone(), None),
                    MountedRead::from_read(&memories::get(7), owner.clone(), None),
                    MountedRead::from_read(&page, owner.clone(), None),
                ]);
            }
            let view = WatchView {
                picked_project: Some(if picked { PROJECT } else { OTHER_PROJECT }),
                visible_projects: &rows,
                existing_sessions: &existing,
                you_visible: true,
                ..Default::default()
            };
            let watch_id = started(watch.update(view, &mounted)).generation;
            let mut memory_calls = vec![stats_call.clone()];
            let mut owner_resync = vec![
                stats_call.clone(),
                status_call.clone(),
                global_stats_call.clone(),
                observations_call.clone(),
            ];
            if picked {
                memory_calls.extend(memory_view_calls.clone());
                owner_resync.extend(memory_view_calls.clone());
            }
            let from_wire = [
                (
                    "session resync",
                    sample(fixture!("mc-app-read-samples-v26/watch.json")).1,
                    vec![states_call.clone()],
                ),
                (
                    "owner resync",
                    sample(fixture!("mc-app-read-samples-v26/watch-owners.json")).1,
                    owner_resync,
                ),
                (
                    "memories",
                    sample(fixture!("mc-app-read-samples-v26/watch-memories.json")).1,
                    memory_calls,
                ),
                (
                    "dreamer",
                    sample(fixture!("mc-app-read-samples-v26/watch-dreamer.json")).1,
                    vec![status_call.clone()],
                ),
                (
                    "notes",
                    sample(fixture!("mc-app-read-samples-v26/watch-notes.json")).1,
                    vec![],
                ),
                (
                    "session change",
                    hint(json!({"kind":"changes","cursor":"abc:2","sessions":[session_args("s")]})),
                    vec![states_call.clone()],
                ),
                (
                    "unshown project",
                    hint(
                        json!({"kind":"memories","cursor":"abc:3","level":"project","owner":"pj-hidden"}),
                    ),
                    vec![],
                ),
                (
                    "global memories",
                    hint(
                        json!({"kind":"memories","cursor":"abc:4","level":"global","owner":"self"}),
                    ),
                    vec![global_stats_call.clone(), observations_call.clone()],
                ),
                (
                    "unknown hint",
                    hint(json!({"kind":"future-hint","cursor":"abc:5"})),
                    vec![],
                ),
            ];
            for (name, notice, expected) in from_wire {
                assert_eq!(
                    calls(watch.notice(watch_id, notice, &mounted)),
                    expected,
                    "{name}, project picked: {picked}"
                );
            }
        }
    }

    #[test]
    fn a_notes_hint_refreshes_the_mounted_open_chat_and_page() {
        let owner = project(PROJECT);
        let list = memories::sessions(
            PROJECT,
            memories::SessionFilter {
                harness: Some("opencode2".into()),
                preset: None,
            },
            Paging {
                limit: Some(20),
                cursor: None,
            },
        );
        let list = MountedRead::from_read(&list, owner.clone(), None);
        let facts = memories::facts(
            PROJECT,
            Paging {
                limit: Some(15),
                cursor: None,
            },
        );
        let shown = MountedReads(vec![
            list.clone(),
            notes("s"),
            notes("a-second-chat"),
            notes("s"),
            list,
            MountedRead::from_read(&facts, owner, None),
        ]);
        let existing = [session("s")];
        let view = || WatchView {
            picked_project: Some(PROJECT),
            existing_sessions: &existing,
            ..Default::default()
        };
        let mut watch = Watch::default();
        let watch_id = started(watch.update(view(), &shown)).generation;
        let page_call = (
            Op::McSessionsPage,
            json!({"project":"pj-sample","harness":"opencode2","limit":20}),
        );
        assert_eq!(watch.update(view(), &shown), Update::default());

        let notice = sample(fixture!("mc-app-read-samples-v26/watch-notes.json")).1;
        assert_eq!(
            calls(watch.notice(watch_id, notice, &shown)),
            [
                page_call.clone(),
                (
                    Op::McNotesPage,
                    json!({"project":"pj-sample","session":session_args("s"),"status":"pending","limit":12})
                ),
            ]
        );
        let notice = hint(
            json!({"kind":"notes","cursor":"abc:2","project":"pj-sample","session":{
                "harness":"opencode2","runner":"other-runner","session":"s"
            }}),
        );
        assert_eq!(
            calls(watch.notice(watch_id, notice, &shown)).as_slice(),
            std::slice::from_ref(&page_call)
        );

        let notice = sample(fixture!("mc-app-read-samples-v26/watch-memories.json")).1;
        assert_eq!(
            calls(watch.notice(watch_id, notice, &shown)),
            [(Op::McFactsPage, json!({"project":"pj-sample","limit":15})),]
        );
        assert_eq!(
            watch.update(view(), &MountedReads::default()),
            Update::default()
        );
    }

    #[test]
    fn a_dreamer_hint_reads_the_shown_run_list_and_open_run_once() {
        let owner = project(PROJECT);
        let runs = memories::dreamer_runs(
            PROJECT,
            Some("classify-memories"),
            Paging {
                limit: Some(8),
                cursor: Some("next-run".into()),
            },
        );
        let run = MountedRead::from_read(&memories::dreamer_run(7), owner.clone(), None);
        let shown = MountedReads(vec![
            status(PROJECT),
            status(OTHER_PROJECT),
            MountedRead::from_read(&runs, owner, None),
            run.clone(),
            run,
            stats(PROJECT),
        ]);
        let mut watch = Watch::default();
        let watch_id = started(watch.update(
            WatchView {
                picked_project: Some(PROJECT),
                ..Default::default()
            },
            &shown,
        ))
        .generation;
        let notice = sample(fixture!("mc-app-read-samples-v26/watch-dreamer.json")).1;
        assert_eq!(
            calls(watch.notice(watch_id, notice, &shown)),
            [
                (Op::McDreamerStatus, json!({"project":"pj-sample"})),
                (
                    Op::McDreamerRuns,
                    json!({"project":"pj-sample","task":"classify-memories","limit":8,"cursor":"next-run"})
                ),
                (Op::McDreamerRun, json!({"id":7})),
            ]
        );
    }

    #[test]
    fn scroll_replaces_one_bounded_watch_and_catches_up_the_admitted_row_once() {
        fn view<'a>(rows: &'a [String], panes: &'a [String]) -> WatchView<'a> {
            WatchView {
                picked_project: Some("p20"),
                pane_projects: panes,
                visible_projects: rows,
                ..Default::default()
            }
        }
        let projects: Vec<_> = (0..33).map(|id| format!("p{id:02}")).collect();
        let panes = ["p31".into(), "p30".into(), "p20".into()];
        let mut mounted = MountedReads(projects.iter().map(|id| stats(id)).collect());
        mounted.0.extend([status("p32"), stats("p32")]);
        let mut watch = Watch::default();
        let initial = watch.update(view(&projects, &panes), &mounted);
        assert_eq!(
            calls(initial.reads.clone()),
            (0..32)
                .map(|id| (
                    Op::McMemoriesStats,
                    json!({"level":"project","owner":format!("p{id:02}")})
                ))
                .collect::<Vec<_>>(),
            "an out-of-scope row is not read"
        );
        let first = started(initial);
        let mut wanted = vec!["p20".to_owned(), "p31".to_owned(), "p30".to_owned()];
        wanted.extend((0..30).filter(|id| *id != 20).map(|id| format!("p{id:02}")));
        assert_eq!(first.params, json!({"projects":wanted}));
        assert_eq!(
            watch.update(view(&projects, &panes), &mounted),
            Update::default()
        );
        let outside =
            hint(json!({"kind":"memories","cursor":"abc:1","level":"project","owner":"p32"}));
        assert!(watch.notice(first.generation, outside, &mounted).is_empty());

        let update = watch.update(view(&projects[1..], &panes), &mounted);
        let Some(WatchAction::Replace(next)) = update.action else {
            panic!("scroll must replace the watch, not start a parallel stream");
        };
        assert_ne!(next.generation, first.generation);
        wanted.remove(3);
        wanted.push("p32".into());
        assert_eq!(next.params, json!({"projects":wanted,"cursor":"abc:1"}));
        assert_eq!(
            calls(update.reads),
            [
                (
                    Op::McMemoriesStats,
                    json!({"level":"project","owner":"p32"})
                ),
                (Op::McDreamerStatus, json!({"project":"p32"})),
            ],
            "only the newly admitted row is read, once per mounted request"
        );

        let delayed =
            hint(json!({"kind":"memories","cursor":"old:9","level":"project","owner":"p32"}));
        assert!(
            watch.notice(first.generation, delayed, &mounted).is_empty(),
            "a reply from a replaced stream must not reload the new view"
        );
        let current =
            hint(json!({"kind":"memories","cursor":"abc:2","level":"project","owner":"p32"}));
        assert_eq!(
            calls(watch.notice(next.generation, current, &mounted)),
            [(
                Op::McMemoriesStats,
                json!({"level":"project","owner":"p32"})
            ),]
        );
        let delayed =
            hint(json!({"kind":"memories","cursor":"old:10","level":"project","owner":"p32"}));
        assert!(watch.notice(first.generation, delayed, &mounted).is_empty());
        for _ in 0..10 {
            assert_eq!(
                watch.update(view(&projects[1..], &panes), &mounted),
                Update::default(),
                "holding a watch does not poll"
            );
        }
        let reversed: Vec<_> = projects[1..].iter().rev().cloned().collect();
        assert_eq!(
            watch.update(view(&reversed, &panes), &mounted),
            Update::default(),
            "changing only the order does not replace the watch"
        );
        let update = watch.update(view(&projects, &panes), &mounted);
        let Some(WatchAction::Replace(back)) = update.action else {
            panic!("returning to the previous rows replaces the watch");
        };
        assert_eq!(
            back.params["cursor"], "abc:2",
            "a delayed notice cannot overwrite the current cursor"
        );
        assert_eq!(
            calls(update.reads),
            [(
                Op::McMemoriesStats,
                json!({"level":"project","owner":"p00"})
            )]
        );
    }

    #[test]
    fn one_watch_has_separate_session_and_workspace_limits_plus_global() {
        let sessions: Vec<_> = [session("existing"), session("v-3")]
            .into_iter()
            .chain((0..33).map(|id| session(&format!("v-{id}"))))
            .collect();
        let mut workspaces: Vec<_> = (0..33).map(|id| format!("w-{id}")).collect();
        workspaces.insert(1, "w-0".into());
        let rows = [PROJECT.into()];
        let workspace_read = |id: &str| {
            let owner = Owner {
                level: Level::Workspace,
                owner: Some(id.into()),
            };
            MountedRead::from_read(&memories::stats(owner.clone()), owner, None)
        };
        let shown = MountedReads(vec![
            session_states("existing"),
            session_states("v-32"),
            workspace_read("w-0"),
            workspace_read("w-32"),
        ]);
        let mut watch = Watch::default();
        let start = started(watch.update(
            WatchView {
                existing_sessions: &sessions,
                visible_projects: &rows,
                workspaces: &workspaces,
                you_visible: true,
                ..Default::default()
            },
            &shown,
        ));
        let wanted_sessions: Vec<_> = [session_args("existing"), session_args("v-3")]
            .into_iter()
            .chain(
                (0..31)
                    .filter(|id| *id != 3)
                    .map(|id| session_args(&format!("v-{id}"))),
            )
            .collect();
        assert_eq!(
            start.params,
            json!({
                "sessions":wanted_sessions, "projects":["pj-sample"],
                "workspaces":(0..32).map(|id| format!("w-{id}")).collect::<Vec<_>>(), "global":true,
            })
        );
        let notice = hint(json!({"kind":"resync","cursor":"abc:8",
            "sessions":[session_args("existing"),session_args("v-32")], "workspaces":["w-0","w-32"]
        }));
        assert_eq!(
            calls(watch.notice(start.generation, notice, &shown)),
            [
                (
                    Op::McContextStates,
                    json!({"session":session_args("existing"),"message_ids":["m-1"],"if_version":"v1"})
                ),
                (
                    Op::McMemoriesStats,
                    json!({"level":"workspace","owner":"w-0"})
                ),
            ]
        );
        assert_eq!(
            watch
                .update(WatchView::default(), &MountedReads::default())
                .action,
            Some(WatchAction::Stop)
        );
        assert_eq!(
            watch.update(WatchView::default(), &MountedReads::default()),
            Update::default()
        );
        let restart = started(watch.update(
            WatchView {
                you_visible: true,
                ..Default::default()
            },
            &MountedReads::default(),
        ));
        assert_eq!(restart.params, json!({"global":true,"cursor":"abc:8"}));
    }

    #[test]
    fn a_named_workspace_is_watched_and_its_notice_reads_only_its_memories() {
        let (params, notice) = sample(fixture!(
            "mc-app-read-samples-v41/watch-workspace-memories.json"
        ));
        let owner = Owner {
            level: Level::Workspace,
            owner: Some("studio".into()),
        };
        let page = memories::page(owner.clone(), MemoryFilter::default(), Paging::default());
        let shown = MountedReads(vec![
            stats(PROJECT),
            MountedRead::from_read(&memories::stats(owner.clone()), owner.clone(), None),
            MountedRead::from_read(&page, owner.clone(), None),
            MountedRead::from_read(&memories::get(902), owner, None),
            MountedRead::from_read(&memories::stats(global()), global(), None),
        ]);
        let mut watch = Watch::default();
        let start = started(watch.update(
            WatchView {
                picked_project: Some(PROJECT),
                workspaces: &["studio".into()],
                you_visible: true,
                ..Default::default()
            },
            &shown,
        ));
        assert_eq!(start.params, params);
        assert_eq!(
            calls(watch.notice(start.generation, notice, &shown)),
            [
                (
                    Op::McMemoriesStats,
                    json!({"level":"workspace","owner":"studio"})
                ),
                (
                    Op::McMemoriesPage,
                    json!({"level":"workspace","owner":"studio"})
                ),
                (Op::McMemoriesGet, json!({"id":902})),
            ]
        );
    }

    #[test]
    fn session_only_and_owner_only_watch_arguments_match_the_recordings() {
        let empty = MountedReads::default();
        let sessions = [session("s")];
        let (_, notice) = sample(fixture!("mc-app-read-samples-v26/watch.json"));
        let mut watch = Watch::default();
        let start = started(watch.update(
            WatchView {
                existing_sessions: &sessions,
                ..Default::default()
            },
            &empty,
        ));
        assert_eq!(
            start.params,
            sample(fixture!("mc-app-read-samples-v26/watch.json")).0
        );
        assert!(watch.notice(start.generation, notice, &empty).is_empty());

        let mut watch = Watch::default();
        let start = started(watch.update(
            WatchView {
                picked_project: Some(PROJECT),
                you_visible: true,
                ..Default::default()
            },
            &empty,
        ));
        assert_eq!(
            start.params,
            sample(fixture!("mc-app-read-samples-v26/watch-owners.json")).0
        );
    }
}
