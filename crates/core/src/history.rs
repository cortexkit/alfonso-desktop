//! Back and forward through the places a window showed, as in a browser.
//!
//! A window's place is the view it shows, the Alfonso each of that view's
//! groups shows, the tab each of its panes that hold tabs shows, and its
//! stack of reading dialogs. Opening or closing a
//! reading is a step: a question, a document, a worker transcript, a run
//! chart, the notices panel, a call, a conversation between Alfonsos, the
//! words a chat card is about, what was said on a voice call, a room, an
//! Alfonso's details, a part of a session's context (such as a request's tool
//! definitions), one step of a chat, the modules' health report, one of an
//! Alfonso's notes, a Usage account, or what waits in an Alfonso's newer plan.
//! So is showing a question's attached file in place of its details, moving to another view,
//! showing another Alfonso in a group or showing another of a pane's tabs,
//! and switching the Analytics tab, or opening Runs from Explore, in this
//! window (another window switching the shared tab is no step here).
//! Switching one pane's tabs again and again, with no other step between,
//! is one step, so going back shows the tab the pane had before the
//! switching began. Moving the pick inside a reading
//! (to another tool, step, note or artifact of a list) is not a step, but
//! the place keeps the pick, so going back or forward shows it again.
//! In Settings, another page, another scope, a map entry opened or closed
//! and a search begun or ended are steps, and the row the window is at
//! comes back with its place ([`crate::panes::settings::navigation`]).
//! Forms, action dialogs and pickers are not saved: going back must
//! never reopen an unfinished action. While one is open, history waits for
//! the person to close it, so navigation cannot discard unfinished input. A
//! reading with one of its own forms open (Rename in an Alfonso's details,
//! say) counts as a form until that form closes.
//! Some other changes are not steps: focus moving between groups that already show their Alfonsos,
//! adding or removing a group, which changes the view's shape rather than
//! where the person is, a change to the tabs a pane holds, and the Alfonso
//! in focus changing in another window. A pane closed since a step was
//! taken leaves that step, and a step that only switched its tabs is gone.
//!
//! Each window keeps its own history, while it is open; going back after a
//! new step drops the steps that were ahead, as a browser does.

/// Moves back or forward through saved window places.
pub const HISTORY_HINT: (&[&str], &str) = (
    if cfg!(target_os = "macos") {
        &["⌘[", "⌘]"]
    } else {
        &["Alt+←", "Alt+→"]
    },
    "Back or forward",
);

/// What the document reader shows, without its window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Document {
    /// A file on this computer, at `line` (from 1) when a link names one.
    /// `from` is the session whose transcript held the link, named by the
    /// agent program that runs it (such as `opencode`) and its id there;
    /// Prefrontal needs it to show an HTML file as that session's page.
    File {
        /// The path on this computer.
        path: String,
        /// The link's line number, when given.
        line: Option<u32>,
        /// The last line of an explicit range, inclusive.
        last_line: Option<u32>,
        /// The chat where the link appeared, if known.
        from: Option<(String, String)>,
    },
    /// A file that words from another computer named by its path there. The
    /// app can't read it, and what is at that path on this computer is
    /// another file, so nothing is done with the path but to copy it.
    Elsewhere {
        /// The path on that computer.
        path: String,
        /// That computer's name as shown, when it has one.
        computer: Option<String>,
    },
    /// An artifact by its id.
    Artifact {
        /// The stored artifact's id.
        id: String,
    },
    /// The file attached to question `ask` at `index` among its attachments,
    /// stored as artifact `artifact`.
    Attachment {
        /// The ask that carries this file.
        ask: String,
        /// The file's position among the ask's attachments.
        index: usize,
        /// The stored copy of the file.
        artifact: String,
        /// The title of the attachment.
        title: String,
        /// The file's media type, when given.
        mime: Option<String>,
        /// The original path, only for copying; opening still uses the stored bytes.
        source_path: Option<String>,
    },
    /// A file a message in chat `chat` carries, read from Occipital by its
    /// digest.
    ChatFile {
        /// The program that runs the chat and the chat's id.
        chat: (String, String),
        /// The digest that names the file in the chat's store.
        sha256: String,
        /// The name the message gave the file.
        name: String,
        /// The file's media type, when given.
        mime: Option<String>,
    },
    /// A change set an agent sent with `say`: the record its card was drawn
    /// from, whose `artifact` holds the unified diff the reader reads.
    Changes {
        /// The record from the change card.
        media: Box<crate::wire::transcript::SayMedia>,
    },
    /// A file this app holds itself, such as an image staged for a message
    /// or one it sent, shown from its bytes.
    Held {
        /// Preserve a stored file's known kind across Back and Forward. Its
        /// name and media type need not say what it is, and the Artifacts
        /// list may no longer contain it when the reader reopens.
        known: Option<crate::wire::artifacts::Kind>,
        /// The held file's name.
        name: String,
        /// The held file's media type.
        mime: String,
        /// The contents held by the app.
        bytes: std::sync::Arc<[u8]>,
    },
}

/// A transcript from work an Alfonso delegated.
#[derive(Clone, Debug)]
pub struct WorkReading {
    pub agent: String,
    pub item: String,
    /// A looked-up row can be absent from the list even on Forward. Keep
    /// the row as it was when found: its status can age, but the transcript
    /// and session facts are read live without another lookup on Back.
    pub snapshot: Option<std::rc::Rc<crate::model::Work>>,
}

impl PartialEq for WorkReading {
    fn eq(&self, other: &Self) -> bool {
        self.agent == other.agent && self.item == other.item
    }
}

impl Eq for WorkReading {}

/// A part of a session's context as the model saw it, without the part
/// itself: reopening reads it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextReading {
    /// The session whose latest request the part is from.
    pub session: crate::wire::context::SessionRef,
    /// Which part: the system prompt, the tool definitions and the like.
    pub row: crate::context_parts::Row,
    /// The name of the Alfonso or worker the session belongs to, shown under
    /// the title.
    pub name: String,
    /// In a part made of entries, the one picked, by its name: one tool
    /// among the tool definitions, say. A name rather than a position, so
    /// the same tool comes back even if the read again lists another set.
    pub pick: Option<String>,
}

/// The document reader opened from a row of a pane's list of artifacts, as
/// Return or a double click on the row opens it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedReading {
    /// The pane whose list opened it, which gets the keyboard back when it
    /// closes.
    pub pane: u64,
    /// The list's key: an Alfonso's id, or the Artifacts place's scope.
    pub list: String,
    /// The row shown now, by its id, which the dialog's arrows move.
    pub row: String,
    /// What the row shows, opened again even if the list no longer holds it.
    pub document: Document,
}

/// One step of a chat, shown beside the chat's other steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepReading {
    /// The pane whose step log opened it, which gets the keyboard back when
    /// it closes.
    pub pane: u64,
    /// The chat the steps are from.
    pub chat: crate::wire::transcript::Key,
    /// The step it was opened on, by its message id.
    pub origin: String,
    /// The name shown with the steps.
    pub name: String,
    /// The step picked now, by its message id.
    pub pick: String,
}

/// The detail of one execution of Analytics' Runs, opened from its row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunDetailReading {
    /// The Analytics pane whose list opened it, which gets the keyboard
    /// back when it closes.
    pub pane: u64,
    /// The execution, by the key the service gave it.
    pub key: crate::wire::runs::v2::ExecutionKey,
}

