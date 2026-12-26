//! A chat's items under its settings: what shows, and each stretch of work
//! gathered into one.
//!
//! A stretch is everything an Alfonso does between two things that stand in
//! the chat: its calls, its thinking, and whatever else the settings fold in
//! with them (its words to nobody, the messages it sends other Alfonsos,
//! what arrives meanwhile). The settings say, for each kind of thing,
//! whether it shows at all, whether it belongs to the stretch or stands in
//! the chat by itself, and whether it is kept short. A thing that doesn't
//! show ends nothing, so the stretches on either side of it are one.
//!
//! A stretch can be one line that says what was done, by kind and in the
//! order each kind first happened: "Read 3 files, Wrote to 2 channels, Sent
//! 2 PMs". A kind that names things counts each thing once, so reading one
//! file three times is one file. The line names four kinds at most and says
//! how many more there are, so it stays one line.
//!
//! The rules of the four levels (`fixtures/rune-chat/README.md` shows
//! every form). Nothing here draws.

use std::collections::HashMap;
use std::sync::Arc;

use crate::transcript::CallFacts;

use super::items::{Entry, Item, Pinned};
use super::steps::{Counted, Tally};
#[cfg(test)]
use super::tools;
use crate::chat_levels::{Kind, Stretches, View};

/// How many kinds a stretch's line names before it says "and N more".
pub(super) const NAMED: usize = 4;

/// A stretch this long, in milliseconds, holds several turns, and its line
/// says from when to when rather than for how long.
pub(super) const LONG: i64 = 10 * 60_000;

/// One thing folded into a stretch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Atom<'a> {
    Entry(&'a Entry),
    /// Commentary, a message sent, or arrivals.
    Item(&'a Item),
}

impl Atom<'_> {
    fn id(&self) -> &str {
        match self {
            Atom::Entry(entry) => entry.id(),
            Atom::Item(item) => item.id(),
        }
    }
}

/// Calls, thinking and what came with a result, drawn together as one block.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Block<'a> {
    pub id: String,
    pub entries: Vec<&'a Entry>,
}

/// One part of a stretch in full: a block of work, or something else folded
/// into the stretch, which stands between blocks.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Part<'a> {
    Block(Block<'a>),
    Item(&'a Item),
}

/// How a stretch stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum How {
    /// Shut to its line; a press opens it.
    Line,
    /// Open under its line; a press shuts it.
    Open,
    /// In full, with no line.
    Full,
}

/// What a stretch did, for its line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// "Read 3 files", "Ran 2 commands", then "and N more" past four.
    pub phrases: Vec<String>,
    /// How many of its calls failed.
    pub failed: usize,
    /// When its first call began and its last ended, in epoch milliseconds,
    /// for a stretch long enough to say from when to when.
    pub long: Option<(i64, i64)>,
    /// How long it took from its first call to its last, in words.
    pub took: String,
    /// What its results cost in the Alfonso's context, in tokens.
    pub tokens: Option<crate::context::TokenCount>,
    /// Its calls that name a view, so that while its line is in sight their
    /// views and records are read to word it.
    pub calls: Vec<Arc<Pinned>>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Stretch<'a> {
    /// `run:` and the id of the first thing in the stretch. The stretches
    /// the person opened or shut are named by this.
    pub id: String,
    pub how: How,
    /// The chat's newest stretch.
    pub newest: bool,
    pub summary: Summary,
    pub parts: Vec<Part<'a>>,
}

/// What the Alfonso is doing now, at the chat's end, while it works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now {
    /// The chat shows the stretch itself above, so the line only says that
    /// the Alfonso works.
    Working,
    /// The chat shows none of its work: one line says what the call the
    /// chat's reader says runs now does, or that the Alfonso thinks. The
    /// words are the chat's, not the rows': they change without the rows
    /// changing.
    Doing,
}

/// One thing the chat column draws, top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Shown<'a> {
    Item(&'a Item),
    /// Calls that stand in the chat by themselves, outside any stretch.
    Block(Block<'a>),
    Stretch(Stretch<'a>),
    Now(Now),
}

/// `items` as the chat column draws them under `view`. `chosen` holds the
/// stretches the person opened or shut by a press on their line, by id,
/// true for open; any other stretch stands as the settings say. `live` is
/// whether the Alfonso works.
#[cfg(test)]
pub(super) fn shown<'a>(
    items: &'a [Item],
    view: &View,
    chosen: &HashMap<String, bool>,
    live: bool,
) -> Vec<Shown<'a>> {
    shown_with(items, view, chosen, live, &crate::transcript::NoFacts)
}

