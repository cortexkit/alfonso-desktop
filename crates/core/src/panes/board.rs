//! The board pane: an Alfonso's lanes and their items.
//!
//! The pane's form, lane folds, progress, and what each item is waiting for.

use crate::clock::Zone;
use std::{collections::HashSet, hash::Hash};

use crate::model::{Agent, Item, ItemState, Lane, Model, Source, Wait, WaitEnd, ago};
use crate::panes::empty::Empty;

pub const CAPTION: &str = "Board";
const COLUMN_BELOW: f32 = 190.;
/// Below this width counts share the bar's line, giving the title the whole width.
const COUNTS_BESIDE_TITLE: f32 = 300.;

/// The board's representations, smallest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardRep {
    /// A progress bar per lane under a small caption, without the pane's header.
    Summary,
    /// Lanes folded to their titles and bars.
    Lanes,
    /// Lanes with unfinished items open.
    Full,
}

impl BoardRep {
    pub fn for_size(w: f32, h: f32) -> Self {
        if h < 110. || w < COLUMN_BELOW {
            Self::Summary
        } else if w < 300. || h < 280. {
            Self::Lanes
        } else {
            Self::Full
        }
    }
}

/// In a narrow summary the caption and count come first, so a board too tall
/// for the pane loses its last lanes rather than its caption and count.
pub fn summary_vertical(width: f32) -> bool {
    width < COLUMN_BELOW
}

pub fn counts_by_bar(width: f32) -> bool {
    width < COUNTS_BESIDE_TITLE
}

/// A live board that hasn't been read is not an empty one.
pub fn lanes_for(model: &Model, agent: &str) -> Option<Vec<Lane>> {
    (model.source != Source::Live || model.boards.contains_key(agent))
        .then(|| model.board_shown(agent))
}

pub enum BoardRow<'a> {
    Lane {
        lane: &'a Lane,
        reached: bool,
    },
    Later {
        text: String,
        label: String,
    },
    LaterLane {
        lane: &'a Lane,
        reached: bool,
        text: String,
    },
}

/// Lanes that need nothing for more than a day come last, under Later. When
/// folded they retain their places in the cursor order and show their dates.
pub fn rows(
    lanes: &[Lane],
    now: i64,
    zone: Zone,
    later_open: bool,
    cursor: Option<usize>,
) -> Vec<BoardRow<'_>> {
    let later_at = lanes
        .iter()
        .position(|lane| lane.later(now).is_some())
        .unwrap_or(lanes.len());
    let mut rows = Vec::new();
    for (at, lane) in lanes.iter().enumerate() {
        if at == later_at {
            let count = lanes.len() - at;
            let unit = if count == 1 { "lane" } else { "lanes" };
            rows.push(BoardRow::Later {
                text: format!("Later · {count}"),
                label: format!("Later, {count} {unit}"),
            });
        }
        let reached = cursor == Some(at);
        rows.push(if at >= later_at && !later_open {
            let next = day_of(lane.later(now).unwrap_or(now), now, zone);
            BoardRow::LaterLane {
                lane,
                reached,
                text: format!("{} · next: {next}", lane.title),
            }
        } else {
            BoardRow::Lane { lane, reached }
        });
    }
    rows
}

pub fn header_count(lanes: &[Lane]) -> String {
    lanes.len().to_string()
}

/// What `name`'s board says while it has no lanes, or none while it has some.
pub fn empty_board(lanes: &[Lane], name: &str) -> Option<Empty> {
    lanes.is_empty().then(|| {
        Empty::new(
            "No lanes yet",
            format!("Each piece of work {name} takes on shows here as a lane."),
            format!("No lanes on {name}’s board."),
        )
    })
}

pub fn summary_on_you(lanes: &[Lane]) -> Option<String> {
    let count: usize = lanes.iter().map(|lane| on_you_count(&lane.items)).sum();
    (count > 0).then(|| format!("{count} on you"))
}

/// A date as a day: "21 Nov", with its year when it isn't `now`'s.
fn day_of(ms: i64, now: i64, zone: Zone) -> String {
    use chrono::Datelike as _;
    let (Some(day), Some(today)) = (zone.at(ms), zone.at(now)) else {
        return String::new();
    };
    day.format(if day.year() == today.year() {
        "%-d %b"
    } else {
        "%-d %b %Y"
    })
    .to_string()
}

/// A lane starts open only in the full board, and only while it has unfinished items.
fn default_open(lane: &Lane, rep: BoardRep) -> bool {
    rep == BoardRep::Full && lane.items.iter().any(|item| item.state != ItemState::Done)
}

pub fn is_open(lane: &Lane, rep: BoardRep, saved: Option<bool>) -> bool {
    saved.unwrap_or_else(|| default_open(lane, rep))
}

