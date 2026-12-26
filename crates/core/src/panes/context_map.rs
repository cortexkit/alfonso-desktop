//! What the context map says and which boxes its keys reach, independently of drawing.

use crate::clock::Zone;
use crate::phrases::capitalized;
use std::collections::HashMap;

use crate::context_map::{self, Block, CallSize, Grouping, Kind, Rect, Source};
use crate::model::{number, percent, tokens, written_at};
use crate::tool_label::tool_label;
use crate::wire::context::{Breakdown, Meta};
use crate::wire::map_states::{Holds, MapRead};
use crate::wire::transcript::{Message, Part};
use alfonso_chat::list::messages::Messages;

pub const TITLE: &str = "Context map";
pub const TOOLBAR: f32 = 30.;
pub const LEGEND_WIDTH: f32 = 232.;
const WITH_LEGEND: f32 = 620.;
pub const LIVE_ONLY: &str = "The context map shows a live session.";
pub const READING: &str = "Reading…";
pub const UNMANAGED: &str = "Magic Context doesn’t manage this session.";
const OPEN_HINT: &str = if cfg!(target_os = "macos") {
    "Click, or Return, opens it in the chat."
} else {
    "Click, or Enter, opens it in the chat."
};
const POINT_HINT: &str = "Point at a box to see what it is.";

/// The pane's choices and pointers. Reading the view does not change them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    grouping: Grouping,
    conversation: bool,
    picked: Option<Picked>,
    hovered: Option<usize>,
    lit: Option<Kind>,
}

/// The box reached. A step of the session adds boxes and takes others out, so
/// it is held by what it stands for; its place among them only tells it from
/// others that stand for nothing of their own.
#[derive(Clone, Debug, PartialEq)]
struct Picked {
    index: usize,
    stands_for: StandsFor,
}

/// The kind of a box and what of the session it shows.
type StandsFor = (Kind, Option<Source>);

impl State {
    pub fn toggle_grouping(&mut self) {
        self.grouping = match self.grouping {
            Grouping::ByMessage => Grouping::ByKind,
            Grouping::ByKind => Grouping::ByMessage,
        };
    }

    /// The conversation has different boxes, so the old pick and pointer no longer stand.
    pub fn toggle_conversation(&mut self) {
        self.conversation = !self.conversation;
        self.clear_box();
    }

    /// Clears the box reached or pointed at, as when the pane changes sessions.
    pub fn clear_box(&mut self) {
        self.picked = None;
        self.hovered = None;
    }

    /// Picks box `index` of those `navigation` goes through.
    pub fn pick(&mut self, index: usize, navigation: &Navigation) {
        self.picked = navigation.boxes.get(index).map(|stands_for| Picked {
            index,
            stands_for: stands_for.clone(),
        });
    }

    /// Where the box reached stands among those `navigation` goes through;
    /// none once it is gone.
    fn at(&self, navigation: &Navigation) -> Option<usize> {
        let picked = self.picked.as_ref()?;
        let boxes = &navigation.boxes;
        if boxes.get(picked.index) == Some(&picked.stands_for) {
            return Some(picked.index);
        }
        boxes.iter().position(|held| *held == picked.stands_for)
    }

    pub fn hover_box(&mut self, index: usize, over: bool) {
        if over {
            self.hovered = Some(index);
        } else if self.hovered == Some(index) {
            self.hovered = None;
        }
    }

    pub fn hover_kind(&mut self, kind: &Kind, over: bool) {
        if over {
            self.lit = Some(kind.clone());
        } else if self.lit.as_ref() == Some(kind) {
            self.lit = None;
        }
    }

    /// Moves in largest-first order. `isize::MIN` and `isize::MAX` go to the ends.
    pub fn step(&mut self, navigation: &Navigation, by: isize) {
        let order = &navigation.order;
        let Some(last) = order.len().checked_sub(1) else {
            return;
        };
        let at = self
            .at(navigation)
            .and_then(|picked| order.iter().position(|i| *i == picked));
        let next = match (by, at) {
            (isize::MIN, _) => 0,
            (isize::MAX, _) => last,
            (by, None) if by > 0 => 0,
            (_, None) => last,
            (by, Some(at)) => (at as isize + by).clamp(0, last as isize) as usize,
        };
        self.pick(order[next], navigation);
    }

    pub fn picked(&self, navigation: &Navigation) -> Option<MessageTarget> {
        navigation.targets.get(self.at(navigation)?)?.clone()
    }
}

