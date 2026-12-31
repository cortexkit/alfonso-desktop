//! The delegated work pane: what an Alfonso handed to workers, and how each stands.
//!
//! Which form and rows to show, their words, and how the filters and cursor move.

use std::collections::HashMap;

use crate::clock::Zone;
use crate::model::Work;
use crate::panes::empty::{Empty, Quiet};
use crate::phrases::capitalized;
use crate::wire::model_names::{self, Names};
pub use alfonso_wire::work_phase::Phase;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Strip,
    Card,
    Full,
    Wide,
}

/// The strip takes precedence over the table. A wide table fits its detail
/// column even when it is too short for second lines. Until measured, use the
/// full list.
pub fn form(room: Option<[f32; 2]>) -> Form {
    match room {
        None => Form::Full,
        Some([_, h]) if h < 92. => Form::Strip,
        Some([w, _]) if w >= 560. => Form::Wide,
        Some([w, h]) if h >= 380. && w >= 400. => Form::Full,
        Some(_) => Form::Card,
    }
}

/// The work to list, or `None` while it is unread. The built-in sample fleet
/// (`fixtures/sample.json`, shown when the app runs without Subconscious)
/// holds everything it has, so an Alfonso with no list there has no work. On
/// a live window a missing list has not been read yet.
pub fn available(items: Option<&[Work]>, live: bool) -> Option<&[Work]> {
    items.or_else(|| (!live).then_some(&[]))
}

/// What the pane says in place of an empty list of the Alfonso called
/// `name`. Nothing while older pages are still being read, since a row may
/// yet arrive. A list of one kind says one line: work of other kinds may
/// still be there.
pub fn empty_words(filter: Filter, no_rows: bool, more_coming: bool, name: &str) -> Option<Quiet> {
    (no_rows && !more_coming).then(|| match filter {
        Filter::All => Quiet::Empty(Empty::new(
            "No delegated work",
            format!("Masons, sidekicks and Athena consults {name} starts show here."),
            "No delegated work.",
        )),
        Filter::Only(_) => Quiet::Line("No delegated work of this kind."),
    })
}

pub fn older_failed(reason: &str) -> String {
    format!("Couldn’t read older work: {reason} It is read again shortly.")
}

/// A kind of delegated work, by the names the work rows carry once read
/// ([`crate::wire::details`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mason,
    Sidekick,
    Athena,
    Campaign,
}

impl Kind {
    /// In the order the filter chips list them.
    pub const ALL: [Kind; 4] = [Kind::Mason, Kind::Sidekick, Kind::Athena, Kind::Campaign];

    /// The kind of `work`, or `None` for a kind this app doesn't know.
    pub fn of(work: &Work) -> Option<Kind> {
        match work.kind.as_str() {
            "Mason" => Some(Kind::Mason),
            "Sidekick" => Some(Kind::Sidekick),
            "Athena" => Some(Kind::Athena),
            "Spec" => Some(Kind::Campaign),
            _ => None,
        }
    }

    /// The label of the kind's filter chip.
    pub fn plural(self) -> &'static str {
        match self {
            Kind::Mason => "Masons",
            Kind::Sidekick => "Sidekicks",
            Kind::Athena => "Athena",
            Kind::Campaign => "Campaigns",
        }
    }

    /// One piece of work of the kind, for a screen reader and a tooltip.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Mason => "Mason",
            Kind::Sidekick => "Sidekick",
            Kind::Athena => "Athena consult",
            Kind::Campaign => "Spec campaign",
        }
    }

    /// The kind as Prefrontal names it in a request's `kinds`.
    pub fn wire(self) -> &'static str {
        match self {
            Kind::Mason => "mason",
            Kind::Sidekick => "sidekick",
            Kind::Athena => "consult",
            Kind::Campaign => "spec_campaign",
        }
    }
}

/// Running and failed work stand out among the finished work around them.
pub fn tone(phase: Phase) -> Tone {
    match phase {
        Phase::Running => Tone::Warning,
        Phase::Failed => Tone::Danger,
        Phase::Delivered | Phase::OnOwner => Tone::Secondary,
        _ => Tone::Muted,
    }
}

/// Whether `item` can still come to look different: it hasn't ended, as far
/// as its row says.
pub fn may_change(item: &Work) -> bool {
    item.ended_at.is_none() && !Phase::of(item.shown_state()).over()
}

/// How strongly a state or age should draw, independent of the theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Warning,
    Danger,
    Secondary,
    Muted,
}

/// Prefrontal's state word as a person reads it: "awaiting_owner" as "Awaiting
/// owner".
pub fn state_words(state: &str) -> String {
    match state {
        "detached_running" | "completing" => "Running".into(),
        "detached_pending" => "Pending".into(),
        "error" => "Failed".into(),
        "cancelled" | "interrupt" | "interrupted" => "Stopped".into(),
        other => capitalized(&other.replace('_', " ")),
    }
}

