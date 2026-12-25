//! Follow the containing Alfonso's project, never a previous or global scope.

use std::{collections::BTreeMap, time::Instant};

use super::{
    dispatch::{Dispatch, MountedRead, MountedReads, RunUpdate},
    dreamer::{self, Attention, CompactTask},
    memories::{ListLayout, MemoryView, PageKey, PageStore},
    place::Destination,
};
use crate::{
    model::Agent,
    wire::{
        commands::{Failure as CommandFailure, RunReply},
        memories::{self, DreamerStatus, Failure, Read, Stats},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Memories,
    Dreamer,
}

impl Kind {
    fn placement_words(self) -> &'static str {
        match self {
            Self::Memories => "Place this pane in a Fonso’s group to see its project’s memories.",
            Self::Dreamer => "Place this pane in a Fonso’s group to see its project’s dreamer.",
        }
    }

    /// Whose memories, or whose upkeep by the dreamer, the pane shows, for
    /// the corner of its head: the project named as the person knows it,
    /// so a pane in a group says which project it follows.
    pub fn whose(self, project: &str) -> String {
        match self {
            Self::Memories => format!("{project}’s memories"),
            Self::Dreamer => format!("{project}’s upkeep"),
        }
    }
}

/// A read keeps this key from the time it is sent. The project id alone
/// cannot distinguish an old answer if the pane leaves and then returns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    project: String,
    revision: u64,
}

impl Binding {
    pub fn project(&self) -> &str {
        &self.project
    }
}

pub struct Pane {
    kind: Kind,
    revision: u64,
    scope: Option<(Binding, View)>,
    commands: BTreeMap<usize, Dispatch>,
}

pub enum View {
    Memories(Box<PaneMemories>),
    Dreamer(Box<DreamerView>),
}

/// A Memories pane's list: what it shows of its project's memories, and the
/// pages it read for that, which no other list shares.
pub struct PaneMemories {
    pub view: MemoryView,
    pub pages: PageStore,
}

pub enum FirstRead {
    Memories(Read<Stats>),
    Dreamer(Read<DreamerStatus>),
}

impl Pane {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            revision: 0,
            scope: None,
            commands: BTreeMap::new(),
        }
    }

    pub fn show(&mut self, group_alfonso: Option<&Agent>, now: Instant) -> bool {
        self.show_project(
            group_alfonso.and_then(|agent| agent.project_id.as_deref()),
            now,
        )
    }

    fn show_project(&mut self, project: Option<&str>, now: Instant) -> bool {
        let project = project.filter(|project| !project.is_empty());
        if self.binding().map(Binding::project) == project {
            return false;
        }
        for dispatch in self.commands.values_mut() {
            dispatch.show(None, [], now);
        }
        self.revision += 1;
        self.scope = project.map(|project| {
            let binding = Binding {
                project: project.into(),
                revision: self.revision,
            };
            let view = match self.kind {
                Kind::Memories => View::Memories(Box::new(PaneMemories {
                    view: MemoryView::new(PageKey::new(
                        Destination::Project(project.into()).owner(),
                    )),
                    pages: PageStore::default(),
                })),
                Kind::Dreamer => View::Dreamer(Box::new(DreamerView::new(project))),
            };
            (binding, view)
        });
        true
    }

    pub fn placement_words(&self) -> Option<&'static str> {
        self.scope.is_none().then(|| self.kind.placement_words())
    }

    pub fn binding(&self) -> Option<&Binding> {
        self.scope.as_ref().map(|(binding, _)| binding)
    }

    pub fn view(&self) -> Option<&View> {
        self.scope.as_ref().map(|(_, view)| view)
    }

    pub fn view_mut(&mut self, asked: &Binding) -> Option<&mut View> {
        let (current, view) = self.scope.as_mut()?;
        (current == asked).then_some(view)
    }

    pub fn first_read(&self) -> Option<(Binding, FirstRead, MountedRead)> {
        let binding = self.binding()?;
        let owner = Destination::Project(binding.project.clone()).owner();
        let (read, mounted) = match self.kind {
            Kind::Memories => {
                let read = memories::stats(owner.clone());
                let mounted = MountedRead::from_read(&read, owner, None);
                (FirstRead::Memories(read), mounted)
            }
            Kind::Dreamer => {
                let read = memories::dreamer_status(&binding.project);
                let mounted = MountedRead::from_read(&read, owner, None);
                (FirstRead::Dreamer(read), mounted)
            }
        };
        Some((binding.clone(), read, mounted))
    }

    pub fn command_slot(&self, slot: usize) -> Option<&Dispatch> {
        self.binding()?;
        self.commands.get(&slot)
    }

    /// Keep a slot for each separate target shown at the same time. Its
    /// command replies must carry the binding under which they were read.
    pub fn command_slot_mut(&mut self, asked: &Binding, slot: usize) -> Option<&mut Dispatch> {
        (self.binding()? == asked).then(|| self.commands.entry(slot).or_default())
    }

    /// An already sent write still needs its answer after the pane moves.
    /// Dispatch retains the attempt, but cannot restore its hidden preview.
    pub fn apply_run(
        &mut self,
        slot: usize,
        id: &str,
        answer: Result<RunReply, CommandFailure>,
        mounted: &MountedReads,
        now: Instant,
    ) -> RunUpdate {
        self.commands
            .get_mut(&slot)
            .map_or_else(RunUpdate::default, |dispatch| {
                dispatch.apply_run(id, answer, mounted, now)
            })
    }
}

