//! Delivery is read for visible results, independently of publishing a change.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use alfonso_core::{
    model::Source,
    panes::spending::{Scope, Span, draft, settings as limits, shared::Change},
    wire::{
        setting_status::{Error, RecordKey, RecordSet, RecordStatus, SettingRecords, Snapshot},
        settings::WatchEvent,
        spend_limits::{Computer, Sent},
    },
};
use tokio::task::AbortHandle;

use super::{published, route_epoch};
use crate::{
    dialog::{
        Dialog,
        budget::{Opened, SharedOpened},
    },
    panes::analytics::{budget_shared, budgets},
    shown::Shown,
    source::Data,
    state::{App, WindowId},
};

#[cfg(all(test, tests_in = "source"))]
mod tests;
mod transport;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Unit {
    OverallDay,
    OverallMonth,
    DefaultDay,
    DefaultMonth,
}

impl Unit {
    const ALL: [Self; 4] = [
        Self::OverallDay,
        Self::OverallMonth,
        Self::DefaultDay,
        Self::DefaultMonth,
    ];

    pub(super) fn of(scope: &Scope, span: Span) -> Self {
        match (scope, span) {
            (Scope::Overall, Span::Day) => Self::OverallDay,
            (Scope::Overall, Span::Month) => Self::OverallMonth,
            (Scope::EveryAlfonso, Span::Day) => Self::DefaultDay,
            (Scope::EveryAlfonso, Span::Month) => Self::DefaultMonth,
            _ => unreachable!("shared budget reviews only open for supported limits"),
        }
    }

    pub(crate) fn scope(self) -> Scope {
        match self {
            Self::OverallDay | Self::OverallMonth => Scope::Overall,
            Self::DefaultDay | Self::DefaultMonth => Scope::EveryAlfonso,
        }
    }

    pub(crate) fn span(self) -> Span {
        match self {
            Self::OverallDay | Self::DefaultDay => Span::Day,
            Self::OverallMonth | Self::DefaultMonth => Span::Month,
        }
    }

