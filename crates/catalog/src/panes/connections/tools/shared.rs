//! The tool lists every window shows, how fresh they are, and the one
//! change per tool at a time: one [`Shared`] for the whole app. And one
//! window's tool area ([`Local`]): the target it shows and its open review
//! or label editor, with the check a press must pass before the input gate
//! is asked ([`Shared::check`]). The dialog that approves several tools at
//! once (`super::approve_all`) holds its own rows and asks here whether they
//! still stand ([`Shared::stands`]).
//!
//! Freshness: a list enables controls only when it was sent after an
//! overview that was itself sent after the last barrier, and answered. A
//! barrier is a watch frame naming a digest other than the one known, the
//! watch ending, and the watch opening again after it ended. Answers to
//! reads sent before a barrier still show, but enable nothing. A frame
//! repeating the digest (a search count changed) asks for no tool list. A
//! current overview read that fails does more than a barrier: every list
//! shows as out of date and every open draft closes.
//!
//! A connection's facts: its health, the sign-in or key it uses and its
//! server's address, as the overview gives them. When an overview that
//! answered gives other facts for a shown target's connection than the one
//! before, as when a new sign-in is bound, its list is read again even while
//! the watch is down or before a fresh overview: the server may list other
//! tools now. Such a list shows, but enables nothing until the freshness
//! above holds.
//!
//! Writes: while a change to a tool is out, no window may send another to
//! that tool of that connection. When its result comes, the tool stays
//! locked until a list sent after the result answers, so a list that was
//! already on its way can't show the old state as pressable. One approval of
//! several tools holds each of them so.
//!
//! Reads are stamped in the order they are sent ([`Stamp`]), and each answer
//! comes back with its stamp, so an answer is always judged by when its read
//! went out, not by when it arrived.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use super::target::Target;
use super::write::{Action, Batch, Write, outcome_words};
use super::{Choice, face};
use crate::wire::connections::tools::{List, ListError, ListError::Unread, Refusal, Refused, Tool};
use crate::wire::connections::{Connection, Health, Overview};

/// What a connection's tool list rests on, as the overview gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Facts {
    state: Health,
    credential: Option<String>,
    url: Option<String>,
}

impl Facts {
    fn of(connection: &Connection) -> Self {
        Self {
            state: connection.state,
            credential: connection.credential.clone(),
            url: connection.url.clone(),
        }
    }
}

/// A first tool list that couldn't be read.
pub const LIST_UNREAD: &str = "The tool list couldn\u{2019}t be read.";
/// A later tool list that couldn't be read, under the rows last read.
pub const OUT_OF_DATE: &str = "This tool list may be out of date.";
pub const TRY_AGAIN: &str = "Try again";

/// When something was sent or happened: a later one has a greater stamp.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stamp(u64);

/// One target some window shows the tool area of.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    target: Target,
    /// The latest list that answered, with when it was sent.
    list: Option<(Stamp, List)>,
    /// The list read on its way.
    out: Option<Stamp>,
    /// Another list is wanted: on first sight, after a barrier, after a
    /// fresh overview naming a new digest, after a write's result, and on
    /// Try again. Many reasons while one read is out still make one read.
    wanted: bool,
    /// The last list read failed, or a current overview read did: the rows
    /// may be out of date until a list sent after a fresh overview answers.
    failed: bool,
    /// Its connection's facts in the last overview that answered; none
    /// while no overview that answered named the connection.
    facts: Option<Facts>,
    /// Its connection's facts changed, or the person asked for the list once
    /// more: the wanted list is read without waiting for the watch or a
    /// fresh overview.
    refresh: bool,
    /// The unambiguous rows and how long each has been safe to review.
    /// A duplicate name has no usable row, even if both copies look alike.
    rows: HashMap<String, Option<Row>>,
    /// The words of the last change to each tool that didn't go through,
    /// by tool name.
    notices: Vec<(String, &'static str)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    index: usize,
    since: Stamp,
    /// Two tools can first appear in the same list. Keep the index from
    /// that list with its stamp so they remain distinct even if reordered.
    first_index: usize,
}

