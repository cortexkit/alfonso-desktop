//! A chat as the rows its list draws, top to bottom.
//!
//! The list builds only the rows near what is in sight and finds each by
//! its key, so the rows are kept as data of their own, made again only when
//! the chat or its settings change. Each row carries the room above it:
//! the list places rows by their own heights, and room given any other way
//! would not be counted.

pub mod call_facts;
pub mod call_row;
mod excerpt;
pub mod fold;
pub mod items;
pub mod live;
pub mod steps;
pub mod tools;

use std::collections::HashMap;

use crate::transcript::CallFacts;

use self::fold::{How, Now, Part, Shown, Summary, shown_with};
use self::items::{Entry, Item, Sending};
use self::live::Origins;
use crate::chat_levels::View;

/// The room above a row, by what the row follows. How many points each is,
/// the app that draws the rows decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    /// Between any two things that stand in the chat: a message, a block of
    /// work, a card, a stretch's line.
    Apart,
    /// Between a stretch's line and the stretch open under it.
    UnderLine,
    /// Above the system's instructions and a module's prompt, which only a
    /// run's transcript shows as entries of their own: those entries stand
    /// close, so a run's turns read as one exchange each.
    AbovePrompt,
    /// Between such an entry and what follows it, the model's answer.
    UnderPrompt,
    /// Under the chat's last row.
    End {
        /// The line that says the Alfonso works, where it isn't there now:
        /// its room stays, with the room above it.
        kept: Option<Now>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Names the row for as long as the chat holds it.
    pub key: String,
    pub above: Room,
    pub what: What,
    /// The summary line above this set of calls and other work, if drawn.
    pub stretch: Option<String>,
    /// Whether to draw a sent message's status below its bubble.
    pub show_standing: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Item(Item),
    /// Calls, thinking and what came with a result, on one ground.
    Block(Vec<Entry>),
    /// A stretch's line: what it did, and whether it is open under it.
    Stretch {
        summary: Summary,
        open: bool,
        /// Keys of the items and work entries represented by a closed line.
        folded: Vec<String>,
    },
    Now(Now),
    /// The room under the chat's last row.
    End,
}

impl Row {
    fn item(&self) -> Option<&Item> {
        match &self.what {
            What::Item(item) => Some(item),
            _ => None,
        }
    }

    pub fn represents(&self, message: &str, origins: &Origins) -> bool {
        self.has_origin(origins, |id| id == message)
    }

    pub fn has_origin(&self, origins: &Origins, matches: impl Fn(&str) -> bool) -> bool {
        let came_from = |key: &str| origins.get(key).is_some_and(|id| matches(id));
        match &self.what {
            What::Item(item) => came_from(item.id()),
            What::Block(entries) => entries.iter().any(|entry| came_from(entry.id())),
            What::Stretch { folded, .. } => folded.iter().any(|key| came_from(key)),
            What::Now(_) | What::End => false,
        }
    }
}

/// `items` as rows under `view`. `chosen` holds the stretches the person
/// opened or shut, true for open, and `live` is whether the Alfonso works.
#[cfg(any(test, feature = "test-support"))]
pub fn rows(items: &[Item], view: &View, chosen: &HashMap<String, bool>, live: bool) -> Vec<Row> {
    rows_with(items, view, chosen, live, &crate::transcript::NoFacts)
}

/// [`rows`], with each call whose view serves a `summary` that `facts`
/// hold sorted and worded by the shared chat library
/// ([`tools::summarised`]).
pub fn rows_with(
    items: &[Item],
    view: &View,
    chosen: &HashMap<String, bool>,
    live: bool,
    facts: &dyn CallFacts,
) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut push = |key: String, above: Room, what: What, stretch: Option<String>| {
        rows.push(Row {
            key,
            above,
            what,
            stretch,
            show_standing: true,
        })
    };
    let mut any = false;
    for one in shown_with(items, view, chosen, live, facts) {
        any = true;
        match one {
            Shown::Item(item) => push(
                item.id().to_string(),
                Room::Apart,
                What::Item(item.clone()),
                None,
            ),
            Shown::Block(block) => push(
                block.id,
                Room::Apart,
                What::Block(owned(&block.entries)),
                None,
            ),
            Shown::Stretch(stretch) => {
                let mut above = Room::Apart;
                if stretch.how != How::Full {
                    push(
                        stretch.id.clone(),
                        Room::Apart,
                        What::Stretch {
                            summary: stretch.summary,
                            open: stretch.how == How::Open,
                            folded: if stretch.how == How::Line {
                                folded_keys(&stretch.parts)
                            } else {
                                Vec::new()
                            },
                        },
                        None,
                    );
                    above = Room::UnderLine;
                }
                if stretch.how == How::Line {
                    continue;
                }
                let parent = (stretch.how == How::Open).then_some(stretch.id);
                for part in stretch.parts {
                    match part {
                        Part::Block(block) => push(
                            block.id,
                            above,
                            What::Block(owned(&block.entries)),
                            parent.clone(),
                        ),
                        Part::Item(item) => push(
                            item.id().to_string(),
                            above,
                            What::Item(item.clone()),
                            parent.clone(),
                        ),
                    }
                    above = Room::Apart;
                }
            }
            Shown::Now(now) => push("now".to_string(), Room::Apart, What::Now(now), None),
        }
    }
    let end = under_the_last_row(live, any, view);
    push("end".to_string(), end, What::End, None);
    group_standing(&mut rows);
    close_up_prompts(&mut rows);
    rows
}