/// What distinguishes runs in the same execution and chat. Turns that
/// ended before billing have only a recorded message to identify them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RunIdentity {
    Billed(String),
    Start(String),
    FirstReply(String),
}

/// One run's transcript, opened over its execution's detail. It names the
/// run, and the message the reader went to last. Going back to it opens
/// the run at the message the window names then; the saved message only
/// records where the reader last went, so a reopening can tell whether the
/// run still starts there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunTranscriptReading {
    /// The Analytics pane whose list opened the detail under it.
    pub pane: u64,
    /// The execution the run belongs to, by its key.
    pub execution: crate::wire::runs::v2::ExecutionKey,
    pub runner: crate::wire::runs::v2::RunnerKind,
    pub identity: RunIdentity,
    /// The chat the transcript is read from: the program and its session.
    pub chat: crate::wire::transcript::Key,
    /// The id of the run's first message the reader went to last.
    pub message: String,
    /// Where the person was in the reader, which comes back only when the
    /// reader opens at `message` again: a run that starts elsewhere now
    /// opens where it starts now.
    pub view: RunView,
}

/// Where the person was in a run's transcript: the row at the top of its
/// chat, the step picked beside it and the control holding the keyboard.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunView {
    pub top: Option<String>,
    pub pick: Option<String>,
    pub focus: Option<String>,
}

impl RunTranscriptReading {
    /// Whether `other` reads the same run in the same chat over the same
    /// detail, whatever message each went to.
    pub fn same_run(&self, other: &RunTranscriptReading) -> bool {
        self.pane == other.pane
            && self.execution == other.execution
            && self.runner == other.runner
            && self.identity == other.identity
            && self.chat == other.chat
    }
}

/// What was said on a voice call. The card in the chat held all of it, so it
/// comes back even if the chat has let go of the card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallReading {
    /// The pane whose chat has the card.
    pub pane: u64,
    /// The Alfonso whose chat it is.
    pub agent: Option<String>,
    pub call: std::sync::Arc<alfonso_chat::rows::items::CallCard>,
    /// What had the keyboard when it opened, and gets it back.
    pub return_to: Option<String>,
}

/// Enough to reopen a reading dialog, without replaying any action.
/// The stack in a place runs from the bottom dialog to the top one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    /// An ask, by its id, with the attached file shown in place of its
    /// details, by its place among the ask's attachments.
    Ask {
        /// The ask's id.
        id: String,
        /// The index of the file shown, or none when showing the details.
        reading: Option<usize>,
    },
    /// The document reader.
    Document(Document),
    /// The document reader on a row of a pane's list of artifacts, whose
    /// arrows step through that list.
    Listed(ListedReading),
    /// A transcript from work an Alfonso delegated.
    Work(WorkReading),
    /// The chart of a delegated run.
    Run {
        /// The run shown on the chart.
        run: String,
        /// The Alfonso who delegated the run.
        agent: String,
        /// The title over the chart.
        title: String,
    },
    /// The Notices panel.
    Notices,
    /// A call read from a chat, without any of the reads it already made.
    Call {
        chat: crate::wire::transcript::Key,
        call: crate::panes::call_dialog::CallRef,
    },
    /// The card that opened a conversation, without any pages already read.
    Conversation(crate::panes::conversation::Opening),
    /// The words already held for a chat card, even if it scrolls out of sight.
    Words {
        page: std::sync::Arc<crate::panes::words::Page>,
        card: Option<String>,
    },
    /// What was said on a voice call.
    CallWords(CallReading),
    /// The room and the post the reader opened it for.
    Room(crate::panes::room::dialog::Open),
    /// The details of one Alfonso, by its id, read again on reopening.
    Details {
        /// The Alfonso's id.
        agent: String,
    },
    /// A part of a session's context, such as a request's tool definitions.
    ContextPart(ContextReading),
    /// One step of a chat beside its other steps.
    Step(StepReading),
    /// One of an Alfonso's own notes, opened from its row in a Notes pane.
    MagicNote {
        /// The Notes pane the note is listed in.
        pane: u64,
        /// The Alfonso's project and session the notes are kept for.
        home: crate::panes::notes::Home,
        /// The note shown now, which the dialog's arrows move.
        note: u64,
    },
    /// A Usage account's limits, saved resets and reading.
    UsageAccount {
        /// The Usage pane the account is listed in.
        pane: u64,
        /// The account.
        account: crate::panes::quotas::AccountId,
    },
    /// What waits in an Alfonso's newer plan, read again on reopening.
    PlanChange {
        /// The Alfonso's id.
        agent: String,
    },
    /// The detail of one execution of Analytics' Runs.
    RunDetail(RunDetailReading),
    /// One run's transcript over its execution's detail.
    RunTranscript(RunTranscriptReading),
}

impl Shown {
    /// Whether `self` and `other` are the same reading, apart from what is
    /// picked inside it: a tool among a request's tools, a step among a
    /// chat's steps, a note among a pane's notes, a row among a list's
    /// artifacts, or the message a run's transcript went to. Moving that
    /// pick is not a step of its own, and a reading that stays open across
    /// a step keeps the pick it has.
    pub fn same_reading(&self, other: &Shown) -> bool {
        match (self, other) {
            (Self::ContextPart(a), Self::ContextPart(b)) => {
                a.session == b.session && a.row == b.row
            }
            (Self::Step(a), Self::Step(b)) => {
                a.pane == b.pane && a.chat == b.chat && a.origin == b.origin
            }
            (Self::RunTranscript(a), Self::RunTranscript(b)) => a.same_run(b),
            (Self::Listed(a), Self::Listed(b)) => a.pane == b.pane && a.list == b.list,
            (
                Self::MagicNote { pane, home, .. },
                Self::MagicNote {
                    pane: other_pane,
                    home: other_home,
                    ..
                },
            ) => pane == other_pane && home == other_home,
            _ => self == other,
        }
    }
}

/// The dialogs that stay open when restoring another place. Only a shared
/// bottom prefix can stay: a matching dialog above a different one must be
/// closed and reopened in the target order. A reading that matches apart
/// from its pick ([`Shown::same_reading`]) stays open as it is.
pub fn shared_prefix(from: &[Shown], to: &[Shown]) -> usize {
    from.iter()
        .zip(to)
        .take_while(|(a, b)| a.same_reading(b))
        .count()
}

/// Which readings to keep, change, close and open when going to another place.
pub struct Restore<'a> {
    /// The bottom readings that stay open, described as they are now.
    pub keep: &'a [Shown],
    /// The readings to close, starting at the top (the end of this slice).
    pub close: &'a [Shown],
    /// The readings to open, bottom first. If one cannot open, stop there.
    pub open: &'a [Shown],
    /// The retained ask and its new file, or its details if the file is absent.
    /// An absent pair means no retained reading changes.
    pub reading: Option<(&'a str, Option<usize>)>,
}

/// Plans the change from the reading stack open now to the one at the place
/// gone to. Both stacks run from the bottom reading to the top one.
pub fn restore<'a>(from: &'a [Shown], to: &'a [Shown]) -> Restore<'a> {
    let mut keep = shared_prefix(from, to);
    // Keep the same ask open when only the file it shows has changed.
    let mut reading = None;
    if let (Some(Shown::Ask { id: was, .. }), Some(Shown::Ask { id, reading: shows })) =
        (from.get(keep), to.get(keep))
        && was == id
    {
        reading = Some((id.as_str(), *shows));
        keep += 1;
    }
    Restore {
        keep: &from[..keep],
        close: &from[keep..],
        open: &to[keep..],
        reading,
    }
}