impl Entry {
    fn new(target: Target, facts: Option<Facts>) -> Self {
        Self {
            target,
            list: None,
            out: None,
            wanted: true,
            failed: false,
            facts,
            refresh: false,
            rows: HashMap::new(),
            notices: Vec::new(),
        }
    }

    fn row(&self, tool: &str) -> Option<&Tool> {
        let row = self.rows.get(tool)?.as_ref()?;
        self.list.as_ref()?.1.tools.get(row.index)
    }

    fn since(&self, tool: &str) -> Option<Stamp> {
        Some(self.rows.get(tool)?.as_ref()?.since)
    }

    // Keep the last list for display, but retire its reviews immediately.
    // A window can miss both a failure and its recovery between draws.
    fn failed(&mut self) {
        self.failed = true;
        self.rows.clear();
    }

    /// A review survives a refresh only for an unchanged, unique row. Match
    /// by name once per row so a large list doesn't need a scan per tool.
    fn take_list(&mut self, sent: Stamp, list: List) {
        let mut rows = HashMap::with_capacity(list.tools.len());
        for (index, tool) in list.tools.iter().enumerate() {
            rows.entry(tool.name.clone())
                .and_modify(|row| *row = None)
                .or_insert_with(|| {
                    let previous = self.rows.get(&tool.name).copied().flatten().filter(|row| {
                        self.list
                            .as_ref()
                            .and_then(|(_, list)| list.tools.get(row.index))
                            == Some(tool)
                    });
                    Some(match previous {
                        Some(row) => Row { index, ..row },
                        None => Row {
                            index,
                            since: sent,
                            first_index: index,
                        },
                    })
                });
        }
        self.rows = rows;
        self.list = Some((sent, list));
    }
}

/// A change sent, the tools it changes, and when its result came.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Lock {
    target: Target,
    tools: Vec<String>,
    action: Action,
    sent: Stamp,
    settled: Option<Stamp>,
}

impl Lock {
    fn holds(&self, connection_id: &str, tool: &str) -> bool {
        self.target.connection_id == connection_id && self.tools.iter().any(|name| name == tool)
    }
}

/// Every window's tool lists, their freshness and the changes on their way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shared {
    clock: u64,
    /// The last barrier.
    barrier: Stamp,
    /// The overview digest last heard of, from a frame or a fresh overview.
    known: Option<String>,
    /// The overview sent after the last barrier that answered, with its
    /// digest. Lists sent after it can enable controls.
    checked: Option<(Stamp, String)>,
    /// The last overview read sent.
    asked: Option<Stamp>,
    /// The watch ended and hasn't opened again: nothing read now can be
    /// trusted to stay true, so nothing enables controls.
    recovering: bool,
    /// Each connection's facts in the last overview that answered, by
    /// connection id: a target shown later starts from them.
    facts: HashMap<String, Facts>,
    entries: Vec<Entry>,
    locks: Vec<Lock>,
}

impl Shared {
    fn stamp(&mut self) -> Stamp {
        self.clock += 1;
        Stamp(self.clock)
    }

    /// Disables every control until a fresh overview and then a fresh list
    /// answer. True when a window shows a tool area.
    fn barrier(&mut self) -> bool {
        self.barrier = self.stamp();
        self.checked = None;
        for entry in &mut self.entries {
            entry.wanted = true;
        }
        !self.entries.is_empty()
    }

