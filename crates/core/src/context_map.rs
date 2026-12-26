//! The context map: an agent's whole context as boxes sized by the tokens
//! each piece costs, as a treemap. What stands before the live messages (the
//! system prompt, tool definitions, memories, project docs, the person's
//! profile and the summaries) comes from Magic Context's token breakdown;
//! each live message's parts, with what each costs, from its message states.
//! Laying the boxes out is plain geometry here, so it is tested without a
//! window and the app only draws the rectangles.

use std::collections::HashMap;

use crate::wire::context::{
    Breakdown, HeadItem, Item, MessageState, Origin, PartRef, State, find_call,
};
use crate::wire::transcript::{Message, Part, Role};

/// What a box holds; the map colours and the legend groups by it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    SystemPrompt,
    ToolDefinitions,
    Memories,
    ProjectDocs,
    Profile,
    /// The plan and tool notes a runner adds to every request, outside the
    /// messages.
    RunnerNotes,
    /// Another kind of item before the messages, by Magic Context's name.
    Head(String),
    /// A super summary: one text that stands for a long stretch of the
    /// oldest history, in place of that stretch's summaries.
    SuperSummary,
    Summary,
    /// The person's words.
    YourText,
    /// A notice a module put in the chat, such as a reminder.
    Notice,
    /// The agent's reply.
    Reply,
    Reasoning,
    /// A tool call's result, by the tool's name.
    Tool(String),
    File,
    /// A part of a kind this app doesn't name.
    Other,
    /// Live messages older than the ones read, by what the breakdown counts
    /// for the conversation beyond them.
    Earlier,
    /// Tokens the model counted that Magic Context can't place.
    NotBrokenDown,
}

/// Where a box's content is in the chat, for opening it there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A part of a message: its index among the message's parts, when the
    /// app could place it.
    Message { id: String, part: Option<usize> },
    /// The summary of a compartment.
    Compartment(String),
    /// A super summary, by the first and the last message it stands for.
    Stretch { first: u64, last: u64 },
}

/// One box of the map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    pub tokens: u64,
    /// Magic Context estimated the size rather than counting it.
    pub estimate: bool,
    /// Magic Context has marked the part to be taken out of the context the
    /// next time it reduces it, and it is still there until then.
    pub stamped: bool,
    /// The two parts of a call's `tokens`, when Magic Context gives both.
    pub call: Option<CallSize>,
    pub source: Option<Source>,
    /// When its message was written, when known.
    pub at_ms: Option<i64>,
}

/// What a tool call takes, in tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallSize {
    /// What the model wrote to make it.
    pub call: u64,
    pub result: u64,
}

impl Block {
    /// Part of the conversation: a message's part, or the live messages the
    /// read didn't reach. What stands before the messages (the system prompt,
    /// tool definitions, memories and the like), the summaries and what Magic
    /// Context can't place are the context's fixed start instead, which a map
    /// can leave out to show only what the conversation itself holds.
    pub fn in_conversation(&self) -> bool {
        matches!(self.source, Some(Source::Message { .. })) || self.kind == Kind::Earlier
    }
}

/// What the map is drawn from.
pub struct Read<'a> {
    pub breakdown: &'a Breakdown,
    /// The messages read, oldest first.
    pub messages: Vec<Live<'a>>,
    /// The read went back to the first live message, so no live message is
    /// left out.
    pub complete: bool,
}

/// A stored message, with what Magic Context said of it.
#[derive(Clone)]
pub struct Live<'a> {
    pub message: &'a Message,
    pub state: &'a MessageState,
    /// For each of the message's parts, which part of the stored message that
    /// is ([`Messages::stored_parts`](alfonso_chat::list::messages::Messages::stored_parts)).
    pub stored: &'a [Option<usize>],
}

/// The kinds of the breakdown's parts that are the conversation's live
/// messages, which the messages read stand for. Magic Context counts the
/// reasoning the model is shown again as its own part, apart from the rest
/// of the history, and user text as person messages and module notices.
/// Include all of them so the Earlier box also counts user text not read.
const CONVERSATION: [&str; 6] = [
    "history_raw",
    "tool_calls_results",
    "reasoning",
    "last_user_message",
    "user_messages",
    "notices",
];