/// Which work the pane lists: all of it, or one kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Only(Kind),
}

impl Filter {
    /// The `f` key goes from All through the kinds in chip order and back.
    pub fn next(self) -> Filter {
        match self {
            Filter::All => Filter::Only(Kind::ALL[0]),
            Filter::Only(kind) => {
                let at = Kind::ALL.iter().position(|k| *k == kind).unwrap_or(0);
                Kind::ALL
                    .get(at + 1)
                    .map_or(Filter::All, |next| Filter::Only(*next))
            }
        }
    }

    pub fn admits(self, work: &Work) -> bool {
        match self {
            Filter::All => true,
            Filter::Only(kind) => Kind::of(work) == Some(kind),
        }
    }

    /// Picking a filter restarts cursor navigation in the new list.
    pub fn select(self, filter: &mut Filter, cursor: &mut Option<usize>) {
        *filter = self;
        *cursor = None;
    }

    /// The request kind for older work under this filter, if it names one kind.
    pub fn wire(self) -> Option<&'static str> {
        match self {
            Filter::All => None,
            Filter::Only(kind) => Some(kind.wire()),
        }
    }
}

/// One row of the list: a piece of work and how many levels it sits under
/// the work that launched it, 0 for work listed at the top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown<'a> {
    pub work: &'a Work,
    /// Its place among the items the list was made from.
    pub at: usize,
    pub depth: usize,
}

/// The work `filter` lets through, each piece right under the work that
/// launched it and one level deeper, to any depth, in the order of `items`
/// among work launched by the same piece. Work whose parent isn't listed,
/// because the filter hides it or Prefrontal named none, sits at the top.
pub fn shown(items: &[Work], filter: Filter) -> Vec<Shown<'_>> {
    let (from, kept): (Vec<usize>, Vec<&Work>) = items
        .iter()
        .enumerate()
        .filter(|(_, work)| filter.admits(work))
        .unzip();
    let mut places: HashMap<(&str, &str), usize> = HashMap::with_capacity(kept.len());
    for (at, work) in kept.iter().enumerate() {
        places.entry((&work.kind, &work.id)).or_insert(at);
    }
    // Each row's children, and whether it has a parent here.
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); kept.len()];
    let mut nested = vec![false; kept.len()];
    for (at, work) in kept.iter().enumerate() {
        let parent = work.parent.as_ref();
        let parent = parent.and_then(|parent| {
            let place = places.get(&(parent.kind.as_str(), parent.id.as_str()));
            place.copied().filter(|&place| place != at)
        });
        if let Some(parent) = parent {
            children[parent].push(at);
            nested[at] = true;
        }
    }
    fn place(
        at: usize,
        depth: usize,
        children: &[Vec<usize>],
        placed: &mut [bool],
        rows: &mut Vec<(usize, usize)>,
    ) {
        if placed[at] {
            return;
        }
        placed[at] = true;
        rows.push((at, depth));
        for &child in &children[at] {
            place(child, depth + 1, children, placed, rows);
        }
    }
    let mut placed = vec![false; kept.len()];
    let mut rows = Vec::with_capacity(kept.len());
    for at in (0..kept.len()).filter(|&at| !nested[at]) {
        place(at, 0, &children, &mut placed, &mut rows);
    }
    // Work in a loop of parents, which Prefrontal never sends, has no top to
    // hang from; it is listed from wherever the loop is first entered.
    for at in 0..kept.len() {
        place(at, 0, &children, &mut placed, &mut rows);
    }
    rows.into_iter()
        .map(|(at, depth)| Shown {
            work: kept[at],
            at: from[at],
            depth,
        })
        .collect()
}

/// Live running or waiting workers, of `kind` or of every kind.
fn active(items: &[Work], kind: Option<Kind>) -> usize {
    items
        .iter()
        .filter(|work| {
            matches!(
                Phase::of(work.shown_state()),
                Phase::Running | Phase::WorkerWaiting
            )
        })
        .filter(|work| kind.is_none_or(|kind| Kind::of(work) == Some(kind)))
        .count()
}

pub struct Chip {
    pub choice: Filter,
    pub kind: Option<Kind>,
    pub words: &'static str,
    pub count: Option<String>,
    pub label: String,
}