/// The room under the last row. The line that says the Alfonso works stands
/// only while it works. Its room stays when it goes, as part of the room
/// under the last row: a chat follows its end, so a line that left its room
/// too would move every message down the moment a reply finished, and up
/// again when the next began. `any` is whether the chat shows anything.
fn under_the_last_row(live: bool, any: bool, view: &View) -> Room {
    Room::End {
        kept: (!live && any).then(|| fold::now(view)),
    }
}

/// The room above a row that would stand [`Room::Apart`], by the item it
/// shows and the one the row before it shows, if either shows one. Brings
/// the entries of a run's system instructions and module prompts, and the
/// row after each, closer than the chat's usual room apart. A chat with no
/// such entry keeps its rhythm.
fn beside_a_prompt(this: Option<&Item>, before: Option<&Item>) -> Room {
    let prompt = |item: Option<&Item>| matches!(item, Some(Item::Prompt(_)));
    if prompt(this) {
        Room::AbovePrompt
    } else if prompt(before) {
        Room::UnderPrompt
    } else {
        Room::Apart
    }
}

/// Whether two messages right after each other wait alike, so that only the
/// second draws the line that says so. One that offers the person a choice
/// keeps its own line.
fn wait_alike(this: Option<&Item>, next: Option<&Item>) -> bool {
    fn shareable(item: Option<&Item>) -> Option<&Sending> {
        match item {
            Some(Item::User(user)) => user.sending.as_ref().filter(|s| s.actions.is_empty()),
            _ => None,
        }
    }
    shareable(this)
        .zip(shareable(next))
        .is_some_and(|(a, b)| a.text == b.text && a.kind == b.kind)
}

fn close_up_prompts(rows: &mut [Row]) {
    for at in 0..rows.len() {
        if rows[at].above == Room::Apart {
            let before = at.checked_sub(1).and_then(|before| rows[before].item());
            rows[at].above = beside_a_prompt(rows[at].item(), before);
        }
    }
}

fn group_standing(rows: &mut [Row]) {
    for at in 1..rows.len() {
        if wait_alike(rows[at - 1].item(), rows[at].item()) {
            // Keep the state on both messages. Only the second draws the
            // shared line, unless the same state continues after it too.
            rows[at - 1].show_standing = false;
        }
    }
}

fn folded_keys(parts: &[Part<'_>]) -> Vec<String> {
    let mut keys = Vec::new();
    for part in parts {
        match part {
            Part::Block(block) => keys.extend(block.entries.iter().map(|entry| entry.id().into())),
            Part::Item(item) => keys.push(item.id().into()),
        }
    }
    keys
}

fn owned(entries: &[&Entry]) -> Vec<Entry> {
    entries.iter().map(|entry| (*entry).clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::items::{Action, Does, SendingKind, User};
    use super::*;
    use crate::chat_levels::Level;

    fn sent(id: &str, text: &str, kind: SendingKind, does: Option<Does>) -> Item {
        Item::User(User {
            id: id.into(),
            text: id.into(),
            quote: None,
            about: None,
            photos: 0,
            files: Vec::new(),
            sending: Some(Sending {
                kind,
                text: text.into(),
                reason: None,
                actions: does
                    .into_iter()
                    .map(|does| Action {
                        label: does.key().into(),
                        does: Some(does),
                    })
                    .collect(),
                press: None,
                tip: None,
            }),
            time: String::new(),
        })
    }

    fn standing_shown(items: &[Item]) -> Vec<bool> {
        rows(items, &Level::Conversation.view(), &HashMap::new(), false)
            .into_iter()
            .filter_map(|row| match row.what {
                What::Item(Item::User(user)) if user.sending.is_some() => Some(row.show_standing),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn consecutive_waiting_messages_show_one_standing_line() {
        use SendingKind::Floating;
        for text in [
            "Adding to this turn",
            "Queued: sends when Mira finishes this turn",
            "Sending…",
        ] {
            let mut items = [
                sent("first", text, Floating, None),
                sent("second", text, Floating, None),
            ];
            assert_eq!(
                standing_shown(&items),
                [false, true],
                "{text}: only the last row shows the line"
            );
            let Item::User(first) = &mut items[0] else {
                unreachable!()
            };
            first.sending.as_mut().unwrap().text = "Sent · 12:34".into();
            assert_eq!(
                standing_shown(&items),
                [true, true],
                "different states each show a line"
            );
            let Item::User(first) = &mut items[0] else {
                unreachable!()
            };
            first.sending = None;
            assert_eq!(
                standing_shown(&items),
                [true],
                "only the second still waits"
            );
        }
    }

    #[test]
    fn a_control_a_different_tone_or_another_row_ends_the_run() {
        let text = "Queued: sends when Mira finishes this turn";
        let waiting = |id| sent(id, text, SendingKind::Floating, None);
        let shows = |between| {
            standing_shown(&[waiting("first"), between, waiting("last"), waiting("later")])
        };
        for action in [
            Does::SendNow,
            Does::TryAgain,
            Does::Edit,
            Does::Delete,
            Does::Discard,
        ] {
            assert_eq!(
                shows(sent("middle", text, SendingKind::Floating, Some(action))),
                [true, true, false, true]
            );
        }
        assert_eq!(
            shows(sent("middle", text, SendingKind::Unconfirmed, None)),
            [true, true, false, true]
        );
        assert_eq!(
            shows(Item::Caption {
                id: "break".into(),
                text: "Next steps".into()
            }),
            [true, false, true]
        );
    }
}