/// Whether history waits rather than closing a surface that may hold
/// unfinished input. `open` counts all surfaces and `readings` only those
/// that can be shown again without taking an action. A reading with one of
/// its own forms open, or a hold on one of its buttons under way, is not
/// counted among `readings` until that ends: closing it would drop what the
/// person typed or cancel what they are doing.
pub fn blocked(open: usize, readings: usize) -> bool {
    open != readings
}

/// Where a window is: its view, by id, the Alfonso each of the view's
/// groups shows, by group id, the tab each pane holding tabs shows, where
/// it is in Settings, and the reading dialogs over it. `focus` is the
/// Alfonso in focus there, restored with the place but not part of what
/// makes two places differ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The view as named in the saved views.
    pub view: String,
    /// Each group and the Alfonso it shows, in view order.
    pub groups: Vec<(u64, String)>,
    /// Each pane that holds more than one tab, in view order.
    pub tabs: Vec<PaneTab>,
    /// The Alfonso in focus.
    pub focus: String,
    /// The readings open over the view, bottom first.
    pub dialogs: Vec<Shown>,
    /// Where the window is in Settings, while its view shows Settings.
    pub settings: Option<crate::panes::settings::navigation::Place>,
    /// Where the window is in Analytics, while its view shows Analytics.
    pub analytics: Option<AnalyticsPlace>,
}

/// Where a window is in Analytics: the tab every window shares, this
/// window's Runs filters, and how many times this window switched the tab
/// itself. A switch is a step; another window switching the shared tab is
/// not one here, as the Alfonso in focus changing in another window isn't.
/// The Runs filters come back with the place, but changing them is no step:
/// going back from Runs returns to where Runs was entered from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnalyticsPlace {
    pub tab: crate::analytics::Tab,
    pub switches: u64,
    pub runs: crate::analytics::runs::live::Kept,
}

/// A pane that holds tabs, such as Chat, Context map and Artifacts on one
/// pane, and the one of them it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaneTab {
    /// The pane's id in its view.
    pub pane: u64,
    /// The tab the pane shows.
    pub shown: crate::views::Component,
    /// Every tab the pane holds, in its header's order. Two places whose
    /// pane holds other tabs differ by a change to the layout, not by a
    /// switch of tab.
    pub tabs: Vec<crate::views::Component>,
}

impl PaneTab {
    /// Each pane of `root` that holds more than one tab, with the one it
    /// shows, in the tree's order.
    pub fn of(root: &crate::views::Node) -> Vec<PaneTab> {
        root.panes()
            .into_iter()
            .filter_map(|(pane, shown)| match root.find(pane)? {
                crate::views::Node::Pane { tabs, .. } if tabs.len() > 1 => Some(PaneTab {
                    pane,
                    shown,
                    tabs: tabs.clone(),
                }),
                _ => None,
            })
            .collect()
    }
}

impl Place {
    fn same_dialogs(&self, other: &Place) -> bool {
        self.dialogs.len() == other.dialogs.len()
            && shared_prefix(&self.dialogs, &other.dialogs) == self.dialogs.len()
    }

    /// Whether the window moved in Settings between `self` and `other`. A
    /// view that gained or lost its Settings pane changed its layout, which
    /// is no step of its own.
    fn settings_stepped(&self, other: &Place) -> bool {
        match (&self.settings, &other.settings) {
            (Some(was), Some(now)) => was.stepped_to(now),
            _ => false,
        }
    }

    /// Whether the window switched its Analytics tab itself between `self`
    /// and `other`. A view that gained or lost its Analytics pane changed
    /// its layout, which is no step of its own.
    fn analytics_switched(&self, other: &Place) -> bool {
        match (&self.analytics, &other.analytics) {
            (Some(was), Some(now)) => was.switches != now.switches,
            _ => false,
        }
    }

    /// Whether `other` is `self` with its Settings search ended and nothing
    /// else changed.
    fn search_ended(&self, other: &Place) -> bool {
        self.view == other.view
            && self.groups == other.groups
            && self.tabs == other.tabs
            && self.same_dialogs(other)
            && !self.analytics_switched(other)
            && match (&self.settings, &other.settings) {
                (Some(was), Some(now)) => was.search_ended(now),
                _ => false,
            }
    }

    /// Whether moving from `self` to `other` is a step: another view, another
    /// dialog stack, the same groups showing other Alfonsos, a pane showing
    /// another of the tabs it holds, a step in Settings, or this window
    /// switching its Analytics tab. Groups added or
    /// removed are not, nor a group taking its first Alfonso, as when the
    /// list of Alfonsos arrives from the daemon after the window opened, nor
    /// a change to the tabs a pane holds.
    fn stepped_to(&self, other: &Place) -> bool {
        if self.view != other.view
            || !self.same_dialogs(other)
            || self.settings_stepped(other)
            || self.analytics_switched(other)
        {
            return true;
        }
        let ids = |place: &Place| place.groups.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        let filled = self.groups.iter().all(|(_, agent)| !agent.is_empty());
        (filled && ids(self) == ids(other) && self.groups != other.groups)
            || !self.switched_tabs(other).is_empty()
    }

    /// The panes that show another tab in `other`, among the panes both
    /// places have holding the same tabs.
    fn switched_tabs(&self, other: &Place) -> Vec<u64> {
        self.tabs
            .iter()
            .filter(|tab| {
                other.tabs.iter().any(|then| {
                    then.pane == tab.pane && then.tabs == tab.tabs && then.shown != tab.shown
                })
            })
            .map(|tab| tab.pane)
            .collect()
    }

    /// The one pane whose tab differs between `self` and `other` when that
    /// is all that differs between them.
    fn tab_switch(&self, other: &Place) -> Option<u64> {
        if self.view != other.view
            || self.groups != other.groups
            || !self.same_dialogs(other)
            || self.settings_stepped(other)
            || self.analytics_switched(other)
        {
            return None;
        }
        match self.switched_tabs(other)[..] {
            [pane] => Some(pane),
            _ => None,
        }
    }

    /// Whether `self` and `other` show the same: no step apart and no
    /// difference a step could restore.
    fn same_place(&self, other: &Place) -> bool {
        self.view == other.view
            && self.groups == other.groups
            && self.tabs == other.tabs
            && self.same_dialogs(other)
            && !self.settings_stepped(other)
            && !self.analytics_switched(other)
    }
}

/// The most steps kept behind a window.
const KEEP: usize = 50;

/// One window's history.
#[derive(Debug, Default)]
pub struct History {
    back: Vec<Place>,
    forward: Vec<Place>,
    at: Option<Place>,
    /// The pane whose tab the latest step switched, while nothing else has
    /// happened since: another switch of its tabs joins that step.
    switching: Option<u64>,
}