/// [`shown`], with each call whose view serves a `summary` that `facts`
/// hold sorted and worded by the shared chat library
/// ([`tools::summarised`]).
pub(super) fn shown_with<'a>(
    items: &'a [Item],
    view: &View,
    chosen: &HashMap<String, bool>,
    live: bool,
    facts: &dyn CallFacts,
) -> Vec<Shown<'a>> {
    // What stands in the chat, in order: an item, a block of calls standing
    // apart, or the atoms of one stretch.
    enum Stands<'a> {
        Item(&'a Item),
        Apart(Block<'a>),
        Stretch(Vec<Atom<'a>>),
    }
    let mut out: Vec<Stands> = Vec::new();
    // What is folded joins the stretch `out` ends on, or starts one. So a
    // stretch goes on until something else stands in the chat.
    fn fold<'a>(out: &mut Vec<Stands<'a>>, atom: Atom<'a>) {
        if let Some(Stands::Stretch(atoms)) = out.last_mut() {
            atoms.push(atom);
            return;
        }
        out.push(Stands::Stretch(vec![atom]));
    }
    // A call that stands apart joins the block of such calls `out` ends
    // on, or starts one.
    fn stand_in<'a>(out: &mut Vec<Stands<'a>>, entry: &'a Entry) {
        if let Some(Stands::Apart(block)) = out.last_mut() {
            block.entries.push(entry);
            return;
        }
        out.push(Stands::Apart(Block {
            id: format!("a:{}", entry.id()),
            entries: vec![entry],
        }));
    }
    for item in forms(items, view) {
        match item {
            Item::Work { entries, .. } => {
                let mut went = Goes::Nowhere;
                for entry in entries {
                    let kind = Counted::entry(entry, facts).kind;
                    match entry_goes(entry, kind, view, &mut went) {
                        Goes::Apart => stand_in(&mut out, entry),
                        Goes::Folded => fold(&mut out, Atom::Entry(entry)),
                        Goes::Alone | Goes::Nowhere => {}
                    }
                }
            }
            // `forms` gave the form of it that shows instead.
            Item::HandOff { .. } => {}
            _ => match item_goes(Counted::item(item).kind, view) {
                Goes::Alone => out.push(Stands::Item(item)),
                Goes::Folded => fold(&mut out, Atom::Item(item)),
                Goes::Apart | Goes::Nowhere => {}
            },
        }
    }

    let summaries: Vec<Option<Summary>> = out
        .iter()
        .map(|one| match one {
            Stands::Stretch(atoms) => Some(summed_with(atoms, facts)),
            _ => None,
        })
        .collect();
    // The newest stretch that has anything to say for itself.
    let newest = summaries
        .iter()
        .rposition(|sum| sum.as_ref().is_some_and(|sum| !sum.phrases.is_empty()));
    // The stretch the Alfonso is in, when it works: the one the chat ends on.
    let end = out
        .iter()
        .rposition(|one| !matches!(one, Stands::Item(item) if queued(item)));
    let running = end.filter(|end| live && matches!(out[*end], Stands::Stretch(_)));

    let mut drawn = Vec::new();
    for (at, (one, summary)) in out.into_iter().zip(summaries).enumerate() {
        match one {
            Stands::Item(item) => drawn.push(Shown::Item(item)),
            Stands::Apart(block) => drawn.push(Shown::Block(block)),
            Stands::Stretch(atoms) => {
                let summary = summary.unwrap_or_default();
                if summary.phrases.is_empty() {
                    for atom in atoms {
                        if let Atom::Item(note) = atom
                            && shows_without_a_line(note)
                        {
                            drawn.push(Shown::Item(note));
                        }
                    }
                    continue;
                }
                let is_newest = newest == Some(at);
                let id = stretch_key(atoms[0].id());
                let choice = chosen.get(&id).copied();
                let Some(how) = stands(view.stretches, is_newest, running == Some(at), choice)
                else {
                    continue;
                };
                drawn.push(Shown::Stretch(Stretch {
                    id,
                    how,
                    newest: is_newest,
                    summary,
                    parts: parts(&atoms),
                }));
            }
        }
    }
    if live {
        drawn.push(Shown::Now(now(view)));
    }
    drawn
}