pub fn folded_later(lane: &Lane, now: i64, later_open: bool) -> bool {
    !later_open && lane.later(now).is_some()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    OpenLater,
    SetLane(bool),
}

/// Enter opens Later before acting on a lane folded into it.
pub fn confirm(lane: &Lane, now: i64, later_open: bool, open: bool) -> Fold {
    if folded_later(lane, now, later_open) {
        Fold::OpenLater
    } else {
        Fold::SetLane(!open)
    }
}

pub fn toggle_membership<K: Eq + Hash>(set: &mut HashSet<K>, key: K) {
    if !set.remove(&key) {
        set.insert(key);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinishedChange {
    OpenAndShow,
    Toggle,
}

/// The finished-items key opens a folded lane first. With no completed items
/// there is nothing to show, even in a lane that was previously open.
pub fn toggle_finished(lane: &Lane, open: bool) -> Option<FinishedChange> {
    (done_count(lane) > 0).then_some(if open {
        FinishedChange::Toggle
    } else {
        FinishedChange::OpenAndShow
    })
}

fn done_count(lane: &Lane) -> usize {
    lane.items
        .iter()
        .filter(|i| i.state == ItemState::Done)
        .count()
}

fn on_you_count(items: &[Item]) -> usize {
    items.iter().filter(|i| i.on_you()).count()
}

pub struct LaneCounts {
    pub progress: String,
    pub on_you: Option<usize>,
}

pub fn lane_counts(lane: &Lane) -> LaneCounts {
    let on_you = on_you_count(&lane.items);
    LaneCounts {
        progress: format!("{}/{}", done_count(lane), lane.items.len()),
        on_you: (on_you > 0).then_some(on_you),
    }
}

/// How far a lane is, as a screen reader says it: "3 of 5 finished".
pub fn lane_done(lane: &Lane) -> String {
    format!("{} of {} finished", done_count(lane), lane.items.len())
}

/// Open lanes put one control for finished items first, then their rows if
/// unfolded, then unfinished items. Each keeps its original index so controls
/// stay apart however the lane is folded.
pub struct LaneItems<'a> {
    pub finished_label: Option<String>,
    pub finished: Vec<(usize, &'a Item)>,
    pub unfinished: Vec<(usize, &'a Item)>,
}

pub fn lane_items(lane: &Lane, finished: bool) -> LaneItems<'_> {
    let (done, unfinished): (Vec<_>, Vec<_>) = lane
        .items
        .iter()
        .enumerate()
        .partition(|(_, item)| item.state == ItemState::Done);
    let finished_label = (!done.is_empty()).then(|| {
        if finished {
            "Hide finished".to_string()
        } else {
            format!("{} finished", done.len())
        }
    });
    LaneItems {
        finished_label,
        finished: if finished { done } else { Vec::new() },
        unfinished,
    }
}

/// The lane's items in the order its progress bar draws them: the finished
/// ones first, then the rest, each part in the board's order. That is the
/// order the lane's list shows them, which folds the finished items to its
/// top, so the bar and the list read the same way.
pub fn bar_items(items: &[Item]) -> impl Iterator<Item = &Item> {
    let done = |item: &&Item| item.state == ItemState::Done;
    items
        .iter()
        .filter(done)
        .chain(items.iter().filter(move |item| !done(item)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Segment {
    OnYou,
    Done,
    Active,
    Blocked,
    Pending,
}

/// On the progress bar, waiting on the person takes precedence over state.
pub fn segment(state: ItemState, on_you: bool) -> Segment {
    if on_you {
        return Segment::OnYou;
    }
    match state {
        ItemState::Done => Segment::Done,
        ItemState::Active => Segment::Active,
        ItemState::Blocked => Segment::Blocked,
        ItemState::Pending => Segment::Pending,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemMark {
    Done,
    OnYou,
    Active,
    Blocked,
    Pending,
}

/// Unlike the bar, a finished row always gets a check.
pub fn item_mark(item: &Item) -> ItemMark {
    match item.state {
        ItemState::Done => ItemMark::Done,
        _ if item.on_you() => ItemMark::OnYou,
        ItemState::Active => ItemMark::Active,
        ItemState::Blocked => ItemMark::Blocked,
        ItemState::Pending => ItemMark::Pending,
    }
}

#[derive(Clone, Copy)]
pub enum MetaMark<'a> {
    Due,
    Overdue,
    Ended,
    /// Ended because what it waited on was removed, not finished.
    Removed,
    Outside,
    Ci,
    Agent(Option<&'a Agent>),
}

pub struct AnswerLink<'a> {
    pub ask: &'a str,
    pub label: String,
}

/// An open ask that an item waits on, as the app holds it.
pub struct HeldAsk<'a> {
    /// The name of the Alfonso that asked, when it is not the board's own.
    /// An item may wait on a question another Alfonso put to the person, and
    /// that ask is listed under the Alfonso that asked, not under this one.
    pub asked_by: Option<&'a str>,
}

/// The open ask `id` for an item on `owner`'s board. An asker the model has
/// no name for is left out, so no raw id reaches the screen.
pub fn held_ask<'a>(model: &'a Model, owner: &str, id: &str) -> Option<HeldAsk<'a>> {
    let ask = model.asks.iter().find(|ask| ask.id == id)?;
    Some(HeldAsk {
        asked_by: (ask.agent != owner)
            .then(|| model.agent(&ask.agent))
            .flatten()
            .map(|agent| agent.name.as_str()),
    })
}

pub enum ItemMeta<'a> {
    Line {
        mark: MetaMark<'a>,
        text: String,
    },
    Answer {
        text: String,
        age: String,
        link: Option<AnswerLink<'a>>,
    },
    /// A question to the person that they parked for later: it waits on them,
    /// but not now.
    Kept {
        text: &'static str,
        age: String,
        link: Option<AnswerLink<'a>>,
    },
}

/// What the chip of a question the person parked for later says, in place of
/// "Your answer".
pub const KEPT_FOR_LATER: &str = "Parked for later";

pub struct ItemRow<'a> {
    pub mark: ItemMark,
    pub text: &'a str,
    pub meta: Option<ItemMeta<'a>>,
    /// Where the item's chain of waits ends, under its wait, when the item
    /// waits on an Alfonso that itself waits on something.
    pub end: Option<ItemMeta<'a>>,
    pub follow_up: Option<&'a str>,
}

/// The row of `item` on `owner`'s board. Finished rows have no wait, due date
/// or follow-up on screen.
pub fn item_row<'a>(item: &'a Item, now: i64, model: &'a Model, owner: &str) -> ItemRow<'a> {
    item_row_with(
        item,
        now,
        |id| held_ask(model, owner, id),
        |wait| model_wait_agent(model, wait),
        |id| model.agent(id),
    )
}

fn model_wait_agent<'a>(model: &'a Model, wait: &Wait) -> Option<&'a Agent> {
    wait.agent
        .as_deref()
        .and_then(|id| model.agent(id))
        .or_else(|| {
            model
                .agents
                .iter()
                .find(|agent| agent.name.eq_ignore_ascii_case(&wait.on))
        })
}