/// Every box of the map, from `read`: what stands before the messages, each
/// live message's parts, an [`Kind::Earlier`] box for live messages not read
/// when the read didn't reach the first one, and what Magic Context can't
/// place. A box that costs nothing is left out.
pub fn blocks(read: &Read) -> Vec<Block> {
    let mut blocks = head(read.breakdown);
    let mut conversation = 0;
    for live in &read.messages {
        if live.state.state != State::Raw {
            continue;
        }
        for item in live.state.items.iter().flatten() {
            // Without the size of its result, a call's is unknown.
            let Some(result) = item.tokens else {
                continue;
            };
            let call = item.call_tokens.filter(|_| item.kind == "tool");
            let tokens = result + call.unwrap_or(0);
            if tokens == 0 {
                continue;
            }
            conversation += tokens;
            let message = live.message;
            let part = place(message, live.stored, &item.part_ref);
            blocks.push(Block {
                kind: kind_of(message, item, part.and_then(|at| message.parts.get(at))),
                tokens,
                estimate: item.source == "estimate",
                stamped: item.state == "stamped",
                call: call.map(|call| CallSize { call, result }),
                source: Some(Source::Message {
                    id: message.message_id.clone(),
                    part,
                }),
                at_ms: message.created_at_ms,
            });
        }
    }
    if !read.complete {
        let counted: u64 = read
            .breakdown
            .parts
            .iter()
            .filter(|part| CONVERSATION.contains(&part.part.as_str()))
            .filter_map(|part| part.tokens)
            .sum();
        if counted > conversation {
            blocks.push(Block {
                kind: Kind::Earlier,
                tokens: counted - conversation,
                estimate: true,
                stamped: false,
                call: None,
                source: None,
                at_ms: None,
            });
        }
    }
    if let Some(tokens) = read.breakdown.unattributed.filter(|tokens| *tokens > 0) {
        blocks.push(Block {
            kind: Kind::NotBrokenDown,
            tokens,
            estimate: false,
            stamped: false,
            call: None,
            source: None,
            at_ms: None,
        });
    }
    blocks
}

/// What stands before the messages: the breakdown's items, one box each,
/// or with a build that doesn't list them, its parts.
fn head(breakdown: &Breakdown) -> Vec<Block> {
    let block = |kind: Kind, tokens: Option<u64>, estimate: bool, source: Option<Source>| {
        tokens.filter(|tokens| *tokens > 0).map(|tokens| Block {
            kind,
            tokens,
            estimate,
            stamped: false,
            call: None,
            source,
            at_ms: None,
        })
    };
    let summaries_listed = breakdown
        .items
        .iter()
        .flatten()
        .any(|item| item.item == "summary");
    let mut blocks: Vec<Block> = match &breakdown.items {
        Some(items) => items
            .iter()
            .filter_map(|item: &HeadItem| {
                let source = item
                    .compartment_id
                    .clone()
                    .map(Source::Compartment)
                    .or_else(|| {
                        let (first, last) = item.first_message.zip(item.last_message)?;
                        Some(Source::Stretch { first, last })
                    });
                block(
                    head_kind(&item.item),
                    item.tokens,
                    item.source == "estimate",
                    source,
                )
            })
            .collect(),
        None => breakdown
            .parts
            .iter()
            .filter(|part| part.part != "history_summaries")
            .filter(|part| !CONVERSATION.contains(&part.part.as_str()))
            .filter_map(|part| block(head_kind(&part.part), part.tokens, part.estimate, None))
            .collect(),
    };
    // Summaries the items don't list one by one stand as one box, at what
    // the breakdown counts for them.
    if !summaries_listed {
        let summaries = breakdown
            .parts
            .iter()
            .find(|part| part.part == "history_summaries");
        if let Some(summaries) = summaries {
            blocks.extend(block(
                Kind::Summary,
                summaries.tokens,
                summaries.estimate,
                None,
            ));
        }
    }
    blocks
}

/// The kind of an item or part before the messages, by Magic Context's name.
fn head_kind(name: &str) -> Kind {
    match name {
        "system_prompt" => Kind::SystemPrompt,
        "tool_definitions" => Kind::ToolDefinitions,
        "memory" => Kind::Memories,
        "project_docs" => Kind::ProjectDocs,
        "user_profile" => Kind::Profile,
        "notes" => Kind::RunnerNotes,
        "summary" | "history_summaries" => Kind::Summary,
        "stretch" => Kind::SuperSummary,
        other => Kind::Head(other.to_string()),
    }
}

/// The index of the part `at` names among `message`'s parts, when the app
/// can tell: by its number in the stored message, of which `stored` has one for
/// each part, or by what a tool call is called.
fn place(message: &Message, stored: &[Option<usize>], at: &PartRef) -> Option<usize> {
    match at {
        PartRef::Index(index) => stored
            .iter()
            .position(|own| own.is_some_and(|own| own as u64 == *index)),
        PartRef::PartKey(_) => {
            let calls = message.parts.iter().enumerate();
            let calls = calls.filter_map(|(index, part)| Some((index, part.call_name()?)));
            find_call(calls, |(_, call)| (at, *call)).map(|(index, _)| index)
        }
        PartRef::TextOrdinal(ordinal) => {
            let texts = message.parts.iter().enumerate();
            let (index, _) = texts
                .filter(|(_, part)| matches!(part, Part::Text(_)))
                .nth(*ordinal as usize)?;
            // The chat leaves out blank texts, and those count, too. So the
            // texts can be counted only where no part above is left out.
            let above = 0..stored.get(index).copied().flatten()?;
            above
                .into_iter()
                .all(|number| stored.contains(&Some(number)))
                .then_some(index)
        }
        PartRef::ContentKey(_) | PartRef::Other => None,
    }
}