pub const NARROW_MEMORY: ListLayout = ListLayout::Narrow;

pub struct DreamerView {
    project: String,
    status: Option<DreamerStatus>,
    failure: Option<Failure>,
}

impl DreamerView {
    fn new(project: &str) -> Self {
        Self {
            project: project.into(),
            status: None,
            failure: None,
        }
    }

    pub fn apply_status(&mut self, answer: Result<DreamerStatus, Failure>) -> bool {
        match answer {
            Ok(status) if status.project == self.project => {
                self.status = Some(status);
                self.failure = None;
            }
            Ok(_) => return false,
            Err(error) => self.failure = Some(error),
        }
        true
    }

    pub fn failure(&self) -> Option<&Failure> {
        self.failure.as_ref()
    }

    pub fn narrow(&self) -> Option<NarrowDreamer<'_>> {
        self.status.as_ref().map(NarrowDreamer)
    }
}

pub struct NarrowDreamer<'a>(&'a DreamerStatus);

impl<'a> NarrowDreamer<'a> {
    pub fn notice(&self) -> impl Iterator<Item = Attention<'a>> {
        dreamer::attention(self.0)
    }

    pub fn tasks(&self) -> impl Iterator<Item = CompactTask<'a>> {
        dreamer::compact_tasks(self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        gate::{Gate, Press},
        magic_context::{
            dispatch::CommandRead,
            memories::PageStep,
            place::Sight,
            test_support::{listed, only, response},
        },
        model::Model,
        wire::{Op, commands::Preview},
    };
    use serde_json::json;

    fn alfonso(project: Option<&str>) -> Agent {
        let mut agent = Model::sample(0).agents.remove(0);
        agent.project_id = project.map(str::to_owned);
        agent
    }

    /// A pane in a group says in its head's corner whose memories or upkeep
    /// it shows, by the project's name, and says plainly when Magic Context
    /// has no dreamer for that project.
    #[test]
    fn a_pane_says_whose_memories_or_upkeep_it_shows() {
        assert_eq!(
            Kind::Memories.whose("bakery-orders"),
            "bakery-orders’s memories"
        );
        assert_eq!(
            Kind::Dreamer.whose("bakery-orders"),
            "bakery-orders’s upkeep"
        );
        assert_eq!(
            dreamer::unknown_project_words("bakery-orders"),
            "Magic Context has no chat in bakery-orders yet, so there’s no upkeep to show."
        );
    }

    #[test]
    fn both_unplaced_panes_have_words_but_no_reads_or_actions() {
        let now = Instant::now();
        for (kind, words, op) in [
            (
                Kind::Memories,
                "Place this pane in a Fonso’s group to see its project’s memories.",
                Op::McMemoriesStats,
            ),
            (
                Kind::Dreamer,
                "Place this pane in a Fonso’s group to see its project’s dreamer.",
                Op::McDreamerStatus,
            ),
        ] {
            let mut pane = Pane::new(kind);
            assert!(!pane.show(None, now));
            assert_eq!(pane.placement_words(), Some(words));
            assert!(pane.first_read().is_none());
            assert!(pane.show(Some(&alfonso(Some("pj-sample"))), now));
            assert!(pane.placement_words().is_none());
            let (binding, _, first) = pane.first_read().unwrap();
            assert_eq!(first.op, op);
            assert_eq!(binding.project(), "pj-sample");
            assert!(pane.command_slot_mut(&binding, 0).is_some());
            assert!(pane.show(Some(&alfonso(None)), now));
            assert_eq!(pane.placement_words(), Some(words));
            assert!(pane.first_read().is_none());
            assert!(pane.view().is_none());
            assert!(pane.command_slot(0).is_none());
            assert!(pane.command_slot_mut(&binding, 0).is_none());
        }
    }

    #[test]
    fn changing_projects_drops_pick_and_rejects_a_read_from_the_first_visit() {
        let now = Instant::now();
        let mut pane = Pane::new(Kind::Memories);
        let a = alfonso(Some("pj-sample"));
        let b = alfonso(Some("other-project"));
        pane.show(Some(&a), now);
        let old = pane.binding().unwrap().clone();
        let Some(View::Memories(list)) = pane.view_mut(&old) else {
            panic!("expected memories")
        };
        let PaneMemories { view, pages } = &mut **list;
        let start = view.begin_page(pages, None, PageStep::Start).unwrap();
        let page = start
            .read()
            .decode(&response(fixture!(
                "mc-app-read-samples-v26/memories-page.json"
            )))
            .unwrap()
            .data;
        let id = page.memories[0].id;
        assert!(pages.apply_page(&start, Ok(page.clone())));
        view.toggle_pick(id, pages);
        view.open(id);
        assert_eq!(view.picked(), [id]);
        assert!(view.detail_read().is_some());
        let late = view.begin_page(pages, None, PageStep::Refresh).unwrap();

        assert!(pane.show(Some(&b), now));
        let Some(View::Memories(list)) = pane.view() else {
            panic!("expected memories")
        };
        let view = &list.view;
        assert_eq!(view.key().owner.owner.as_deref(), Some("other-project"));
        assert!(view.picked().is_empty());
        assert!(view.detail_read().is_none());
        assert!(view.page(&list.pages, None).is_none());
        assert!(pane.show(Some(&a), now));
        let returned = pane.binding().unwrap().clone();
        assert_eq!(old.project(), returned.project());
        let Some(View::Memories(list)) = pane.view_mut(&returned) else {
            panic!("expected memories")
        };
        let PaneMemories { view, pages } = &mut **list;
        let start = view.begin_page(pages, None, PageStep::Start).unwrap();
        assert!(pages.apply_page(&start, Err(Failure::Transport("connection lost".into()))));
        let fresh = view.begin_page(pages, None, PageStep::Refresh).unwrap();
        assert_eq!(late.key(), start.key());
        assert_eq!(late.read().params(), fresh.read().params());
        assert!(
            pane.view_mut(&old).is_none(),
            "a late read from the first A must not reach the new A"
        );
        let Some(View::Memories(list)) = pane.view_mut(&returned) else {
            panic!("expected memories")
        };
        assert!(list.pages.apply_page(&fresh, Ok(page)));
    }

    fn begin_task(
        pane: &mut Pane,
        binding: &Binding,
        now: Instant,
    ) -> (
        crate::wire::commands::AppPreviewRequest,
        crate::wire::commands::PreviewRead,
    ) {
        let dispatch = pane.command_slot_mut(binding, 0).unwrap();
        let (target, params) = dreamer::run_now(binding.project(), "classify-memories");
        let CommandRead::List(list) = only(dispatch.show(Some(target), [params.clone()], now))
        else {
            panic!("expected a fresh list")
        };
        let CommandRead::Preview(asked) =
            only(dispatch.apply_list(list, Ok(listed(&["dreamer_run_now"])), now))
        else {
            panic!("expected a fresh preview")
        };
        (params, asked)
    }

    #[test]
    fn rebinding_hides_old_previews_and_keeps_already_sent_runs() {
        let now = Instant::now();
        let mut pane = Pane::new(Kind::Dreamer);
        let a = alfonso(Some("pj-sample"));
        pane.show(Some(&a), now);
        let (old, _, first) = pane.first_read().unwrap();
        let (params, asked) = begin_task(&mut pane, &old, now);
        let available: Preview = serde_json::from_str(fixture!(
            "mc-user-commands-samples-v4/dreamer-run-now-preview.json"
        ))
        .unwrap();
        let dispatch = pane.command_slot_mut(&old, 0).unwrap();
        dispatch.apply_preview(&asked, Ok(available.clone()));
        let control = dispatch.control(&params).unwrap();
        let run = dispatch
            .press(&control, Press::Direct, &mut Gate::settled(now), now)
            .unwrap();

        pane.show(Some(&alfonso(Some("other-project"))), now);
        assert!(
            pane.command_slot(0).unwrap().list().is_none(),
            "changing projects must hide the old list"
        );
        assert!(pane.command_slot(0).unwrap().control(&params).is_none());
        assert!(pane.command_slot_mut(&old, 0).is_none());
        let answer: RunReply = serde_json::from_str(fixture!(
            "mc-user-commands-samples-v4/dreamer-run-now-run.json"
        ))
        .unwrap();
        let update = pane.apply_run(
            0,
            &run.request_id,
            Ok(answer),
            &MountedReads(vec![first.clone()]),
            now,
        );
        assert_eq!(
            update.rereads,
            [first],
            "a sent run still completes even when only another surface shows that project"
        );

        pane.show(Some(&a), now);
        let returned = pane.binding().unwrap().clone();
        let (params, current) = begin_task(&mut pane, &returned, now);
        let dispatch = pane.command_slot_mut(&returned, 0).unwrap();
        dispatch.apply_preview(&asked, Ok(available.clone()));
        assert!(
            dispatch.control(&params).is_none(),
            "the old preview cannot ready the new control"
        );
        dispatch.apply_preview(&current, Ok(available));
        assert!(dispatch.control(&params).is_some());
    }

    #[test]
    fn narrow_panes_keep_memory_words_and_importance_and_one_line_per_task() {
        let now = Instant::now();
        let agent = alfonso(Some("pj-sample"));
        let mut memory = Pane::new(Kind::Memories);
        memory.show(Some(&agent), now);
        let binding = memory.binding().unwrap().clone();
        let Some(View::Memories(list)) = memory.view_mut(&binding) else {
            panic!("expected memories")
        };
        let PaneMemories { view, pages } = &mut **list;
        let asked = view.begin_page(pages, None, PageStep::Start).unwrap();
        let page = asked
            .read()
            .decode(&response(fixture!(
                "mc-app-read-samples-v26/memories-page.json"
            )))
            .unwrap()
            .data;
        assert!(pages.apply_page(&asked, Ok(page)));
        let sight = Sight {
            visible: 0..1,
            padding: 0,
        };
        let (_, row) = view
            .page(pages, None)
            .unwrap()
            .near(&sight, NARROW_MEMORY)
            .unwrap()
            .next()
            .unwrap();
        assert!(!row.words.is_empty());
        assert!(row.importance.is_some());
        assert_eq!(row.mark, None);

        let mut dreamer = Pane::new(Kind::Dreamer);
        dreamer.show(Some(&agent), now);
        let (binding, FirstRead::Dreamer(asked), mounted) = dreamer.first_read().unwrap() else {
            panic!("expected dreamer.status")
        };
        assert_eq!(mounted.params, json!({"project":"pj-sample"}));
        let Some(View::Dreamer(view)) = dreamer.view_mut(&binding) else {
            panic!("expected dreamer")
        };
        assert!(view.narrow().is_none());
        let answer = asked
            .decode(&response(fixture!(
                "mc-app-read-samples-v26/dreamer-status.json"
            )))
            .unwrap()
            .data;
        assert!(view.apply_status(Ok(answer)));
        let narrow = view.narrow().unwrap();
        assert_eq!(
            narrow.notice().map(Attention::words).collect::<Vec<_>>(),
            [
                "Compress cues failed on its last run. It tries again at its next scheduled time.",
                "Classify memories is already running.",
            ]
        );
        let rows: Vec<_> = narrow
            .tasks()
            .map(|row| (row.name, row.state.words()))
            .collect();
        assert_eq!(
            rows,
            [
                ("Classify memories".into(), Some("Running")),
                ("Compress cues".into(), Some("Failed"))
            ]
        );
        assert!(view.apply_status(Err(Failure::Transport("connection lost".into()))));
        assert!(view.failure().is_some());
        assert_eq!(view.narrow().unwrap().tasks().count(), 2);
    }
}