    fn entry(&self, target: &Target) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.target == *target)
    }

    fn locked(&self, connection_id: &str, tool: &str) -> bool {
        self.locks
            .iter()
            .any(|lock| lock.holds(connection_id, tool))
    }

    /// Whether `entry`'s list was sent after the overview that answered
    /// after the last barrier, and answered.
    fn fresh(&self, entry: &Entry) -> bool {
        match (&self.checked, &entry.list) {
            (Some((checked, _)), Some((sent, _))) => {
                !self.recovering && !entry.failed && sent > checked
            }
            _ => false,
        }
    }

    // ---- What windows show

    /// Notes the targets whose tool area some window shows now, each once.
    /// A target no window shows any longer is forgotten, with its rows: a
    /// window showing it again starts from a new list. So is the lock of a
    /// settled change to a connection no window shows. True when what
    /// windows show changed.
    pub fn demand(&mut self, shown: &[Target]) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| shown.contains(&entry.target));
        let mut changed = self.entries.len() != before;
        for target in shown {
            if self.entry(target).is_none() {
                let facts = self.facts.get(&target.connection_id).cloned();
                self.entries.push(Entry::new(target.clone(), facts));
                changed = true;
            }
        }
        let entries = &self.entries;
        self.locks.retain(|lock| {
            lock.settled.is_none()
                || entries
                    .iter()
                    .any(|entry| entry.target.connection_id == lock.target.connection_id)
        });
        changed
    }

    /// What the tool area of `target` shows, while some window shows it.
    pub fn view(&self, target: &Target) -> Option<View<'_>> {
        Some(View {
            shared: self,
            entry: self.entry(target)?,
        })
    }

    /// Try again, under a list that couldn't be read. True when a read is
    /// now wanted.
    pub fn retry(&mut self, target: &Target) -> bool {
        match self
            .entries
            .iter_mut()
            .find(|entry| entry.target == *target)
        {
            Some(entry) if entry.failed && entry.out.is_none() && !entry.wanted => {
                entry.wanted = true;
                true
            }
            _ => false,
        }
    }

    /// Retry, beside a program on this computer that didn't start: asks for
    /// its tools once more, whether or not the last list could be read,
    /// because asking is what has the program started again. The read goes at
    /// once, and like any other it enables a control only while the list is
    /// fresh. True when a read is now wanted; none is while one is out.
    pub fn ask_again(&mut self, target: &Target) -> bool {
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.target == *target && entry.out.is_none() && !entry.refresh);
        let Some(entry) = entry else {
            return false;
        };
        entry.wanted = true;
        entry.refresh = true;
        true
    }

    // ---- The overview and its watch

    /// A watch frame came, naming the overview's digest now. A digest other
    /// than the one known is a barrier; the same one changes nothing here.
    /// True when controls a window shows were disabled.
    pub fn frame(&mut self, digest: &str) -> bool {
        if self.known.as_deref() == Some(digest) {
            return false;
        }
        self.known = Some(digest.to_owned());
        self.barrier()
    }

    /// The watch ended, however: until it opens again nothing enables
    /// controls. True when controls a window shows were disabled.
    pub fn watch_ended(&mut self) -> bool {
        self.recovering = true;
        self.barrier()
    }

    /// The watch is established again after it ended. Being subscribed
    /// proves nothing about what changed meanwhile, so this is a barrier
    /// too: a new overview and then a new list must answer. Called again
    /// before the watch ends again, it does nothing, so one recovery makes
    /// one round of reads however many times it is reported. True when it
    /// was a recovery.
    pub fn watch_opened(&mut self) -> bool {
        if !std::mem::take(&mut self.recovering) {
            return false;
        }
        self.barrier();
        true
    }

    /// Whether a window's tool area waits for an overview that no read
    /// sent since the last barrier will bring. A failed overview read isn't
    /// asked for again here: the overview's own retry, after its pause,
    /// brings the next.
    pub fn wants_overview(&self) -> bool {
        !self.recovering
            && self.checked.is_none()
            && self.asked.is_none_or(|asked| asked < self.barrier)
            && self.entries.iter().any(|entry| entry.wanted)
    }

    /// An overview read is being sent, for whatever reason; its answer
    /// comes back with this stamp.
    pub fn overview_sent(&mut self) -> Stamp {
        let sent = self.stamp();
        self.asked = Some(sent);
        sent
    }

    /// Whether the overview read stamped `sent` was superseded: sent before
    /// the last barrier, before the overview checked or before another
    /// overview read.
    fn superseded(&self, sent: Stamp) -> bool {
        sent < self.barrier
            || self.asked.is_some_and(|asked| sent < asked)
            || self
                .checked
                .as_ref()
                .is_some_and(|(checked, _)| sent < *checked)
    }

    /// The overview read stamped `sent` answered with `overview`. Each shown
    /// target whose connection's facts differ from those in the overview
    /// that answered before is read again, even while the watch is down.
    /// An answer to a superseded read changes nothing. Only which reads are
    /// wanted changes, which no window draws.
    pub fn connections_answered(&mut self, sent: Stamp, overview: &Overview) {
        if self.superseded(sent) {
            return;
        }
        self.facts = overview
            .connections
            .iter()
            .map(|connection| (connection.connection_id.clone(), Facts::of(connection)))
            .collect();
        for entry in &mut self.entries {
            let now = self.facts.get(&entry.target.connection_id).cloned();
            if entry.facts != now {
                entry.facts = now;
                entry.wanted = true;
                entry.refresh = true;
            }
        }
    }

    /// The overview read stamped `sent` answered with `digest`, or failed
    /// (`None`). An answer to a read already superseded, sent before the
    /// last barrier, before the overview checked or before another overview
    /// read, changes nothing, not even by failing. A current failure
    /// disables every control and marks every list out of date, which
    /// closes the drafts open on it. An answer while the watch is down
    /// enables nothing. A fresh answer naming the digest already checked
    /// changes nothing, so a count's refresh asks for no tool list; one
    /// naming a new digest needs new lists. True when what windows show
    /// changed.
    pub fn overview_answered(&mut self, sent: Stamp, digest: Option<&str>) -> bool {
        if self.superseded(sent) {
            return false;
        }
        let Some(digest) = digest else {
            self.checked = None;
            for entry in &mut self.entries {
                entry.failed();
            }
            return !self.entries.is_empty();
        };
        if self.recovering {
            return false;
        }
        self.known = Some(digest.to_owned());
        if self
            .checked
            .as_ref()
            .is_some_and(|(_, checked)| checked == digest)
        {
            return false;
        }
        self.checked = Some((sent, digest.to_owned()));
        for entry in &mut self.entries {
            entry.wanted = true;
        }
        !self.entries.is_empty()
    }

    // ---- Tool lists

    /// The tool lists to send now, each with the stamp its answer comes back
    /// with: one per target that wants one and has none on its way, once a
    /// fresh overview has answered, or at once when its connection's facts
    /// changed.
    pub fn reads(&mut self) -> Vec<(Target, Stamp)> {
        let current = !self.recovering && self.checked.is_some();
        let mut reads = Vec::new();
        let mut clock = self.clock;
        for entry in &mut self.entries {
            if entry.wanted && entry.out.is_none() && (current || entry.refresh) {
                clock += 1;
                entry.wanted = false;
                entry.refresh = false;
                entry.out = Some(Stamp(clock));
                reads.push((entry.target.clone(), Stamp(clock)));
            }
        }
        self.clock = clock;
        reads
    }

    /// The list read of `target` stamped `sent` answered. An answer for a
    /// target no window shows now, or to a read since replaced, is dropped.
    /// Only a list sent after the fresh overview clears an earlier failure.
    /// A list releases the lock of every change to the connection whose
    /// result came before the list was sent. True when what windows show
    /// changed.
    pub fn list_answered(
        &mut self,
        target: &Target,
        sent: Stamp,
        answer: Result<List, ListError>,
    ) -> bool {
        let checked = self.checked.as_ref().map(|(checked, _)| *checked);
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.target == *target && entry.out == Some(sent))
        else {
            return false;
        };
        entry.out = None;
        match answer {
            Ok(list) => {
                if checked.is_some_and(|checked| sent > checked) {
                    entry.failed = false;
                }
                entry.take_list(sent, list);
                self.locks.retain(|lock| {
                    lock.target.connection_id != target.connection_id
                        || lock.settled.is_none_or(|settled| settled > sent)
                });
            }
            Err(ListError::NotFromServer) => {
                // Retire controls from the old list, including any open
                // review. No retry is due until the overview changes.
                entry.list = None;
                entry.rows.clear();
                entry.notices.clear();
                entry.failed = false;
            }
            Err(Unread) => entry.failed(),
        }
        true
    }

    // ---- Changes

    /// The change a press asks for, when everything the person saw is still
    /// so: the press was drawn in this very window, which shows the same
    /// target as then, with the same review or label editor, still standing;
    /// the list the row came from is still the latest and fresh; the row's
    /// every value is unchanged; the row still offers the control; and no
    /// change to the tool is on its way. Asked before the input gate
    /// (`crate::gate`) uses up the press's one authorisation.
    pub fn check(&self, press: &Press, local: &Local) -> Option<Write> {
        if press.local != local.id
            || local.shown.as_ref() != Some(&press.target)
            || local.sight != press.sight
            || local.draft.as_ref() != press.draft.as_ref()
        {
            return None;
        }
        let entry = self.entry(&press.target)?;
        let row = entry.row(&press.row.name)?;
        if !self.fresh(entry)
            || entry.list.as_ref().map(|(sent, _)| *sent) != Some(press.list)
            || *row != press.row
            || self.locked(&press.target.connection_id, &row.name)
        {
            return None;
        }
        let offer = face(row).offer;
        let drafted = |kind: DraftKind| {
            press.draft.as_ref().is_some_and(|draft| {
                draft.target == press.target
                    && draft.tool == row.name
                    && draft.kind == kind
                    && self.keeps(draft)
            })
        };
        let allowed = match press.action {
            Action::Approve => offer.review && drafted(DraftKind::Review),
            Action::TurnOff => offer.turn_off,
            Action::TurnOn => offer.turn_on,
            Action::Label(choice) => {
                offer.label
                    && choice.label() != row.label
                    && drafted(DraftKind::Label(Some(choice)))
            }
        };
        allowed.then(|| Write {
            target: press.target.clone(),
            tool: row.name.clone(),
            revision: row.revision.clone(),
            action: press.action,
        })
    }

    /// Notes `write` as sent, once the input gate let its press through,
    /// and gives the stamp its result comes back with. None, and nothing
    /// to send, while another change to the tool is out.
    pub fn send(&mut self, write: &Write) -> Option<Stamp> {
        self.lock(&write.target, vec![write.tool.clone()], write.action)
    }

    /// [`Shared::send`] for one approval of several tools. None, and
    /// nothing to send, while another change to any of them is out.
    pub fn send_batch(&mut self, batch: &Batch) -> Option<Stamp> {
        self.lock(
            &batch.target,
            batch.tools.iter().map(|(name, _)| name.clone()).collect(),
            Action::Approve,
        )
    }

    fn lock(&mut self, target: &Target, tools: Vec<String>, action: Action) -> Option<Stamp> {
        if tools
            .iter()
            .any(|tool| self.locked(&target.connection_id, tool))
        {
            return None;
        }
        for entry in &mut self.entries {
            // A covered window may next draw after both the write and the
            // refresh. Even an unchanged reply needs a new review there.
            if entry.target.connection_id == target.connection_id {
                for tool in &tools {
                    entry.rows.remove(tool);
                }
            }
            if entry.target == *target {
                entry.notices.retain(|(tool, _)| !tools.contains(tool));
            }
        }
        let sent = self.stamp();
        self.locks.push(Lock {
            target: target.clone(),
            tools,
            action,
            sent,
            settled: None,
        });
        Some(sent)
    }

    /// The change stamped `sent` came to `result`. Its words show on its
    /// tool only while its own target shows; the connection's list is read
    /// again where some window shows it, and the tool stays locked until
    /// that list answers. Where none shows it, its lock goes and the next
    /// sight starts from a new list. True when the change was out.
    pub fn settled(&mut self, sent: Stamp, result: Result<(), Refusal>) -> bool {
        self.unlock(sent, |lock| {
            let words = outcome_words(lock.action, result.err()?);
            Some((lock.tools.first()?.clone(), words))
        })
    }

    /// [`Shared::settled`] for one approval of several tools. The dialog it
    /// was pressed in says how it went; of the rows, only the one the
    /// refusal names says why, so it still does once the dialog has closed.
    pub fn batch_settled(&mut self, sent: Stamp, result: &Result<(), Refused>) -> bool {
        self.unlock(sent, |_| {
            let refused = result.as_ref().err()?;
            Some((
                refused.tool.clone()?,
                outcome_words(Action::Approve, refused.refusal),
            ))
        })
    }

    /// Marks the change stamped `sent` as settled, with the line `said` gives
    /// one of its tools.
    fn unlock(
        &mut self,
        sent: Stamp,
        said: impl FnOnce(&Lock) -> Option<(String, &'static str)>,
    ) -> bool {
        let at = self.stamp();
        let Some(lock) = self
            .locks
            .iter_mut()
            .find(|lock| lock.sent == sent && lock.settled.is_none())
        else {
            return false;
        };
        lock.settled = Some(at);
        let target = lock.target.clone();
        let mut said = said(lock);
        let mut shown = false;
        for entry in &mut self.entries {
            if entry.target.connection_id != target.connection_id {
                continue;
            }
            shown = true;
            entry.wanted = true;
            if entry.target == target
                && let Some((tool, words)) = said.take()
            {
                entry.notices.retain(|(name, _)| *name != tool);
                entry.notices.push((tool, words));
            }
        }
        if !shown {
            self.locks.retain(|lock| lock.sent != sent);
        }
        true
    }

    /// Whether every one of `rows` may be approved now as it was shown from
    /// `target`'s list stamped `list`: that list is still the latest and
    /// fresh, each row is unchanged and still awaits an approval that can be
    /// given, and no change to any of them is out.
    pub fn stands<'t>(
        &self,
        target: &Target,
        list: Stamp,
        rows: impl IntoIterator<Item = &'t Tool>,
    ) -> bool {
        self.entry(target).is_some_and(|entry| {
            self.fresh(entry)
                && entry.list.as_ref().is_some_and(|(sent, _)| *sent == list)
                && rows.into_iter().all(|shown| {
                    entry.row(&shown.name).is_some_and(|row| {
                        row == shown
                            && face(row).offer.review
                            && !self.locked(&target.connection_id, &row.name)
                    })
                })
        })
    }

    /// Whether `draft` still stands: its target shows with a list read
    /// well, no list since it opened changed any of its tool's facts (its
    /// revision, label, label source or any other value), its row still
    /// offers it, and no change to its tool is out. A barrier alone leaves
    /// it open, with its controls disabled. Once its facts changed it never
    /// stands again, even if a later list shows them as they were.
    fn keeps(&self, draft: &Draft) -> bool {
        let Some(entry) = self.entry(&draft.target) else {
            return false;
        };
        let Some(row) = entry.row(&draft.tool) else {
            return false;
        };
        let offer = face(row).offer;
        !entry.failed
            && !self.locked(&draft.target.connection_id, &draft.tool)
            && entry
                .since(&draft.tool)
                .is_some_and(|since| since <= draft.since)
            && match draft.kind {
                DraftKind::Review => offer.review,
                DraftKind::Label(_) => offer.label,
            }
    }

    /// The stamp of `target`'s list when `row` is its current row, the list
    /// is fresh and no change to the tool is out: a row a window may open a
    /// review or an editor on.
    fn current(&self, target: &Target, row: &Tool) -> Option<Stamp> {
        let entry = self.entry(target)?;
        let (sent, _) = entry.list.as_ref()?;
        (self.fresh(entry)
            && entry.row(&row.name) == Some(row)
            && !self.locked(&target.connection_id, &row.name))
        .then_some(*sent)
    }
}