/// Where one thing of a chat goes under the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Goes {
    /// It stands in the chat as an item of its own.
    Alone,
    /// It stands in the chat in a block of calls outside any stretch.
    Apart,
    /// It is part of the stretch it happened in.
    Folded,
    /// It doesn't show, and ends nothing.
    #[default]
    Nowhere,
}

/// Where an entry of a block of work goes. `kind` is which of the settings'
/// kinds it is, and `went` where the newest call of the same block went, for
/// what came with its result: a notice goes wherever its call went, and
/// nowhere if its call doesn't show. It is Nowhere before the block's first
/// call, and each call sets it here.
pub(super) fn entry_goes(entry: &Entry, kind: Option<Kind>, view: &View, went: &mut Goes) -> Goes {
    let kind = view.displayed_kind(kind.unwrap_or(Kind::Other));
    let goes = match entry {
        _ if !kind.show => Goes::Nowhere,
        Entry::Notice(_) => *went,
        _ if kind.group => Goes::Folded,
        _ => Goes::Apart,
    };
    if matches!(entry, Entry::Call(_)) {
        *went = goes;
    }
    goes
}

/// Where an item that is no block of work goes. One of no `kind` stands in
/// the chat whatever the settings.
pub(super) fn item_goes(kind: Option<Kind>, view: &View) -> Goes {
    let Some(kind) = kind else {
        return Goes::Alone;
    };
    let kind = view.displayed_kind(kind);
    if !kind.show {
        Goes::Nowhere
    } else if kind.group {
        Goes::Folded
    } else {
        Goes::Alone
    }
}

/// What the key of a stretch's line begins with.
pub(super) const STRETCH: &str = "run:";

/// What names a stretch whose first thing has the id `first`.
pub(super) fn stretch_key(first: &str) -> String {
    format!("{STRETCH}{first}")
}

/// A message the person wrote that waits for the Alfonso to finish is not in
/// the chat yet, so it ends neither a stretch nor a turn.
pub(super) fn queued(item: &Item) -> bool {
    matches!(item, Item::User(user) if user.sending.is_some())
}

/// Commentary contributes no phrase to a stretch's line. When nothing else
/// in the stretch does either, each visible note keeps its place with no
/// line above it, and the rest of the stretch isn't shown.
pub(super) fn shows_without_a_line(item: &Item) -> bool {
    matches!(item, Item::Commentary { .. })
}

/// How a stretch that has a line's words stands, or None where the settings
/// show no stretch. `running` is whether the Alfonso works in it now, and
/// `chosen` what the person last did to it, true for open.
pub(super) fn stands(
    stretches: Stretches,
    newest: bool,
    running: bool,
    chosen: Option<bool>,
) -> Option<How> {
    let open = match stretches {
        Stretches::Hidden => return None,
        // One shown in full has no line to press.
        Stretches::Open => return Some(How::Full),
        Stretches::Collapsed => running,
        Stretches::Older => newest,
    };
    // A stretch with a line stands as the person last left it.
    Some(if chosen.unwrap_or(open) {
        How::Open
    } else {
        How::Line
    })
}

/// `items` with each voice call's hand-off as the form of it `view` shows.
/// The call module's message, as it sent it, is an arrival in full, so it
/// shows where arrivals show in full. Everywhere else the line with the
/// person's words from the call shows, even where arrivals are hidden: the
/// line is the person's own words, not an arrival.
fn forms<'a>(items: &'a [Item], view: &View) -> impl Iterator<Item = &'a Item> {
    let in_full = hand_offs_in_full(view);
    items.iter().flat_map(move |item| match item {
        Item::HandOff { sent, .. } if in_full => sent.iter(),
        Item::HandOff { line, .. } => std::slice::from_ref(line.as_ref()).iter(),
        _ => std::slice::from_ref(item).iter(),
    })
}

/// Whether a hand-off shows as the message its module sent.
pub(super) fn hand_offs_in_full(view: &View) -> bool {
    let arrivals = view.kind(Kind::Arrivals);
    arrivals.show && !arrivals.collapse
}

/// A stretch's atoms as it draws in full: calls, thinking and what came
/// with a result stand together in one block, and anything else folded into
/// the stretch stands between blocks.
fn parts<'a>(atoms: &[Atom<'a>]) -> Vec<Part<'a>> {
    let mut parts: Vec<Part> = Vec::new();
    let mut in_block = false;
    for atom in atoms {
        match atom {
            Atom::Entry(entry) => {
                if !in_block {
                    parts.push(Part::Block(Block {
                        id: format!("s:{}", entry.id()),
                        entries: Vec::new(),
                    }));
                    in_block = true;
                }
                if let Some(Part::Block(block)) = parts.last_mut() {
                    block.entries.push(entry);
                }
            }
            Atom::Item(item) => {
                in_block = false;
                parts.push(Part::Item(item));
            }
        }
    }
    parts
}