impl History {
    /// Do not let Back or Forward open an ordinary editor through a page
    /// saved when the same setting was reserved for a project.
    pub fn retire_settings_pages(
        &mut self,
        before: &crate::wire::settings::Schema,
        after: &crate::wire::settings::Schema,
    ) -> bool {
        use crate::panes::settings::navigation::{kept_page, retired_path};
        let mut changed = false;
        for place in self
            .back
            .iter_mut()
            .chain(&mut self.forward)
            .chain(&mut self.at)
        {
            let Some(saved) = &mut place.settings else {
                continue;
            };
            let next = kept_page(before, after, &saved.page);
            if next != saved.page {
                saved.page = next;
                saved.open.clear();
                saved.anchor = None;
                saved.reveal = None;
                changed = true;
                continue;
            }
            for target in [&mut saved.anchor, &mut saved.reveal] {
                if target
                    .as_ref()
                    .is_some_and(|a| retired_path(before, after, &a.module, &a.path))
                {
                    *target = None;
                    changed = true;
                }
            }
            if let Some(module) = saved.page.module() {
                let count = saved.open.len();
                saved
                    .open
                    .retain(|entry| !retired_path(before, after, module, entry));
                changed |= saved.open.len() != count;
            }
        }
        if changed {
            self.switching = None;
            self.merge_repeats();
        }
        changed
    }

    /// Removes a closed page from Back, Forward and the last observed place.
    pub fn forget_view(&mut self, view: &str) {
        self.back.retain(|place| place.view != view);
        self.forward.retain(|place| place.view != view);
        if self.at.as_ref().is_some_and(|place| place.view == view) {
            self.at = None;
        }
        self.switching = None;
    }

    /// Forgets, in every place on view `view`, the tab of each pane that
    /// `holds` no longer says holds it: a pane closed since, or one that no
    /// longer holds that tab. A step that only switched such a pane's tab is
    /// then no step, and going back or forward passes it.
    pub fn forget_tabs(
        &mut self,
        view: &str,
        holds: impl Fn(u64, crate::views::Component) -> bool,
    ) {
        let mut forgot = false;
        let places = self
            .back
            .iter_mut()
            .chain(self.forward.iter_mut())
            .chain(self.at.as_mut());
        for place in places.filter(|place| place.view == view) {
            let before = place.tabs.len();
            place.tabs.retain(|tab| holds(tab.pane, tab.shown));
            forgot |= place.tabs.len() != before;
        }
        if !forgot {
            return;
        }
        self.switching = None;
        self.merge_repeats();
    }

    /// Forgets every place that shows a reading `lost` picks, as when what
    /// the reading showed is gone for good: going back or forward never
    /// tries to show it again. `here`, where the window is now that the
    /// reading closed by itself, becomes the place last noted, so its
    /// closing is no step either.
    pub fn forget_readings(&mut self, lost: impl Fn(&Shown) -> bool, here: Place) {
        let shows_lost = |place: &Place| place.dialogs.iter().any(&lost);
        self.back.retain(|place| !shows_lost(place));
        self.forward.retain(|place| !shows_lost(place));
        self.at = Some(here);
        self.switching = None;
        self.merge_repeats();
    }

    /// Merges places left side by side that show the same, so going back or
    /// forward never stops where nothing changes.
    fn merge_repeats(&mut self) {
        // Back runs from the oldest place to the one before `at`, and
        // Forward from the furthest place to the one after it.
        let mut after = self.at.clone();
        let mut kept = Vec::new();
        for place in self.back.drain(..).rev() {
            if after.as_ref().is_none_or(|after| !place.same_place(after)) {
                after = Some(place.clone());
                kept.push(place);
            }
        }
        kept.reverse();
        self.back = kept;
        let mut before = self.at.clone();
        let mut kept = Vec::new();
        for place in self.forward.drain(..).rev() {
            if before
                .as_ref()
                .is_none_or(|before| !place.same_place(before))
            {
                before = Some(place.clone());
                kept.push(place);
            }
        }
        kept.reverse();
        self.forward = kept;
    }

    /// Notes where the window is now. A step from where it was goes on the
    /// back list and clears the forward one. Another switch of the tabs of
    /// the pane the latest step switched joins that step, and a switch back
    /// to the tab the pane had before leaves no step at all. So does a
    /// Settings search ended where it began: emptying the search box takes
    /// back the step its first word made.
    pub fn note(&mut self, here: Place) {
        match self.at.take() {
            Some(was) if was.stepped_to(&here) => {
                let pane = was.tab_switch(&here);
                let back_where_it_was =
                    |back: &Vec<Place>| back.last().is_some_and(|first| !first.stepped_to(&here));
                if pane.is_some() && pane == self.switching {
                    if back_where_it_was(&self.back) {
                        self.back.pop();
                        self.switching = None;
                    }
                } else if was.search_ended(&here) && back_where_it_was(&self.back) {
                    self.back.pop();
                    self.switching = None;
                } else {
                    self.back.push(was);
                    if self.back.len() > KEEP {
                        self.back.remove(0);
                    }
                    self.forward.clear();
                    self.switching = pane;
                }
            }
            _ => {}
        }
        self.at = Some(here);
    }

    /// The place to go back to from `here`, if any; `here` goes on the
    /// forward list. Call [`Self::arrived`] once the window shows it.
    pub fn back(&mut self, here: Place) -> Option<Place> {
        let to = self.back.pop()?;
        self.forward.push(here);
        self.switching = None;
        Some(to)
    }

    /// The place to go forward to from `here`, if any; `here` goes back on
    /// the back list. Call [`Self::arrived`] once the window shows it.
    pub fn forward(&mut self, here: Place) -> Option<Place> {
        let to = self.forward.pop()?;
        self.back.push(here);
        self.switching = None;
        Some(to)
    }

    /// Notes where the window is after going back or forward, without
    /// counting it as a step: what it shows can differ from the place gone
    /// to, when a group it named is no longer in the view.
    pub fn arrived(&mut self, here: Place) {
        // A reading may have vanished since it was recorded. If opening it
        // left the window where it was, the return step just pushed by Back
        // or Forward would take us to the very same screen. Compare the
        // actual places: restoring an Analytics tab doesn't increment this
        // window's switch count, but its previous tab is still a destination.
        for steps in [&mut self.back, &mut self.forward] {
            while steps.last() == Some(&here) {
                steps.pop();
            }
        }
        self.at = Some(here);
    }

    /// Keeps what changed in the window's place that is no step, such as
    /// the Settings row it is at, just before a change that may be one:
    /// the step then saves the place as the person left it. A `here` that
    /// is a step from the place last noted, or a window with none noted
    /// yet, changes nothing; the next [`Self::note`] takes it.
    pub fn keep(&mut self, here: Place) {
        if self.at.as_ref().is_some_and(|at| !at.stepped_to(&here)) {
            self.at = Some(here);
        }
    }

    /// Whether the window has a step behind it.
    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// Whether the window has a step ahead of it.
    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_work_snapshot_does_not_make_another_history_step() {
        let mut listed = place(0, &[(1, "agent")]);
        let reading = WorkReading {
            agent: "agent".into(),
            item: "wi_item".into(),
            snapshot: None,
        };
        listed.dialogs.push(Shown::Work(reading.clone()));
        let mut looked_up = listed.clone();
        looked_up.dialogs[0] = Shown::Work(WorkReading {
            snapshot: Some(std::rc::Rc::new(
                serde_json::from_value(serde_json::json!({
                    "id":"wi_item", "type":"Mason", "title":"An older row", "state":"done"
                }))
                .unwrap(),
            )),
            ..reading
        });
        assert_eq!(shared_prefix(&listed.dialogs, &looked_up.dialogs), 1);

        let mut history = History::default();
        history.note(listed);
        history.note(looked_up.clone());
        assert!(
            history.back(looked_up).is_none(),
            "the same row is not a second step"
        );
    }