/// What `item` of `message` is, with its part when the app placed it.
fn kind_of(message: &Message, item: &Item, part: Option<&Part>) -> Kind {
    match item.kind.as_str() {
        "tool" => Kind::Tool(item.tool.clone().unwrap_or_default()),
        "reasoning" => Kind::Reasoning,
        "file" => Kind::File,
        "text" => {
            if message.role == Role::User {
                // Another agent's words count with the notices, as Magic
                // Context's own totals count them, never as the person's.
                match &item.origin {
                    Some(Origin::Notice { .. } | Origin::Agent { .. }) => return Kind::Notice,
                    Some(Origin::Person) => return Kind::YourText,
                    _ => {}
                }
            }
            match (part, &message.role) {
                (Some(Part::Injected { .. } | Part::HostNote(_)), _) => Kind::Notice,
                (_, Role::User) => Kind::YourText,
                _ => Kind::Reply,
            }
        }
        _ => Kind::Other,
    }
}

/// One row of the map's legend: a kind, its tokens, and how many of those
/// Magic Context has marked to drop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegendRow {
    pub kind: Kind,
    pub tokens: u64,
    pub stamped: u64,
}

/// Each kind's tokens, largest first, for the map's legend.
pub fn legend(blocks: &[Block]) -> Vec<LegendRow> {
    let mut sums: HashMap<&Kind, (u64, u64)> = HashMap::new();
    for block in blocks {
        let sum = sums.entry(&block.kind).or_default();
        sum.0 += block.tokens;
        if block.stamped {
            sum.1 += block.tokens;
        }
    }
    let mut rows: Vec<LegendRow> = sums
        .into_iter()
        .map(|(kind, (tokens, stamped))| LegendRow {
            kind: kind.clone(),
            tokens,
            stamped,
        })
        .collect();
    // Equal sums keep one order from draw to draw.
    rows.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.kind.cmp(&b.kind)));
    rows
}

/* -------------------------------------------------------------- layout */

/// A rectangle, in points from the map's top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    /// Shrunk by `by` on every side, never below nothing.
    fn inset(self, by: f32) -> Rect {
        Rect {
            x: self.x + by,
            y: self.y + by,
            w: (self.w - 2. * by).max(0.),
            h: (self.h - 2. * by).max(0.),
        }
    }
}

/// Lays `sizes` into `rect` as a squarified treemap (Bruls, Huizing and van
/// Wijk), each rectangle's area in proportion to its size and as close to
/// square as the rows allow, largest first from the top left. The
/// rectangles come back in `sizes`' order; a size of nothing gets an empty
/// one.
pub fn squarify(sizes: &[f64], rect: Rect) -> Vec<Rect> {
    let mut out = vec![
        Rect {
            x: rect.x,
            y: rect.y,
            w: 0.,
            h: 0.
        };
        sizes.len()
    ];
    let total: f64 = sizes.iter().filter(|size| **size > 0.).sum();
    if total <= 0. || rect.w <= 0. || rect.h <= 0. {
        return out;
    }
    let scale = f64::from(rect.w) * f64::from(rect.h) / total;
    let mut order: Vec<usize> = (0..sizes.len()).filter(|i| sizes[*i] > 0.).collect();
    order.sort_by(|a, b| sizes[*b].total_cmp(&sizes[*a]));
    let area = |i: usize| sizes[i] * scale;
    let (mut x, mut y, mut w, mut h) = (
        f64::from(rect.x),
        f64::from(rect.y),
        f64::from(rect.w),
        f64::from(rect.h),
    );
    // The worst aspect ratio of a row of `areas` along a side `side` long.
    let worst = |areas: &[f64], side: f64| {
        let sum: f64 = areas.iter().sum();
        let most = areas.iter().cloned().fold(f64::MIN, f64::max);
        let least = areas.iter().cloned().fold(f64::MAX, f64::min);
        f64::max(
            side * side * most / (sum * sum),
            sum * sum / (side * side * least),
        )
    };
    let mut row: Vec<usize> = Vec::new();
    let mut lay = |row: &[usize], x: &mut f64, y: &mut f64, w: &mut f64, h: &mut f64| {
        let sum: f64 = row.iter().map(|i| area(*i)).sum();
        if *w >= *h {
            let column = sum / *h;
            let mut top = *y;
            for i in row {
                let tall = area(*i) / column;
                out[*i] = Rect {
                    x: *x as f32,
                    y: top as f32,
                    w: column as f32,
                    h: tall as f32,
                };
                top += tall;
            }
            *x += column;
            *w -= column;
        } else {
            let band = sum / *w;
            let mut left = *x;
            for i in row {
                let wide = area(*i) / band;
                out[*i] = Rect {
                    x: left as f32,
                    y: *y as f32,
                    w: wide as f32,
                    h: band as f32,
                };
                left += wide;
            }
            *y += band;
            *h -= band;
        }
    };
    for i in order {
        let side = w.min(h);
        let with: Vec<f64> = row.iter().chain([&i]).map(|i| area(*i)).collect();
        let without: Vec<f64> = row.iter().map(|i| area(*i)).collect();
        if row.is_empty() || worst(&with, side) <= worst(&without, side) {
            row.push(i);
        } else {
            lay(&row, &mut x, &mut y, &mut w, &mut h);
            row = vec![i];
        }
    }
    if !row.is_empty() {
        lay(&row, &mut x, &mut y, &mut w, &mut h);
    }
    out
}

