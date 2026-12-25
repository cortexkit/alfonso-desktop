//! Memory list, selection and editing rules. None of these start a write.

use std::collections::{HashMap, HashSet};

use crate::{
    panes::command_sheet::{Fact, facts},
    wire::{
        commands::{AppPreviewRequest, Commands, Failure as CommandFailure, RunReply, Subject},
        memories::{
            self, CategoryCount, Failure, Level, Memory, MemoryFilter, MemoryGet, MemoryPage,
            Owner, Paging, Read, Stats,
        },
    },
};

use super::{
    cards::Arrow,
    commands::{InvalidArgs, MAX_MEMORY_IDS},
    dispatch::{ColumnChange, OpenItem},
    place::{Action, Sight},
};

pub const SEARCH: &str = "Search memories";
pub const ANY_CATEGORY: &str = "Any category";
pub const PICK_LIMIT_HINT: &str = "Up to 200 at once";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatusFilter {
    #[default]
    Live,
    Archived,
    All,
}

impl StatusFilter {
    pub const ALL: [Self; 3] = [Self::Live, Self::Archived, Self::All];

    pub fn words(self) -> &'static str {
        match self {
            Self::Live => "Live",
            Self::Archived => "Archived",
            Self::All => "All",
        }
    }

    fn wire(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Archived => "archived",
            Self::All => "all",
        }
    }

    pub fn category_count(self, count: &CategoryCount) -> u64 {
        let live = count.active.saturating_add(count.permanent);
        match self {
            Self::Live => live,
            Self::Archived => count.archived,
            Self::All => live.saturating_add(count.archived),
        }
    }

    pub fn owner_count(self, stats: &Stats) -> u64 {
        if self == Self::All {
            return stats.total;
        }
        stats
            .by_category
            .values()
            .map(|count| self.category_count(count))
            .fold(0, u64::saturating_add)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageKey {
    pub owner: Owner,
    pub status: StatusFilter,
    pub category: Option<String>,
    pub text: String,
}

impl PageKey {
    pub fn new(owner: Owner) -> Self {
        Self {
            owner,
            status: StatusFilter::Live,
            category: None,
            text: String::new(),
        }
    }

    pub fn read(&self, paging: Paging) -> Read<MemoryPage> {
        memories::page(
            self.owner.clone(),
            MemoryFilter {
                status: Some(self.status.wire().into()),
                category: self.category.clone(),
                text: (!self.text.is_empty()).then(|| self.text.clone()),
            },
            paging,
        )
    }
}

fn owns(owner: &Owner, level: &Level, id: &str) -> bool {
    owner.level == *level
        && owner
            .owner
            .as_deref()
            .or((*level == Level::Global).then_some("self"))
            == Some(id)
}

fn owner_subject(owner: &Owner) -> Option<Subject> {
    match owner.level {
        Level::Global => Some(Subject::Computer {}),
        Level::Project => Some(Subject::Project {
            project_id: owner.owner.clone()?,
        }),
        Level::Workspace => Some(Subject::Workspace {
            workspace_id: owner.owner.clone()?,
        }),
    }
}

#[derive(Clone, Debug)]
pub struct PageRead {
    key: PageKey,
    number: u64,
    cursor: Option<String>,
}

impl PageRead {
    pub fn key(&self) -> &PageKey {
        &self.key
    }

    pub fn read(&self) -> Read<MemoryPage> {
        self.key.read(Paging {
            limit: None,
            cursor: self.cursor.clone(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageStep {
    Start,
    More,
    Refresh,
}

#[derive(Default)]
pub struct PageRows {
    rows: Option<Vec<Memory>>,
    live: HashMap<u64, bool>,
    next: Option<String>,
    pending: Option<u64>,
    failure: Option<Failure>,
}

impl PageRows {
    pub fn rows(&self) -> Option<&[Memory]> {
        self.rows.as_deref()
    }

    pub fn continues(&self) -> bool {
        self.next.is_some()
    }

    pub fn failure(&self) -> Option<&Failure> {
        self.failure.as_ref()
    }

    pub fn near(
        &self,
        sight: &Sight,
        layout: ListLayout,
    ) -> Option<impl Iterator<Item = (usize, Row<'_>)>> {
        let rows = self.rows()?;
        Some(
            sight
                .range(rows.len())
                .map(move |at| (at, Row::new(&rows[at], layout))),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickLimit {
    Refused,
    CappedRange,
}

impl PickLimit {
    pub fn words(self) -> &'static str {
        match self {
            Self::Refused => "You can pick up to 200 memories at once.",
            Self::CappedRange => "Picked the first 200; you can pick up to 200 memories at once.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkAction {
    Archive,
    Delete,
}

impl BulkAction {
    pub fn action(self) -> Action {
        match self {
            Self::Archive => Action::Archive,
            Self::Delete => Action::Delete,
        }
    }

    pub fn preview(self, subject: &Subject, ids: &[u64]) -> Result<AppPreviewRequest, InvalidArgs> {
        match self {
            Self::Archive => Commands::memory_archive(subject, ids),
            Self::Delete => Commands::memory_delete(subject, ids),
        }
    }
}

struct BulkRun {
    request_id: String,
    action: BulkAction,
    answered: bool,
}

/// What the last bulk run did: the notice it left when the service could not
/// find some picks, or the facts it reported once applied. Every view that
/// lists the run's owner shows it, but only the view whose press started the
/// run dismisses it, through its own pick changes, Clear or a change of what
/// it lists. A new bulk run from any view replaces it.
struct BulkOutcome {
    request_id: String,
    owner: Owner,
    notice: Option<String>,
    facts: Vec<Fact>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BulkBar<'a> {
    pub ids: &'a [u64],
    pub actions: &'static [Action],
    pub notice: Option<&'a str>,
}

impl BulkBar<'_> {
    pub fn count_words(&self) -> String {
        format!("{} picked", self.ids.len())
    }
}

/// The memory pages read for every view, each kept under the whole query it
/// answers: owner, status, category and search words. Two views that list
/// the same query share its pages and its one read, and a reply lands on the
/// query it answers, whatever any view lists when it arrives.
#[derive(Default)]
pub struct PageStore {
    pages: Vec<(PageKey, PageRows)>,
    parked: Option<(PageKey, PageRows)>,
    next_read: u64,
    outcome: Option<BulkOutcome>,
    revision: u64,
}

impl PageStore {
    pub fn page(&self, key: &PageKey) -> Option<&PageRows> {
        self.pages
            .iter()
            .find(|(held, _)| held == key)
            .map(|(_, page)| page)
    }

    fn page_mut(&mut self, key: &PageKey) -> Option<&mut PageRows> {
        self.pages
            .iter_mut()
            .find(|(held, _)| held == key)
            .map(|(_, page)| page)
    }

    /// Starts a read of `key`'s page, unless one is already awaited: a
    /// second view on the same query waits for the first view's read.
    pub fn begin_page(&mut self, key: PageKey, step: PageStep) -> Option<PageRead> {
        let at = match self.pages.iter().position(|(held, _)| *held == key) {
            Some(at) => at,
            None => {
                self.pages.push((key.clone(), PageRows::default()));
                self.pages.len() - 1
            }
        };
        let page = &mut self.pages[at].1;
        if page.pending.is_some() {
            return None;
        }
        let cursor = match step {
            PageStep::Start if page.rows.is_some() => return None,
            PageStep::More => Some(page.next.clone()?),
            PageStep::Start | PageStep::Refresh => None,
        };
        self.next_read += 1;
        let number = self.next_read;
        page.pending = Some(number);
        Some(PageRead {
            key,
            number,
            cursor,
        })
    }

    /// A reply needs the page of the query it answers to still await that
    /// very read; which query any view lists does not matter. A page dropped
    /// and mounted again does not take an answer to its earlier read.
    pub fn apply_page(&mut self, read: &PageRead, answer: Result<MemoryPage, Failure>) -> bool {
        let Some(page) = self.page_mut(&read.key) else {
            return false;
        };
        if page.pending != Some(read.number) {
            return false;
        }
        page.pending = None;
        match answer {
            Ok(answer) if owns(&read.key.owner, &answer.level, &answer.owner) => {
                let mut rows = answer.memories;
                rows.retain(|row| owns(&read.key.owner, &row.level, &row.owner));
                if read.cursor.is_none() {
                    page.live.clear();
                }
                page.live
                    .extend(rows.iter().map(|row| (row.id, is_live(row))));
                if read.cursor.is_some() {
                    page.rows.get_or_insert_with(Vec::new).extend(rows);
                } else {
                    page.rows = Some(rows);
                }
                page.next = answer.next;
                page.failure = None;
            }
            Ok(_) => page.failure = Some(Failure::Unreadable("wrong memory owner".into())),
            Err(failure) => page.failure = Some(failure),
        }
        true
    }

    /// Dropping a page also drops any unanswered read for it.
    pub fn unmount(&mut self, key: &PageKey) {
        self.pages.retain(|(held, _)| held != key);
    }

    /// Keeps only the pages that some view still lists, so no cursor
    /// outlives every view's change of search or owner. Says whether any
    /// page went.
    pub fn keep(&mut self, listed: impl Fn(&PageKey) -> bool) -> bool {
        let before = self.pages.len();
        let returning = self.parked.take_if(|(key, _)| listed(key));
        let changed = returning.is_some();
        for (key, page) in self.pages.extract_if(.., |(key, _)| !listed(key)) {
            if let Some(mut rows) = page.rows {
                // Keep card previews, not accumulated pages or full bodies.
                // A fresh answer supplies pagination and the bulk action state.
                rows.truncate(50);
                rows.shrink_to_fit();
                for row in &mut rows {
                    row.content.truncate(row.content.floor_char_boundary(2048));
                    row.content.shrink_to_fit();
                }
                self.parked = Some((
                    key,
                    PageRows {
                        rows: Some(rows),
                        ..PageRows::default()
                    },
                ));
            }
        }
        if let Some((key, page)) = returning
            && self.page(&key).is_none()
        {
            self.pages.push((key, page));
        }
        changed || before != self.pages.len()
    }

    /// Raised by every change to the bulk run's outcome. A caller that
    /// changed the store through a borrow that doesn't tell the window to
    /// redraw compares it before and after to know whether to.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The last bulk run's notice, for a view that lists `owner`.
    pub fn bulk_notice(&self, owner: &Owner) -> Option<&str> {
        self.outcome
            .as_ref()
            .filter(|outcome| outcome.owner == *owner)?
            .notice
            .as_deref()
    }

    /// The facts the last bulk run reported, for a view that lists `owner`.
    pub fn bulk_facts(&self, owner: &Owner) -> &[Fact] {
        self.outcome
            .as_ref()
            .filter(|outcome| outcome.owner == *owner)
            .map_or(&[], |outcome| &outcome.facts)
    }

    /// The outcome of the run `ran` names, the last one a view started.
    fn own_outcome(&self, ran: Option<&str>) -> Option<&BulkOutcome> {
        self.outcome
            .as_ref()
            .filter(|outcome| ran == Some(outcome.request_id.as_str()))
    }

    fn set_outcome(&mut self, outcome: Option<BulkOutcome>) {
        if self.outcome.is_some() || outcome.is_some() {
            self.revision += 1;
        }
        self.outcome = outcome;
    }

    fn drop_outcome(&mut self, ran: Option<&str>) {
        if self.own_outcome(ran).is_some() {
            self.set_outcome(None);
        }
    }

    fn drop_facts(&mut self, ran: Option<&str>) {
        if self
            .own_outcome(ran)
            .is_some_and(|outcome| !outcome.facts.is_empty())
            && let Some(outcome) = &mut self.outcome
        {
            outcome.facts.clear();
            self.revision += 1;
        }
    }

    fn drop_notice(&mut self, ran: Option<&str>) {
        if self
            .own_outcome(ran)
            .is_some_and(|outcome| outcome.notice.is_some())
            && let Some(outcome) = &mut self.outcome
        {
            outcome.notice = None;
            self.revision += 1;
        }
    }
}

/// What one view shows of the memory pages: the query it lists, what it
/// picked and the memory it opened. A shown memory list can mount a separate
/// page for each category; the pages are kept in the shared [`PageStore`],
/// each with its own cursor.
pub struct MemoryView {
    key: PageKey,
    picked: Vec<u64>,
    anchor: Option<u64>,
    range_base: Option<Vec<u64>>,
    pick_limit: Option<PickLimit>,
    /// The bulk run this view's press started, while its reply or its
    /// reread can still change the picks.
    bulk: Option<BulkRun>,
    /// The request id of the last bulk run this view started: the store's
    /// outcome is this view's to dismiss only while it names that run.
    ran: Option<String>,
    open: Option<OpenItem>,
    pub list_top: usize,
}

impl MemoryView {
    pub fn new(key: PageKey) -> Self {
        Self {
            key,
            picked: Vec::new(),
            anchor: None,
            range_base: None,
            pick_limit: None,
            bulk: None,
            ran: None,
            open: None,
            list_top: 0,
        }
    }

    pub fn key(&self) -> &PageKey {
        &self.key
    }

    pub fn show(&mut self, key: PageKey, store: &mut PageStore) {
        if self.key == key {
            return;
        }
        if self.key.owner != key.owner {
            self.open = None;
        }
        self.key = key;
        self.bulk = None;
        self.clear_pick(store);
        self.list_top = 0;
    }

    /// The query of the page this view lists for `category`; none for a
    /// category its own category filter leaves out.
    pub fn page_key(&self, category: Option<&str>) -> Option<PageKey> {
        if let (Some(shown), Some(category)) = (self.key.category.as_deref(), category)
            && shown != category
        {
            return None;
        }
        let mut key = self.key.clone();
        if let Some(category) = category {
            key.category = Some(category.into());
        }
        Some(key)
    }

    /// Whether `key` names one of the pages this view lists.
    pub fn shows(&self, key: &PageKey) -> bool {
        self.page_key(key.category.as_deref()).as_ref() == Some(key)
    }

    pub fn page<'a>(&self, store: &'a PageStore, category: Option<&str>) -> Option<&'a PageRows> {
        store.page(&self.page_key(category)?)
    }

    pub fn begin_page(
        &self,
        store: &mut PageStore,
        category: Option<&str>,
        step: PageStep,
    ) -> Option<PageRead> {
        store.begin_page(self.page_key(category)?, step)
    }

    fn listed<'a>(&'a self, store: &'a PageStore) -> impl Iterator<Item = &'a PageRows> {
        store
            .pages
            .iter()
            .filter(|(key, _)| self.shows(key))
            .map(|(_, page)| page)
    }

    pub fn picked(&self) -> &[u64] {
        &self.picked
    }

    pub fn pick_limit(&self) -> Option<PickLimit> {
        self.pick_limit
    }

    pub fn clear_pick(&mut self, store: &mut PageStore) {
        if self.bulk.as_ref().is_none_or(|run| run.answered) {
            self.bulk = None;
            self.picked.clear();
            self.anchor = None;
            self.range_base = None;
            self.pick_limit = None;
            store.drop_outcome(self.ran.as_deref());
        }
    }

    pub fn toggle_pick(&mut self, id: u64, store: &mut PageStore) {
        if self.bulk.as_ref().is_some_and(|run| !run.answered) || id == 0 {
            return;
        }
        self.bulk = None;
        store.drop_facts(self.ran.as_deref());
        if let Some(at) = self.picked.iter().position(|&picked| picked == id) {
            self.picked.remove(at);
        } else if self.picked.len() >= MAX_MEMORY_IDS {
            self.pick_limit = Some(PickLimit::Refused);
            return;
        } else {
            self.picked.push(id);
        }
        self.anchor = Some(id);
        self.range_base = None;
        self.pick_limit = None;
        store.drop_notice(self.ran.as_deref());
    }

    /// The order is the list's loaded, unfolded rows, not just those in sight.
    /// Successive Shift steps resize the same range from its anchor.
    pub fn extend_pick(&mut self, order: &[u64], from: u64, to: u64, store: &mut PageStore) {
        if self.bulk.as_ref().is_some_and(|run| !run.answered) {
            return;
        }
        self.bulk = None;
        store.drop_facts(self.ran.as_deref());
        let Some(end) = order.iter().position(|&id| id == to) else {
            return;
        };
        let start = self
            .anchor
            .and_then(|anchor| order.iter().position(|&id| id == anchor))
            .or_else(|| order.iter().position(|&id| id == from))
            .unwrap_or(end);
        if self.anchor != Some(order[start]) {
            self.anchor = Some(order[start]);
            self.range_base = None;
        }
        let base = self.range_base.get_or_insert_with(|| self.picked.clone());
        self.picked.clone_from(base);
        let mut seen: HashSet<_> = self.picked.iter().copied().collect();
        self.pick_limit = None;
        store.drop_notice(self.ran.as_deref());
        let rows = start.min(end)..=start.max(end);
        let order = &order[rows];
        for at in 0..order.len() {
            let id = order[if start <= end {
                at
            } else {
                order.len() - at - 1
            }];
            if id == 0 || !seen.insert(id) {
                continue;
            }
            if self.picked.len() >= MAX_MEMORY_IDS {
                self.pick_limit = Some(PickLimit::CappedRange);
                break;
            }
            self.picked.push(id);
        }
    }

    fn all_picks_live(&self, store: &PageStore) -> bool {
        self.picked.iter().all(|id| {
            let mut shown = self.listed(store).filter_map(|page| page.live.get(id));
            shown.next() == Some(&true) && shown.all(|live| *live)
        })
    }

    /// The pick bar. Its notice is this view's own: the pick limit, or the
    /// last bulk run's notice only when this view started that run.
    pub fn bulk_bar<'a>(&'a self, store: &'a PageStore) -> Option<BulkBar<'a>> {
        if self.picked.is_empty() {
            return None;
        }
        let actions: &[_] = if self.bulk.as_ref().is_some_and(|run| !run.answered) {
            &[]
        } else if self.all_picks_live(store) {
            &[Action::Archive, Action::Delete, Action::Clear]
        } else {
            &[Action::Delete, Action::Clear]
        };
        Some(BulkBar {
            ids: self.picked(),
            actions,
            notice: self
                .pick_limit
                .map(PickLimit::words)
                .or_else(|| store.own_outcome(self.ran.as_deref())?.notice.as_deref()),
        })
    }

    /// Record the ids submitted for this bulk run. A key change invalidates its local
    /// selection update, even if the run still changes data at the service.
    pub fn begin_bulk(
        &mut self,
        request_id: String,
        action: BulkAction,
        submitted: &[u64],
        store: &mut PageStore,
    ) -> bool {
        if self.picked != submitted
            || !self
                .bulk_bar(store)
                .is_some_and(|bar| bar.actions.contains(&action.action()))
        {
            return false;
        }
        self.pick_limit = None;
        // A new write replaces what the last one did, whichever view ran it.
        store.set_outcome(None);
        self.ran = Some(request_id.clone());
        self.bulk = Some(BulkRun {
            request_id,
            action,
            answered: false,
        });
        true
    }

    pub fn apply_bulk_reply(
        &mut self,
        request_id: &str,
        reply: Result<&RunReply, &CommandFailure>,
        store: &mut PageStore,
    ) -> bool {
        let Some(run) = self
            .bulk
            .as_mut()
            .filter(|run| run.request_id == request_id && !run.answered)
        else {
            return false;
        };
        let reply = match reply {
            Ok(reply) => reply,
            Err(error) => {
                self.bulk = None;
                if let Some(notice) = self.missing_picks(store, error) {
                    store.set_outcome(Some(BulkOutcome {
                        request_id: request_id.into(),
                        owner: self.key.owner.clone(),
                        notice: Some(notice),
                        facts: Vec::new(),
                    }));
                }
                return true;
            }
        };
        if reply.outcome != "applied" {
            // Not applied (a declined computer check on a delete, a stale
            // preview, a clash) says why under the bar, as a delete of one
            // memory does beside its button, rather than leaving the picks as
            // if nothing had been pressed.
            self.bulk = None;
            store.set_outcome(Some(BulkOutcome {
                request_id: request_id.into(),
                owner: self.key.owner.clone(),
                notice: Some(crate::wire::commands::outcome_words(&reply.outcome).into()),
                facts: Vec::new(),
            }));
            return true;
        }
        if run.action == BulkAction::Delete {
            self.bulk = None;
            self.clear_pick(store);
            return true;
        }
        run.answered = true;
        store.set_outcome(Some(BulkOutcome {
            request_id: request_id.into(),
            owner: self.key.owner.clone(),
            notice: None,
            facts: facts(reply.facts.as_deref().unwrap_or_default()),
        }));
        true
    }

    fn missing_picks(&self, store: &PageStore, error: &CommandFailure) -> Option<String> {
        let CommandFailure::Refused(error) = error else {
            return None;
        };
        let detail = error.detail.as_ref()?;
        if error.code != "invalid_params" || detail.get("field")?.as_str()? != "args.ids" {
            return None;
        }
        let missing: HashSet<_> = detail
            .get("ids")?
            .as_array()?
            .iter()
            .filter_map(|id| id.as_u64())
            .filter(|id| self.picked.contains(id))
            .collect();
        if missing.is_empty() {
            return None;
        }
        let words: Vec<_> = self
            .listed(store)
            .filter_map(PageRows::rows)
            .flatten()
            .filter(|row| missing.contains(&row.id))
            .map(|row| {
                row.content
                    .split_whitespace()
                    .take(12)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        if self.picked.len() == 1 {
            return Some(if let Some(words) = words.first() {
                format!("Couldn't find the picked memory: {words}")
            } else {
                "Couldn't find the picked memory.".into()
            });
        }
        if words.is_empty() {
            Some(format!(
                "Couldn't find {} of the picked memories.",
                missing.len()
            ))
        } else {
            Some(format!(
                "Couldn't find {} of the picked memories: {}",
                missing.len(),
                words.join("; ")
            ))
        }
    }

    pub fn bulk_reread_id(&self) -> Option<&str> {
        Some(&self.bulk.as_ref().filter(|run| run.answered)?.request_id)
    }

    /// Remove a picked memory when a reread shows it archived. A filtered
    /// or unfinished page cannot establish that a memory is gone.
    pub fn apply_bulk_reread(
        &mut self,
        request_id: &str,
        owner: &Owner,
        rows: &[Memory],
        store: &mut PageStore,
    ) -> bool {
        let Some(run) = self
            .bulk
            .as_ref()
            .filter(|run| run.request_id == request_id && run.answered)
        else {
            return false;
        };
        if owner != &self.key.owner || rows.iter().any(|row| !owns(owner, &row.level, &row.owner)) {
            return false;
        }
        let shown: HashMap<u64, bool> = rows.iter().map(|row| (row.id, is_live(row))).collect();
        if run.action == BulkAction::Archive {
            self.picked.retain(|id| shown.get(id) != Some(&false));
        }
        // The reread can know a picked memory's status before the list refreshes.
        // Do not offer Archive based on the older page in the meantime.
        for (_, page) in store
            .pages
            .iter_mut()
            .filter(|(key, _)| key.owner == *owner)
        {
            for (id, live) in &shown {
                if let Some(shown) = page.live.get_mut(id) {
                    *shown = *live;
                }
            }
        }
        self.anchor = None;
        self.range_base = None;
        true
    }

    pub fn open(&mut self, id: u64) -> bool {
        let Some(subject) = owner_subject(&self.key.owner).filter(|_| id != 0) else {
            return false;
        };
        self.open = Some(OpenItem::Memory { subject, id });
        true
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    pub fn detail_read(&self) -> Option<(&OpenItem, Read<MemoryGet>)> {
        let item @ OpenItem::Memory { id, .. } = self.open.as_ref()? else {
            return None;
        };
        Some((item, memories::get(*id)))
    }

    pub fn apply_column_change(&mut self, change: &ColumnChange) -> bool {
        if self.bulk.as_ref().is_none_or(|run| run.answered)
            && let ColumnChange::Missing(OpenItem::Memory { subject, id }) = change
            && owner_subject(&self.key.owner).as_ref() == Some(subject)
        {
            self.picked.retain(|picked| picked != id);
            self.anchor = self.anchor.filter(|anchor| anchor != id);
            self.range_base = None;
        }
        change.close(&mut self.open)
    }

    pub fn column_count(&self) -> usize {
        if self.open.is_some() { 3 } else { 2 }
    }

    pub fn has_importance<'a>(
        &self,
        store: &PageStore,
        categories: impl IntoIterator<Item = &'a str>,
    ) -> bool {
        categories.into_iter().any(|category| {
            self.page(store, Some(category))
                .and_then(PageRows::rows)
                .is_some_and(|rows| rows.iter().any(|row| row.importance.is_some()))
        })
    }
}

pub fn is_live(row: &Memory) -> bool {
    matches!(row.status.as_str(), "active" | "permanent")
}

pub fn detail_actions(row: &Memory) -> &'static [Action] {
    if is_live(row) {
        &[Action::Archive, Action::Delete]
    } else if row.status == "archived" {
        &[Action::Restore, Action::Delete]
    } else {
        &[Action::Delete]
    }
}

pub const DETAIL_FIELDS: [&str; 3] = ["Says", "Category", "Importance"];
pub const DETAIL_FACTS: [&str; 4] = ["Status", "From", "Seen · used", "First · last seen"];
pub const HISTORY: &str = "History";
/// Said while the opened memory holds no change that isn't saved: beside one
/// it would read as if that change were on its way already.
pub const WORDS_NOTE: &str = "A change reaches each Fonso at its next turn.";
/// The buttons under the opened memory's fields while one of them differs from
/// what is saved.
pub const SAVE: &str = "Save";
pub const UNDO_CHANGES: &str = "Undo changes";
/// What a memory's place in the list says aloud while it has such changes.
pub const NOT_SAVED: &str = "not saved";
pub const ACTIONS_NOTE: &str =
    "Archive takes it out of what Fonsos read, and can be undone. Delete is permanent.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListLayout {
    Place,
    Narrow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Safety,
    Permanent,
}

impl Mark {
    pub fn words(self) -> &'static str {
        match self {
            Self::Safety => "Safety",
            Self::Permanent => "Permanent",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row<'a> {
    pub id: u64,
    pub words: &'a str,
    pub max_lines: usize,
    pub mark: Option<Mark>,
    pub importance: Option<i64>,
    /// When the memory's words last changed, or when it was made if they never
    /// did, in milliseconds since the Unix epoch. Not `updated_at`, which a
    /// search hit or a summary seeing the memory again also moves.
    pub changed_at: i64,
}

impl<'a> Row<'a> {
    /// The card or row `row` shows as, in a list laid out as `layout`.
    pub fn new(row: &'a Memory, layout: ListLayout) -> Self {
        let mark = if layout == ListLayout::Narrow {
            None
        } else if row.safety_critical == Some(true) {
            Some(Mark::Safety)
        } else if row.status == "permanent" {
            Some(Mark::Permanent)
        } else {
            None
        };
        // The place draws each memory as a card with room for four lines of
        // words; a narrow pane's row has two.
        let max_lines = match layout {
            ListLayout::Place => 4,
            ListLayout::Narrow => 2,
        };
        // The renderer also clamps wrapped text; do not send a line past the
        // last one shown.
        let end = row
            .content
            .match_indices('\n')
            .nth(max_lines - 1)
            .map_or(row.content.len(), |(at, _)| at);
        Self {
            id: row.id,
            words: row.content[..end].trim_end_matches('\r'),
            max_lines,
            mark,
            importance: row.importance,
            changed_at: row.text_changed_at.unwrap_or(row.created_at),
        }
    }
}

pub fn seen_used_times(seen: u64, used: u64) -> String {
    let times = |count| super::count_words(count, "time", "times");
    format!("{} · {}", times(seen), times(used))
}

pub fn emphasized_importance(value: Option<i64>) -> bool {
    value.is_some_and(|value| value >= 80)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Windows,
    Linux,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub command: bool,
    pub control: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    fn primary(self, keys: Modifiers) -> bool {
        match self {
            Self::MacOs => keys.command && !keys.control,
            Self::Windows | Self::Linux => keys.control && !keys.command,
        }
    }

    /// Whether a Return with `keys` saves the opened memory's change.
    pub fn saves(self, keys: Modifiers) -> bool {
        self.primary(keys) && !keys.shift && !keys.alt
    }

    /// The keys that do ([`Self::saves`]), as the app names them.
    pub fn words_commit(self) -> &'static str {
        match self {
            Self::MacOs => "⌘Return",
            Self::Windows | Self::Linux => "Ctrl+Return",
        }
    }

    pub fn toggle_click(self) -> &'static str {
        match self {
            Self::MacOs => "⌘-click",
            Self::Windows | Self::Linux => "Ctrl-click",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Click,
    Return,
    Escape,
    Space,
    Up,
    Down,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowStep {
    Open,
    Toggle,
    ExtendTo,
    /// Move to the card that way; with `extend`, the pick grows or shrinks
    /// from its anchor to that card.
    Move {
        arrow: Arrow,
        extend: bool,
    },
}

pub fn row_step(platform: Platform, input: Input, keys: Modifiers) -> Option<RowStep> {
    if keys.alt || ((keys.command || keys.control) && !platform.primary(keys)) {
        return None;
    }
    let primary = platform.primary(keys);
    match (input, primary, keys.shift) {
        (Input::Click, false, true) => Some(RowStep::ExtendTo),
        (Input::Click, true, false) | (Input::Space, false, false) => Some(RowStep::Toggle),
        (Input::Click | Input::Return, false, false) => Some(RowStep::Open),
        (Input::Up, false, extend) => Some(RowStep::Move {
            arrow: Arrow::Up,
            extend,
        }),
        (Input::Down, false, extend) => Some(RowStep::Move {
            arrow: Arrow::Down,
            extend,
        }),
        (Input::Left, false, extend) => Some(RowStep::Move {
            arrow: Arrow::Left,
            extend,
        }),
        (Input::Right, false, extend) => Some(RowStep::Move {
            arrow: Arrow::Right,
            extend,
        }),
        _ => None,
    }
}

/// A change to one memory, all of it in one edit. What it leaves out stays as
/// it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edit<'a> {
    pub words: Option<&'a str>,
    pub category: Option<&'a str>,
    pub importance: Option<u8>,
}

impl Edit<'_> {
    pub fn preview(self, subject: &Subject, id: u64) -> Result<AppPreviewRequest, InvalidArgs> {
        Commands::memory_edit(subject, id, self.words, self.category, self.importance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{magic_context::place::Destination, wire::Op};
    use serde_json::{Value, json};

    const PAGE: &str =
        include_str!("../../../../fixtures/mc-app-read-samples-v26/memories-page.json");
    const ARCHIVE: &str = include_str!(
        "../../../../fixtures/mc-user-commands-samples-v4/project-memory-archive-run.json"
    );
    const DELETE: &str = include_str!(
        "../../../../fixtures/mc-user-commands-samples-v4/project-memory-delete-run.json"
    );

    fn key() -> PageKey {
        PageKey::new(Destination::Project("pj-sample".into()).owner())
    }

    fn reply() -> MemoryPage {
        let fixture: Value = serde_json::from_str(PAGE).unwrap();
        key()
            .read(Paging::default())
            .decode(&serde_json::to_vec(&fixture["response"]).unwrap())
            .unwrap()
            .data
    }

    fn view() -> MemoryView {
        MemoryView::new(key())
    }

    fn load(view: &MemoryView, store: &mut PageStore, rows: MemoryPage) {
        let read = view.begin_page(store, None, PageStep::Start).unwrap();
        assert!(store.apply_page(&read, Ok(rows)));
    }

    #[test]
    fn a_workspaces_recorded_pages_search_and_opened_memory_belong_to_it() {
        use crate::wire::memories as wire;

        let studio = Destination::Workspace("studio".into());
        let sample = |sample: &str| {
            let sample: Value = serde_json::from_str(sample).unwrap();
            (
                sample["request"]["params"].clone(),
                serde_json::to_vec(&sample["response"]).unwrap(),
            )
        };
        let first = sample(fixture!(
            "mc-app-read-samples-v41/memories-page-workspace.json"
        ));
        let last = sample(fixture!(
            "mc-app-read-samples-v41/memories-page-workspace-2.json"
        ));
        let page = |cursor| {
            wire::page(
                studio.owner(),
                MemoryFilter::default(),
                Paging {
                    limit: Some(2),
                    cursor,
                },
            )
        };
        assert_eq!(page(None).params(), &first.0);

        let mut store = PageStore::default();
        let mut view = MemoryView::new(PageKey::new(studio.owner()));
        let read = view.begin_page(&mut store, None, PageStep::Start).unwrap();
        assert!(store.apply_page(&read, page(None).decode(&first.1).map(|reply| reply.data)));
        assert!(view.page(&store, None).unwrap().continues());
        let read = view.begin_page(&mut store, None, PageStep::More).unwrap();
        let next = page(read.cursor.clone());
        assert_eq!(next.params(), &last.0, "the last page follows the cursor");
        assert!(store.apply_page(&read, next.decode(&last.1).map(|reply| reply.data)));
        let held = view.page(&store, None).unwrap();
        assert!(held.failure().is_none() && !held.continues());
        let ids: Vec<_> = held.rows().unwrap().iter().map(|row| row.id).collect();
        assert_eq!(ids, [902, 903, 901]);

        assert!(view.open(902));
        let (item, read) = view.detail_read().unwrap();
        assert_eq!(read.params(), &json!({"id": 902}));
        assert!(
            matches!(item, OpenItem::Memory { subject, id: 902 } if *subject == studio.subject()),
            "the opened memory's commands go to the workspace"
        );

        let (params, body) = sample(fixture!(
            "mc-app-read-samples-v41/memories-page-workspace-search.json"
        ));
        let search = PageKey {
            status: StatusFilter::All,
            text: "library".into(),
            ..PageKey::new(studio.owner())
        };
        assert_eq!(search.read(Paging::default()).params(), &params);
        view.show(search, &mut store);
        let read = view.begin_page(&mut store, None, PageStep::Start).unwrap();
        assert!(store.apply_page(&read, read.read().decode(&body).map(|reply| reply.data)));
        let found = view.page(&store, None).unwrap().rows().unwrap();
        assert_eq!((found.len(), found[0].id), (1, 904));

        let (_, body) = sample(fixture!(
            "mc-app-read-samples-v41/memories-page-workspace-empty.json"
        ));
        view.show(
            PageKey::new(Destination::Workspace("unknown".into()).owner()),
            &mut store,
        );
        let read = view.begin_page(&mut store, None, PageStep::Start).unwrap();
        assert!(store.apply_page(&read, read.read().decode(&body).map(|reply| reply.data)));
        assert_eq!(view.page(&store, None).unwrap().rows(), Some(&[][..]));
    }

    #[test]
    fn changing_each_page_key_part_clears_the_pick_and_rejects_late_answers() {
        let base = key();
        let changed = [
            PageKey {
                owner: Owner {
                    level: Level::Workspace,
                    ..base.owner.clone()
                },
                ..base.clone()
            },
            PageKey {
                owner: Owner {
                    owner: Some("somewhere-else".into()),
                    ..base.owner.clone()
                },
                ..base.clone()
            },
            PageKey {
                status: StatusFilter::Archived,
                ..base.clone()
            },
            PageKey {
                category: Some("swe:architecture".into()),
                ..base.clone()
            },
            PageKey {
                text: "execute threshold".into(),
                ..base.clone()
            },
        ];
        for key in changed {
            let mut store = PageStore::default();
            let mut view = view();
            let stale = view.begin_page(&mut store, None, PageStep::Start).unwrap();
            view.toggle_pick(2, &mut store);
            view.show(base.clone(), &mut store);
            assert_eq!(view.picked(), &[2]);
            view.show(key, &mut store);
            assert!(view.picked().is_empty());
            // No view lists the first query any more, so its page goes,
            // and with it the read that page awaited.
            assert!(store.keep(|key| view.shows(key)));
            let pending = view.begin_page(&mut store, None, PageStep::Start).unwrap();
            assert!(!store.apply_page(&stale, Ok(reply())));
            assert_ne!(stale.key(), pending.key());
            assert!(view.page(&store, None).unwrap().rows().is_none());
        }
    }

    #[test]
    fn reopening_a_category_does_not_accept_its_old_page() {
        let mut store = PageStore::default();
        let view = view();
        let category = Some("swe:architecture");
        let earlier = view
            .begin_page(&mut store, category, PageStep::Start)
            .unwrap();
        store.unmount(earlier.key());
        assert!(!store.apply_page(&earlier, Ok(reply())));
        let current = view
            .begin_page(&mut store, category, PageStep::Start)
            .unwrap();
        assert!(
            !store.apply_page(&earlier, Ok(reply())),
            "the first read is no longer awaited"
        );
        assert!(store.apply_page(&current, Ok(reply())));
    }

    #[test]
    fn a_revisited_memory_page_keeps_rows_but_restarts_the_read() {
        let mut store = PageStore::default();
        let view = view();
        let old = view.begin_page(&mut store, None, PageStep::Start).unwrap();
        let answer = reply();
        let first = answer.memories[0].id;
        assert!(store.apply_page(&old, Ok(answer)));
        assert!(store.keep(|_| false));
        assert!(store.keep(|_| true));
        let rows = view.page(&store, None).unwrap();
        assert_eq!(rows.rows().unwrap()[0].id, first);
        assert!(!rows.continues());
        let new = view
            .begin_page(&mut store, None, PageStep::Refresh)
            .unwrap();
        assert!(!store.apply_page(&old, Ok(reply())));
        assert!(store.apply_page(&new, Ok(reply())));
    }

    #[test]
    fn two_views_on_one_key_share_one_read() {
        let mut store = PageStore::default();
        let (a, b) = (view(), view());
        let category = Some("swe:architecture");
        let read = a.begin_page(&mut store, category, PageStep::Start).unwrap();
        assert!(
            b.begin_page(&mut store, category, PageStep::Start)
                .is_none(),
            "the second view waits for the first view's read"
        );
        assert!(store.apply_page(&read, Ok(reply())));
        assert!(
            b.begin_page(&mut store, category, PageStep::Start)
                .is_none(),
            "the page both views list is read already"
        );
        let rows = |view: &MemoryView| view.page(&store, category)?.rows().map(<[_]>::len);
        assert_eq!(rows(&b), Some(reply().memories.len()));
        assert_eq!(rows(&a), rows(&b));
    }

    #[test]
    fn a_reply_lands_on_the_key_it_answers_whatever_a_view_shows() {
        let mut store = PageStore::default();
        let (mut a, b) = (view(), view());
        let read = a.begin_page(&mut store, None, PageStep::Start).unwrap();
        a.show(
            PageKey {
                text: "execute threshold".into(),
                ..key()
            },
            &mut store,
        );
        // The other view still lists the first query, so its page stays.
        assert!(!store.keep(|key| a.shows(key) || b.shows(key)));
        assert!(
            store.apply_page(&read, Ok(reply())),
            "the reply answers a query a view lists, though not the view that asked"
        );
        assert_eq!(
            b.page(&store, None).unwrap().rows().map(<[_]>::len),
            Some(reply().memories.len())
        );
        assert!(a.page(&store, None).is_none());
        a.show(key(), &mut store);
        assert!(
            a.begin_page(&mut store, None, PageStep::Start).is_none(),
            "back on the first query, the view finds its rows read"
        );
        assert!(a.page(&store, None).unwrap().rows().is_some());
    }

    #[test]
    fn replies_arriving_in_reverse_order_each_land() {
        let mut store = PageStore::default();
        let live = view();
        let archived = MemoryView::new(PageKey {
            status: StatusFilter::Archived,
            ..key()
        });
        let first = live.begin_page(&mut store, None, PageStep::Start).unwrap();
        let second = archived
            .begin_page(&mut store, None, PageStep::Start)
            .unwrap();
        let mut one = reply();
        one.memories.truncate(1);
        assert!(store.apply_page(&second, Ok(one)));
        assert!(store.apply_page(&first, Ok(reply())));
        let rows = |view: &MemoryView| view.page(&store, None)?.rows().map(<[_]>::len);
        assert_eq!(rows(&archived), Some(1));
        assert_eq!(rows(&live), Some(reply().memories.len()));
    }

    #[test]
    fn categories_keep_their_own_cursor_and_failed_reads_keep_last_good_rows() {
        let key = PageKey {
            status: StatusFilter::All,
            text: "execute threshold".into(),
            ..key()
        };
        let mut store = PageStore::default();
        let view = MemoryView::new(key);
        let arch = Some("swe:architecture");
        let conf = Some("swe:config-values");
        let first = view.begin_page(&mut store, arch, PageStep::Start).unwrap();
        assert_eq!(first.read().op(), Op::McMemoriesPage);
        assert_eq!(
            first.read().params(),
            &json!({"level":"project","owner":"pj-sample","status":"all","text":"execute threshold","category":"swe:architecture"})
        );
        assert!(view.begin_page(&mut store, arch, PageStep::Start).is_none());
        let mut page = reply();
        page.memories.truncate(1);
        page.next = Some("the-architecture-cursor".into());
        assert!(store.apply_page(&first, Ok(page)));
        assert!(view.page(&store, arch).unwrap().continues());
        let other = view.begin_page(&mut store, conf, PageStep::Start).unwrap();
        assert_eq!(other.read().params()["category"], "swe:config-values");
        assert!(other.read().params().get("cursor").is_none());
        let more = view.begin_page(&mut store, arch, PageStep::More).unwrap();
        assert_eq!(more.read().params()["cursor"], "the-architecture-cursor");
        assert!(store.apply_page(&more, Err(Failure::Unreadable("broken reply".into()))));
        let page = view.page(&store, arch).unwrap();
        assert_eq!(page.rows().unwrap()[0].id, 2);
        assert!(page.failure().is_some());
        assert!(page.continues());
        assert!(view.page(&store, conf).unwrap().rows().is_none());
    }

    #[test]
    fn a_201st_toggle_is_refused_with_the_limit_sentence() {
        let mut store = PageStore::default();
        let mut view = view();
        for id in 1..=201 {
            view.toggle_pick(id, &mut store);
        }
        assert_eq!(
            view.picked(),
            &(1..=200).collect::<Vec<_>>(),
            "the 201st pick was refused"
        );
        assert_eq!(
            view.bulk_bar(&store).unwrap().notice,
            Some("You can pick up to 200 memories at once.")
        );
        view.toggle_pick(4, &mut store);
        view.toggle_pick(201, &mut store);
        assert_eq!(view.picked().last(), Some(&201));
        assert_eq!(view.pick_limit(), None);
    }

    #[test]
    fn a_shift_range_stops_at_200_in_its_direction_and_can_shrink() {
        let order: Vec<_> = (1..=206).collect();
        let mut store = PageStore::default();
        let mut view = view();
        view.toggle_pick(206, &mut store);
        view.extend_pick(&order, 206, 1, &mut store);
        assert_eq!(view.picked(), &(7..=206).rev().collect::<Vec<_>>());
        assert_eq!(
            view.bulk_bar(&store).unwrap().notice,
            Some("Picked the first 200; you can pick up to 200 memories at once.")
        );
        view.extend_pick(&order, 1, 204, &mut store);
        assert_eq!(view.picked(), &[206, 205, 204]);
        assert!(view.pick_limit().is_none());
        assert_eq!(view.bulk_bar(&store).unwrap().count_words(), "3 picked");
        assert_eq!(PICK_LIMIT_HINT, "Up to 200 at once");
    }

    #[test]
    fn archive_requires_every_pick_to_be_live_and_restore_is_only_singular() {
        let mut page = reply();
        page.memories[1].status = "permanent".into();
        page.memories[2].status = "archived".into();
        let restore = detail_actions(&page.memories[2])
            .iter()
            .map(|action| action.words())
            .collect::<Vec<_>>();
        assert_eq!(restore, ["Restore", "Hold to delete"]);
        let mut store = PageStore::default();
        let mut view = view();
        load(&view, &mut store, page);
        view.toggle_pick(2, &mut store);
        view.toggle_pick(6, &mut store);
        assert_eq!(
            view.bulk_bar(&store).unwrap().actions,
            [Action::Archive, Action::Delete, Action::Clear]
        );
        view.toggle_pick(3, &mut store);
        assert_eq!(
            view.bulk_bar(&store).unwrap().actions,
            [Action::Delete, Action::Clear]
        );
        assert!(!view.begin_bulk("wrong".into(), BulkAction::Archive, &[2, 6, 3], &mut store));
        assert!(!view.begin_bulk("wrong".into(), BulkAction::Delete, &[2, 6], &mut store));
    }

    fn run_reply(fixture: &str, applied: Option<u64>) -> RunReply {
        let mut result: Value = serde_json::from_str(fixture).unwrap();
        if let Some(applied) = applied {
            result["facts"][0]["value"] = json!(applied);
        }
        crate::wire::commands::decode(&serde_json::to_vec(&json!({"result":result})).unwrap())
            .unwrap()
    }

    #[test]
    fn a_partial_archive_shows_facts_and_unpicks_only_a_proven_archive() {
        let mut store = PageStore::default();
        let mut view = view();
        load(&view, &mut store, reply());
        for id in [2, 6, 3] {
            view.toggle_pick(id, &mut store);
        }
        assert!(view.begin_bulk("run".into(), BulkAction::Archive, &[2, 6, 3], &mut store));
        let owner = view.key().owner.clone();
        assert!(!view.apply_bulk_reread("run", &owner, &[], &mut store));
        let answer = run_reply(ARCHIVE, None);
        assert!(view.apply_bulk_reply("run", Ok(&answer), &mut store));
        assert_eq!(store.bulk_facts(&owner)[0].label, "Memories archived");
        assert_eq!(view.picked(), &[2, 6, 3]);
        assert_eq!(
            view.bulk_bar(&store).unwrap().actions,
            [Action::Archive, Action::Delete, Action::Clear]
        );
        let mut rows = vec![reply().memories.swap_remove(1)];
        rows[0].status = "archived".into();
        assert!(!view.apply_bulk_reread("older-run", &owner, &rows, &mut store));
        assert!(view.apply_bulk_reread("run", &owner, &rows, &mut store));
        assert_eq!(
            view.picked(),
            &[2, 3],
            "unpick only a submitted id known to be archived"
        );
        assert_eq!(store.bulk_facts(&owner)[0].label, "Memories archived");
    }

    fn not_in_subject() -> CommandFailure {
        crate::wire::commands::decode::<RunReply>(include_bytes!(
            "../../../../fixtures/mc-user-commands-samples-v4/not-in-subject.json"
        ))
        .unwrap_err()
    }

    #[test]
    fn an_out_of_scope_id_refuses_the_whole_delete_and_names_the_missing_pick() {
        let mut store = PageStore::default();
        let mut view = view();
        let mut page = reply();
        page.memories[1].id = 1;
        load(&view, &mut store, page);
        view.toggle_pick(2, &mut store);
        view.toggle_pick(1, &mut store);
        let answer = not_in_subject();
        assert!(view.begin_bulk("run".into(), BulkAction::Delete, &[2, 1], &mut store));
        assert!(view.apply_bulk_reply("run", Err(&answer), &mut store));
        assert_eq!(view.picked(), &[2, 1]);
        let words = "Couldn't find 1 of the picked memories: The execute threshold defaults to 65% of the usable window.";
        assert_eq!(store.bulk_notice(&view.key().owner), Some(words));
        assert_eq!(view.bulk_bar(&store).unwrap().notice, Some(words));
    }

    #[test]
    fn a_bulk_outcome_shows_in_every_view_of_its_owner_and_only_its_runner_dismisses_it() {
        let mut store = PageStore::default();
        let (mut a, mut b) = (view(), view());
        let mut page = reply();
        page.memories[1].id = 1;
        load(&a, &mut store, page);
        a.toggle_pick(2, &mut store);
        a.toggle_pick(1, &mut store);
        assert!(a.begin_bulk("run".into(), BulkAction::Delete, &[2, 1], &mut store));
        assert!(a.apply_bulk_reply("run", Err(&not_in_subject()), &mut store));
        let owner = key().owner;
        let notice = store.bulk_notice(&owner).map(str::to_owned);
        assert!(notice.is_some());
        assert_eq!(
            store.bulk_notice(&Destination::You.owner()),
            None,
            "a view of another owner shows none of it"
        );
        b.toggle_pick(6, &mut store);
        assert_eq!(
            b.bulk_bar(&store).unwrap().notice,
            None,
            "the other view's pick bar keeps its own notice"
        );
        b.clear_pick(&mut store);
        assert_eq!(
            store.bulk_notice(&owner).map(str::to_owned),
            notice,
            "the other view's picks leave the outcome be"
        );
        assert_eq!(a.picked(), &[2, 1]);
        a.clear_pick(&mut store);
        assert_eq!(store.bulk_notice(&owner), None);

        a.toggle_pick(2, &mut store);
        assert!(a.begin_bulk("archive".into(), BulkAction::Archive, &[2], &mut store));
        assert!(a.apply_bulk_reply("archive", Ok(&run_reply(ARCHIVE, None)), &mut store));
        assert_eq!(store.bulk_facts(&owner)[0].label, "Memories archived");
        b.toggle_pick(3, &mut store);
        assert_eq!(
            store.bulk_facts(&owner)[0].label,
            "Memories archived",
            "the other view's pick leaves the facts be"
        );
        assert!(b.begin_bulk("other".into(), BulkAction::Archive, &[3], &mut store));
        assert!(
            store.bulk_facts(&owner).is_empty(),
            "a new run from any view replaces the outcome"
        );
    }

    #[test]
    fn all_applied_clears_the_pick_without_waiting_for_a_reread() {
        let mut store = PageStore::default();
        let mut view = view();
        load(&view, &mut store, reply());
        for id in [2, 6] {
            view.toggle_pick(id, &mut store);
        }
        let answer = run_reply(DELETE, Some(2));
        assert!(view.begin_bulk("run".into(), BulkAction::Delete, &[2, 6], &mut store));
        assert!(view.apply_bulk_reply("run", Ok(&answer), &mut store));
        assert_eq!(store.bulk_notice(&view.key().owner), None);
        assert!(view.picked().is_empty());
        assert!(view.bulk_bar(&store).is_none());
    }

    /// Magic Context answers `approval_declined` when the person cancels the
    /// computer's check on a delete: the picks stay and the bar says why.
    #[test]
    fn a_declined_check_keeps_the_picks_and_says_nothing_ran() {
        let mut store = PageStore::default();
        let mut view = view();
        load(&view, &mut store, reply());
        for id in [2, 6] {
            view.toggle_pick(id, &mut store);
        }
        let mut result: Value = serde_json::from_str(DELETE).unwrap();
        result["outcome"] = json!("approval_declined");
        let answer =
            crate::wire::commands::decode(&serde_json::to_vec(&json!({"result": result})).unwrap())
                .unwrap();
        assert!(view.begin_bulk("run".into(), BulkAction::Delete, &[2, 6], &mut store));
        assert!(view.apply_bulk_reply("run", Ok(&answer), &mut store));
        assert_eq!(view.picked(), &[2, 6]);
        assert_eq!(
            store.bulk_notice(&view.key().owner),
            Some("The approval was declined. Nothing ran.")
        );
    }

    #[test]
    fn an_answer_for_a_previous_owner_cannot_touch_the_new_pick() {
        let mut store = PageStore::default();
        let mut view = view();
        load(&view, &mut store, reply());
        view.toggle_pick(2, &mut store);
        assert!(view.begin_bulk("old".into(), BulkAction::Delete, &[2], &mut store));
        view.show(PageKey::new(Destination::You.owner()), &mut store);
        view.toggle_pick(2, &mut store);
        let answer = run_reply(DELETE, None);
        assert!(!view.apply_bulk_reply("old", Ok(&answer), &mut store));
        assert_eq!(view.picked(), &[2]);
        assert_eq!(store.bulk_notice(&view.key().owner), None);
    }

    #[test]
    fn the_third_column_keeps_list_position() {
        let mut view = view();
        view.list_top = 34;
        assert_eq!(view.column_count(), 2);
        assert!(view.open(2));
        assert_eq!(view.column_count(), 3);
        assert_eq!(view.list_top, 34);
        let (_, read) = view.detail_read().unwrap();
        assert_eq!(read.op(), Op::McMemoriesGet);
        assert_eq!(read.params(), &json!({"id":2}));
        let other = ColumnChange::DeletedMemories {
            subject: Destination::You.subject(),
            ids: vec![2],
        };
        assert!(!view.apply_column_change(&other));
        let deleted = ColumnChange::DeletedMemories {
            subject: Destination::Project("pj-sample".into()).subject(),
            ids: vec![2],
        };
        assert!(view.apply_column_change(&deleted));
        assert_eq!(view.column_count(), 2);
        assert_eq!(view.list_top, 34);
        assert_eq!(DETAIL_FIELDS, ["Says", "Category", "Importance"]);
        assert_eq!(
            DETAIL_FACTS,
            ["Status", "From", "Seen · used", "First · last seen"]
        );
        assert_eq!(HISTORY, "History");
        assert_eq!(WORDS_NOTE, "A change reaches each Fonso at its next turn.");
        assert_eq!(
            ACTIONS_NOTE,
            "Archive takes it out of what Fonsos read, and can be undone. Delete is permanent."
        );
    }

    /// A card dates a memory by when its words last changed, not by
    /// `updated_at`, which a search hit also moves; a memory whose words
    /// never changed is dated by when it was made.
    #[test]
    fn a_card_dates_a_memory_by_its_last_text_change() {
        let sample = reply().memories.remove(0);
        let touched = Memory {
            created_at: 1_000,
            text_changed_at: Some(2_000),
            updated_at: 9_000,
            ..sample.clone()
        };
        assert_eq!(Row::new(&touched, ListLayout::Place).changed_at, 2_000);
        let never = Memory {
            created_at: 1_000,
            text_changed_at: None,
            updated_at: 9_000,
            ..sample
        };
        assert_eq!(Row::new(&never, ListLayout::Place).changed_at, 1_000);
        // Magic Context's own page sends the time beside `updated_at`.
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/mc-app-read-samples-v41/memories-page.json"
        ))
        .unwrap();
        let page = key()
            .read(Paging::default())
            .decode(&serde_json::to_vec(&fixture["response"]).unwrap())
            .unwrap()
            .data;
        assert!(
            page.memories
                .iter()
                .any(|row| row.text_changed_at == Some(1_700_000_200_000))
        );
    }

    #[test]
    fn busy_categories_only_project_the_rows_near_sight() {
        let mut store = PageStore::default();
        let view = view();
        let mut sample = reply().memories.remove(0);
        sample.content = "First line\nSecond line\nThird line\nFourth line\nNot the fifth".into();
        sample.importance = Some(82);
        let sight = Sight {
            visible: 248..251,
            padding: 1,
        };
        for n in 0..6 {
            let category = format!("category-{n}");
            let read = view
                .begin_page(&mut store, Some(&category), PageStep::Start)
                .unwrap();
            let rows = (1..=500)
                .map(|id| Memory {
                    id,
                    category: category.clone(),
                    status: "permanent".into(),
                    safety_critical: Some(id == 249),
                    ..sample.clone()
                })
                .collect();
            let page = MemoryPage {
                memories: rows,
                next: None,
                ..reply()
            };
            assert!(store.apply_page(&read, Ok(page)));
            let rows = view.page(&store, Some(&category)).unwrap();
            let full = rows
                .near(&sight, ListLayout::Place)
                .unwrap()
                .collect::<Vec<_>>();
            assert_eq!(
                full.iter()
                    .map(|(at, row)| (*at, row.id))
                    .collect::<Vec<_>>(),
                [(247, 248), (248, 249), (249, 250), (250, 251), (251, 252)]
            );
            let row = &full[1].1;
            assert_eq!(
                (row.words, row.max_lines),
                ("First line\nSecond line\nThird line\nFourth line", 4)
            );
            assert_eq!(
                row.changed_at,
                sample.text_changed_at.unwrap_or(sample.created_at)
            );
            assert_eq!(row.mark.map(Mark::words), Some("Safety"));
            assert_eq!(full[0].1.mark.map(Mark::words), Some("Permanent"));
            assert_eq!(row.importance, Some(82));
            let (_, narrow) = rows
                .near(&sight, ListLayout::Narrow)
                .unwrap()
                .next()
                .unwrap();
            assert_eq!(narrow.mark, None);
            assert_eq!(narrow.importance, Some(82));
            assert_eq!(
                (narrow.words, narrow.max_lines),
                ("First line\nSecond line", 2)
            );
        }
        assert_eq!(
            StatusFilter::ALL.map(StatusFilter::words),
            ["Live", "Archived", "All"]
        );
        assert_eq!((SEARCH, ANY_CATEGORY), ("Search memories", "Any category"));
    }

    #[test]
    fn row_and_edit_shortcuts_use_the_os_modifier_and_escape_reverts() {
        let none = Modifiers::default();
        let cmd = Modifiers {
            command: true,
            ..none
        };
        let ctrl = Modifiers {
            control: true,
            ..none
        };
        let shift = Modifiers {
            shift: true,
            ..none
        };
        for (os, use_this, not_this, click, commit) in [
            (Platform::MacOs, cmd, ctrl, "⌘-click", "⌘Return"),
            (Platform::Windows, ctrl, cmd, "Ctrl-click", "Ctrl+Return"),
            (Platform::Linux, ctrl, cmd, "Ctrl-click", "Ctrl+Return"),
        ] {
            assert_eq!(os.toggle_click(), click);
            assert_eq!(os.words_commit(), commit);
            assert_eq!(row_step(os, Input::Click, use_this), Some(RowStep::Toggle));
            assert_eq!(row_step(os, Input::Click, not_this), None);
            assert_eq!(row_step(os, Input::Click, shift), Some(RowStep::ExtendTo));
            assert_eq!(
                row_step(os, Input::Down, shift),
                Some(RowStep::Move {
                    arrow: Arrow::Down,
                    extend: true
                })
            );
            assert_eq!(
                row_step(os, Input::Up, shift),
                Some(RowStep::Move {
                    arrow: Arrow::Up,
                    extend: true
                })
            );
            assert_eq!(
                row_step(os, Input::Left, shift),
                Some(RowStep::Move {
                    arrow: Arrow::Left,
                    extend: true
                })
            );
            assert_eq!(
                row_step(os, Input::Right, none),
                Some(RowStep::Move {
                    arrow: Arrow::Right,
                    extend: false
                })
            );
            assert_eq!(row_step(os, Input::Right, use_this), None);
            assert_eq!(row_step(os, Input::Space, none), Some(RowStep::Toggle));
            assert_eq!(row_step(os, Input::Click, none), Some(RowStep::Open));
            assert_eq!(row_step(os, Input::Return, none), Some(RowStep::Open));
            let and_shift = Modifiers {
                shift: true,
                ..use_this
            };
            assert!(os.saves(use_this));
            for keys in [none, not_this, shift, and_shift] {
                assert!(!os.saves(keys), "{keys:?}");
            }
        }
    }

    #[test]
    fn an_edit_sends_what_it_changes_and_nothing_else() {
        let subject = Destination::You.subject();
        let words = Some("New words");
        let category = Some("swe:architecture");
        for (edit, expected) in [
            (
                Edit {
                    words,
                    ..Edit::default()
                },
                json!({"id":2,"content":"New words"}),
            ),
            (
                Edit {
                    category,
                    ..Edit::default()
                },
                json!({"id":2,"category":"swe:architecture"}),
            ),
            (
                Edit {
                    words,
                    category,
                    importance: Some(82),
                },
                json!({"id":2,"content":"New words","category":"swe:architecture","importance":82}),
            ),
        ] {
            let preview = edit.preview(&subject, 2).unwrap();
            assert_eq!(preview.id, "global_memory_edit");
            assert_eq!(serde_json::to_value(preview.args).unwrap(), expected);
        }
    }
}