    fn place(view: usize, groups: &[(u64, &str)]) -> Place {
        Place {
            view: view.to_string(),
            groups: groups.iter().map(|(id, a)| (*id, a.to_string())).collect(),
            tabs: Vec::new(),
            focus: groups.first().map_or(String::new(), |(_, a)| a.to_string()),
            dialogs: Vec::new(),
            settings: None,
            analytics: None,
        }
    }

    #[test]
    fn another_view_or_another_alfonso_is_a_step_and_back_and_forward_retrace_it() {
        let mut history = History::default();
        let focus_alf = place(0, &[(1, "Alma")]);
        let focus_mc = place(0, &[(1, "Mae")]);
        let rooms = place(5, &[]);
        history.note(focus_alf.clone());
        history.note(focus_mc.clone());
        history.note(rooms.clone());
        assert_eq!(history.back(rooms.clone()), Some(focus_mc.clone()));
        history.arrived(focus_mc.clone());
        assert_eq!(history.back(focus_mc.clone()), Some(focus_alf.clone()));
        history.arrived(focus_alf.clone());
        assert!(!history.can_go_back());
        assert_eq!(history.forward(focus_alf.clone()), Some(focus_mc.clone()));
        history.arrived(focus_mc.clone());
        assert_eq!(history.forward(focus_mc), Some(rooms));
        assert!(!history.can_go_forward());
    }

    #[test]
    fn a_failed_restore_leaves_no_return_step_in_either_direction() {
        let (before, gone, after) = (place(1, &[]), place(2, &[]), place(3, &[]));
        let mut history = History::default();
        history.note(before.clone());
        history.note(gone.clone());
        history.note(after.clone());
        assert_eq!(history.back(after.clone()), Some(gone.clone()));
        history.arrived(after.clone());
        assert!(!history.can_go_forward());
        assert_eq!(history.back(after.clone()), Some(before.clone()));
        history.arrived(before.clone());
        assert_eq!(history.forward(before.clone()), Some(after.clone()));
        history.arrived(after.clone());

        history.note(gone.clone());
        assert_eq!(history.back(gone.clone()), Some(after.clone()));
        history.arrived(after.clone());
        assert_eq!(history.forward(after.clone()), Some(gone));
        history.arrived(after.clone());
        assert!(!history.can_go_forward());
        assert_eq!(history.back(after), Some(before));
    }

    #[test]
    fn a_new_step_after_going_back_drops_what_was_ahead() {
        let mut history = History::default();
        let (a, b, c) = (place(0, &[]), place(1, &[]), place(2, &[]));
        history.note(a.clone());
        history.note(b.clone());
        history.back(b);
        history.arrived(a.clone());
        assert!(history.can_go_forward());
        history.note(c);
        assert!(
            !history.can_go_forward(),
            "a new step kept the old way ahead"
        );
        assert!(history.can_go_back());
    }

    fn with_dialogs(dialogs: &[Shown]) -> Place {
        Place {
            dialogs: dialogs.to_vec(),
            ..place(0, &[(1, "Alma")])
        }
    }

    #[test]
    fn opening_a_dialog_is_a_step() {
        let mut history = History::default();
        history.note(with_dialogs(&[]));
        history.note(with_dialogs(&[Shown::Ask {
            id: "question".into(),
            reading: None,
        }]));
        assert!(history.can_go_back());
    }

    #[test]
    fn closing_a_dialog_is_a_step() {
        let mut history = History::default();
        history.note(with_dialogs(&[Shown::Ask {
            id: "question".into(),
            reading: None,
        }]));
        history.note(with_dialogs(&[]));
        assert!(history.can_go_back());
    }

    #[test]
    fn readings_that_are_gone_leave_no_stop_and_unrelated_ones_stay() {
        use crate::wire::runs::v2::{ExecutionId, ExecutionKey, RunHandle, RunnerKind};
        let key = |run: &str| ExecutionKey {
            computer: "c".into(),
            id: ExecutionId::Run(RunHandle::Broca { run_id: run.into() }),
        };
        let detail = |run: &str| {
            Shown::RunDetail(RunDetailReading {
                pane: 2,
                key: key(run),
            })
        };
        let transcript = Shown::RunTranscript(RunTranscriptReading {
            pane: 2,
            execution: key("gone"),
            runner: RunnerKind::Broca,
            identity: RunIdentity::Billed("r".into()),
            chat: ("broca".into(), "s".into()),
            message: "m".into(),
            view: RunView::default(),
        });
        let other = place(5, &[]);
        let list = with_dialogs(&[]);
        let kept = with_dialogs(&[detail("kept")]);
        let mut history = History::default();
        history.note(other.clone());
        history.note(list.clone());
        history.note(kept.clone());
        history.note(list.clone());
        history.note(with_dialogs(&[detail("gone")]));
        history.note(with_dialogs(&[detail("gone"), transcript]));
        // The execution goes, and both its readings close by themselves.
        history.forget_readings(
            |shown| match shown {
                Shown::RunDetail(reading) => reading.key == key("gone"),
                Shown::RunTranscript(reading) => reading.execution == key("gone"),
                _ => false,
            },
            list.clone(),
        );
        assert!(!history.can_go_forward());
        assert_eq!(
            history.back(list.clone()),
            Some(kept.clone()),
            "no stop at the same list, nor at a vanished reading"
        );
        history.arrived(kept.clone());
        assert_eq!(history.back(kept), Some(list));
        history.arrived(with_dialogs(&[]));
        assert_eq!(history.back(with_dialogs(&[])), Some(other));
    }

    #[test]
    fn a_runs_transcript_going_to_another_message_is_no_step_but_another_chat_is() {
        use crate::wire::runs::v2::{ExecutionId, ExecutionKey, RunHandle, RunnerKind};
        let reading = |chat: &str, message: &str| {
            Shown::RunTranscript(RunTranscriptReading {
                pane: 2,
                execution: ExecutionKey {
                    computer: "c".into(),
                    id: ExecutionId::Run(RunHandle::Thalamus {
                        turn_id: "t".into(),
                    }),
                },
                runner: RunnerKind::Thalamus,
                identity: RunIdentity::Billed("r".into()),
                chat: (chat.into(), "s".into()),
                message: message.into(),
                view: RunView::default(),
            })
        };
        let mut history = History::default();
        history.note(with_dialogs(&[]));
        history.note(with_dialogs(&[reading("opencode2", "m-b")]));
        // While the reader finds its run, the run's first message is named
        // again: the window stays where it is.
        history.note(with_dialogs(&[reading("opencode2", "m-a")]));
        assert_eq!(
            history.back(with_dialogs(&[reading("opencode2", "m-a")])),
            Some(with_dialogs(&[])),
            "one step back closes the reader"
        );
        assert!(reading("opencode2", "m-a").same_reading(&reading("opencode2", "m-b")));
        assert!(!reading("opencode2", "m-a").same_reading(&reading("opencode", "m-a")));
    }

    #[test]
    fn back_after_a_close_reopens_the_dialog() {
        let mut history = History::default();
        let open = with_dialogs(&[Shown::Ask {
            id: "question".into(),
            reading: None,
        }]);
        let closed = with_dialogs(&[]);
        history.note(open.clone());
        history.note(closed.clone());
        assert_eq!(history.back(closed.clone()), Some(open.clone()));
        history.arrived(open.clone());
        assert_eq!(history.forward(open), Some(closed));
    }