/// The row of `item`, finding the open asks the app holds with `held_ask`,
/// the Alfonso a wait names with `agent_for`, and an Alfonso by its id with
/// `agent_by_id`.
pub fn item_row_with<'a>(
    item: &'a Item,
    now: i64,
    held_ask: impl Fn(&str) -> Option<HeldAsk<'a>>,
    agent_for: impl Fn(&Wait) -> Option<&'a Agent>,
    agent_by_id: impl Fn(&str) -> Option<&'a Agent>,
) -> ItemRow<'a> {
    let mark = item_mark(item);
    let unfinished = mark != ItemMark::Done;
    ItemRow {
        mark,
        text: &item.text,
        meta: unfinished
            .then(|| item_meta(item, now, &held_ask, &agent_for))
            .flatten(),
        end: unfinished
            .then(|| chain_end(item, now, &held_ask, &agent_for, &agent_by_id))
            .flatten(),
        follow_up: if unfinished {
            item.follow_up.as_deref()
        } else {
            None
        },
    }
}

fn due_words(eta: i64, now: i64) -> (String, bool) {
    if eta >= now && eta - now < 60_000 {
        ("Due now".into(), false)
    } else if eta >= now {
        (format!("Due in {}", ago(eta, now)), false)
    } else {
        (format!("Overdue by {}", ago(now, eta)), true)
    }
}