pub const CHECKING_TOOLS: &str = "Checking for tools…";

/// What one target's tool area shows.
#[derive(Clone, Copy, Debug)]
pub struct View<'a> {
    shared: &'a Shared,
    entry: &'a Entry,
}

impl<'a> View<'a> {
    /// The first list may be waiting for a fresh overview after a restart.
    /// No list by itself isn't enough: some connections don't supply one.
    pub fn awaiting_first_list(&self) -> bool {
        self.entry.list.is_none()
            && !self.entry.failed
            && (self.entry.wanted || self.entry.out.is_some())
    }

    /// Only a complete, current list can give a count. An empty list
    /// already has a sentence of its own in the tool area.
    pub fn count(&self) -> Option<usize> {
        let list = self.list()?;
        (self.shared.fresh(self.entry) && list.skipped == 0 && !list.tools.is_empty())
            .then_some(list.tools.len())
    }

    /// The latest list that answered; none before one has. A list that
    /// failed after it leaves it showing, out of date.
    pub fn list(&self) -> Option<&'a List> {
        self.entry.list.as_ref().map(|(_, list)| list)
    }

    /// The line over the rows, with Try again, when the last list read
    /// failed or a current overview read did.
    pub fn problem(&self) -> Option<&'static str> {
        self.entry.failed.then(|| {
            if self.entry.list.is_some() {
                OUT_OF_DATE
            } else {
                LIST_UNREAD
            }
        })
    }

    /// Whether the controls of the tool `tool` may be pressed: the list is
    /// fresh and no change to the tool is out.
    pub fn live(&self, tool: &str) -> bool {
        self.shared.fresh(self.entry) && !self.shared.locked(&self.entry.target.connection_id, tool)
    }

    /// The tools that await approval and can be approved, in the service's
    /// order.
    pub fn approvable(&self) -> impl Iterator<Item = &'a Tool> + use<'a> {
        self.list()
            .into_iter()
            .flat_map(|list| &list.tools)
            .filter(|tool| face(tool).offer.review)
    }

    /// Whether all of [`View::approvable`] may be reviewed together now: the
    /// list is fresh and no change to any of them is out.
    pub fn all_live(&self) -> bool {
        self.shared.fresh(self.entry)
            && self.approvable().all(|tool| {
                !self
                    .shared
                    .locked(&self.entry.target.connection_id, &tool.name)
            })
    }

    /// The latest list that answered, with its stamp, while no read of it or
    /// of the overview has failed since.
    pub(super) fn latest(&self) -> Option<(Stamp, &'a List)> {
        self.entry
            .list
            .as_ref()
            .filter(|_| !self.entry.failed)
            .map(|(sent, list)| (*sent, list))
    }

    /// Why the last change to the tool `tool` didn't go through, or may not
    /// have.
    pub fn notice(&self, tool: &str) -> Option<&'static str> {
        self.entry
            .notices
            .iter()
            .find(|(name, _)| name == tool)
            .map(|(_, words)| *words)
    }

    /// Identify an uninterrupted view of the same tool and draft, even if
    /// several replies arrive between draws. No server text goes in the key.
    pub fn controls_key(&self, local: &Local, tool: &str) -> String {
        let Some(row) = self.entry.rows.get(tool).copied().flatten() else {
            return "unavailable".into();
        };
        let opening = local
            .draft()
            .filter(|draft| draft.tool == tool)
            .map_or(0, |draft| draft.opened);
        format!(
            "{}-{}-{}-{}-{opening}",
            local.id, local.sight, row.since.0, row.first_index
        )
    }

    /// The press `action` on `row` would be, drawn now in the window whose
    /// tool area is `local`: it remembers that window, the list the row came
    /// from and the window's sight of the target, so it counts only in that
    /// window and only while that list and that sight are still current.
    pub fn press(&self, row: &Tool, action: Action, local: &Local) -> Press {
        Press {
            target: self.entry.target.clone(),
            row: row.clone(),
            action,
            draft: local.draft.clone(),
            list: self
                .entry
                .list
                .as_ref()
                .map(|(sent, _)| *sent)
                .unwrap_or_default(),
            local: local.id,
            sight: local.sight,
        }
    }
}