    fn pointer(self) -> String {
        draft::period_path(&self.scope(), self.span())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Published {
    pub(super) unit: Unit,
    pub(super) key: RecordKey,
    pub(super) change: Change,
}

#[derive(Debug, PartialEq, Eq)]
enum Subject {
    Absent,
    Unavailable,
    Records(SettingRecords),
}

#[derive(Default, Debug, PartialEq, Eq)]
enum Status {
    #[default]
    Unread,
    Failed,
    Ready(Box<[Subject; 4]>),
}

impl Status {
    fn of(resolve: impl Fn(&str) -> Result<Option<SettingRecords>, Error>) -> Self {
        Self::Ready(Box::new(Unit::ALL.map(|unit| {
            match resolve(&unit.pointer()) {
                Ok(Some(records)) => Subject::Records(records),
                Ok(None) => Subject::Absent,
                Err(_) => Subject::Unavailable,
            }
        })))
    }

    fn subjects(&self) -> impl Iterator<Item = (Unit, &Subject)> {
        let subjects = match self {
            Self::Ready(subjects) => subjects.as_slice(),
            _ => &[],
        };
        Unit::ALL.into_iter().zip(subjects)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Link {
    Hidden,
    Open,
    Retry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Visit {
    pub(crate) window: WindowId,
    pub(crate) pane: u64,
    version: u64,
}

impl Visit {
    pub(crate) fn current(s: &App, window: WindowId, pane: u64) -> Self {
        Self {
            window,
            pane,
            version: Shown::version(&s.windows.get(window).dialog),
        }
    }
}

#[derive(PartialEq, Eq)]
struct Viewing {
    visit: Visit,
    pin: Option<Published>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Turn {
    epoch: u64,
    number: u64,
}

struct Task(Turn, AbortHandle);

impl Drop for Task {
    fn drop(&mut self) {
        self.1.abort();
    }
}

type Keys = BTreeSet<RecordKey>;

struct Group {
    turn: Turn,
    _watch: Task,
    read: Option<Task>,
    snapshot: Option<Snapshot>,
    watched: bool,
}

#[derive(Default)]
pub(in crate::source::settings_reads) struct Reads {
    pages: HashSet<(WindowId, u64)>,
    views: HashMap<WindowId, Viewing>,
    epoch: Option<u64>,
    machine: Option<String>,
    number: u64,
    due: bool,
    status_read: Option<Task>,
    status: Status,
    groups: BTreeMap<Keys, Group>,
}

impl Reads {
    fn turn(&mut self, epoch: u64) -> Turn {
        self.number += 1;
        Turn {
            epoch,
            number: self.number,
        }
    }

    fn reset(&mut self, epoch: Option<u64>) -> bool {
        if self.epoch == epoch {
            return false;
        }
        self.epoch = epoch;
        self.machine = None;
        self.due = true;
        self.status = Status::Unread;
        self.status_read = None;
        self.groups.clear();
        true
    }

    fn status_answer(&mut self, turn: Turn, status: Status) -> bool {
        if self.epoch != Some(turn.epoch)
            || self.status_read.as_ref().map(|task| task.0) != Some(turn)
        {
            return false;
        }
        self.status_read = None;
        // A notice during the read means its answer may predate the change.
        if self.due {
            return false;
        }
        if self.status != status {
            self.status = status;
            return true;
        }
        // A current read can enable restore again even if its keys stayed put.
        self.views.values().any(|view| view.pin.is_some())
    }

    fn record_answer(&mut self, keys: &Keys, turn: Turn, frame: Frame) -> bool {
        let Some(group) = self.groups.get_mut(keys).filter(|group| group.turn == turn) else {
            return false;
        };
        if self.epoch != Some(turn.epoch) {
            return false;
        }
        match frame {
            Frame::Read(snapshot) => {
                if group.read.take().is_none() || group.watched {
                    return false;
                }
                // The record may have advanced since the status that found it.
                self.due |= snapshot.is_some();
                group.snapshot = snapshot;
                true
            }
            Frame::Watch(snapshot) => {
                group.watched = true;
                if group.snapshot.as_ref() == Some(&snapshot) {
                    return false;
                }
                group.snapshot = Some(snapshot);
                self.due = true;
                true
            }
        }
    }

    fn link(&self) -> Link {
        if self.epoch.is_none() || self.status == Status::Failed {
            Link::Retry
        } else if self
            .status
            .subjects()
            .any(|(_, subject)| *subject != Subject::Absent)
        {
            Link::Open
        } else {
            Link::Hidden
        }
    }

    fn reconcile(
        &mut self,
        epoch: u64,
        mut start: impl FnMut(Turn, Keys, RecordSet) -> Group,
    ) -> bool {
        let wanted: BTreeSet<_> = self
            .views
            .values()
            .map(|view| keys(&self.status, view.pin.as_ref()))
            .filter(|keys| !keys.is_empty())
            .collect();
        self.groups.retain(|keys, _| wanted.contains(keys));
        let mut changed = false;
        for keys in wanted {
            if !self.groups.contains_key(&keys)
                && let Ok(records) = RecordSet::new(keys.iter().cloned().collect())
            {
                let turn = self.turn(epoch);
                self.groups.insert(keys.clone(), start(turn, keys, records));
                changed = true;
            }
        }
        changed
    }
}

enum Frame {
    Read(Option<Snapshot>),
    Watch(Snapshot),
}

pub(in crate::source::settings_reads) fn disconnect(data: &mut Data) {
    Shown::apply(&mut data.settings_reads, |inbox| inbox.delivery.reset(None));
}

pub(in crate::source::settings_reads) fn notice(data: &mut Data, event: &WatchEvent) {
    if matches!(event, WatchEvent::Resync(_))
        || matches!(event, WatchEvent::Change { module_id, project_id: None, workspace_id: None, .. } if module_id == limits::MODULE)
    {
        refresh(data);
    }
}

fn refresh(data: &mut Data) {
    Shown::apply(&mut data.settings_reads, |inbox| {
        let reads = &mut inbox.delivery;
        if reads.pages.is_empty() {
            return false;
        }
        let changed = !reads.due;
        reads.due = true;
        changed
    });
}

fn panes(s: &App, window: WindowId) -> impl Iterator<Item = u64> + '_ {
    s.shown_panes(window)
        .into_iter()
        .filter_map(move |(pane, component)| {
            (component == crate::views::Component::Analytics
                && budgets::shown_in(s, window)
                && budget_shared::selected(s, window, pane))
            .then_some(pane)
        })
}

fn viewing(s: &App, window: WindowId) -> Option<Viewing> {
    let Some(Dialog::Budget(opened)) = &*s.windows.get(window).dialog else {
        return None;
    };
    let (pane, pin) = match &**opened {
        Opened::Shared(SharedOpened::Results { pane }) => (*pane, None),
        Opened::Shared(SharedOpened::Review(owner)) => (owner.pane, Some(published(s, *owner)?)),
        _ => return None,
    };
    panes(s, window).any(|p| p == pane).then(|| Viewing {
        visit: Visit::current(s, window, pane),
        pin,
    })
}

pub(crate) fn current(s: &App, visit: Visit) -> bool {
    s.windows.has(visit.window) && viewing(s, visit.window).is_some_and(|held| held.visit == visit)
}

pub(crate) fn page_link(s: &App) -> Link {
    if s.model.source != Source::Live {
        return Link::Hidden;
    }
    s.data.settings_reads.delivery.link()
}

pub(crate) fn page_press(s: &mut App, window: WindowId, pane: u64, link: Link) {
    if !s.windows.has(window)
        || !panes(s, window).any(|p| p == pane)
        || s.windows.get(window).dialog.is_some()
        || page_link(s) != link
    {
        return;
    }
    match link {
        Link::Open => s.open_dialog(
            window,
            Dialog::Budget(Box::new(Opened::Shared(SharedOpened::Results { pane }))),
        ),
        Link::Retry => refresh(&mut s.data),
        Link::Hidden => return,
    }
    s.wake_for_poll();
}

pub(crate) fn retry(s: &mut App, visit: Visit) {
    if current(s, visit) && s.data.settings_reads.delivery.link() == Link::Retry {
        refresh(&mut s.data);
        s.wake_for_poll();
    }
}

fn usable(pin: Option<&Published>, unit: Unit, key: &RecordKey) -> bool {
    // A corrupted status row cannot move the pinned identity to a different
    // unit or make a conflicting digest replace the reviewed digest.
    pin.is_none_or(|pin| key.id() != pin.key.id() || (unit == pin.unit && *key == pin.key))
}

fn keys(status: &Status, pin: Option<&Published>) -> Keys {
    let mut keys = Keys::new();
    keys.extend(pin.map(|pin| pin.key.clone()));
    for (unit, subject) in status.subjects() {
        if let Subject::Records(records) = subject {
            keys.extend(
                records
                    .accepted
                    .iter()
                    .chain(&records.pending)
                    .filter(|key| usable(pin, unit, key))
                    .cloned(),
            );
        }
    }
    keys
}

pub(super) fn poll(s: &mut App) {
    let mut pages = HashSet::new();
    let mut views = HashMap::new();
    if s.model.source == Source::Live {
        for window in s.windows.ids() {
            let held = s.windows.get(window);
            if held.on_screen || held.gate.looks_only() {
                pages.extend(panes(s, window).map(|pane| (window, pane)));
                views.extend(viewing(s, window).map(|view| (window, view)));
            }
        }
    }
    let live = s.live.as_ref();
    let route = live
        .and_then(|live| live.shared_consumer(&s.data))
        .filter(|(epoch, _)| *epoch != 0);
    let epoch = route.as_ref().map(|(epoch, _)| *epoch);
    let machine = s
        .data
        .approval_keys
        .shared_reviews
        .machine
        .as_ref()
        .filter(|(at, _)| Some(*at) == epoch)
        .map(|(_, machine)| machine.clone());
    Shown::apply(&mut s.data.settings_reads, |inbox| {
        let reads = &mut inbox.delivery;
        let mut changed = reads.reset(epoch);
        if reads.machine != machine {
            changed = true;
            reads.machine = machine;
        }
        reads.due |= pages.iter().any(|page| !reads.pages.contains(page))
            || views
                .iter()
                .any(|(window, view)| reads.views.get(window) != Some(view));
        reads.pages = pages;
        reads.views = views;
        let (Some(live), Some(route)) = (live, route) else {
            return changed;
        };
        if reads.pages.is_empty() {
            reads.status_read = None;
            reads.status = Status::Unread;
            reads.due = false;
        } else if reads.due && reads.status_read.is_none() {
            let turn = reads.turn(route.0);
            reads.due = false;
            reads.status_read = Some(transport::status(live, route.clone(), turn));
        }
        changed
            | reads.reconcile(route.0, |turn, keys, records| {
                transport::group(live, &route, turn, keys, records)
            })
    });
}

pub(crate) struct Section<'a> {
    pub(crate) unit: Unit,
    pub(crate) key: Option<&'a RecordKey>,
    pub(crate) change: Option<Change>,
    pub(crate) accepted: bool,
    pub(crate) newer: bool,
    pub(crate) status: Option<&'a RecordStatus>,
}

pub(crate) struct Results<'a> {
    pub(crate) sections: Vec<Section<'a>>,
    pub(crate) retry: bool,
    pub(crate) checking: bool,
    pub(crate) machine: Option<&'a str>,
    pub(crate) computers: &'a [Computer],
}

fn sections<'a>(reads: &'a Reads, pin: Option<&'a Published>) -> Vec<Section<'a>> {
    let keys = keys(&reads.status, pin);
    let snapshot = reads
        .groups
        .get(&keys)
        .and_then(|group| group.snapshot.as_ref());
    let make = |unit, key: Option<&'a RecordKey>, accepted, newer, change| Section {
        unit,
        key,
        change,
        accepted,
        newer,
        status: key.and_then(|key| snapshot?.setting(key)),
    };
    let mut sections = Vec::new();
    if let Some(pin) = pin {
        let accepted = accepted_key(&reads.status, pin.unit) == Some(&pin.key);
        // The published record stays first, even if this computer is still
        // using an older change for the same limit.
        let newer = reads.status.subjects().any(|(unit, subject)| {
            unit == pin.unit
                && matches!(subject, Subject::Records(records)
                if records.accepted.is_some() && records.pending.as_ref() == Some(&pin.key))
        });
        sections.push(make(
            pin.unit,
            Some(&pin.key),
            accepted,
            newer,
            Some(pin.change),
        ));
    }
    for (unit, subject) in reads.status.subjects() {
        match subject {
            Subject::Absent => (),
            Subject::Unavailable => sections.push(make(unit, None, false, false, None)),
            Subject::Records(records) => {
                for (key, accepted, newer) in [
                    (records.accepted.as_ref(), true, false),
                    (records.pending.as_ref(), false, records.accepted.is_some()),
                ] {
                    let Some(key) = key else { continue };
                    if pin.is_some_and(|pin| pin.unit == unit && pin.key == *key) {
                        continue;
                    }
                    // Status doesn't include the value digest, and a record
                    // digest alone doesn't attest to the current pair's amount.
                    sections.push(make(
                        unit,
                        usable(pin, unit, key).then_some(key),
                        accepted,
                        newer,
                        None,
                    ));
                }
            }
        }
    }
    sections
}

pub(crate) fn results<'a>(s: &'a App, pin: Option<&'a Published>) -> Results<'a> {
    let reads = &s.data.settings_reads.delivery;
    let computers = reads
        .epoch
        .and_then(|epoch| s.data.spending.read_on(epoch))
        .and_then(|read| match &read.status.fleet.computers {
            Sent::Read(computers) => Some(computers.as_slice()),
            _ => None,
        })
        .unwrap_or_default();
    Results {
        sections: sections(reads, pin),
        retry: reads.link() == Link::Retry,
        checking: reads.status == Status::Unread && reads.epoch.is_some(),
        machine: reads.machine.as_deref(),
        computers,
    }
}

fn accepted_key(status: &Status, unit: Unit) -> Option<&RecordKey> {
    status
        .subjects()
        .find_map(|(candidate, subject)| match subject {
            Subject::Records(records) if candidate == unit => records.accepted.as_ref(),
            _ => None,
        })
}

/// A checked accepted key and the published value together prove an amount.
/// The current pair is checked independently by the restore editor.
pub(crate) fn accepts(s: &App, visit: Visit, unit: Unit, key: &RecordKey, cents: u64) -> bool {
    let reads = &s.data.settings_reads.delivery;
    reads.epoch.is_some()
        && reads.epoch == route_epoch(s)
        && current(s, visit)
        && !reads.due
        && reads.status_read.is_none()
        && proven(
            &reads.status,
            reads.views.get(&visit.window).and_then(|v| v.pin.as_ref()),
            unit,
            key,
            cents,
        )
}

fn proven(
    status: &Status,
    pin: Option<&Published>,
    unit: Unit,
    key: &RecordKey,
    cents: u64,
) -> bool {
    pin.is_some_and(|pin| pin.unit == unit && pin.key == *key && pin.change == Change::Set(cents))
        && accepted_key(status, unit) == Some(key)
}