/// A wait takes precedence over a due date; a named outside wait takes
/// precedence over the general wait kind.
fn item_meta<'a>(
    item: &'a Item,
    now: i64,
    held_ask: &impl Fn(&str) -> Option<HeldAsk<'a>>,
    agent_for: &impl Fn(&Wait) -> Option<&'a Agent>,
) -> Option<ItemMeta<'a>> {
    let line = |mark, text| Some(ItemMeta::Line { mark, text });
    let Some(wait) = &item.wait else {
        let (text, overdue) = due_words(item.eta?, now);
        return line(
            if overdue {
                MetaMark::Overdue
            } else {
                MetaMark::Due
            },
            text,
        );
    };
    let waited = ago(now, wait.at);
    if wait.ended {
        // What it waited on was taken away, not done: saying the other
        // Alfonso's part is done would read as if the item could go on.
        let removed = wait.removed && !matches!(wait.on.as_str(), "you" | "ci" | "external");
        let label = match wait.on.as_str() {
            "you" => "No longer waiting on you".to_string(),
            "ci" => "CI finished".into(),
            "external" => "The outside wait is over".into(),
            _ if removed => removed_words(&waited_agent(wait, agent_for(wait)).0),
            _ => format!("{}’s part is done", waited_agent(wait, agent_for(wait)).0),
        };
        let text = match wait.ended_at {
            Some(at) => format!("{label} · {}", ago(now, at)),
            None => label,
        };
        return line(
            if removed {
                MetaMark::Removed
            } else {
                MetaMark::Ended
            },
            text,
        );
    }
    if let Some(outside) = wait.outside() {
        return line(
            MetaMark::Outside,
            format!("Waiting on {outside} · {waited}"),
        );
    }
    match wait.on.as_str() {
        "you" => {
            // The chip names the asker when the ask is another Alfonso's:
            // this Alfonso's own list of asks doesn't show that ask, and the
            // name says where it is.
            let held = wait.ask().and_then(|id| Some((id, held_ask(id)?)));
            let asked_by = held.as_ref().and_then(|(_, held)| held.asked_by);
            Some(your_answer(
                wait.kept,
                asked_by,
                format!("· {waited}"),
                held.map(|(ask, _)| ask),
            ))
        }
        "ci" => line(MetaMark::Ci, format!("Waiting on CI · {waited}")),
        "external" => line(
            MetaMark::Outside,
            format!("Waiting on something outside · {waited}"),
        ),
        _ => {
            let (name, creature) = waited_agent(wait, agent_for(wait));
            line(
                MetaMark::Agent(creature),
                format!("Waiting on {name} · {waited}"),
            )
        }
    }
}

/// What an ended wait says when what it waited on, Alfonso `name`'s part,
/// was removed rather than finished. The board doesn't say who removed it.
fn removed_words(name: &str) -> String {
    format!("{name}’s part was removed")
}

/// The chip of a question to the person, open as `ask` when the app holds
/// it: "Your answer", naming `asked_by` when another Alfonso asked, or
/// "Parked for later" once the person `kept` it for later.
fn your_answer<'a>(
    kept: bool,
    asked_by: Option<&str>,
    age: String,
    ask: Option<&'a str>,
) -> ItemMeta<'a> {
    if kept {
        return ItemMeta::Kept {
            text: KEPT_FOR_LATER,
            age,
            link: ask.map(|ask| AnswerLink {
                ask,
                label: match asked_by {
                    Some(name) => format!("Open {name}’s question you parked for later"),
                    None => "Open the question you parked for later".into(),
                },
            }),
        };
    }
    ItemMeta::Answer {
        text: match asked_by {
            Some(name) => format!("Your answer to {name}"),
            None => "Your answer".into(),
        },
        age,
        link: ask.map(|ask| AnswerLink {
            ask,
            label: match asked_by {
                Some(name) => format!("Open {name}’s ask waiting on your answer"),
                None => "Open the ask waiting on your answer".into(),
            },
        }),
    }
}

/// Where `item`'s chain of waits ends, for a wait still open on an Alfonso
/// that itself waits on something: the person's answer, or another
/// Alfonso. The first step's line already names the Alfonso waited on, so a
/// question that Alfonso asked doesn't name it again; one another Alfonso
/// asked does, as a direct wait's chip does. An Alfonso the model doesn't
/// know reads as "another agent", never as its id.
fn chain_end<'a>(
    item: &'a Item,
    now: i64,
    held_ask: &impl Fn(&str) -> Option<HeldAsk<'a>>,
    agent_for: &impl Fn(&Wait) -> Option<&'a Agent>,
    agent_by_id: &impl Fn(&str) -> Option<&'a Agent>,
) -> Option<ItemMeta<'a>> {
    let wait = item.wait.as_ref().filter(|wait| !wait.ended)?;
    let root = wait.root.as_ref()?;
    let age = root.at.map(|at| ago(now, at));
    match &root.end {
        WaitEnd::Ask { id, kept, .. } => {
            let held = held_ask(id);
            let first = waited_agent(wait, agent_for(wait)).0;
            let asked_by = held
                .as_ref()
                .and_then(|held| held.asked_by)
                .filter(|name| *name != first);
            Some(your_answer(
                *kept,
                asked_by,
                age.map(|age| format!("· {age}")).unwrap_or_default(),
                held.map(|_| id.as_str()),
            ))
        }
        WaitEnd::Peer { agent } => {
            if wait.agent.as_ref() == Some(agent) {
                return None;
            }
            let creature = agent_by_id(agent);
            let name = creature.map_or("another Fonso", |agent| agent.name.as_str());
            Some(ItemMeta::Line {
                mark: MetaMark::Agent(creature),
                text: match age {
                    Some(age) => format!("{name} · {age}"),
                    None => name.to_owned(),
                },
            })
        }
    }
}