/// All comes first, then the kinds in filter order. A chip doubles as the
/// legend for its kind and names its active count only when there is one.
pub fn chips(items: &[Work]) -> impl Iterator<Item = Chip> {
    std::iter::once(None)
        .chain(Kind::ALL.map(Some))
        .map(move |kind| {
            let words = kind.map_or("All", Kind::plural);
            let count = active(items, kind);
            let label = match count {
                0 => words.to_string(),
                n => format!("{words}, {n} active"),
            };
            Chip {
                choice: kind.map_or(Filter::All, Filter::Only),
                kind,
                words,
                count: (count > 0).then(|| count.to_string()),
                label,
            }
        })
}

fn running(items: &[Work]) -> usize {
    items
        .iter()
        .filter(|i| Phase::of(i.shown_state()) == Phase::Running)
        .count()
}

pub fn header(items: &[Work]) -> String {
    format!("{} running", running(items))
}

/// The running count covers all work; only the total reflects the filter.
pub fn strip_words(items: &[Work], shown: usize) -> String {
    format!("{} running of {shown}", running(items))
}

/// Nesting changes the order, not how many rows the cursor can reach.
pub fn row_count(items: &[Work], filter: Filter) -> usize {
    items.iter().filter(|work| filter.admits(work)).count()
}

/// Step by a row or jump to an end. Before reaching a row, start at the end
/// the person is moving away from.
pub fn step(cursor: Option<usize>, by: isize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match (by, cursor) {
        (isize::MIN, _) => 0,
        (isize::MAX, _) => last,
        (by, None) if by > 0 => 0,
        (_, None) => last,
        (by, Some(at)) => at.saturating_add_signed(by).min(last),
    })
}

/// A row's state in words, including when a worker began waiting or its
/// owner paused it, and the pause reason when known. A worker the runner
/// paused at a spending limit says so, in the words the phone uses.
pub fn state_of(work: &Work, now: i64, zone: Zone) -> String {
    if Phase::of(work.shown_state()).over() {
        return state_words(work.shown_state());
    }
    match &work.paused {
        Some(paused) => paused.words(now, zone),
        None if at_spend_limit(work) => {
            crate::panes::spending::pause::worker_state(sentences::Language::English)
        }
        None => {
            if matches!(
                Phase::of(work.shown_state()),
                Phase::Waiting | Phase::WorkerWaiting
            ) && let Some(words) = &work.model_wait
            {
                return words.clone();
            }
            work.run_state
                .as_ref()
                .and_then(|state| state.waiting_words(now, zone))
                .unwrap_or_else(|| state_words(work.shown_state()))
        }
    }
}

/// Whether the runner holds the work paused at a spending limit, which
/// leaves it open, unlike its owner's pause.
pub fn at_spend_limit(work: &Work) -> bool {
    work.run_state.as_ref().is_some_and(|state| {
        Phase::of(work.shown_state()) == Phase::Paused
            && Phase::of(&state.state) == Phase::Paused
            && state.waiting_on.as_deref() == Some("spend_limit")
    })
}

/// Live work's elapsed time excludes owner pauses; finished rows keep their age.
pub fn age(work: &Work, now: i64) -> String {
    work.at
        .map(|at| {
            let paused = if matches!(Phase::of(&work.state), Phase::Running | Phase::Paused) {
                work.paused_total_ms.unwrap_or(0).max(0)
            } else {
                0
            };
            crate::model::ago(now.saturating_sub(paused), at)
        })
        .unwrap_or_default()
}

/// A row's name for a screen reader: its kind, then its title, since the
/// kind shows only as an icon, for a row listed under its parent (`nested`)
/// the parent's title, since the indent shows only to the eye, and its
/// state ([`state_of`]), which shows only as an icon too.
fn label(work: &Work, nested: bool, state: &str) -> String {
    let kind = match Kind::of(work) {
        Some(kind) => kind.name(),
        None => &work.kind,
    };
    match work.parent.as_ref().filter(|_| nested) {
        Some(parent) => format!("{kind}: {}, under {}, {state}", work.title, parent.title),
        None => format!("{kind}: {}, {state}", work.title),
    }
}

/// An unrecognized kind keeps the words Prefrontal sent rather than a guess.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KindCell<'a> {
    Icon(Kind),
    Words(&'a str),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Detail {
    pub inline: Option<String>,
    pub below: Option<String>,
}

/// The wide table reserves a column even for an empty detail; the full list
/// only adds a second line if it has words to show there.
/// A model stands there by its name.
fn detail(work: &Work, form: Form, names: &Names) -> Detail {
    let model = |model: &str| model_names::shown(model, None, names);
    let detail = || match (work.model.as_deref().map(model), work.note.as_deref()) {
        (Some(model), Some(note)) => format!("{model} · {note}"),
        (Some(model), None) => model,
        (None, Some(note)) => note.to_owned(),
        (None, None) => String::new(),
    };
    Detail {
        inline: (form == Form::Wide).then(detail),
        below: (form == Form::Full)
            .then(detail)
            .filter(|words| !words.is_empty()),
    }
}