/// How the map groups its boxes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grouping {
    /// What stands before the messages, the summaries, and the messages,
    /// each message a block of its parts, so the map keeps the chat's shape.
    #[default]
    ByMessage,
    /// Like with like: every tool's results together, every reply, and so on.
    ByKind,
}

/// The gap between two groups, in points; between a message's parts it is
/// half that.
const GAP: f32 = 2.;

/// Where each of `blocks` goes in `area`, by `grouping`: a rectangle for
/// each, in `blocks`' order. Groups are laid out first and each group's boxes
/// inside it, so like boxes sit together; within each, the largest comes
/// first.
pub fn layout(blocks: &[Block], grouping: Grouping, area: Rect) -> Vec<Rect> {
    let mut out = vec![
        Rect {
            w: 0.,
            h: 0.,
            ..area
        };
        blocks.len()
    ];
    let group_of = |block: &Block| -> String {
        match grouping {
            Grouping::ByKind => format!("{:?}", block.kind),
            Grouping::ByMessage => match (&block.kind, &block.source) {
                (Kind::Summary | Kind::SuperSummary, _) => "summaries".into(),
                (_, Some(Source::Message { .. })) | (Kind::Earlier, _) => "messages".into(),
                _ => "head".into(),
            },
        }
    };
    let groups = grouped(blocks, group_of);
    let sizes: Vec<f64> = groups
        .iter()
        .map(|(_, members)| tokens(blocks, members))
        .collect();
    for ((name, members), rect) in groups.iter().zip(squarify(&sizes, area)) {
        let inner = rect.inset(GAP / 2.);
        if grouping == Grouping::ByMessage && name == "messages" {
            // Each message a block of its own parts.
            let messages = grouped_in(blocks, members, |block| match &block.source {
                Some(Source::Message { id, .. }) => id.clone(),
                _ => String::new(),
            });
            let sizes: Vec<f64> = messages
                .iter()
                .map(|(_, parts)| tokens(blocks, parts))
                .collect();
            for ((_, parts), rect) in messages.iter().zip(squarify(&sizes, inner)) {
                place_in(blocks, parts, rect.inset(GAP / 4.), &mut out);
            }
        } else {
            place_in(blocks, members, inner, &mut out);
        }
    }
    out
}

/// Lays the blocks `members` names into `rect`, writing their rectangles.
fn place_in(blocks: &[Block], members: &[usize], rect: Rect, out: &mut [Rect]) {
    let sizes: Vec<f64> = members.iter().map(|i| blocks[*i].tokens as f64).collect();
    for (i, rect) in members.iter().zip(squarify(&sizes, rect)) {
        out[*i] = rect;
    }
}

fn tokens(blocks: &[Block], members: &[usize]) -> f64 {
    members.iter().map(|i| blocks[*i].tokens as f64).sum()
}

/// The blocks by `key`, each group's members in `blocks`' order, groups in
/// the order they first appear.
fn grouped(blocks: &[Block], key: impl Fn(&Block) -> String) -> Vec<(String, Vec<usize>)> {
    let all: Vec<usize> = (0..blocks.len()).collect();
    grouped_in(blocks, &all, key)
}

