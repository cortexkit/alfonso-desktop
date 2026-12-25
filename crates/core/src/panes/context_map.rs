//! What the context map says and which boxes its keys reach, independently of drawing.

use crate::clock::Zone;
use std::collections::HashMap;

use crate::context_map::{self, Block, Grouping, Kind, Rect, Source};
use crate::model::{number, percent, tokens, written_at};
use crate::tool_label::tool_label;
use crate::wire::context::{Breakdown, Meta};
use crate::wire::map_states::MapRead;
use crate::wire::transcript::{Message, Part, Transcript};

pub const TITLE: &str = "Context map";
pub const TOOLBAR: f32 = 30.;
pub const LEGEND_WIDTH: f32 = 232.;
const WITH_LEGEND: f32 = 620.;
pub const LIVE_ONLY: &str = "The context map shows a live session.";
pub const READING: &str = "Reading…";
pub const UNMANAGED: &str = "Magic Context doesn’t manage this session.";
const OPEN_HINT: &str = "Click, or Enter, opens it in the chat.";
const POINT_HINT: &str = "Point at a box to see what it is.";

/// The pane's choices and pointers. Reading the view does not change them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    grouping: Grouping,
    conversation: bool,
    picked: Option<usize>,
    hovered: Option<usize>,
    lit: Option<Kind>,
}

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

    pub fn pick(&mut self, index: usize) {
        self.picked = Some(index);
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
            .picked
            .and_then(|picked| order.iter().position(|i| *i == picked));
        let next = match (by, at) {
            (isize::MIN, _) => 0,
            (isize::MAX, _) => last,
            (by, None) if by > 0 => 0,
            (_, None) => last,
            (by, Some(at)) => (at as isize + by).clamp(0, last as isize) as usize,
        };
        self.pick(order[next]);
    }

    pub fn picked(&self, navigation: &Navigation) -> Option<MessageTarget> {
        navigation.targets.get(self.picked?)?.clone()
    }

    fn highlighted(&self) -> Option<usize> {
        self.hovered.or(self.picked)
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
    pub transcript: Option<&'a Transcript>,
    pub states: Option<&'a MapRead>,
}

/// What opening a box asks the front end to reveal in the chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageTarget(pub String);

/// Largest-first cursor order and the targets of the boxes, including ones too small to draw.
#[derive(Default)]
pub struct Navigation {
    order: Vec<usize>,
    targets: Vec<Option<MessageTarget>>,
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
        }
    }
}

pub enum Shown {
    Notice(String),
    Map(Box<Map>),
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

/// Projects one pane without changing the readings or the pane's choices.
/// `now` tells today's messages from older ones where a box says when its
/// message was written.
pub fn show(state: &State, readings: Readings<'_>, room: Room, now: i64, zone: Zone) -> Shown {
    let notice = |text: &str| Shown::Notice(text.to_owned());
    let session = match readings {
        Readings::Sample => return notice(LIVE_ONLY),
        Readings::NoSession(notice) => return Shown::Notice(notice),
        Readings::AwaitingRunner => return notice(READING),
        Readings::Session(session) => session,
    };
    let breakdown = match session.breakdown {
        Some(Ok(breakdown)) if !breakdown.managed => return notice(UNMANAGED),
        Some(Ok(breakdown)) => breakdown,
        Some(Err(reason)) => return notice(reason),
        None => return notice(READING),
    };
    let meta = session.meta.and_then(|r| r.as_ref().ok());
    let messages = session.transcript.map_or(&[][..], |t| &t.messages);
    let held: Vec<String> = messages.iter().map(|m| m.message_id.clone()).collect();
    let older = session.transcript.is_some_and(|t| t.older.is_some());
    let read = session.states.map(|states| states.read(&held, older));
    let read = context_map::Read {
        breakdown,
        messages: messages
            .iter()
            .filter_map(|message| {
                let state = read.as_ref()?.states.get(message.message_id.as_str())?;
                Some((message, *state))
            })
            .collect(),
        complete: read.as_ref().is_some_and(|read| read.complete),
    };
    let blocks = context_map::blocks(&read);
    if blocks.is_empty() {
        return notice(READING);
    }
    Shown::Map(Box::new(present(
        state, room, breakdown, meta, blocks, messages, now, zone,
    )))
}

#[allow(clippy::too_many_arguments)]
fn present(
    state: &State,
    room: Room,
    breakdown: &Breakdown,
    meta: Option<&Meta>,
    mut blocks: Vec<Block>,
    messages: &[Message],
    now: i64,
    zone: Zone,
) -> Map {
    // The denominator stays the whole context even when only the conversation is shown.
    let total = blocks.iter().map(|b| b.tokens).sum();
    if state.conversation {
        blocks.retain(Block::in_conversation);
    }
    let conversation = state
        .conversation
        .then(|| blocks.iter().map(|b| b.tokens).sum());
    let labels = labels(&blocks, messages);
    let with_legend = room.size[0] >= WITH_LEGEND;
    let alongside = if with_legend {
        LEGEND_WIDTH + room.gutter
    } else {
        0.
    };
    let w = (room.size[0] - 2. * room.gutter - alongside).max(0.);
    let h = (room.size[1] - room.head - TOOLBAR - room.gutter).max(0.);
    let rects = context_map::layout(&blocks, state.grouping, Rect { x: 0., y: 0., w, h });
    let highlighted = state
        .highlighted()
        .and_then(|i| Some((blocks.get(i)?, labels.get(i)?)));
    let toolbar = match (with_legend, highlighted) {
        (false, Some((block, label))) => {
            ToolbarLine::Highlight(format!("{label} \u{b7} {}", share_line(block, total)))
        }
        _ => ToolbarLine::Fill(fill_line(breakdown, meta, conversation)),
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
                picked: state.picked == Some(index),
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
        navigation: Navigation::new(&blocks),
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

/// "421k of 872k · 48% · reduces at 65%": the readings that are known, and
/// the conversation's count when it is shown alone.
fn fill_line(breakdown: &Breakdown, meta: Option<&Meta>, conversation: Option<u64>) -> String {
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
    if let Some(conversation) = conversation {
        line.push_str(&format!(
            " \u{b7} conversation {}",
            tokens(conversation as f64)
        ));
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
/// Context estimated it.
fn share_line(block: &Block, total: u64) -> String {
    format!(
        "{}{} tokens \u{b7} {} of the context",
        if block.estimate { "~" } else { "" },
        tokens(block.tokens as f64),
        percent(block.tokens as f64 / total.max(1) as f64)
    )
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
        Kind::Head(name) => {
            let words = name.replace('_', " ");
            let mut chars = words.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        }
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
        assert_eq!(map.picked, Some(1), "the first press reaches the largest");
        map.step(&navigation, 1);
        assert_eq!(map.picked, Some(2));
        map.step(&navigation, isize::MAX);
        assert_eq!(map.picked, Some(0), "the end is the smallest");
        map.step(&navigation, 1);
        assert_eq!(map.picked, Some(0), "past the end stays there");
    }

    #[test]
    fn the_two_forms_put_the_box_detail_in_different_places() {
        let breakdown = Breakdown {
            managed: true,
            total: None,
            window: None,
            parts: Vec::new(),
            unattributed: None,
            items: None,
        };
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
        state.pick(0);
        let draw = |w| {
            present(
                &state,
                room(w),
                &breakdown,
                None,
                vec![report.clone()],
                &[],
                0,
                crate::clock::Zone::Local,
            )
        };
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
}