/// Whether the row has a second line, for its detail.
pub fn has_second_line(work: &Work, form: Form) -> bool {
    form == Form::Full && (work.model.is_some() || work.note.is_some())
}

/// What a row shows in addition to its indentation. Only work with a run
/// chart or a readable session offers an open control and names it aloud.
pub struct Line<'a> {
    pub title: &'a str,
    pub kind: KindCell<'a>,
    pub detail: Detail,
    pub phase: Phase,
    pub state: String,
    pub age: String,
    pub age_tone: Tone,
    pub open_label: Option<String>,
}

pub fn line<'a>(
    work: &'a Work,
    depth: usize,
    form: Form,
    names: &Names,
    now: i64,
    zone: Zone,
) -> Line<'a> {
    let state = state_of(work, now, zone);
    let opens = work.run.is_some() || !work.tasks().is_empty();
    Line {
        title: &work.title,
        kind: Kind::of(work).map_or(KindCell::Words(&work.kind), KindCell::Icon),
        detail: detail(work, form, names),
        phase: Phase::of(work.shown_state()),
        age: age(work, now),
        age_tone: if Phase::of(&work.state) == Phase::Running {
            Tone::Secondary
        } else {
            Tone::Muted
        },
        open_label: opens.then(|| label(work, depth > 0, &state)),
        state,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Paused, RunState, WorkParent, clock};

    fn work(kind: &str, state: &str) -> Work {
        Work {
            id: String::new(),
            kind: kind.into(),
            title: format!("{kind} work"),
            state: state.into(),
            at: None,
            model: None,
            note: None,
            failure: None,
            run: None,
            session: None,
            executions: Vec::new(),
            parent: None,
            paused: None,
            run_state: None,
            model_wait: None,
            spend_limit: None,
            variant: None,
            paused_total_ms: None,
            started_at: None,
            ended_at: None,
        }
    }

    fn read_work(sample: &str) -> Vec<Work> {
        let exchange: serde_json::Value = serde_json::from_str(sample).unwrap();
        let (read, unreadable) =
            crate::wire::details::details(&serde_json::to_vec(&exchange["reply"]).unwrap())
                .unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        read.work
    }

    #[test]
    fn a_worker_paused_at_a_spending_limit_says_so_in_its_row_and_details() {
        for (sample, card) in [
            (
                include_str!("../../../../fixtures/agent-details-v1/spend-limit-with-card.json"),
                true,
            ),
            (
                include_str!("../../../../fixtures/agent-details-v1/spend-limit-no-card.json"),
                false,
            ),
        ] {
            let rows = read_work(sample);
            let row = rows.iter().find(|row| row.id == "wi_bg_broca").unwrap();
            assert!(row.paused.is_none(), "not its owner's pause");
            assert_eq!(
                state_of(row, 900, crate::clock::Zone::Utc),
                "Paused: spending limit"
            );
            let Some(crate::panes::work_side::Opening::Transcript(work)) =
                crate::panes::work_side::opening(row)
            else {
                panic!("the row has a session");
            };
            let worker = crate::panes::work_side::Worker::from_work(&work).unwrap();
            let now = 1_900_000_300_000 - 150_000;
            let goes_on = if card {
                "It resumes when you approve the card or there’s room under the limit. The limit resets in 2 min."
            } else {
                "It resumes when there’s room under the limit. The limit resets in 2 min."
            };
            assert_eq!(
                worker
                    .spend_limit_words(now, crate::clock::Zone::Utc)
                    .unwrap(),
                format!(
                    "Paused: the next step could cost more than the project\u{2019}s $0.20 daily spending limit has left. $0.19 is spent or held back today. {goes_on}"
                )
            );
        }
        let running = work("Mason", "running");
        assert!(!at_spend_limit(&running));
    }

    #[test]
    fn a_worker_waiting_on_a_sidekick_reads_waiting_since_not_running() {
        let rows = read_work(include_str!(
            "../../../../fixtures/agent-details-v1/run-state-research.json"
        ));
        let row = rows.iter().find(|row| row.id == "wi_bg_broca").unwrap();
        assert_eq!(row.state, "running", "the lifecycle is still live");
        let words = format!(
            "Waiting on a sidekick since {}",
            clock(600, crate::clock::Zone::Local)
        );
        assert_eq!(state_of(row, 180_600, crate::clock::Zone::Local), words);
        assert_eq!(Phase::of(row.shown_state()), Phase::WorkerWaiting);
        assert_eq!(tone(Phase::WorkerWaiting), tone(Phase::Paused));
        assert_eq!(
            label(row, false, &words),
            format!("Mason: Fix retry handling, {words}")
        );
        assert_eq!(active(&rows, Some(Kind::Mason)), 2);
        let masons = shown(&rows, Filter::Only(Kind::Mason));
        assert_eq!(
            masons
                .iter()
                .filter(|row| row.work.shown_state() == "running")
                .count(),
            1
        );

        let at = 1_800_000_025_000;
        let mut waiting = work("Mason", "running");
        waiting.run_state = Some(RunState {
            state: "waiting".into(),
            since_ms: at,
            waiting_on: Some("research".into()),
        });
        assert_eq!(Phase::of(waiting.shown_state()), Phase::WorkerWaiting);
        for (reason, prefix) in [
            ("research", "Waiting on a sidekick since"),
            ("answer", "Waiting for an answer since"),
            ("unknown reason", "Waiting since"),
        ] {
            waiting.run_state.as_mut().unwrap().waiting_on = Some(reason.into());
            assert_eq!(
                state_of(&waiting, at + 60_000, crate::clock::Zone::Local),
                format!("{prefix} {}", clock(at, crate::clock::Zone::Local))
            );
        }
        let items = [
            waiting,
            work("Sidekick", "running"),
            work("Mason", "settled"),
        ];
        assert_eq!(active(&items, None), 2);
        assert_eq!(active(&items, Some(Kind::Mason)), 1);
        assert_eq!(header(&items), "1 running");
        assert_eq!(
            strip_words(&items, shown(&items, Filter::Only(Kind::Mason)).len()),
            "1 running of 2"
        );
        assert_eq!(strip_words(&[], 0), "0 running of 0");
    }

    #[test]
    fn waiting_reasons_are_plain_and_legacy_workers_keep_their_state() {
        let rows = read_work(include_str!(
            "../../../../fixtures/agent-details-v1/run-state-answer.json"
        ));
        let mut row = rows
            .into_iter()
            .find(|row| row.id == "wi_bg_broca")
            .unwrap();
        assert_eq!(
            state_of(&row, 60_600, crate::clock::Zone::Local),
            format!(
                "Waiting for an answer since {}",
                clock(600, crate::clock::Zone::Local)
            )
        );
        for reason in [None, Some("future_internal_reason".to_string())] {
            row.run_state.as_mut().unwrap().waiting_on = reason;
            assert_eq!(
                state_of(&row, 60_600, crate::clock::Zone::Local),
                format!("Waiting since {}", clock(600, crate::clock::Zone::Local))
            );
        }
        let another_day = state_of(&row, 3 * 86_400_000, crate::clock::Zone::Local);
        assert!(!another_day.contains(':'));
        assert!(another_day.starts_with("Waiting since "));
        row.run_state = None;
        assert_eq!(state_of(&row, 60_600, crate::clock::Zone::Local), "Running");
    }

    #[test]
    fn shown_running_time_excludes_owner_pauses() {
        let mut row = work("Mason", "running");
        row.at = Some(60_000);
        row.paused_total_ms = Some(120_000);
        assert_eq!(age(&row, 360_000), "3m");
        row.state = "paused".into();
        assert_eq!(age(&row, 360_000), "3m");
        row.state = "settled".into();
        assert_eq!(age(&row, 360_000), "5m");
        row.state = "running".into();
        row.paused_total_ms = Some(600_000);
        assert_eq!(
            age(&row, 360_000),
            "now",
            "pause accounting cannot make a negative age"
        );
        row.paused_total_ms = Some(-120_000);
        assert_eq!(age(&row, 360_000), "5m");
        row.paused_total_ms = None;
        assert_eq!(age(&row, 360_000), "5m");
        row.at = None;
        assert_eq!(age(&row, 360_000), "");
        let rows = read_work(include_str!(
            "../../../../fixtures/agent-details-v1/paused-work.json"
        ));
        let paused = rows.iter().find(|row| row.id == "wi_bg_broca").unwrap();
        // The producer uses a fixed reply clock and two pauses; keep its sample unchanged.
        assert_eq!(age(paused, 1_700_000_100_000), "now");
    }

    fn launched(kind: &str, id: &str, by: Option<(&str, &str)>) -> Work {
        Work {
            id: id.into(),
            parent: by.map(|(kind, id)| WorkParent {
                id: id.into(),
                kind: kind.into(),
                title: format!("{id}'s title"),
            }),
            ..work(kind, "running")
        }
    }

    fn tree<'a>(rows: &[Shown<'a>]) -> Vec<(&'a str, usize)> {
        rows.iter().map(|r| (r.work.id.as_str(), r.depth)).collect()
    }

    /// A child follows its parent even if it arrived first; siblings keep the
    /// order in which Prefrontal sent them.
    #[test]
    fn work_nests_under_what_launched_it() {
        let items = [
            launched("Mason", "slice-b", Some(("Spec", "camp"))),
            launched("Sidekick", "look", Some(("Mason", "slice-a"))),
            launched("Mason", "slice-a", Some(("Spec", "camp"))),
            launched("Mason", "alone", None),
            launched("Spec", "camp", None),
        ];
        assert_eq!(
            tree(&shown(&items, Filter::All)),
            [
                ("alone", 0),
                ("camp", 0),
                ("slice-b", 1),
                ("slice-a", 1),
                ("look", 2)
            ]
        );
        // With campaigns hidden, their masons have no listed parent.
        assert_eq!(
            tree(&shown(&items, Filter::Only(Kind::Mason))),
            [("slice-b", 0), ("slice-a", 0), ("alone", 0)]
        );
        assert_eq!(
            label(&items[1], true, "Running"),
            "Sidekick: Sidekick work, under slice-a's title, Running"
        );
        assert_eq!(
            label(&items[1], false, "Running"),
            "Sidekick: Sidekick work, Running"
        );
    }

    /// A parent of another kind with the same id is not the parent, and a
    /// loop of parents still lists every piece once.
    #[test]
    fn a_parent_matches_by_kind_and_id_and_a_loop_lists_each_once() {
        let items = [
            launched("Mason", "x", Some(("Spec", "m"))),
            launched("Mason", "m", None),
        ];
        assert_eq!(tree(&shown(&items, Filter::All)), [("x", 0), ("m", 0)]);
        let looped = [
            launched("Mason", "a", Some(("Mason", "b"))),
            launched("Mason", "b", Some(("Mason", "a"))),
        ];
        assert_eq!(tree(&shown(&looped, Filter::All)), [("a", 0), ("b", 1)]);
    }

    /// An unfamiliar state stays neutral and keeps its own words.
    #[test]
    fn a_state_draws_as_the_icon_of_what_it_means() {
        for (state, phase, expected_tone) in [
            ("running", Phase::Running, Tone::Warning),
            ("answered", Phase::Done, Tone::Muted),
            ("settled", Phase::Done, Tone::Muted),
            ("delivered", Phase::Delivered, Tone::Secondary),
            ("pending", Phase::Waiting, Tone::Muted),
            ("awaiting_owner", Phase::OnOwner, Tone::Secondary),
            ("waiting", Phase::WorkerWaiting, Tone::Muted),
            ("paused", Phase::Paused, Tone::Muted),
            ("failed", Phase::Failed, Tone::Danger),
            ("cancelled", Phase::Stopped, Tone::Muted),
            ("discarded", Phase::Stopped, Tone::Muted),
            ("classify", Phase::Other, Tone::Muted),
        ] {
            assert_eq!(Phase::of(state), phase);
            assert_eq!(tone(phase), expected_tone);
        }
        assert_eq!(state_words("awaiting_owner"), "Awaiting owner");
        assert_eq!(state_words(""), "");
        assert_eq!(
            label(&work("Sidekick", "answered"), false, "Answered"),
            "Sidekick: Sidekick work, Answered"
        );
        // The row's icon alone can't say since when or why the owner paused it.
        let at = 1_800_000_025_000;
        let paused = Work {
            paused: Some(Paused {
                at,
                reason: Some("Review the routing switch".into()),
            }),
            ..work("Mason", "paused")
        };
        assert_eq!(Phase::of(&paused.state), Phase::Paused);
        let since = format!("Paused since {}", clock(at, crate::clock::Zone::Local));
        assert_eq!(
            state_of(&paused, at + 60_000, crate::clock::Zone::Local),
            format!("{since}: Review the routing switch")
        );
        assert!(
            label(
                &paused,
                false,
                &state_of(&paused, at, crate::clock::Zone::Local)
            )
            .ends_with(&format!("{since}: Review the routing switch"))
        );
    }

    #[test]
    fn worker_lifecycle_words_and_phases() {
        for (state, phase, words, over) in [
            ("pending", Phase::Waiting, "Pending", false),
            ("starting", Phase::Waiting, "Starting", false),
            ("running", Phase::Running, "Running", false),
            ("detached_pending", Phase::Waiting, "Pending", false),
            ("detached_running", Phase::Running, "Running", false),
            ("completing", Phase::Running, "Running", false),
            ("completed", Phase::Done, "Completed", true),
            ("error", Phase::Failed, "Failed", true),
            ("cancelled", Phase::Stopped, "Stopped", true),
            ("interrupt", Phase::Stopped, "Stopped", true),
            ("a_new_state", Phase::Other, "A new state", false),
        ] {
            let item = work("Mason", state);
            let line = line(&item, 0, Form::Full, &Names::new(), 0, Zone::Utc);
            assert_eq!(
                (line.phase, line.state.as_str(), may_change(&item)),
                (phase, words, !over),
                "{state}"
            );
        }
        assert_eq!(tone(Phase::Other), Tone::Muted);
        let rows = [
            work("Mason", "detached_running"),
            work("Mason", "completing"),
            work("Mason", "error"),
        ];
        assert_eq!(header(&rows), "2 running");
        assert_eq!(active(&rows, Some(Kind::Mason)), 2);
    }

    /// Pressing `f` cycles through the same filters the chips offer.
    #[test]
    fn the_filter_steps_through_each_kind_and_back() {
        let mut filter = Filter::All;
        let lower = work("mason", "running");
        let mason = work("Mason", "running");
        for next in [
            Filter::Only(Kind::Mason),
            Filter::Only(Kind::Sidekick),
            Filter::Only(Kind::Athena),
            Filter::Only(Kind::Campaign),
            Filter::All,
        ] {
            let mut cursor = Some(2);
            filter.next().select(&mut filter, &mut cursor);
            assert_eq!(filter, next);
            assert_eq!(cursor, None);
            assert_eq!(filter.admits(&lower), next == Filter::All);
            assert_eq!(
                filter.admits(&mason),
                matches!(next, Filter::All | Filter::Only(Kind::Mason))
            );
        }
        assert_eq!(Kind::of(&work("Spec", "ready")), Some(Kind::Campaign));
        let mut cursor = Some(2);
        Filter::All.select(&mut filter, &mut cursor);
        assert_eq!((filter, cursor), (Filter::All, None));
    }

    #[test]
    fn a_kind_lists_only_its_work_and_counts_what_runs() {
        let items = [
            work("Mason", "running"),
            work("Sidekick", "answered"),
            work("Mason", "settled"),
            work("Spec", "running"),
        ];
        let masons = shown(&items, Filter::Only(Kind::Mason));
        assert_eq!(masons.len(), 2);
        assert!(masons.iter().all(|row| row.work.kind == "Mason"));
        assert_eq!(shown(&items, Filter::All).len(), 4);
        assert_eq!(row_count(&items, Filter::Only(Kind::Mason)), 2);
        assert_eq!(row_count(&items, Filter::Only(Kind::Athena)), 0);
        assert_eq!(active(&items, None), 2);
        assert_eq!(active(&items, Some(Kind::Mason)), 1);
        assert_eq!(active(&items, Some(Kind::Sidekick)), 0);
        assert_eq!(active(&items, Some(Kind::Campaign)), 1);
    }

    #[test]
    fn work_chips_name_the_active_counts_and_follow_filter_order() {
        let items = [
            work("Mystery", "running"),
            work("Athena", "waiting"),
            work("Spec", "done"),
        ];
        let actual: Vec<_> = chips(&items)
            .map(|c| (c.kind, c.choice.wire(), c.words, c.count, c.label))
            .collect();
        assert_eq!(
            actual,
            [
                (None, None, "All", Some("2".into()), "All, 2 active".into()),
                (
                    Some(Kind::Mason),
                    Some("mason"),
                    "Masons",
                    None,
                    "Masons".into()
                ),
                (
                    Some(Kind::Sidekick),
                    Some("sidekick"),
                    "Sidekicks",
                    None,
                    "Sidekicks".into()
                ),
                (
                    Some(Kind::Athena),
                    Some("consult"),
                    "Athena",
                    Some("1".into()),
                    "Athena, 1 active".into()
                ),
                (
                    Some(Kind::Campaign),
                    Some("spec_campaign"),
                    "Campaigns",
                    None,
                    "Campaigns".into()
                ),
            ]
        );
        assert_eq!(Kind::Athena.name(), "Athena consult");
        assert_eq!(Kind::Campaign.name(), "Spec campaign");
    }

    #[test]
    fn only_the_strip_ignores_width_and_only_the_inline_model_ignores_list_height() {
        assert_eq!(form(None), Form::Full);
        assert_eq!(form(Some([700., 91.9])), Form::Strip);
        assert_eq!(form(Some([559., 92.])), Form::Card);
        assert_eq!(form(Some([399.9, 700.])), Form::Card);
        assert_eq!(form(Some([400., 379.9])), Form::Card);
        assert_eq!(form(Some([400., 380.])), Form::Full);
        assert_eq!(form(Some([559.9, 700.])), Form::Full);
        assert_eq!(form(Some([560., 92.])), Form::Wide);
    }

    #[test]
    fn the_cursor_starts_from_either_end_and_does_not_wrap() {
        assert_eq!(step(None, 1, 0), None);
        assert_eq!(step(None, 1, 3), Some(0));
        assert_eq!(step(None, -1, 3), Some(2));
        assert_eq!(step(Some(0), -1, 3), Some(0));
        assert_eq!(step(Some(2), 1, 3), Some(2));
        assert_eq!(step(Some(2), isize::MIN, 3), Some(0));
        assert_eq!(step(Some(0), isize::MAX, 3), Some(2));
        assert_eq!(step(Some(8), 1, 3), Some(2));
        assert_eq!(step(Some(1), -1, 3), Some(0));
        assert_eq!(step(Some(1), 1, 3), Some(2));
    }

    #[test]
    fn work_empty_words_wait_for_the_read_and_any_older_pages() {
        assert!(available(None, true).is_none());
        assert_eq!(available(None, false), Some(&[][..]));
        assert_eq!(available(Some(&[]), true), Some(&[][..]));
        assert_eq!(
            empty_words(Filter::All, true, false, "Fonso"),
            Some(Quiet::Empty(Empty::new(
                "No delegated work",
                "Masons, sidekicks and Athena consults Fonso starts show here.",
                "No delegated work.",
            )))
        );
        assert_eq!(
            empty_words(Filter::Only(Kind::Mason), true, false, "Fonso"),
            Some(Quiet::Line("No delegated work of this kind."))
        );
        assert_eq!(empty_words(Filter::All, true, true, "Fonso"), None);
        assert_eq!(empty_words(Filter::All, false, false, "Fonso"), None);
        assert_eq!(
            older_failed("No answer."),
            "Couldn’t read older work: No answer. It is read again shortly."
        );
    }

    #[test]
    fn work_detail_reserves_a_column_but_does_not_add_an_empty_line() {
        let mut work = work("Mason", "running");
        let columns = |row: &Work, form| {
            let Detail { inline, below } =
                line(row, 0, form, &Names::new(), 0, crate::clock::Zone::Local).detail;
            (inline, below)
        };
        assert_eq!(columns(&work, Form::Wide), (Some(String::new()), None));
        assert_eq!(columns(&work, Form::Full), (None, None));
        work.model = Some("anthropic/claude-sonnet-4-5".into());
        assert_eq!(
            columns(&work, Form::Full),
            (None, Some("Claude Sonnet 4.5".into()))
        );
        work.note = Some("Reading five files".into());
        assert_eq!(
            columns(&work, Form::Wide),
            (Some("Claude Sonnet 4.5 · Reading five files".into()), None)
        );
        assert_eq!(
            columns(&work, Form::Full),
            (None, Some("Claude Sonnet 4.5 · Reading five files".into()))
        );
        assert_eq!(columns(&work, Form::Card), (None, None));
        assert_eq!(columns(&work, Form::Strip), (None, None));
        work.model = None;
        assert_eq!(
            columns(&work, Form::Full),
            (None, Some("Reading five files".into()))
        );
    }

    #[test]
    fn work_rows_only_offer_to_open_a_chart_or_readable_session() {
        let mut row = launched("Unfamiliar", "child", Some(("Spec", "parent")));
        row.at = Some(0);
        let plain = line(
            &row,
            1,
            Form::Full,
            &Names::new(),
            60_000,
            crate::clock::Zone::Local,
        );
        assert_eq!(plain.title, "Unfamiliar work");
        assert_eq!(plain.kind, KindCell::Words("Unfamiliar"));
        assert_eq!(
            (plain.phase, plain.state.as_str()),
            (Phase::Running, "Running")
        );
        assert_eq!(
            (plain.age.as_str(), plain.age_tone),
            ("1m", Tone::Secondary)
        );
        assert_eq!(plain.open_label, None);
        row.run = Some("chart".into());
        assert_eq!(
            line(
                &row,
                1,
                Form::Full,
                &Names::new(),
                0,
                crate::clock::Zone::Local
            )
            .open_label
            .as_deref(),
            Some("Unfamiliar: Unfamiliar work, under parent's title, Running")
        );
        row.run = None;
        row.session = Some(crate::wire::context::SessionRef {
            runner: "broca".into(),
            harness: "broca".into(),
            session: "id".into(),
        });
        row.kind = "Mason".into();
        row.state = "done".into();
        let session = line(
            &row,
            0,
            Form::Full,
            &Names::new(),
            0,
            crate::clock::Zone::Local,
        );
        assert_eq!(session.kind, KindCell::Icon(Kind::Mason));
        assert_eq!(
            session.open_label.as_deref(),
            Some("Mason: Unfamiliar work, Done")
        );
        assert_eq!(session.age_tone, Tone::Muted);
    }
}