    #[test]
    fn back_after_an_open_closes_the_dialog() {
        let mut history = History::default();
        let open = with_dialogs(&[Shown::Ask {
            id: "question".into(),
            reading: None,
        }]);
        let closed = with_dialogs(&[]);
        history.note(closed.clone());
        history.note(open.clone());
        assert_eq!(history.back(open.clone()), Some(closed.clone()));
        history.arrived(closed.clone());
        assert_eq!(history.forward(closed), Some(open));
    }

    #[test]
    fn a_shared_dialog_prefix_stays_open() {
        let ask = Shown::Ask {
            id: "question".into(),
            reading: None,
        };
        let from = [ask.clone(), Shown::Notices];
        let to = [
            ask.clone(),
            Shown::Ask {
                id: "another".into(),
                reading: None,
            },
        ];
        let keep = shared_prefix(&from, &to);
        assert_eq!(keep, 1, "the shared question must not close and reopen");
        assert_eq!(&from[keep..], &[Shown::Notices]);
        assert_eq!(
            &to[keep..],
            &[Shown::Ask {
                id: "another".into(),
                reading: None
            }]
        );
        assert_eq!(shared_prefix(&from, &[Shown::Notices, ask]), 0);
    }

    #[test]
    fn a_retained_ask_changes_files_without_reopening() {
        let from = [
            Shown::Notices,
            Shown::Ask {
                id: "question".into(),
                reading: None,
            },
            Shown::Ask {
                id: "old".into(),
                reading: None,
            },
        ];
        let to = [
            Shown::Notices,
            Shown::Ask {
                id: "question".into(),
                reading: Some(2),
            },
            Shown::Ask {
                id: "new".into(),
                reading: None,
            },
        ];
        let plan = restore(&from, &to);
        assert_eq!(plan.keep, &from[..2]);
        assert_eq!(plan.reading, Some(("question", Some(2))));
        assert_eq!(plan.close, &from[2..]);
        assert_eq!(plan.open, &to[2..]);
    }

    #[test]
    fn history_waits_only_when_something_open_is_not_a_reading() {
        assert!(!blocked(0, 0));
        assert!(!blocked(2, 2));
        assert!(blocked(2, 1));
        assert!(blocked(1, 0));
    }

    #[test]
    fn a_new_dialog_step_clears_forward() {
        let mut history = History::default();
        let closed = with_dialogs(&[]);
        let open = with_dialogs(&[Shown::Ask {
            id: "question".into(),
            reading: None,
        }]);
        history.note(closed.clone());
        history.note(open.clone());
        history.back(open);
        history.arrived(closed);
        assert!(history.can_go_forward());
        history.note(with_dialogs(&[Shown::Notices]));
        assert!(!history.can_go_forward());
    }

    #[test]
    fn focus_moving_and_groups_added_or_removed_are_not_steps() {
        let mut history = History::default();
        let two = place(0, &[(1, "Alma"), (2, "Mae")]);
        history.note(two.clone());
        // Focus moved to the other group: the same Alfonsos show.
        history.note(Place {
            focus: "Mae".into(),
            ..two.clone()
        });
        // A group added, then removed.
        history.note(place(0, &[(1, "Alma"), (2, "Mae"), (3, "Stella")]));
        history.note(place(0, &[(1, "Alma"), (2, "Mae")]));
        assert!(
            !history.can_go_back(),
            "a change of shape or focus became a step"
        );
    }

    #[test]
    fn a_group_taking_its_first_alfonso_is_not_a_step() {
        let mut history = History::default();
        history.note(place(0, &[(1, "")]));
        history.note(place(0, &[(1, "Alma")]));
        assert!(!history.can_go_back(), "the fleet arriving became a step");
        history.note(place(0, &[(1, "Mae")]));
        assert!(history.can_go_back());
    }

    #[test]
    fn at_most_fifty_steps_are_kept() {
        let mut history = History::default();
        for view in 0..60 {
            history.note(place(view, &[]));
        }
        let mut steps = 0;
        let mut here = place(59, &[]);
        while let Some(to) = history.back(here) {
            history.arrived(to.clone());
            here = to;
            steps += 1;
        }
        assert_eq!(steps, KEEP);
    }

    fn session() -> crate::wire::context::SessionRef {
        crate::wire::context::SessionRef {
            harness: "opencode".into(),
            runner: "opencode".into(),
            session: "ses_1".into(),
        }
    }

    fn tools(pick: Option<&str>) -> Shown {
        Shown::ContextPart(ContextReading {
            session: session(),
            row: crate::context_parts::Row::ToolDefinitions,
            name: "Alma".into(),
            pick: pick.map(str::to_owned),
        })
    }

    fn step(pick: &str) -> Shown {
        Shown::Step(StepReading {
            pane: 3,
            chat: ("opencode".into(), "ses_1".into()),
            origin: "msg_1".into(),
            name: "Alma".into(),
            pick: pick.into(),
        })
    }

    fn note(note: u64) -> Shown {
        Shown::MagicNote {
            pane: 4,
            home: crate::panes::notes::Home {
                project: "proj".into(),
                session: session(),
                place: None,
                computer: None,
            },
            note,
        }
    }

    /// The reader on row `row` of an Alfonso's list of artifacts.
    fn listed(row: &str) -> Shown {
        Shown::Listed(ListedReading {
            pane: 6,
            list: "Alma".into(),
            row: row.into(),
            document: Document::Artifact {
                id: format!("art_{row}"),
            },
        })
    }

    /// One of each reading added beside the question, document and the
    /// rest: an Alfonso's details, a part of a session's context, a chat's
    /// step, a note, a Usage account, a waiting plan and an artifact read
    /// from a list.
    fn added_readings() -> Vec<Shown> {
        vec![
            Shown::Details {
                agent: "Alma".into(),
            },
            tools(Some("read")),
            step("msg_1"),
            note(7),
            Shown::UsageAccount {
                pane: 5,
                account: crate::panes::quotas::AccountId::named("anthropic", "me@example.com"),
            },
            Shown::PlanChange {
                agent: "Alma".into(),
            },
            listed("plan"),
        ]
    }

    #[test]
    fn each_added_reading_opens_as_a_step_that_back_closes_and_forward_reopens() {
        for reading in added_readings() {
            let mut history = History::default();
            let closed = with_dialogs(&[]);
            let open = with_dialogs(std::slice::from_ref(&reading));
            history.note(closed.clone());
            history.note(open.clone());
            assert!(history.can_go_back(), "{reading:?}: opening was no step");
            assert_eq!(
                history.back(open.clone()),
                Some(closed.clone()),
                "{reading:?}: Back did not close it"
            );
            history.arrived(closed.clone());
            assert_eq!(
                history.forward(closed),
                Some(open),
                "{reading:?}: Forward did not reopen it"
            );
        }
    }

    #[test]
    fn each_added_reading_closing_is_a_step_that_back_reopens() {
        for reading in added_readings() {
            let mut history = History::default();
            let open = with_dialogs(std::slice::from_ref(&reading));
            let closed = with_dialogs(&[]);
            history.note(open.clone());
            history.note(closed.clone());
            assert_eq!(
                history.back(closed),
                Some(open),
                "{reading:?}: Back did not reopen it"
            );
        }
    }

    #[test]
    fn each_added_reading_stays_open_as_a_shared_prefix() {
        let ask = Shown::Ask {
            id: "question".into(),
            reading: None,
        };
        for reading in added_readings() {
            let from = [reading.clone(), Shown::Notices];
            let to = [reading.clone(), ask.clone()];
            let plan = restore(&from, &to);
            assert_eq!(plan.keep, &from[..1], "{reading:?} closed and reopened");
            assert_eq!(plan.close, &from[1..]);
            assert_eq!(plan.open, &to[1..]);
            assert_eq!(
                shared_prefix(
                    &[Shown::Notices, reading.clone()],
                    std::slice::from_ref(&reading)
                ),
                0,
                "{reading:?}: a reading above another one is no shared prefix"
            );
        }
    }