/// The pane's measured size and the space the front end gives its header and gutters.
#[derive(Clone, Copy)]
pub struct Room {
    pub size: [f32; 2],
    pub head: f32,
    pub gutter: f32,
}

pub enum Readings<'a> {
    Sample,
    NoSession(String),
    AwaitingRunner,
    Session(Session<'a>),
}

pub struct Session<'a> {
    pub breakdown: Option<&'a Result<Breakdown, String>>,
    pub meta: Option<&'a Result<Meta, String>>,
    pub messages: Option<&'a Messages>,
    pub states: Option<&'a MapRead>,
}

/// What a map shows of a session, made from what was read of it. An app keeps
/// it while nothing it was made from changed: pointing at a box changes the
/// [`State`] alone.
pub struct Content {
    /// Each box with its name.
    boxes: Vec<(Block, String)>,
    /// How full the context is, for the toolbar.
    fill: String,
}

/// What opening a box asks the front end to reveal in the chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageTarget(pub String);

/// Largest-first cursor order and the targets of the boxes, including ones too small to draw.
#[derive(Default)]
pub struct Navigation {
    order: Vec<usize>,
    targets: Vec<Option<MessageTarget>>,
    boxes: Vec<StandsFor>,
}

impl Navigation {
    /// The message box `index` stands for, if it stands for one.
    pub fn target(&self, index: usize) -> Option<&MessageTarget> {
        self.targets.get(index)?.as_ref()
    }

    fn new(blocks: &[Block]) -> Self {
        let mut order: Vec<usize> = (0..blocks.len()).collect();
        order.sort_by(|a, b| blocks[*b].tokens.cmp(&blocks[*a].tokens));
        Self {
            order,
            targets: blocks.iter().map(target).collect(),
            boxes: blocks
                .iter()
                .map(|block| (block.kind.clone(), block.source.clone()))
                .collect(),
        }
    }
}

pub struct Map {
    pub size: [f32; 2],
    pub toolbar: ToolbarLine,
    pub scope: Switch,
    pub grouping: Switch,
    pub boxes: Vec<Tile>,
    pub legend: Option<Legend>,
    pub navigation: Navigation,
}