// ---- One window's review or label editor

/// What an open draft is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftKind {
    /// The inline review of a tool awaiting approval.
    Review,
    /// The label editor, with the label chosen, if one is.
    Label(Option<Choice>),
}

/// A review or a label editor open on one row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub target: Target,
    pub tool: String,
    /// The revision of the row it opened on.
    pub revision: String,
    pub kind: DraftKind,
    /// The list it opened on: a later list that changes its tool's facts
    /// retires it.
    since: Stamp,
    /// Which opening this is in its window, so a press drawn on a draft
    /// that was closed doesn't count on one opened again just like it.
    opened: u64,
}

/// A number no other [`Local`] in this run of the app has.
fn next_local() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// One window's tool area: the target it shows, and its open review or
/// label editor, at most one at a time. Each is its own: it can't be cloned,
/// and a press drawn in one never counts in another, however alike the two
/// are.
#[derive(Debug, PartialEq, Eq)]
pub struct Local {
    id: u64,
    shown: Option<Target>,
    /// Counts each change of the target shown, so a press drawn before the
    /// window left a target doesn't count once it shows it again.
    sight: u64,
    draft: Option<Draft>,
    opened: u64,
}

impl Default for Local {
    fn default() -> Self {
        Self {
            id: next_local(),
            shown: None,
            sight: 0,
            draft: None,
            opened: 0,
        }
    }
}