    #[test]
    fn another_alfonsos_details_or_plan_is_a_step() {
        for (one, other) in [
            (
                Shown::Details {
                    agent: "Alma".into(),
                },
                Shown::Details {
                    agent: "Mae".into(),
                },
            ),
            (
                Shown::PlanChange {
                    agent: "Alma".into(),
                },
                Shown::PlanChange {
                    agent: "Mae".into(),
                },
            ),
        ] {
            let mut history = History::default();
            history.note(with_dialogs(std::slice::from_ref(&one)));
            history.note(with_dialogs(std::slice::from_ref(&other)));
            assert!(history.can_go_back(), "{one:?} to {other:?} was no step");
        }
    }

    #[test]
    fn moving_the_pick_inside_a_reading_is_no_step_but_back_shows_it_again() {
        for (first, moved) in [
            (tools(Some("read")), tools(Some("write"))),
            (step("msg_1"), step("msg_2")),
            (note(7), note(8)),
            (listed("plan"), listed("report")),
        ] {
            assert!(first.same_reading(&moved) && first != moved);
            let mut history = History::default();
            let closed = with_dialogs(&[]);
            history.note(closed.clone());
            history.note(with_dialogs(std::slice::from_ref(&first)));
            history.note(with_dialogs(std::slice::from_ref(&moved)));
            history.note(closed.clone());
            let back = history.back(closed.clone()).expect("closing was a step");
            assert_eq!(
                back.dialogs,
                std::slice::from_ref(&moved),
                "{first:?}: Back reopened an older pick"
            );
            history.arrived(back.clone());
            assert_eq!(
                history.back(back),
                Some(closed),
                "{first:?}: moving the pick was a step"
            );
        }
    }

    #[test]
    fn a_reading_kept_open_keeps_its_own_pick() {
        let (from, to) = ([tools(Some("read"))], [tools(Some("write"))]);
        let plan = restore(&from, &to);
        assert_eq!(plan.keep.len(), 1, "the same tools closed and reopened");
        assert!(plan.close.is_empty() && plan.open.is_empty());
        let other_part = Shown::ContextPart(ContextReading {
            row: crate::context_parts::Row::SystemPrompt,
            pick: None,
            ..match tools(None) {
                Shown::ContextPart(reading) => reading,
                _ => unreachable!(),
            }
        });
        assert_eq!(
            shared_prefix(&[tools(None)], &[other_part]),
            0,
            "another part of the same session counted as the same reading"
        );
    }

    use crate::views::Component::{Artifacts, Chat, ContextMap, Work};

    /// The Focus page with pane 4 holding Chat, Context map and Artifacts
    /// and showing `four`, and pane 7 holding Chat and Work, showing `seven`.
    fn tabbed(four: crate::views::Component, seven: crate::views::Component) -> Place {
        Place {
            tabs: vec![
                PaneTab {
                    pane: 4,
                    shown: four,
                    tabs: vec![Chat, ContextMap, Artifacts],
                },
                PaneTab {
                    pane: 7,
                    shown: seven,
                    tabs: vec![Chat, Work],
                },
            ],
            ..place(0, &[(1, "Alma")])
        }
    }

    #[test]
    fn switching_a_panes_tab_is_a_step_that_back_and_forward_retrace() {
        let mut history = History::default();
        let (chat, map) = (tabbed(Chat, Chat), tabbed(ContextMap, Chat));
        history.note(chat.clone());
        history.note(map.clone());
        assert_eq!(history.back(map.clone()), Some(chat.clone()));
        history.arrived(chat.clone());
        // The window noting the place it arrived at adds no step.
        history.note(chat.clone());
        assert!(!history.can_go_back());
        assert_eq!(history.forward(chat), Some(map));
        assert!(!history.can_go_forward());
    }

    #[test]
    fn switches_of_one_panes_tabs_one_after_another_are_one_step() {
        let mut history = History::default();
        history.note(tabbed(Chat, Chat));
        history.note(tabbed(ContextMap, Chat));
        history.note(tabbed(Artifacts, Chat));
        history.note(tabbed(ContextMap, Chat));
        let here = tabbed(ContextMap, Chat);
        assert_eq!(
            history.back(here.clone()),
            Some(tabbed(Chat, Chat)),
            "back goes to the tab before the switching began"
        );
        history.arrived(tabbed(Chat, Chat));
        assert!(
            !history.can_go_back(),
            "the switches made more than one step"
        );
        assert_eq!(history.forward(tabbed(Chat, Chat)), Some(here));
    }

    #[test]
    fn switching_back_to_the_first_tab_leaves_no_step() {
        let mut history = History::default();
        history.note(place(1, &[]));
        history.note(tabbed(Chat, Chat));
        history.note(tabbed(Artifacts, Chat));
        history.note(tabbed(Chat, Chat));
        assert_eq!(
            history.back(tabbed(Chat, Chat)),
            Some(place(1, &[])),
            "a step that changed nothing was kept"
        );
    }

    #[test]
    fn switches_in_two_panes_or_with_another_step_between_are_steps_each() {
        let mut history = History::default();
        history.note(tabbed(Chat, Chat));
        history.note(tabbed(Artifacts, Chat));
        history.note(tabbed(Artifacts, Work));
        history.note(tabbed(ContextMap, Work));
        let mut here = tabbed(ContextMap, Work);
        for was in [
            tabbed(Artifacts, Work),
            tabbed(Artifacts, Chat),
            tabbed(Chat, Chat),
        ] {
            assert_eq!(history.back(here), Some(was.clone()));
            history.arrived(was.clone());
            here = was;
        }
        assert!(!history.can_go_back());

        // A step to another view between two switches keeps them apart.
        let mut history = History::default();
        history.note(tabbed(Chat, Chat));
        history.note(tabbed(Artifacts, Chat));
        history.note(Place {
            dialogs: vec![Shown::Notices],
            ..tabbed(Artifacts, Chat)
        });
        history.note(tabbed(Artifacts, Chat));
        history.note(tabbed(ContextMap, Chat));
        assert_eq!(
            history.back(tabbed(ContextMap, Chat)),
            Some(tabbed(Artifacts, Chat))
        );
    }

    #[test]
    fn a_switch_after_going_back_is_a_new_step() {
        let mut history = History::default();
        history.note(tabbed(Chat, Chat));
        history.note(tabbed(Artifacts, Chat));
        assert_eq!(
            history.back(tabbed(Artifacts, Chat)),
            Some(tabbed(Chat, Chat))
        );
        history.arrived(tabbed(Chat, Chat));
        history.note(tabbed(ContextMap, Chat));
        assert!(
            !history.can_go_forward(),
            "the new step kept the old way ahead"
        );
        assert_eq!(
            history.back(tabbed(ContextMap, Chat)),
            Some(tabbed(Chat, Chat))
        );
    }

    #[test]
    fn a_change_to_the_tabs_a_pane_holds_is_not_a_step() {
        let mut history = History::default();
        let mut closed_shown = tabbed(Artifacts, Chat);
        history.note(closed_shown.clone());
        // The layout closed Artifacts, the tab the pane showed.
        closed_shown.tabs[0] = PaneTab {
            pane: 4,
            shown: Chat,
            tabs: vec![Chat, ContextMap],
        };
        history.note(closed_shown);
        assert!(!history.can_go_back());
    }