fn grouped_in(
    blocks: &[Block],
    members: &[usize],
    key: impl Fn(&Block) -> String,
) -> Vec<(String, Vec<usize>)> {
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for i in members {
        let name = key(&blocks[*i]);
        match groups.iter_mut().find(|(held, _)| *held == name) {
            Some((_, group)) => group.push(*i),
            None => groups.push((name, vec![*i])),
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::context::{States, breakdown, result_of, states};

    fn wrapped(sample: &str) -> Vec<u8> {
        let sample: serde_json::Value = serde_json::from_str(sample).unwrap();
        result_of(&serde_json::to_vec(&sample["response"]).unwrap()).unwrap()
    }

    fn area(rect: &Rect) -> f64 {
        f64::from(rect.w) * f64::from(rect.h)
    }

    /// Magic Context's tagged breakdown with one super summary: it is a box
    /// of its own kind that knows the messages it stands for, and it stands
    /// with the summaries when the map keeps the chat's shape.
    #[test]
    fn a_super_summary_is_its_own_kind_among_the_summaries() {
        let breakdown = breakdown(&wrapped(include_str!(
            "../../../fixtures/mc-app-read-samples-v26/token-breakdown-stretches.json"
        )))
        .unwrap();
        let blocks = head(&breakdown);
        let supers: Vec<_> = blocks
            .iter()
            .filter(|block| block.kind == Kind::SuperSummary)
            .collect();
        assert_eq!(supers.len(), 1);
        assert_eq!(
            (supers[0].tokens, &supers[0].source),
            (20, &Some(Source::Stretch { first: 1, last: 14 }))
        );
        assert!(
            blocks.iter().any(|block| block.kind == Kind::Summary),
            "the summaries after it are still summaries"
        );
        assert!(
            !blocks
                .iter()
                .any(|block| matches!(block.kind, Kind::Head(_))),
            "no box takes Magic Context's own word for a kind"
        );
        // One group for both, so the oldest history stays together.
        let rect = Rect {
            x: 0.,
            y: 0.,
            w: 400.,
            h: 300.,
        };
        let laid = layout(&blocks, Grouping::ByMessage, rect);
        let summaries: Vec<&Rect> = blocks
            .iter()
            .zip(&laid)
            .filter(|(block, _)| matches!(block.kind, Kind::Summary | Kind::SuperSummary))
            .map(|(_, rect)| rect)
            .collect();
        let others: Vec<&Rect> = blocks
            .iter()
            .zip(&laid)
            .filter(|(block, _)| !matches!(block.kind, Kind::Summary | Kind::SuperSummary))
            .map(|(_, rect)| rect)
            .collect();
        let bounds = |rects: &[&Rect]| {
            let left = rects.iter().map(|r| r.x).fold(f32::MAX, f32::min);
            let top = rects.iter().map(|r| r.y).fold(f32::MAX, f32::min);
            let right = rects.iter().map(|r| r.x + r.w).fold(f32::MIN, f32::max);
            let bottom = rects.iter().map(|r| r.y + r.h).fold(f32::MIN, f32::max);
            (left, top, right, bottom)
        };
        let (left, top, right, bottom) = bounds(&summaries);
        for other in others.iter().filter(|rect| rect.w > 0. && rect.h > 0.) {
            let inside = other.x + other.w / 2. > left
                && other.x + other.w / 2. < right
                && other.y + other.h / 2. > top
                && other.y + other.h / 2. < bottom;
            assert!(!inside, "a box of another kind stands among the summaries");
        }
    }

    #[test]
    fn squarify_gives_each_size_its_share_and_tiles_the_rectangle() {
        let sizes = [500., 120., 90., 60., 30., 0., 200.];
        let rect = Rect {
            x: 10.,
            y: 20.,
            w: 300.,
            h: 180.,
        };
        let laid = squarify(&sizes, rect);
        let total: f64 = sizes.iter().sum();
        for (size, rect_i) in sizes.iter().zip(&laid) {
            let want = size / total * area(&rect);
            assert!((area(rect_i) - want).abs() < 0.5, "{size} got {rect_i:?}");
            if *size > 0. {
                assert!(rect_i.x >= 10. - 0.01 && rect_i.y >= 20. - 0.01);
                assert!(rect_i.x + rect_i.w <= 310.01 && rect_i.y + rect_i.h <= 200.01);
            }
        }
        // No two overlap.
        for (a, first) in laid.iter().enumerate() {
            for second in &laid[a + 1..] {
                let w = (first.x + first.w).min(second.x + second.w) - first.x.max(second.x);
                let h = (first.y + first.h).min(second.y + second.h) - first.y.max(second.y);
                assert!(w <= 0.01 || h <= 0.01, "{first:?} overlaps {second:?}");
            }
        }
        // The largest starts at the top left.
        assert_eq!((laid[0].x, laid[0].y), (10., 20.));
    }

    #[test]
    fn the_blocks_come_from_the_breakdown_and_each_live_message() {
        let breakdown = breakdown(&wrapped(fixture!(
            "mc-app-read-samples-v18/token-breakdown.json"
        )))
        .unwrap();
        let States::Ready { messages, .. } =
            states(&wrapped(fixture!("mc-app-read-samples-v18/states.json"))).unwrap()
        else {
            panic!("ready states");
        };
        let message = |id: &str, role: Role| Message {
            message_id: id.into(),
            ordinal: None,
            role,
            reply_method: Default::default(),
            parts: Vec::new(),
            created_at_ms: Some(1),
            client_message_id: None,
            marks: Default::default(),
            rich_ui: None,
            error: None,
            model_fallback: None,
            runner_entry: None,
            host_frames: Vec::new(),
            orders: Vec::new(),
        };
        // Magic Context gives an origin only to user text, so a message with
        // one is held as the user's and the rest as the agent's.
        let held: Vec<Message> = messages
            .iter()
            .map(|state| {
                let user = state
                    .items
                    .iter()
                    .flatten()
                    .any(|item| item.origin.is_some());
                let role = if user { Role::User } else { Role::Assistant };
                message(&state.message_id, role)
            })
            .collect();
        let read = Read {
            breakdown: &breakdown,
            messages: held
                .iter()
                .zip(&messages)
                .map(|(message, state)| Live {
                    message,
                    state,
                    stored: &[],
                })
                .collect(),
            complete: true,
        };
        let blocks = blocks(&read);
        let kinds: Vec<(&Kind, u64)> = blocks.iter().map(|b| (&b.kind, b.tokens)).collect();
        // The head's items with a size (the runner's notes among them), the
        // one summary, and of the
        // messages only the raw ones: m2's stamped text, read call and two
        // reasoning parts, then m4's brief from another agent and m5's
        // relayed post, both counted with the notices. m1 is summarized and
        // m3 dropped, so neither is in the context.
        assert_eq!(
            kinds,
            [
                (&Kind::SystemPrompt, 120),
                (&Kind::RunnerNotes, 11),
                (&Kind::ProjectDocs, 12),
                (&Kind::Summary, 9),
                (&Kind::Reply, 3),
                (&Kind::Tool("read".into()), 700),
                (&Kind::Reasoning, 333),
                (&Kind::Reasoning, 668),
                (&Kind::Notice, 5),
                (&Kind::Notice, 2),
            ]
        );
        let stamped = blocks.iter().find(|b| b.kind == Kind::Reply).unwrap();
        assert!(stamped.stamped, "the stamped text isn't marked");
        assert_eq!(
            blocks
                .iter()
                .find(|b| b.kind == Kind::Summary)
                .unwrap()
                .source,
            Some(Source::Compartment("1".into()))
        );
    }

    /// Magic Context counts a message's parts as they are stored, and the chat
    /// leaves out those that show nothing, such as a blank text.
    #[test]
    fn a_part_is_found_by_its_number_in_the_stored_message() {
        let message: Message = serde_json::from_value(serde_json::json!({
            "messageId": "m", "role": "assistant", "parts": [
                {"type": "reasoning", "text": "Let me see."},
                {"type": "tool", "tool": "bash", "callId": "c", "partKey": "k"},
                {"type": "text", "text": "Done."},
            ],
        }))
        .unwrap();
        let blank_first = [Some(1), Some(2), Some(3)];
        let find = |stored: &[_], at: PartRef| place(&message, stored, &at);
        assert_eq!(find(&blank_first, PartRef::Index(0)), None, "the blank one");
        assert_eq!(find(&blank_first, PartRef::Index(1)), Some(0));
        assert_eq!(find(&blank_first, PartRef::Index(3)), Some(2));
        assert_eq!(find(&blank_first, PartRef::PartKey("k".into())), Some(1));
        // The blank one is a text as well, so this may be it.
        assert_eq!(find(&blank_first, PartRef::TextOrdinal(0)), None);
        let whole = [Some(0), Some(1), Some(2)];
        assert_eq!(find(&whole, PartRef::TextOrdinal(0)), Some(2));
        assert_eq!(find(&whole, PartRef::Index(3)), None);
        // Nothing is known of a message that isn't stored yet.
        let running = [None; 3];
        assert_eq!(find(&running, PartRef::Index(0)), None);
        assert_eq!(find(&running, PartRef::TextOrdinal(0)), None);
    }

    /// Both recorded chats: one reply with three calls at once. Each call is found
    /// in its own message, whatever its runner calls it, and takes what the model
    /// wrote and its result together. The messages with the results have no boxes.
    #[test]
    fn a_call_and_its_result_are_one_box_on_its_own_message() {
        for (sample, ids) in [
            (
                fixture!("mc-context-states-calls-v1/states-calls-model-runner.json"),
                ["call_a", "call_b", "call_c"],
            ),
            (
                fixture!("mc-context-states-calls-v1/states-calls-claude-code.json"),
                ["toolu_01A", "toolu_01B", "toolu_01C"],
            ),
        ] {
            let States::Ready { messages, .. } = states(&wrapped(sample)).unwrap() else {
                panic!("ready states");
            };
            let mut parts = vec![serde_json::json!({"type": "text", "text": "Three at once."})];
            for (at, id) in ids.iter().enumerate() {
                let tool = if at == 2 { "grep" } else { "read" };
                parts.push(
                    serde_json::json!({"type": "tool", "tool": tool, "callId": id,
                    "partKey": (at + 1).to_string()}),
                );
            }
            let message: Message = serde_json::from_value(serde_json::json!({
                "messageId": "calls", "role": "assistant", "parts": parts,
            }))
            .unwrap();
            let breakdown = breakdown(&wrapped(fixture!(
                "mc-app-read-samples-v18/token-breakdown.json"
            )))
            .unwrap();
            let read = |states: &[MessageState]| {
                let read = Read {
                    breakdown: &breakdown,
                    messages: states
                        .iter()
                        .map(|state| Live {
                            message: &message,
                            state,
                            stored: &[Some(0), Some(1), Some(2), Some(3)],
                        })
                        .collect(),
                    complete: true,
                };
                let own = blocks(&read).into_iter();
                own.filter(|block| matches!(block.kind, Kind::Tool(_)))
                    .map(|block| {
                        let Some(Source::Message { id, part }) = block.source else {
                            panic!("a call is in a message");
                        };
                        assert_eq!(id, "calls");
                        (part, block.tokens, block.call, block.stamped)
                    })
                    .collect::<Vec<_>>()
            };
            let of = |call, result| Some(CallSize { call, result });
            assert_eq!(
                read(&messages),
                [
                    (Some(1), 1_510, of(10, 1_500), false),
                    (Some(2), 911, of(11, 900), true),
                    (Some(3), 208, of(8, 200), false),
                ]
            );
            // An older Magic Context says only what the results take.
            let mut older = messages.clone();
            let items = |states: &mut Vec<MessageState>| states[0].items.take().unwrap();
            let kept: Vec<Item> = items(&mut older)
                .into_iter()
                .map(|item| Item {
                    call_tokens: None,
                    ..item
                })
                .collect();
            older[0].items = Some(kept);
            let results = read(&older);
            assert_eq!(results[0], (Some(1), 1_500, None, false));
            // Once a call is removed, nothing of it is left.
            let mut removed = messages.clone();
            let kept: Vec<Item> = items(&mut removed)
                .into_iter()
                .map(|item| Item {
                    call_tokens: item.call_tokens.map(|_| 0),
                    tokens: Some(0),
                    ..item
                })
                .collect();
            removed[0].items = Some(kept);
            assert!(read(&removed).is_empty());
        }
    }

    #[test]
    fn user_text_origin_overrides_the_stored_part_kind() {
        let mut item: Item = serde_json::from_value(serde_json::json!({
            "part_ref": { "part_index": 0 }, "kind": "text",
            "origin": { "kind": "notice", "sender": "prefrontal" },
            "tokens": 23, "source": "runner", "state": "live"
        }))
        .unwrap();
        let mut message = Message {
            message_id: "notice".into(),
            ordinal: None,
            role: Role::User,
            reply_method: Default::default(),
            parts: vec![Part::Text("A notice stored as ordinary user text".into())],
            created_at_ms: None,
            client_message_id: None,
            marks: Default::default(),
            rich_ui: None,
            error: None,
            model_fallback: None,
            runner_entry: None,
            host_frames: Vec::new(),
            orders: Vec::new(),
        };
        assert_eq!(
            kind_of(&message, &item, message.parts.first()),
            Kind::Notice
        );
        assert_eq!(kind_of(&message, &item, None), Kind::Notice);

        item.origin = Some(Origin::Person);
        message.parts[0] = Part::Injected {
            text: "A person's words stored as injected text".into(),
            host_code: None,
        };
        assert_eq!(
            kind_of(&message, &item, message.parts.first()),
            Kind::YourText
        );
        assert_eq!(kind_of(&message, &item, None), Kind::YourText);

        item.origin = None;
        assert_eq!(
            kind_of(&message, &item, message.parts.first()),
            Kind::Notice,
            "without origin, injected text keeps its legacy classification"
        );
        message.parts[0] = Part::Text("An older person's message".into());
        assert_eq!(
            kind_of(&message, &item, message.parts.first()),
            Kind::YourText
        );
        item.origin = Some(Origin::Other("future_origin".into()));
        assert_eq!(
            kind_of(&message, &item, message.parts.first()),
            Kind::YourText
        );
        item.origin = Some(Origin::Agent {
            agent_id: "agent_brief".into(),
            name: Some("Bruno".into()),
        });
        assert_eq!(
            kind_of(&message, &item, message.parts.first()),
            Kind::Notice,
            "another Fonso's words aren't the person's"
        );

        message.role = Role::Assistant;
        item.origin = Some(Origin::Notice {
            sender: "prefrontal".into(),
        });
        assert_eq!(
            kind_of(&message, &item, message.parts.first()),
            Kind::Reply,
            "only user text uses origin"
        );
        item.kind = "reasoning".into();
        assert_eq!(
            kind_of(&message, &item, message.parts.first()),
            Kind::Reasoning
        );
    }

    #[test]
    fn live_messages_not_read_stand_as_one_box_of_what_the_breakdown_counts() {
        let mut breakdown = breakdown(&wrapped(fixture!(
            "mc-app-read-samples-v18/token-breakdown.json"
        )))
        .unwrap();
        // The sample's dropped notice costs zero. Give a live notice a size
        // too, so omitting either user-text category loses tokens here.
        breakdown
            .parts
            .iter_mut()
            .find(|part| part.part == "notices")
            .unwrap()
            .tokens = Some(41);
        let read = Read {
            breakdown: &breakdown,
            messages: Vec::new(),
            complete: false,
        };
        let earlier = blocks(&read)
            .into_iter()
            .find(|b| b.kind == Kind::Earlier)
            .expect("an Earlier box");
        // history_raw 3, tool_calls_results 712, reasoning 1001,
        // last_user_message 0, user_messages 3 and notices 41.
        assert_eq!(earlier.tokens, 1760);
        let complete = Read {
            complete: true,
            ..read
        };
        assert!(
            !blocks(&complete).iter().any(|b| b.kind == Kind::Earlier),
            "a read that reached the first message has an Earlier box"
        );
    }

    #[test]
    fn by_message_keeps_each_message_s_parts_together() {
        let part = |id: &str, kind: Kind, tokens: u64| Block {
            kind,
            tokens,
            estimate: false,
            stamped: false,
            call: None,
            source: Some(Source::Message {
                id: id.into(),
                part: None,
            }),
            at_ms: None,
        };
        let blocks = [
            Block {
                kind: Kind::SystemPrompt,
                tokens: 400,
                estimate: false,
                stamped: false,
                call: None,
                source: None,
                at_ms: None,
            },
            part("a", Kind::Reply, 100),
            part("b", Kind::Tool("bash".into()), 300),
            part("a", Kind::Tool("read".into()), 200),
        ];
        let area = Rect {
            x: 0.,
            y: 0.,
            w: 400.,
            h: 250.,
        };
        let laid = layout(&blocks, Grouping::ByMessage, area);
        // Message a's two parts share one block: the smallest rectangle
        // around them holds nothing of b's.
        let around = |a: &Rect, b: &Rect| Rect {
            x: a.x.min(b.x),
            y: a.y.min(b.y),
            w: (a.x + a.w).max(b.x + b.w) - a.x.min(b.x),
            h: (a.y + a.h).max(b.y + b.h) - a.y.min(b.y),
        };
        let a = around(&laid[1], &laid[3]);
        let b = laid[2];
        let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
        let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
        assert!(
            w <= 0.01 || h <= 0.01,
            "message a's block {a:?} takes in b {b:?}"
        );
        for rect in &laid {
            assert!(rect.w > 0. && rect.h > 0.);
        }
    }

    #[test]
    fn the_legend_sums_each_kind_largest_first() {
        let block = |kind: Kind, tokens: u64| Block {
            kind,
            tokens,
            estimate: false,
            stamped: false,
            call: None,
            source: None,
            at_ms: None,
        };
        let stamped = |kind: Kind, tokens: u64| Block {
            stamped: true,
            ..block(kind, tokens)
        };
        let rows = legend(&[
            block(Kind::Tool("bash".into()), 10),
            block(Kind::Reply, 30),
            stamped(Kind::Tool("bash".into()), 25),
        ]);
        let row = |kind: Kind, tokens: u64, stamped: u64| LegendRow {
            kind,
            tokens,
            stamped,
        };
        assert_eq!(
            rows,
            [
                row(Kind::Tool("bash".into()), 35, 25),
                row(Kind::Reply, 30, 0)
            ],
            "each kind counts what it holds and, apart, what is marked to drop"
        );
    }

    #[test]
    fn the_conversation_is_the_messages_without_the_fixed_start() {
        let block = |kind: Kind, source: Option<Source>| Block {
            kind,
            tokens: 1,
            estimate: false,
            stamped: false,
            call: None,
            source,
            at_ms: None,
        };
        let message = || {
            Some(Source::Message {
                id: "m".into(),
                part: None,
            })
        };
        for (kind, source) in [
            (Kind::Reply, message()),
            (Kind::File, message()),
            (Kind::Tool("read".into()), message()),
            (Kind::Earlier, None),
        ] {
            assert!(block(kind.clone(), source).in_conversation(), "{kind:?}");
        }
        for (kind, source) in [
            (Kind::SystemPrompt, None),
            (Kind::ToolDefinitions, None),
            (Kind::Memories, None),
            (Kind::Profile, None),
            (Kind::ProjectDocs, None),
            (Kind::Head("files".into()), None),
            (Kind::Summary, Some(Source::Compartment("c1".into()))),
            (Kind::NotBrokenDown, None),
        ] {
            assert!(!block(kind.clone(), source).in_conversation(), "{kind:?}");
        }
    }
}