impl Local {
    pub fn draft(&self) -> Option<&Draft> {
        self.draft.as_ref()
    }

    /// Notes the target whose tool area the window shows now, if any: none
    /// for another package, a plugin with no target, or the Update and
    /// Remove screens. Another target than before closes the draft. True
    /// when it changed.
    pub fn show(&mut self, target: Option<&Target>) -> bool {
        if self.shown.as_ref() == target {
            return false;
        }
        self.shown = target.cloned();
        self.sight += 1;
        self.draft = None;
        true
    }

    fn open(&mut self, shared: &Shared, target: &Target, row: &Tool, kind: DraftKind) -> bool {
        if self.shown.as_ref() != Some(target) {
            return false;
        }
        let Some(since) = shared.current(target, row) else {
            return false;
        };
        self.opened += 1;
        self.draft = Some(Draft {
            target: target.clone(),
            tool: row.name.clone(),
            revision: row.revision.clone(),
            kind,
            since,
            opened: self.opened,
        });
        true
    }

    /// Review… on `row`: opens its review in place of any other draft.
    pub fn review(&mut self, shared: &Shared, target: &Target, row: &Tool) -> bool {
        face(row).offer.review && self.open(shared, target, row, DraftKind::Review)
    }

    /// Change label… on `row`: opens its label editor with the tool's own
    /// label chosen, or none for a tool not classified.
    pub fn edit_label(&mut self, shared: &Shared, target: &Target, row: &Tool) -> bool {
        face(row).offer.label
            && self.open(shared, target, row, DraftKind::Label(Choice::of(row.label)))
    }