    #[test]
    fn a_step_that_only_switched_a_closed_panes_tab_is_passed() {
        let mut history = History::default();
        history.note(place(1, &[]));
        history.note(tabbed(Chat, Chat));
        history.note(tabbed(Chat, Work));
        history.note(tabbed(Artifacts, Work));
        // Pane 7 closes: the step that switched it is gone; the one that
        // switched pane 4 stays.
        history.forget_tabs("0", |pane, _| pane == 4);
        let here = Place {
            tabs: vec![tabbed(Artifacts, Work).tabs[0].clone()],
            ..place(0, &[(1, "Alma")])
        };
        let before = Place {
            tabs: vec![tabbed(Chat, Work).tabs[0].clone()],
            ..here.clone()
        };
        assert_eq!(history.back(here.clone()), Some(before.clone()));
        history.arrived(before.clone());
        assert_eq!(history.back(before), Some(place(1, &[])));
        // Places on another view keep their tabs.
        let mut other = History::default();
        other.note(tabbed(Chat, Chat));
        other.note(tabbed(Chat, Work));
        other.forget_tabs("5", |_, _| false);
        assert!(other.can_go_back());
    }

    use crate::panes::settings::Page;
    use crate::panes::settings::navigation::{Anchor, Place as SettingsPlace};
    use crate::wire::settings::Level;

    /// The Settings view showing `page` at Everywhere, at no row.
    fn settings(page: Page) -> Place {
        Place {
            settings: Some(SettingsPlace {
                page,
                level: Level::User,
                search: None,
                open: Vec::new(),
                anchor: None,
                reveal: None,
                routing: Default::default(),
            }),
            ..place(9, &[])
        }
    }

    fn edit(place: &Place, change: impl FnOnce(&mut SettingsPlace)) -> Place {
        let mut place = place.clone();
        change(place.settings.as_mut().unwrap());
        place
    }

    fn module() -> Page {
        Page::Module("routing".into())
    }

    #[test]
    fn a_settings_search_is_one_step_however_many_words_are_typed() {
        let mut history = History::default();
        let page = settings(module());
        history.note(place(0, &[]));
        history.note(page.clone());
        let mut typed = page.clone();
        for words in ["p", "pr", "pro"] {
            typed = edit(&page, |at| at.search = Some(words.into()));
            history.note(typed.clone());
        }
        assert_eq!(history.back(typed.clone()), Some(page.clone()));
        history.arrived(page.clone());
        assert_eq!(
            history.forward(page.clone()),
            Some(typed),
            "Forward shows the search as it was last typed"
        );
    }

    #[test]
    fn emptying_the_search_where_it_began_takes_its_step_back() {
        let mut history = History::default();
        let first = place(0, &[]);
        let page = settings(module());
        history.note(first.clone());
        history.note(page.clone());
        history.note(edit(&page, |at| at.search = Some("p".into())));
        history.note(page.clone());
        assert_eq!(
            history.back(page),
            Some(first),
            "an emptied search leaves no step behind"
        );
    }

    #[test]
    fn the_settings_row_comes_back_with_its_place_but_moving_it_is_no_step() {
        let mut history = History::default();
        let page = settings(module());
        let at = |path: &str| {
            edit(&page, |place| {
                place.anchor = Some(Anchor {
                    module: "routing".into(),
                    path: path.into(),
                })
            })
        };
        history.note(page.clone());
        history.note(at("/accounts/order"));
        assert!(!history.can_go_back(), "moving the row became a step");
        // Kept just before the person goes deeper, as the press does.
        history.keep(at("/providers"));
        let providers = settings(Page::Values("routing".into(), "/providers".into()));
        history.keep(providers.clone());
        history.note(providers.clone());
        assert_eq!(history.back(providers), Some(at("/providers")));
    }

    #[test]
    fn switching_scope_or_opening_an_entry_is_a_step_in_settings() {
        let mut history = History::default();
        let providers = settings(Page::Values("routing".into(), "/providers".into()));
        let opened = edit(&providers, |at| {
            at.open = vec!["/providers/anthropic".into()]
        });
        let project = edit(&opened, |at| at.level = Level::Project("P".into()));
        history.note(providers.clone());
        history.note(opened.clone());
        history.note(project.clone());
        assert_eq!(history.back(project), Some(opened.clone()));
        history.arrived(opened.clone());
        assert_eq!(history.back(opened), Some(providers));
    }

    use crate::analytics::Tab;
    use crate::analytics::runs::live::Kept;

    /// The Analytics view on `tab`, after this window switched its tab
    /// `switches` times, with Runs filtered to `alfonso` when given.
    fn analytics(tab: Tab, switches: u64, alfonso: Option<&str>) -> Place {
        let mut runs = Kept::default();
        runs.filter.alfonso = alfonso.map(|id| Some(id.to_owned())).into_iter().collect();
        Place {
            analytics: Some(AnalyticsPlace {
                tab,
                switches,
                runs,
            }),
            ..place(4, &[])
        }
    }

    #[test]
    fn a_restored_tab_is_not_a_repeat_even_when_the_switch_count_stays_put() {
        let mut history = History::default();
        let runs = analytics(Tab::Runs, 1, None);
        history.note(analytics(Tab::Explore, 0, None));
        history.note(runs.clone());
        assert_eq!(
            history.back(runs.clone()),
            Some(analytics(Tab::Explore, 0, None))
        );
        let restored = analytics(Tab::Explore, 1, None);
        history.arrived(restored.clone());
        assert_eq!(history.forward(restored), Some(runs));
    }

    #[test]
    fn this_windows_analytics_switch_is_a_step_and_its_runs_filters_come_back_with_it() {
        let mut history = History::default();
        let explore = analytics(Tab::Explore, 0, None);
        history.note(explore.clone());
        // Entering Runs from Explore is a step.
        history.note(analytics(Tab::Runs, 1, Some("a1")));
        // Changing the filters there is not, but the place keeps them.
        let cleared = analytics(Tab::Runs, 1, None);
        history.note(cleared.clone());
        assert_eq!(history.back(cleared.clone()), Some(explore.clone()));
        history.arrived(explore.clone());
        assert!(
            !history.can_go_back(),
            "filters changed on Runs made a step"
        );
        assert_eq!(history.forward(explore), Some(cleared));
    }

    #[test]
    fn another_windows_switch_of_the_shared_tab_is_no_step_here() {
        let mut history = History::default();
        let explore = analytics(Tab::Explore, 0, None);
        let runs = analytics(Tab::Runs, 1, Some("a1"));
        history.note(explore.clone());
        history.note(runs.clone());
        assert_eq!(history.back(runs.clone()), Some(explore.clone()));
        history.arrived(explore);
        // Another window shows Plans: this window follows the shared tab
        // without a step, and Forward still leads to its own Runs.
        let plans = analytics(Tab::Plans, 0, None);
        history.note(plans.clone());
        assert!(!history.can_go_back());
        assert_eq!(history.forward(plans), Some(runs));
        // A view that gains or loses its Analytics pane changes its layout,
        // which is no step either.
        let mut history = History::default();
        history.note(place(4, &[]));
        history.note(analytics(Tab::Runs, 3, None));
        assert!(!history.can_go_back());
    }
}