/// What the line at the chat's end says while the Alfonso works.
pub(super) fn now(view: &View) -> Now {
    if view.stretches != Stretches::Hidden {
        return Now::Working;
    }
    Now::Doing
}

/// What a stretch did: from each call's own words for it, each message it
/// sent and each thing that arrived in it.
#[cfg(test)]
pub(super) fn summed(atoms: &[Atom]) -> Summary {
    summed_with(atoms, &crate::transcript::NoFacts)
}

/// [`summed`], with each call whose view serves a `summary` that `facts`
/// hold worded by the shared chat library ([`tools::summarised`]).
///
/// [`tools::summarised`]: super::tools::summarised
pub(super) fn summed_with(atoms: &[Atom], facts: &dyn CallFacts) -> Summary {
    let mut tally = Tally::default();
    let mut calls = Vec::new();
    for atom in atoms {
        tally.add(&match atom {
            Atom::Entry(entry) => Counted::entry(entry, facts),
            Atom::Item(item) => Counted::item(item),
        });
        if let Atom::Entry(Entry::Call(call)) = atom {
            calls.extend(call.pinned.clone());
        }
    }
    let did = tally.summary(&Tally::default());
    Summary {
        phrases: did.phrases,
        failed: did.failed,
        long: did.long,
        took: did.took,
        tokens: did.tokens,
        calls,
    }
}

/// How long a call or a command took, or may take, in words: "840 ms",
/// "3.2 s", "45 s", "2 m 05 s", "1 h 20 m". A line of the chat, the page
/// opened from it and the call's window all say it this way.
pub fn lasted(ms: i64) -> String {
    if ms < 1_000 {
        format!("{ms} ms")
    } else if ms < 10_000 {
        format!("{:.1} s", ms as f64 / 1_000.)
    } else if ms < 60_000 {
        format!("{:.0} s", ms as f64 / 1_000.)
    } else if ms < 3_600_000 {
        // Rounded to whole seconds before it is split, so the seconds
        // never read 60.
        let seconds = (ms + 500) / 1_000;
        format!("{} m {:02} s", seconds / 60, seconds % 60)
    } else {
        let minutes = ms.saturating_add(30_000) / 60_000;
        format!("{} h {:02} m", minutes / 60, minutes % 60)
    }
}