/// Whom an item waits on, when that is another Alfonso: the name the board
/// gives for it, else the name the model has for that Alfonso, else the
/// wait's own target, but never a raw id. With it, that Alfonso's row in the
/// model when there is one, so a front end can draw its creature (the face
/// each Alfonso has) beside the name.
fn waited_agent<'a>(wait: &Wait, creature: Option<&'a Agent>) -> (String, Option<&'a Agent>) {
    let name = wait
        .name
        .clone()
        .or_else(|| creature.map(|agent| agent.name.clone()))
        .unwrap_or_else(|| {
            if wait.on.starts_with("agent_") {
                "another Fonso".into()
            } else {
                wait.on.clone()
            }
        });
    (name, creature)
}

pub const FINISHED_KEY: &str = "f";

/// Step without wrapping. An unset cursor starts at the end it steps from.
pub fn next_cursor(cursor: Option<usize>, by: isize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match (by, cursor) {
        (isize::MIN, _) => 0,
        (isize::MAX, _) => last,
        (by, Some(at)) => at.saturating_add_signed(by).min(last),
        (by, None) if by > 0 => 0,
        (_, None) => last,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_board_picks_its_representation_from_its_own_size() {
        assert_eq!(BoardRep::for_size(900., 100.), BoardRep::Summary);
        assert_eq!(BoardRep::for_size(180., 600.), BoardRep::Summary);
        assert_eq!(BoardRep::for_size(260., 600.), BoardRep::Lanes);
        assert_eq!(BoardRep::for_size(500., 200.), BoardRep::Lanes);
        assert_eq!(BoardRep::for_size(340., 600.), BoardRep::Full);
        assert_eq!(BoardRep::for_size(190., 110.), BoardRep::Lanes);
        assert_eq!(BoardRep::for_size(300., 280.), BoardRep::Full);
    }

    #[test]
    fn a_wait_names_its_agent_as_the_person_knows_it() {
        let model = Model::sample(0);
        let known = model.agents[0].clone();
        let wait = |on: &str, agent: Option<&str>, name: Option<&str>| Wait {
            on: on.into(),
            at: 0,
            reference: None,
            ended: false,
            ended_at: None,
            agent: agent.map(str::to_string),
            name: name.map(str::to_string),
            removed: false,
            root: None,
            kept: false,
        };
        let describe = |wait: Wait| waited_agent(&wait, model_wait_agent(&model, &wait));
        // The board's own name comes first, then the model's name for the
        // Alfonso with that id.
        assert_eq!(
            describe(wait("agent_x", Some(&known.id), Some("Board name"))).0,
            "Board name"
        );
        let (name, creature) = describe(wait("agent_x", Some(&known.id), None));
        assert_eq!(
            (name, creature.map(|a| a.id.clone())),
            (known.name.clone(), Some(known.id.clone()))
        );
        // An agent named in `on` is found by its name.
        assert_eq!(
            describe(wait(&known.name.to_lowercase(), None, None))
                .1
                .map(|a| a.id.clone()),
            Some(known.id)
        );
        // A raw id means nothing to the person.
        assert_eq!(
            describe(wait("agent_unknown", None, None)).0,
            "another Fonso"
        );
    }

    #[test]
    fn only_unfinished_lanes_start_open_and_only_in_the_full_board() {
        let model = Model::sample(0);
        let mut lane = model.board("Clio")[0].clone();
        assert!(default_open(&lane, BoardRep::Full));
        assert!(!default_open(&lane, BoardRep::Lanes));
        assert!(!default_open(&lane, BoardRep::Summary));
        lane.items.retain(|item| item.state == ItemState::Done);
        assert!(!default_open(&lane, BoardRep::Full));
    }

    #[test]
    fn cursor_starts_at_the_near_end_and_stops_at_the_far_end() {
        assert_eq!(next_cursor(None, 1, 0), None);
        assert_eq!(next_cursor(None, 1, 4), Some(0));
        assert_eq!(next_cursor(None, -1, 4), Some(3));
        assert_eq!(next_cursor(Some(0), -1, 4), Some(0));
        assert_eq!(next_cursor(Some(3), 1, 4), Some(3));
        assert_eq!(next_cursor(Some(2), isize::MIN, 4), Some(0));
        assert_eq!(next_cursor(Some(2), isize::MAX, 4), Some(3));
    }

    #[test]
    fn due_words_distinguish_now_future_and_overdue() {
        assert_eq!(due_words(59_999, 0), ("Due now".into(), false));
        assert_eq!(due_words(60_000, 0), ("Due in 1m".into(), false));
        assert_eq!(due_words(0, 3_600_000), ("Overdue by 1h".into(), true));
    }

    #[test]
    fn the_board_distinguishes_absent_from_empty_and_places_counts_by_width() {
        let mut live = Model::live(0, Vec::new(), Default::default());
        assert!(lanes_for(&live, "one").is_none());
        live.boards.insert("one".into(), Default::default());
        let lanes = lanes_for(&live, "one").unwrap();
        assert!(lanes.is_empty());
        assert_eq!(header_count(&lanes), "0");
        assert_eq!(
            empty_board(&lanes, "Fonso"),
            Some(Empty::new(
                "No lanes yet",
                "Each piece of work Fonso takes on shows here as a lane.",
                "No lanes on Fonso’s board.",
            ))
        );
        assert_eq!(summary_on_you(&lanes), None);
        assert!(summary_vertical(189.99));
        assert!(!summary_vertical(190.));
        assert!(counts_by_bar(299.99));
        assert!(!counts_by_bar(300.));
    }

    #[test]
    fn later_preserves_lane_order_and_the_cursor_while_folded() {
        use chrono::{Local, TimeZone as _};
        let millis = |year, day| {
            Local
                .with_ymd_and_hms(year, 11, day, 12, 0, 0)
                .single()
                .unwrap()
                .timestamp_millis()
        };
        let now = millis(2026, 18);
        let mut model = Model::sample(now);
        let lane = model.board("Clio")[0].clone();
        let future = |id: &str, year| {
            let mut future = lane.clone();
            future.id = id.into();
            future.title = id.into();
            for item in &mut future.items {
                if item.state != ItemState::Done {
                    item.state = ItemState::Blocked;
                    item.eta_from_wait = true;
                    item.eta = Some(millis(year, 21));
                }
            }
            future
        };
        let (later, next_year) = (future("Later one", 2026), future("Later two", 2027));
        model.boards.insert(
            "one".into(),
            vec![later.clone(), lane.clone(), next_year].into(),
        );
        let lanes = lanes_for(&model, "one").unwrap();
        let folded = rows(&lanes, now, crate::clock::Zone::Local, false, Some(1));
        assert!(
            matches!(&folded[0], BoardRow::Lane { lane: row, reached: false } if row.id == lane.id)
        );
        assert!(
            matches!(&folded[1], BoardRow::Later { text, label } if text == "Later · 2" && label == "Later, 2 lanes")
        );
        assert!(
            matches!(&folded[2], BoardRow::LaterLane { reached: true, text, .. } if text == "Later one · next: 21 Nov")
        );
        assert!(
            matches!(&folded[3], BoardRow::LaterLane { reached: false, text, .. } if text == "Later two · next: 21 Nov 2027")
        );
        assert_eq!(confirm(&later, now, false, true), Fold::OpenLater);
        assert_eq!(confirm(&later, now, true, true), Fold::SetLane(false));
        assert!(matches!(
            &rows(&lanes, now, crate::clock::Zone::Local, true, Some(1))[2],
            BoardRow::Lane { reached: true, .. }
        ));
        assert!(
            matches!(&rows(&[later], now, crate::clock::Zone::Local, false, None)[0], BoardRow::Later { label, .. } if label == "Later, 1 lane")
        );
    }

    #[test]
    fn finished_rows_keep_their_item_indices_and_always_precede_unfinished_rows() {
        let model = Model::sample(0);
        let mut lane = model.board("Clio")[0].clone();
        lane.items.truncate(1);
        let first = lane.items[0].clone();
        lane.items[0].state = ItemState::Active;
        lane.items.push(Item {
            state: ItemState::Done,
            ..first
        });
        assert!(!is_open(&lane, BoardRep::Full, Some(false)));
        assert!(is_open(&lane, BoardRep::Summary, Some(true)));
        assert_eq!(
            toggle_finished(&lane, false),
            Some(FinishedChange::OpenAndShow)
        );
        assert_eq!(toggle_finished(&lane, true), Some(FinishedChange::Toggle));
        assert_eq!(lane_counts(&lane).progress, "1/2");
        let folded = lane_items(&lane, false);
        assert_eq!(folded.finished_label.as_deref(), Some("1 finished"));
        assert!(folded.finished.is_empty());
        assert_eq!(folded.unfinished[0].0, 0);
        let expanded = lane_items(&lane, true);
        assert_eq!(expanded.finished_label.as_deref(), Some("Hide finished"));
        assert_eq!(expanded.finished[0].0, 1);
        assert_eq!(expanded.unfinished[0].0, 0);
        lane.items.pop();
        assert_eq!(toggle_finished(&lane, true), None);
        assert!(lane_items(&lane, true).finished_label.is_none());
    }

    /// The bar puts finished items first, as the list folds them to its top,
    /// and keeps the board's order within the finished and the open items.
    #[test]
    fn the_bar_draws_finished_items_first_in_the_lists_order() {
        let model = Model::sample(0);
        let mut lane = model.board("Clio")[0].clone();
        lane.items.truncate(1);
        let first = lane.items[0].clone();
        let states = [
            ("a", ItemState::Pending),
            ("b", ItemState::Done),
            ("c", ItemState::Blocked),
            ("d", ItemState::Done),
            ("e", ItemState::Active),
        ];
        lane.items = states
            .iter()
            .map(|(text, state)| Item {
                text: (*text).into(),
                state: *state,
                ..first.clone()
            })
            .collect();
        let order: Vec<&str> = bar_items(&lane.items)
            .map(|item| item.text.as_str())
            .collect();
        assert_eq!(order, ["b", "d", "a", "c", "e"]);
    }

    #[test]
    fn segments_and_rows_give_waits_and_finished_items_their_own_marks() {
        for (state, mark) in [
            (ItemState::Done, Segment::Done),
            (ItemState::Active, Segment::Active),
            (ItemState::Blocked, Segment::Blocked),
            (ItemState::Pending, Segment::Pending),
        ] {
            assert_eq!(segment(state, false), mark);
            assert_eq!(segment(state, true), Segment::OnYou);
        }
        let model = Model::sample(120_000);
        let owner = model.asks[0].agent.clone();
        let mut item = Item {
            text: "One".into(),
            state: ItemState::Blocked,
            wait: None,
            eta: Some(180_000),
            id: None,
            eta_from_wait: false,
            follow_up: Some("Do the work".into()),
        };
        assert!(
            matches!(item_row(&item, model.now, &model, &owner).meta, Some(ItemMeta::Line { mark: MetaMark::Due, text }) if text == "Due in 1m")
        );
        item.wait = Some(Wait {
            on: "you".into(),
            at: 0,
            reference: Some(format!("ask:{}", model.asks[0].id)),
            ended: false,
            ended_at: None,
            agent: None,
            name: None,
            removed: false,
            root: None,
            kept: false,
        });
        let row = item_row(&item, model.now, &model, &owner);
        assert_eq!(row.mark, ItemMark::OnYou);
        assert_eq!(row.follow_up, Some("Do the work"));
        assert!(
            matches!(row.meta, Some(ItemMeta::Answer { text, age, link: Some(AnswerLink { label, ask }) }) if text == "Your answer" && label == "Open the ask waiting on your answer" && age == "· 2m" && ask == model.asks[0].id)
        );
        // The same ask under an item on another Alfonso's board: the chip
        // says whose ask it is, since that board's Alfonso didn't ask.
        let asker = &model.agent(&owner).expect("the sample's asker").name;
        let other = model
            .agents
            .iter()
            .find(|agent| agent.id != owner)
            .expect("the sample holds a second Fonso");
        assert!(
            matches!(item_row(&item, model.now, &model, &other.id).meta, Some(ItemMeta::Answer { text, link: Some(AnswerLink { label, ask }), .. }) if text == format!("Your answer to {asker}") && label == format!("Open {asker}’s ask waiting on your answer") && ask == model.asks[0].id)
        );
        item.wait.as_mut().unwrap().reference = Some("ask:not-held".into());
        assert!(matches!(
            item_row(&item, model.now, &model, &other.id).meta,
            Some(ItemMeta::Answer { text, link: None, .. }) if text == "Your answer"
        ));
        item.wait.as_mut().unwrap().ended = true;
        item.wait.as_mut().unwrap().ended_at = Some(60_000);
        assert!(
            matches!(item_row(&item, model.now, &model, &owner).meta, Some(ItemMeta::Line { mark: MetaMark::Ended, text }) if text == "No longer waiting on you · 1m")
        );
        item.state = ItemState::Done;
        let done = item_row(&item, model.now, &model, &owner);
        assert_eq!(done.mark, ItemMark::Done);
        assert!(done.meta.is_none() && done.follow_up.is_none());
    }

    /// Prefrontal's sample board read as the person sees it: each wait's
    /// first step, then where its chain ends, under it. A chain ends at the
    /// person's answer (naming the Alfonso that asked when the first step
    /// doesn't), at an Alfonso, or, once the person keeps that question for
    /// later, at the kept question. A removed target says so, and a wait with
    /// no chain shows no end.
    #[test]
    fn a_wait_names_where_its_chain_ends() {
        let crate::wire::board::Board::Ready { lanes, .. } = crate::wire::board::board(
            &serde_json::to_vec(&serde_json::json!({
                "result": serde_json::from_str::<serde_json::Value>(fixture!(
                    "board-wait-root-v1/state.json"
                ))
                .unwrap()
            }))
            .unwrap(),
        )
        .unwrap() else {
            panic!("a board")
        };
        // Two hours after the sample's waits began.
        let now = 1_700_000_000_000 + 2 * 3_600_000;
        let mut model = Model::sample(now);
        for (id, name) in [("ag_root_bridge", "BRIDGE"), ("ag_root_leaf", "LEAF")] {
            let mut agent = model.agents[0].clone();
            agent.id = id.into();
            agent.name = name.into();
            model.agents.push(agent);
        }
        let mut ask = model
            .asks
            .iter()
            .find(|q| q.kind == crate::model::AskKind::Ask)
            .unwrap()
            .clone();
        ask.id = "ask_board_root_sample".into();
        ask.agent = "ag_root_leaf".into();
        model.asks.push(ask);
        model.boards.insert("owner".into(), lanes.into());
        let row = |model: &Model, at: usize| {
            let item = model.board("owner")[0].items[at].clone();
            let row = item_row(&item, now, model, "owner");
            let words = |meta: &Option<ItemMeta<'_>>| match meta {
                Some(ItemMeta::Line { text, .. }) => text.clone(),
                Some(ItemMeta::Answer { text, age, link }) => {
                    format!("{text} {age} {:?}", link.as_ref().map(|link| link.ask))
                }
                Some(ItemMeta::Kept { text, age, link }) => {
                    format!("{text} {age} {:?}", link.as_ref().map(|link| link.ask))
                }
                None => String::new(),
            };
            (words(&row.meta), words(&row.end))
        };
        assert_eq!(
            row(&model, 0),
            (
                "Waiting on BRIDGE · 2h".into(),
                "Your answer to LEAF · 2h Some(\"ask_board_root_sample\")".into()
            )
        );
        assert_eq!(
            row(&model, 1),
            ("Waiting on BRIDGE · 2h".into(), "LEAF · 2h".into())
        );
        assert_eq!(
            row(&model, 2),
            // It ended 25 ms after the wait began, so a little under two hours ago.
            ("LEAF’s part was removed · 1h".into(), String::new())
        );
        assert_eq!(row(&model, 4).1, "", "a direct wait names no chain");

        // The Alfonso waited on first asked the question: the line above
        // already names it.
        model.boards.get_mut("owner").unwrap()[0].items[0]
            .wait
            .as_mut()
            .unwrap()
            .on = "LEAF".into();
        model.boards.get_mut("owner").unwrap()[0].items[0]
            .wait
            .as_mut()
            .unwrap()
            .agent = Some("ag_root_leaf".into());
        assert_eq!(
            row(&model, 0).1,
            "Your answer · 2h Some(\"ask_board_root_sample\")"
        );

        // Parked for later, the chain ends at the kept question.
        model.asks.last_mut().unwrap().kept = Some(crate::model::KeptForLater {
            note: None,
            at: None,
        });
        model.mark_kept_waits();
        assert_eq!(
            row(&model, 0).1,
            "Parked for later · 2h Some(\"ask_board_root_sample\")"
        );

        // An answered question no longer ends the chain.
        model.end_answered_waits(|id| id == "ask_board_root_sample");
        assert_eq!(row(&model, 0).1, "");
    }

    /// A direct wait on a question the person parked for later shows the kept
    /// chip in place of "Your answer", and the item no longer waits on them.
    #[test]
    fn a_kept_question_shows_as_kept_on_the_item_that_waits_on_it() {
        let mut model = Model::sample(120_000);
        let owner = model.asks[0].agent.clone();
        let id = model.asks[0].id.clone();
        model.asks[0].kept = Some(crate::model::KeptForLater {
            note: None,
            at: None,
        });
        let item = Item {
            text: "One".into(),
            state: ItemState::Blocked,
            wait: Some(Wait {
                on: "you".into(),
                at: 0,
                reference: Some(format!("ask:{id}")),
                ended: false,
                ended_at: None,
                agent: None,
                name: None,
                removed: false,
                root: None,
                kept: true,
            }),
            eta: None,
            id: None,
            eta_from_wait: false,
            follow_up: None,
        };
        let row = item_row(&item, model.now, &model, &owner);
        assert_eq!(row.mark, ItemMark::Blocked);
        assert!(
            matches!(row.meta, Some(ItemMeta::Kept { text, age, link: Some(AnswerLink { ask, label }) }) if text == KEPT_FOR_LATER && age == "· 2m" && ask == id && label == "Open the question you parked for later")
        );
        assert_eq!(
            lane_counts(&Lane {
                id: "ln".into(),
                title: "Lane".into(),
                status: String::new(),
                items: vec![item],
            })
            .on_you,
            None
        );
    }
}