pub type Switch = [(&'static str, bool); 2];

/// The narrower form puts the highlighted box's detail in place of the fill line.
pub enum ToolbarLine {
    Fill(String),
    Highlight(String),
}

pub struct Tile {
    pub index: usize,
    pub rect: Rect,
    pub kind: Kind,
    pub dim: bool,
    pub picked: bool,
    pub stamped: bool,
    pub words: Option<String>,
    pub size: Option<String>,
    pub tooltip: String,
    pub label: String,
}

pub struct Legend {
    pub heading: &'static str,
    pub order: &'static str,
    pub rows: Vec<LegendRow>,
    pub hint: Hint,
}

pub struct LegendRow {
    pub kind: Kind,
    pub lit: bool,
    pub label: String,
    pub tokens: String,
    pub stamped: Option<Stamp>,
    pub share: String,
}

pub struct Stamp {
    pub text: String,
    pub tooltip: String,
}

pub enum Hint {
    Idle(&'static str),
    Box {
        what: String,
        label: String,
        share: String,
        opens: Option<&'static str>,
    },
}

/// What `readings` have for a map, or the words in its place.
pub fn content(readings: Readings<'_>) -> Result<Content, String> {
    let session = match readings {
        Readings::Sample => return Err(LIVE_ONLY.into()),
        Readings::NoSession(notice) => return Err(notice),
        Readings::AwaitingRunner => return Err(READING.into()),
        Readings::Session(session) => session,
    };
    let breakdown = match session.breakdown {
        Some(Ok(breakdown)) if !breakdown.managed => return Err(UNMANAGED.into()),
        Some(Ok(breakdown)) => breakdown,
        Some(Err(reason)) => return Err(reason.clone()),
        None => return Err(READING.into()),
    };
    let meta = session.meta.and_then(|r| r.as_ref().ok());
    let holds = session.messages.map(Holds::from);
    let messages = session.messages.map_or(&[][..], Messages::all);
    let held = holds.map_or(&[][..], |holds| holds.names);
    let older = holds.is_some_and(|holds| holds.older);
    let read = session.states.map(|states| states.read(held, older));
    let read = context_map::Read {
        breakdown,
        messages: held
            .iter()
            .filter_map(|name| {
                let messages = session.messages?;
                Some(context_map::Live {
                    message: messages.message(name)?,
                    state: read.as_ref()?.states.get(name.as_str())?,
                    stored: messages.stored_parts(name),
                })
            })
            .collect(),
        complete: read.as_ref().is_some_and(|read| read.complete),
    };
    let blocks = context_map::blocks(&read);
    if blocks.is_empty() {
        return Err(READING.into());
    }
    let labels = labels(&blocks, messages);
    Ok(Content {
        boxes: blocks.into_iter().zip(labels).collect(),
        fill: fill_line(breakdown, meta),
    })
}

/// Projects one pane without changing what was read or the pane's choices.
/// `now` tells today's messages from older ones where a box says when its
/// message was written.
pub fn show(state: &State, content: &Content, room: Room, now: i64, zone: Zone) -> Map {
    // The denominator stays the whole context even when only the conversation is shown.
    let total: u64 = content.boxes.iter().map(|(block, _)| block.tokens).sum();
    let shown = content.boxes.iter();
    let shown = shown.filter(|(block, _)| !state.conversation || block.in_conversation());
    let (blocks, labels): (Vec<Block>, Vec<String>) = shown.cloned().unzip();
    let conversation: Option<u64> = state
        .conversation
        .then(|| blocks.iter().map(|b| b.tokens).sum());
    let with_legend = room.size[0] >= WITH_LEGEND;
    let alongside = if with_legend {
        LEGEND_WIDTH + room.gutter
    } else {
        0.
    };
    let w = (room.size[0] - 2. * room.gutter - alongside).max(0.);
    let h = (room.size[1] - room.head - TOOLBAR - room.gutter).max(0.);
    let rects = context_map::layout(&blocks, state.grouping, Rect { x: 0., y: 0., w, h });
    let navigation = Navigation::new(&blocks);
    let picked = state.at(&navigation);
    let highlighted = state
        .hovered
        .or(picked)
        .and_then(|i| Some((blocks.get(i)?, labels.get(i)?)));
    let toolbar = match (with_legend, highlighted) {
        (false, Some((block, label))) => {
            ToolbarLine::Highlight(format!("{label} \u{b7} {}", share_line(block, total)))
        }
        _ => {
            let mut line = content.fill.clone();
            if let Some(conversation) = conversation {
                line.push_str(&format!(
                    " \u{b7} conversation {}",
                    tokens(conversation as f64)
                ));
            }
            ToolbarLine::Fill(line)
        }
    };
    let boxes = blocks
        .iter()
        .zip(rects)
        .zip(&labels)
        .enumerate()
        .filter_map(|(index, ((block, rect), label))| {
            if rect.w < 1. || rect.h < 1. {
                return None;
            }
            let tooltip = describe(block, label, total, now, zone);
            Some(Tile {
                index,
                rect,
                kind: block.kind.clone(),
                dim: state.lit.as_ref().is_some_and(|lit| *lit != block.kind),
                picked: picked == Some(index),
                stamped: block.stamped,
                words: (rect.w > 70. && rect.h > 34.).then(|| label.clone()),
                size: (rect.w > 40. && rect.h > 16.).then(|| tokens(block.tokens as f64)),
                label: tooltip.replace('\n', ", "),
                tooltip,
            })
        })
        .collect();
    Map {
        size: [w, h],
        toolbar,
        scope: [
            ("Everything", !state.conversation),
            ("Conversation", state.conversation),
        ],
        grouping: [
            ("By message", state.grouping == Grouping::ByMessage),
            ("By kind", state.grouping == Grouping::ByKind),
        ],
        boxes,
        legend: with_legend.then(|| legend(state, &blocks, total, highlighted, now, zone)),
        navigation,
    }
}

fn target(block: &Block) -> Option<MessageTarget> {
    message_id(block).map(|id| MessageTarget(id.to_owned()))
}

fn message_id(block: &Block) -> Option<&str> {
    match &block.source {
        Some(Source::Message { id, .. }) => Some(id),
        _ => None,
    }
}

fn legend(
    state: &State,
    blocks: &[Block],
    total: u64,
    highlighted: Option<(&Block, &String)>,
    now: i64,
    zone: Zone,
) -> Legend {
    let rows = context_map::legend(blocks)
        .into_iter()
        .map(|row| {
            let stamped = (row.stamped > 0).then(|| {
                let stamped = tokens(row.stamped as f64);
                Stamp {
                    text: format!("/{stamped}"),
                    tooltip: format!("{stamped} of it is marked to drop"),
                }
            });
            LegendRow {
                lit: state.lit.as_ref() == Some(&row.kind),
                label: kind_name(&row.kind),
                kind: row.kind,
                tokens: tokens(row.tokens as f64),
                stamped,
                share: percent(row.tokens as f64 / total.max(1) as f64),
            }
        })
        .collect();
    let hint = match highlighted {
        Some((block, label)) => Hint::Box {
            what: what(block, now, zone),
            label: label.clone(),
            share: share_line(block, total),
            opens: message_id(block).map(|_| OPEN_HINT),
        },
        None => Hint::Idle(POINT_HINT),
    };
    Legend {
        heading: "What's in it",
        order: "Largest first",
        rows,
        hint,
    }
}

/// "421k of 872k · 48% · reduces at 65%": the readings that are known.
fn fill_line(breakdown: &Breakdown, meta: Option<&Meta>) -> String {
    let used = breakdown.total.as_ref().and_then(|c| c.tokens);
    let window = breakdown.window.as_ref().and_then(|c| c.tokens);
    let mut line = match (used, window) {
        (Some(used), Some(window)) if window > 0 => format!(
            "{} of {} \u{b7} {}",
            tokens(used as f64),
            tokens(window as f64),
            percent(used as f64 / window as f64)
        ),
        (Some(used), _) => tokens(used as f64),
        _ => String::new(),
    };
    if let Some(threshold) = meta.and_then(|m| m.execute_threshold.as_ref()) {
        line.push_str(&format!(" \u{b7} reduces at {:.0}%", threshold.percentage));
    }
    line
}

/// What `block` is, for the detail and the tooltip: its kind, and when its
/// message was written, with its day when that isn't today: a context can
/// hold messages from days back.
fn what(block: &Block, now: i64, zone: Zone) -> String {
    let kind = one_of(&block.kind);
    let mut what = match block.at_ms {
        Some(at) => format!("{kind} \u{b7} {}", written_at(at, now, zone)),
        None => kind,
    };
    if block.stamped {
        what.push_str(" \u{b7} stamped to drop");
    }
    what
}

/// "1.2k tokens · 3% of the context", marked as estimated when Magic
/// Context estimated it. Of a call, where both are known, what the model wrote
/// and what came back: "Call 1,204 · Result 310 tokens · 3% of the context".
fn share_line(block: &Block, total: u64) -> String {
    let about = if block.estimate { "~" } else { "" };
    let size = match block.call {
        Some(CallSize { call, result }) => format!(
            "Call {about}{} \u{b7} Result {about}{}",
            number(call as f64),
            number(result as f64)
        ),
        None => format!("{about}{}", tokens(block.tokens as f64)),
    };
    let share = percent(block.tokens as f64 / total.max(1) as f64);
    format!("{size} tokens \u{b7} {share} of the context")
}

/// The tooltip of a box: what it is, its name and its share.
fn describe(block: &Block, label: &str, total: u64, now: i64, zone: Zone) -> String {
    format!(
        "{}\n{label}\n{}",
        what(block, now, zone),
        share_line(block, total)
    )
}

/// What one box of `kind` is called: the legend's name for the kind, for one.
fn one_of(kind: &Kind) -> String {
    match kind {
        Kind::Tool(tool) => format!("{tool} result"),
        Kind::Memories => "Memory".into(),
        Kind::SuperSummary => "Super summary".into(),
        Kind::Summary => "Summary".into(),
        Kind::Reply => "Reply".into(),
        // The other names make their plural with an "s", or have none.
        other => kind_name(other).trim_end_matches('s').to_string(),
    }
}

/// A kind's name in the legend.
fn kind_name(kind: &Kind) -> String {
    match kind {
        Kind::SystemPrompt => "System prompt".into(),
        Kind::ToolDefinitions => "Tool definitions".into(),
        Kind::Memories => "Memories".into(),
        Kind::ProjectDocs => "Project docs".into(),
        Kind::Profile => "Your profile".into(),
        Kind::RunnerNotes => "Runner notes".into(),
        Kind::Head(name) => capitalized(&name.replace('_', " ")),
        Kind::SuperSummary => "Super summaries".into(),
        Kind::Summary => "Summaries".into(),
        Kind::YourText => "Your messages".into(),
        Kind::Notice => "Notices".into(),
        Kind::Reply => "Replies".into(),
        Kind::Reasoning => "Reasoning".into(),
        Kind::Tool(tool) => format!("{tool} results"),
        Kind::File => "Files".into(),
        Kind::Other => "Other parts".into(),
        Kind::Earlier => "Earlier messages".into(),
        Kind::NotBrokenDown => "Not broken down".into(),
    }
}

/// Each box's name: a tool call as its chip reads ("bash · cargo test"), a
/// passage by its first words, a super summary by the messages it stands
/// for, and anything else by its kind.
fn labels(blocks: &[Block], messages: &[Message]) -> Vec<String> {
    let messages: HashMap<&str, &Message> = messages
        .iter()
        .map(|m| (m.message_id.as_str(), m))
        .collect();
    blocks
        .iter()
        .map(|block| {
            let part = match &block.source {
                Some(Source::Message { id, part }) => {
                    part.and_then(|at| messages.get(id.as_str())?.parts.get(at))
                }
                _ => None,
            };
            match (part, &block.kind) {
                (
                    Some(Part::Tool {
                        tool, arguments, ..
                    }),
                    _,
                ) => tool_label(tool, arguments.as_deref()),
                (
                    Some(
                        Part::Text(text)
                        | Part::Reasoning { text, .. }
                        | Part::Injected { text, .. },
                    ),
                    _,
                ) => first_words(text),
                (None, Kind::Tool(tool)) => tool.clone(),
                (_, kind) => match &block.source {
                    Some(Source::Stretch { first, last }) => format!(
                        "Messages {} to {}",
                        number(*first as f64),
                        number(*last as f64)
                    ),
                    _ => kind_name(kind),
                },
            }
        })
        .collect()
}

/// The first words of `text`, on one line.
fn first_words(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().take(14).collect();
    words.join(" ")
}

/// A hue for a tool, from its name, the same on every run of the app.
pub fn tool_hue(tool: &str) -> f32 {
    // FNV-1a, which needs no seed, unlike the standard library's hasher.
    let mut hash: u32 = 0x811c_9dc5;
    for byte in tool.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    (hash % 360) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(tokens: u64) -> Block {
        Block {
            kind: Kind::Reply,
            tokens,
            estimate: false,
            stamped: false,
            call: None,
            source: None,
            at_ms: None,
        }
    }

    #[test]
    fn a_box_says_when_its_message_was_written_with_its_day_when_not_today() {
        let utc = |m, d, h| {
            chrono::NaiveDate::from_ymd_opt(2026, m, d)
                .unwrap()
                .and_hms_opt(h, 26, 0)
                .unwrap()
                .and_utc()
                .timestamp_millis()
        };
        let now = utc(12, 4, 18);
        let mut reply = block(45);
        reply.at_ms = Some(utc(11, 12, 17));
        assert_eq!(what(&reply, now, Zone::Utc), "Reply \u{b7} 12 Nov 17:26");
        reply.at_ms = Some(utc(12, 4, 17));
        assert_eq!(what(&reply, now, Zone::Utc), "Reply \u{b7} 17:26");
    }

    #[test]
    fn a_super_summary_is_named_by_its_messages_and_each_kind_reads_as_one() {
        let stretch = Block {
            kind: Kind::SuperSummary,
            source: Some(Source::Stretch {
                first: 8_163,
                last: 23_040,
            }),
            ..block(147)
        };
        let summary = Block {
            kind: Kind::Summary,
            source: Some(Source::Compartment("96".into())),
            ..block(15)
        };
        assert_eq!(
            labels(&[stretch.clone(), summary], &[]),
            ["Messages 8,163 to 23,040", "Summaries"]
        );
        assert_eq!(kind_name(&Kind::SuperSummary), "Super summaries");
        let zone = Zone::Local;
        assert_eq!(what(&stretch, 0, zone), "Super summary");
        // One box of a kind, in the words a reader would use for one.
        for (kind, one) in [
            (Kind::Summary, "Summary"),
            (Kind::Memories, "Memory"),
            (Kind::Reply, "Reply"),
            (Kind::Notice, "Notice"),
            (Kind::ProjectDocs, "Project doc"),
            (Kind::Reasoning, "Reasoning"),
            (Kind::Tool("bash".into()), "bash result"),
        ] {
            assert_eq!(one_of(&kind), one);
        }
    }

    #[test]
    fn switching_to_the_conversation_lets_go_of_the_box_reached() {
        let navigation = Navigation::new(&[block(5), block(50)]);
        let mut map = State::default();
        map.step(&navigation, 1);
        map.toggle_conversation();
        assert!(map.conversation);
        assert_eq!(map.picked, None, "the box reached stands for another set");
        map.toggle_conversation();
        assert!(!map.conversation, "c switches back to everything");
    }

    #[test]
    fn the_arrows_move_through_the_boxes_largest_first() {
        let navigation = Navigation::new(&[block(5), block(50), block(20)]);
        let mut map = State::default();
        map.step(&navigation, 1);
        let at = |map: &State| map.at(&navigation);
        assert_eq!(at(&map), Some(1), "the first press reaches the largest");
        map.step(&navigation, 1);
        assert_eq!(at(&map), Some(2));
        map.step(&navigation, isize::MAX);
        assert_eq!(at(&map), Some(0), "the end is the smallest");
        map.step(&navigation, 1);
        assert_eq!(at(&map), Some(0), "past the end stays there");
    }

    /// A step adds a message before the one reached and takes one out: Enter
    /// still opens the message that was reached, not the one now at its place.
    #[test]
    fn the_box_reached_is_its_message_wherever_a_step_moves_it() {
        let of = |id: &str| Block {
            source: Some(Source::Message {
                id: id.into(),
                part: Some(0),
            }),
            ..block(20)
        };
        let before = Navigation::new(&[of("a"), of("b"), of("c")]);
        let mut map = State::default();
        map.pick(1, &before);
        let opens = |blocks: &[Block]| map.picked(&Navigation::new(blocks));
        let b = Some(MessageTarget("b".into()));
        assert_eq!(opens(&[of("a"), of("b"), of("c")]), b);
        assert_eq!(opens(&[block(9), of("new"), of("a"), of("b")]), b);
        assert_eq!(opens(&[of("b"), of("c")]), b);
        assert_eq!(opens(&[of("a"), of("c")]), None, "it is gone");
    }

    #[test]
    fn the_two_forms_put_the_box_detail_in_different_places() {
        let room = |w| Room {
            size: [w, 400.],
            head: 32.,
            gutter: 14.,
        };
        let mut report = block(45);
        report.stamped = true;
        report.source = Some(Source::Message {
            id: "first".into(),
            part: None,
        });
        let mut state = State::default();
        state.pick(0, &Navigation::new(std::slice::from_ref(&report)));
        let content = Content {
            boxes: vec![(report, "Replies".into())],
            fill: String::new(),
        };
        let draw = |w| show(&state, &content, room(w), 0, crate::clock::Zone::Local);
        let thin = draw(619.);
        assert!(thin.legend.is_none());
        let ToolbarLine::Highlight(line) = thin.toolbar else {
            panic!("picked box should replace the fill line")
        };
        assert_eq!(line, "Replies · 45 tokens · 100% of the context");
        let wide = draw(620.);
        let detail = wide.legend.unwrap();
        let Hint::Box {
            what, share, opens, ..
        } = detail.hint
        else {
            panic!("picked box should have a legend hint")
        };
        assert_eq!(what, "Reply · stamped to drop");
        assert_eq!(share, "45 tokens · 100% of the context");
        assert_eq!(opens, Some(OPEN_HINT));
        assert_eq!(detail.rows[0].stamped.as_ref().unwrap().text, "/45");
        assert_eq!(
            state.picked(&wide.navigation),
            Some(MessageTarget("first".into()))
        );
    }

    /// In the recorded chat of every runner, a call is found in its own message by
    /// what Magic Context calls it there, and is named with what it did. Only
    /// messages with something of their own are asked about.
    #[test]
    fn a_call_is_one_named_box_on_every_runner() {
        use crate::wire::context::{SessionRef, States};
        use crate::wire::map_states::MapStates;
        use alfonso_chat::list::shared::{Answer, Entry, Held, Kind as Entered, Stretch, Taken};
        use alfonso_chat::list::shown::Place;
        use serde_json::{Value, json};

        // Whether Magic Context calls a call by its id there, or by its place.
        let chats = [
            (
                "broca",
                false,
                fixture!("chat-list-played-draft-6/anthropic.json"),
            ),
            (
                "broca",
                false,
                fixture!("chat-list-played-draft-6/gemini.json"),
            ),
            (
                "broca",
                false,
                fixture!("chat-list-played-draft-6/openai-chat.json"),
            ),
            (
                "broca",
                false,
                fixture!("chat-list-played-draft-6/openai-responses.json"),
            ),
            (
                "opencode2",
                false,
                fixture!("chat-list-played-draft-6/opencode2.json"),
            ),
            (
                "claude-code",
                true,
                fixture!("chat-list-played-draft-6/claude-code.json"),
            ),
            ("pi", true, fixture!("chat-list-played-draft-6/pi.json")),
            (
                "antigravity",
                true,
                fixture!("chat-list-played-draft-6/antigravity.json"),
            ),
        ];
        for (harness, by_id, chat) in chats {
            let chat: Value = serde_json::from_str(chat).unwrap();
            let screen: Vec<Entry> = serde_json::from_value(chat["screen"].clone()).unwrap();
            let mut whole = Answer::told("a", Default::default(), 0, u64::MAX / 2);
            whole.after = None;
            whole.stretches = vec![Stretch::new(None, None)];
            whole.entries.clone_from(&screen);
            let mut held = Held::new();
            assert_eq!(held.opened(&whole), Taken::Done);
            let mut messages = Messages::default();
            messages.take(&held, 1, Place::End);

            let session = SessionRef {
                harness: harness.into(),
                runner: "runner".into(),
                session: "s".into(),
            };
            let mut maps = MapStates::default();
            maps.acquire(&session);
            let now = std::time::Instant::now();
            let request = maps.request(&session, &messages, now).unwrap();
            let asked = request.params()["message_ids"].clone();
            assert_eq!(asked, json!(messages.stored()), "{harness}");
            for entry in &screen {
                let result = entry.content.get("resultMessage");
                let asked = asked.as_array().unwrap();
                assert!(result.is_none_or(|result| !asked.contains(result)));
            }
            let states = messages.stored().iter().map(|name| {
                let calls = screen.iter().filter(|entry| {
                    entry.kind == Entered::Call && entry.message.as_ref() == Some(name)
                });
                let items = calls.map(|call| {
                    let key = match by_id {
                        true => call.content["callId"].clone(),
                        false => json!(call.part),
                    };
                    json!({"kind": "tool", "part_ref": {"part_key": key}, "source": "runner",
                        "state": "live", "tokens": 310, "call_tokens": 1_204,
                        "tool": call.content["tool"]})
                });
                let items: Vec<Value> = items.collect();
                serde_json::from_value(json!({"message_id": name, "state": "raw",
                    "stamped_parts": [], "dropped_parts": [], "items": items}))
                .unwrap()
            });
            let states = States::Ready {
                version: "v".into(),
                compartments: Vec::new(),
                messages: states.collect(),
                unreadable: Vec::new(),
            };
            maps.begin(&request, now);
            maps.apply(&request, Ok(states));
            let breakdown = serde_json::from_str::<Value>(fixture!(
                "mc-app-read-samples-v18/token-breakdown.json"
            ))
            .unwrap();
            let breakdown = serde_json::to_vec(&breakdown["response"]["result"]).unwrap();
            let breakdown = crate::wire::context::breakdown(&breakdown);
            let content = content(Readings::Session(Session {
                breakdown: Some(&breakdown),
                meta: None,
                messages: Some(&messages),
                states: maps.of(&session),
            }));
            let content = content.unwrap_or_else(|why| panic!("{harness}: {why}"));
            let calls = content.boxes.iter();
            let calls: Vec<_> = calls
                .filter(|(block, _)| matches!(block.kind, Kind::Tool(_)))
                .collect();
            assert_eq!(calls.len(), messages.calls().count(), "{harness}");
            assert!(!calls.is_empty());
            for ((block, label), call) in calls.into_iter().zip(messages.calls()) {
                let source = Source::Message {
                    id: call.message.message_id.clone(),
                    part: call.message.parts.iter().position(|part| part == call.part),
                };
                assert_eq!(block.source, Some(source), "{harness}");
                let Part::Tool {
                    tool, arguments, ..
                } = call.part
                else {
                    panic!("a call is a tool's");
                };
                assert_eq!(*label, tool_label(tool, arguments.as_deref()));
                assert_eq!(block.tokens, 1_514);
                assert!(
                    share_line(block, 15_140)
                        .starts_with("Call 1,204 \u{b7} Result 310 tokens \u{b7} 10%")
                );
            }
        }
    }
}