/// A count with a comma between its thousands: "12,480".
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_levels::Level;
    use crate::rows::items::{
        Arrival, Arrivals, Call, Notice, Party, Reasoning, Said, Sign, Sum, User,
    };

    fn call(id: &str, group: Kind, sum: Option<Sum>) -> Entry {
        Entry::Call(Call {
            id: id.into(),
            group,
            icon: Sign::Terminal,
            title: id.into(),
            subtitle: String::new(),
            mono: false,
            cut_middle: false,
            failed: false,
            stamped: false,
            dropped: false,
            not_sent: false,
            trailing: None,
            body: None,
            preview: None,
            took: String::new(),
            tokens: None,
            at: 0,
            end: 0,
            sum,
            doing: None,
            resumed: None,
            pinned: None,
        })
    }

    fn read(id: &str, path: &str) -> Entry {
        call(
            id,
            Kind::Reads,
            Some(Sum {
                key: "read".into(),
                verb: "Read".into(),
                noun: Some(("file".into(), "files".into())),
                once: false,
                thing: Some(path.into()),
            }),
        )
    }

    fn ran(id: &str) -> Entry {
        call(
            id,
            Kind::Shell,
            Some(Sum {
                key: "bash".into(),
                verb: "Ran".into(),
                noun: Some(("command".into(), "commands".into())),
                once: false,
                thing: None,
            }),
        )
    }

    fn verb_only(id: &str, group: Kind, key: &str, verb: &str, once: bool) -> Entry {
        call(
            id,
            group,
            Some(Sum {
                key: key.into(),
                verb: verb.into(),
                noun: None,
                once,
                thing: None,
            }),
        )
    }

    fn thinking(id: &str) -> Entry {
        Entry::Reasoning(Reasoning {
            id: id.into(),
            text: "…".into(),
            dropped: None,
        })
    }

    fn notice(id: &str) -> Entry {
        Entry::Notice(Notice {
            whole: "".into(),
            time: String::new(),
            woke: None,
            id: id.into(),
            from: "Magic Context".into(),
            text: "Context 41% full".into(),
        })
    }

    fn work(id: &str, entries: Vec<Entry>) -> Item {
        Item::Work {
            id: id.into(),
            entries,
        }
    }

    fn user(id: &str) -> Item {
        Item::User(User {
            id: id.into(),
            text: "Hello".into(),
            quote: None,
            changed_by: Vec::new(),
            about: None,
            photos: 0,
            files: Vec::new(),
            sending: None,
            time: String::new(),
        })
    }

    fn said(id: &str) -> Item {
        Item::Said(Said {
            id: id.into(),
            markdown: "Done.".into(),
            rich: None,
            quote: None,
            about: None,
            time: String::new(),
        })
    }

    fn pm(id: &str) -> Item {
        Item::Message(arrival(id))
    }

    fn arrival(id: &str) -> Arrival {
        Arrival {
            reading: Default::default(),
            id: id.into(),
            from: Party::Alfonso {
                name: "Clio".into(),
                id: None,
            },
            to: None,
            subject: None,
            lead: None,
            text: "…".into(),
            time: String::new(),
            urgent: false,
            ended: None,
            status: None,
        }
    }

    fn arrived(id: &str, rows: usize) -> Item {
        Item::Arrivals(Arrivals {
            id: id.into(),
            delivery: None,
            rows: (0..rows).map(|n| arrival(&format!("{id}-{n}"))).collect(),
        })
    }

    fn atoms(items: &[Item]) -> Vec<Atom<'_>> {
        items
            .iter()
            .flat_map(|item| match item {
                Item::Work { entries, .. } => entries.iter().map(Atom::Entry).collect::<Vec<_>>(),
                other => vec![Atom::Item(other)],
            })
            .collect()
    }

    #[test]
    fn a_stretchs_line_counts_each_thing_once_in_the_order_kinds_first_happened() {
        let items = [
            work(
                "w",
                vec![
                    read("r1", "a.rs"),
                    ran("b1"),
                    read("r2", "a.rs"),
                    read("r3", "b.rs"),
                    ran("b2"),
                    ran("b3"),
                ],
            ),
            pm("m1"),
            pm("m2"),
            arrived("in", 3),
        ];
        // One file read twice is one file.
        assert_eq!(
            summed(&atoms(&items)).phrases,
            ["Read 2 files", "Ran 3 commands", "Sent 2 PMs", "3 arrived"]
        );
    }

    #[test]
    fn a_kind_with_no_noun_is_said_by_its_verb_with_how_many_times() {
        let items = [work(
            "w",
            vec![
                verb_only(
                    "s1",
                    Kind::Housekeeping,
                    "stamp",
                    "Stamped old outputs",
                    true,
                ),
                verb_only(
                    "s2",
                    Kind::Housekeeping,
                    "stamp",
                    "Stamped old outputs",
                    true,
                ),
                verb_only(
                    "b1",
                    Kind::Housekeeping,
                    "board",
                    "Updated the board",
                    false,
                ),
                verb_only(
                    "b2",
                    Kind::Housekeeping,
                    "board",
                    "Updated the board",
                    false,
                ),
                verb_only("w1", Kind::Other, "web", "Searched the web", false),
                call("x", Kind::Other, None),
            ],
        )];
        assert_eq!(
            summed(&atoms(&items)).phrases,
            [
                "Stamped old outputs",
                "Updated the board 2 times",
                "Searched the web",
                "Made 1 call"
            ]
        );
    }

    #[test]
    fn a_line_names_four_kinds_and_says_how_many_more() {
        let entries = (0..6)
            .map(|n| {
                verb_only(
                    &format!("c{n}"),
                    Kind::Other,
                    &format!("k{n}"),
                    &format!("Did {n}"),
                    false,
                )
            })
            .collect();
        let items = [work("w", entries)];
        assert_eq!(
            summed(&atoms(&items)).phrases,
            ["Did 0", "Did 1", "Did 2", "Did 3", "and 2 more"]
        );
    }

    #[test]
    fn a_stretch_that_only_thought_says_so_and_one_with_nothing_says_nothing() {
        let thought = [work("w", vec![thinking("t")])];
        assert_eq!(summed(&atoms(&thought)).phrases, ["Thought"]);
        let words = [Item::Commentary {
            id: "c".into(),
            text: "Reading both files now.".into(),
        }];
        assert!(summed(&atoms(&words)).phrases.is_empty());
    }

    #[test]
    fn a_stretchs_time_and_cost_come_from_its_calls() {
        let mut first = ran("a");
        let mut second = ran("b");
        let mut gone = ran("c");
        if let (Entry::Call(a), Entry::Call(b), Entry::Call(c)) =
            (&mut first, &mut second, &mut gone)
        {
            use crate::context::TokenCount;
            (a.at, a.end, a.tokens) = (
                1_000,
                4_000,
                Some(TokenCount {
                    tokens: 1_200,
                    estimated: false,
                }),
            );
            (b.at, b.end, b.tokens, b.failed) = (
                5_000,
                66_000,
                Some(TokenCount {
                    tokens: 11_300,
                    estimated: true,
                }),
                true,
            );
            // A dropped result costs nothing now.
            (c.tokens, c.dropped) = (
                Some(TokenCount {
                    tokens: 900,
                    estimated: false,
                }),
                true,
            );
        }
        let items = [work("w", vec![first, second, gone])];
        let sum = summed(&atoms(&items));
        assert_eq!(sum.took, "1 m 05 s");
        assert_eq!(sum.long, None);
        let count = sum.tokens.unwrap();
        assert_eq!(count.tokens, 12_500);
        assert!(count.estimated);
        assert_eq!(sum.failed, 1);
        assert_eq!(thousands(count.tokens), "12,500");
    }

    #[test]
    fn lengths_of_time_read_in_words() {
        assert_eq!(lasted(840), "840 ms");
        assert_eq!(lasted(3_240), "3.2 s");
        assert_eq!(lasted(45_400), "45 s");
        assert_eq!(lasted(125_000), "2 m 05 s");
        // Rounded before it is split: never "1 m 60 s".
        assert_eq!(lasted(119_600), "2 m 00 s");
        assert_eq!(lasted(4_800_000), "1 h 20 m");
    }

    fn ids(shown: &[Shown]) -> Vec<String> {
        shown
            .iter()
            .map(|one| match one {
                Shown::Item(item) => item.id().to_string(),
                Shown::Block(block) => block.id.clone(),
                Shown::Stretch(stretch) => format!("{}:{:?}", stretch.id, stretch.how),
                Shown::Now(now) => format!("now:{now:?}"),
            })
            .collect()
    }

    fn turn() -> Vec<Item> {
        vec![
            user("u1"),
            work("w1", vec![thinking("t1"), read("r1", "a.rs"), notice("n1")]),
            said("s1"),
            user("u2"),
            work("w2", vec![ran("b1")]),
            Item::Commentary {
                id: "c1".into(),
                text: "Now the tests.".into(),
            },
            work(
                "w3",
                vec![
                    ran("b2"),
                    verb_only(
                        "h1",
                        Kind::Housekeeping,
                        "board",
                        "Updated the board",
                        false,
                    ),
                ],
            ),
            said("s2"),
        ]
    }

    #[test]
    fn a_note_before_a_message_without_a_call_has_no_summary_but_is_still_visible() {
        let items = [
            Item::Commentary {
                id: "note".into(),
                text: "Checking the gate.".into(),
            },
            said("answer"),
        ];
        let everything = shown(&items, &Level::Everything.view(), &HashMap::new(), false);
        assert_eq!(ids(&everything), ["note", "answer"]);
        for level in Level::ALL {
            let mut view = level.view();
            let initial = shown(&items, &view, &HashMap::new(), false);
            match level {
                Level::Conversation | Level::Activity => assert_eq!(ids(&initial), ["answer"]),
                Level::Work | Level::Everything => assert_eq!(ids(&initial), ["note", "answer"]),
            }
            view.kind_mut(Kind::Commentary).show = true;
            for group in [true, false] {
                view.kind_mut(Kind::Commentary).group = group;
                let live = shown(&items[..1], &view, &HashMap::new(), true);
                assert!(matches!(
                    live.as_slice(),
                    [Shown::Item(Item::Commentary { .. }), Shown::Now(_)]
                ));
                let settled = shown(&items, &view, &HashMap::new(), false);
                assert_eq!(ids(&settled), ["note", "answer"]);
            }
        }
    }

    #[test]
    fn conversation_shows_messages_alone() {
        let items = turn();
        let shown = shown(&items, &Level::Conversation.view(), &HashMap::new(), false);
        assert_eq!(ids(&shown), ["u1", "s1", "u2", "s2"]);
    }

    #[test]
    fn activity_shows_one_line_for_each_stretch_and_a_press_opens_it() {
        let items = turn();
        let view = Level::Activity.view();
        let shut = shown(&items, &view, &HashMap::new(), false);
        // Commentary doesn't show at this level, so it ends nothing: the
        // calls on either side of it are one stretch.
        assert_eq!(
            ids(&shut),
            ["u1", "run:r1:Line", "s1", "u2", "run:b1:Line", "s2"]
        );
        let Shown::Stretch(second) = &shut[4] else {
            panic!("the fifth thing is a stretch")
        };
        assert_eq!(second.summary.phrases, ["Ran 2 commands"]);
        assert!(second.newest);
        let opened = HashMap::from([("run:r1".to_string(), true)]);
        let open = shown(&items, &view, &opened, false);
        assert_eq!(ids(&open)[1], "run:r1:Open");
    }

    #[test]
    fn work_opens_the_newest_stretch_and_leaves_housekeeping_out() {
        let items = turn();
        let shown = shown(&items, &Level::Work.view(), &HashMap::new(), false);
        assert_eq!(
            ids(&shown),
            ["u1", "run:t1:Line", "s1", "u2", "run:b1:Open", "s2"]
        );
        let Shown::Stretch(newest) = &shown[4] else {
            panic!("the fifth thing is a stretch")
        };
        // Commentary shows here and is folded in, between two blocks.
        let parts: Vec<String> = newest
            .parts
            .iter()
            .map(|part| match part {
                Part::Block(block) => block
                    .entries
                    .iter()
                    .map(|entry| entry.id())
                    .collect::<Vec<_>>()
                    .join("+"),
                Part::Item(item) => item.id().to_string(),
            })
            .collect();
        assert_eq!(parts, ["b1", "c1", "b2"]);
    }

    // A press on an open stretch's line shuts it, the newest one too, and
    // it stays shut. Where every stretch is shown in full there is no line
    // to press, so nothing the person chose earlier changes that.
    #[test]
    fn a_stretch_stands_as_the_person_last_left_it() {
        let items = turn();
        let chosen = HashMap::from([("run:b1".to_string(), false), ("run:t1".to_string(), true)]);
        let work = shown(&items, &Level::Work.view(), &chosen, false);
        assert_eq!(
            ids(&work),
            ["u1", "run:t1:Open", "s1", "u2", "run:b1:Line", "s2"]
        );
        let everything = shown(&items, &Level::Everything.view(), &chosen, false);
        assert!(
            everything
                .iter()
                .all(|one| !matches!(one, Shown::Stretch(stretch) if stretch.how != How::Full))
        );
    }

    #[test]
    fn everything_shows_every_stretch_in_full_with_what_came_with_results() {
        let items = turn();
        let shown = shown(&items, &Level::Everything.view(), &HashMap::new(), false);
        assert_eq!(
            ids(&shown),
            ["u1", "run:t1:Full", "s1", "u2", "run:b1:Full", "s2"]
        );
        let Shown::Stretch(first) = &shown[1] else {
            panic!("the second thing is a stretch")
        };
        let Part::Block(block) = &first.parts[0] else {
            panic!("the stretch starts with a block")
        };
        let entries: Vec<&str> = block.entries.iter().map(|entry| entry.id()).collect();
        assert_eq!(entries, ["t1", "r1", "n1"]);
    }

    #[test]
    fn conversation_shows_enabled_messages_even_with_group_saved_on() {
        let items = [said("before"), pm("out"), arrived("in", 1), said("after")];
        let mut view = Level::Conversation.view();
        let choices = HashMap::new();
        assert_eq!(
            ids(&shown(&items, &view, &choices, false)),
            ["before", "after"]
        );
        view.kind_mut(Kind::Sent).show = true;
        for collapse in [true, false] {
            view.kind_mut(Kind::Sent).collapse = collapse;
            assert_eq!(
                ids(&shown(&items, &view, &choices, false)),
                ["before", "out", "after"]
            );
        }
        view.kind_mut(Kind::Arrivals).show = true;
        assert_eq!(
            ids(&shown(&items, &view, &choices, false)),
            ["before", "out", "in", "after"]
        );
        view.stretches = Stretches::Collapsed;
        assert_eq!(
            ids(&shown(&items, &view, &choices, false)),
            ["before", "run:out:Line", "after"]
        );
    }

    #[test]
    fn hidden_stretches_keep_shown_calls_with_their_own_result_notices() {
        let items = [work(
            "w",
            vec![
                ran("hidden"),
                notice("not-shown"),
                thinking("thought"),
                read("read", "a.rs"),
                notice("attached"),
            ],
        )];
        let mut view = Level::Conversation.view();
        for kind in [Kind::Thinking, Kind::Reads, Kind::Rides] {
            view.kind_mut(kind).show = true;
        }
        let rows = shown(&items, &view, &HashMap::new(), false);
        let [Shown::Block(block)] = rows.as_slice() else {
            panic!("expected one visible block")
        };
        assert_eq!(
            block.entries.iter().map(|e| e.id()).collect::<Vec<_>>(),
            ["thought", "read", "attached"]
        );
    }

    #[test]
    fn what_came_with_a_result_goes_where_its_call_goes() {
        let items = [work(
            "w",
            vec![
                verb_only(
                    "h1",
                    Kind::Housekeeping,
                    "board",
                    "Updated the board",
                    false,
                ),
                notice("n-hidden"),
                read("r1", "a.rs"),
                notice("n-shown"),
            ],
        )];
        // Housekeeping doesn't show at the Work level, so the notice that
        // came with its result doesn't either.
        let mut view = Level::Work.view();
        let folded = shown(&items, &view, &HashMap::new(), false);
        let Shown::Stretch(stretch) = &folded[0] else {
            panic!("one stretch")
        };
        let Part::Block(block) = &stretch.parts[0] else {
            panic!("one block")
        };
        let entries: Vec<&str> = block.entries.iter().map(|entry| entry.id()).collect();
        assert_eq!(entries, ["r1", "n-shown"]);
        // Reads standing in the chat by themselves take their notice along.
        view.kind_mut(Kind::Reads).group = false;
        let apart = shown(&items, &view, &HashMap::new(), false);
        let Shown::Block(block) = &apart[0] else {
            panic!("a block standing apart")
        };
        let entries: Vec<&str> = block.entries.iter().map(|entry| entry.id()).collect();
        assert_eq!(entries, ["r1", "n-shown"]);
    }

    #[test]
    fn a_working_alfonso_has_a_line_at_the_chats_end() {
        let mut items = turn();
        items.pop();
        let mut doing = ran("b9");
        if let Entry::Call(call) = &mut doing {
            call.doing = Some(crate::rows::items::Doing {
                key: Some("b9".into()),
                words: "Running the tests".into(),
                only_names: false,
            });
        }
        items.push(work("w9", vec![doing]));
        // At Conversation the line stands beside the picture, once. Its
        // words are the chat's, from the call its reader says runs now: the
        // rows carry none of them, so the newest call in the rows can't
        // stand in for the running one.
        let quiet = shown(&items, &Level::Conversation.view(), &HashMap::new(), true);
        assert_eq!(quiet.last(), Some(&Shown::Now(Now::Doing)));
        // Only the row of the very call that runs can word it.
        let words =
            |items: &[Item], call| crate::rows::items::doing(items, call).map(str::to_owned);
        assert_eq!(words(&items, "b9").as_deref(), Some("Running the tests"));
        assert_eq!(words(&items, "b10"), None);
        // A row that only names its tool leaves the words to the tool's view.
        let mut named = ran("b9");
        if let Entry::Call(call) = &mut named {
            call.doing = Some(crate::rows::items::Doing {
                key: Some("b9".into()),
                words: "Calling lookup".into(),
                only_names: true,
            });
        }
        assert_eq!(words(&[work("w9", vec![named])], "b9"), None);
        assert_eq!(
            quiet
                .iter()
                .filter(|one| matches!(one, Shown::Now(_)))
                .count(),
            1
        );
        // At Activity the stretch the Alfonso is in is open, and the line
        // only says that it works.
        let active = shown(&items, &Level::Activity.view(), &HashMap::new(), true);
        assert_eq!(
            ids(&active)[4..],
            ["run:b1:Open".to_string(), "now:Working".to_string()]
        );
        // With no call since the last thing said, the same line stands.
        let thinking = [user("u")];
        let line = shown(
            &thinking,
            &Level::Conversation.view(),
            &HashMap::new(),
            true,
        );
        assert_eq!(line.last(), Some(&Shown::Now(Now::Doing)));
        // At rest there is no line at all.
        let rest = shown(&items, &Level::Conversation.view(), &HashMap::new(), false);
        assert!(!rest.iter().any(|one| matches!(one, Shown::Now(_))));
    }
}

#[cfg(test)]
mod words_tests;