    /// Picks `choice` in the open label editor. True when it changed.
    pub fn choose(&mut self, choice: Choice) -> bool {
        match &mut self.draft {
            Some(Draft {
                kind: DraftKind::Label(chosen),
                ..
            }) if *chosen != Some(choice) => {
                *chosen = Some(choice);
                true
            }
            _ => false,
        }
    }

    /// Cancel, or Escape: closes the draft and changes nothing else.
    pub fn cancel(&mut self) -> bool {
        self.draft.take().is_some()
    }

    /// Whether the label editor open on `row` may save: a label is chosen
    /// and it differs from the tool's own.
    pub fn can_save(&self, row: &Tool) -> bool {
        matches!(
            &self.draft,
            Some(Draft { tool, revision, kind: DraftKind::Label(Some(choice)), .. })
                if *tool == row.name && *revision == row.revision && choice.label() != row.label
        )
    }

    /// Closes the draft once it no longer stands ([`Shared::keeps`]): its
    /// target is gone, its list or the overview failed, a list changed any
    /// of its tool's facts, its row no longer offers it, or a change to its
    /// tool went out. True when it closed.
    pub fn keep(&mut self, shared: &Shared) -> bool {
        if self
            .draft
            .as_ref()
            .is_some_and(|draft| !shared.keeps(draft))
        {
            self.draft = None;
            return true;
        }
        false
    }
}

/// A press on a write control, as the window drew it ([`View::press`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Press {
    pub target: Target,
    /// The row pressed on, with every value as drawn.
    pub row: Tool,
    pub action: Action,
    /// The window's draft as drawn.
    pub draft: Option<Draft>,
    /// The list the row came from.
    list: Stamp,
    /// The window it was drawn in.
    local: u64,
    /// The window's sight of the target.
    sight: u64,
}

#[cfg(test)]
mod tests;
