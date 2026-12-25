//! The words the results of a confirmed project removal show: one status
//! line for each checked group, and the heading above them all.
//!
//! Every count in these words is one a computer reported for itself, or the
//! count the person reviewed. Nothing is added up across computers, nothing
//! is guessed, and a deletion is only ever said to have happened where a
//! computer reported it. Waiting, a missing receipt or changed records never
//! read as success.

use super::{Counted, Entry, Mark, Name, Outcomes, Part, State};
use crate::wire::projects::removal::{
    review::GroupId, selection::progress::RecordTotals, status::Scope,
};

/// Shown under the heading while any computer is still working on the
/// removal and its reads go on.
pub const CLOSE_TIP: &str = "Deletion will continue even if you close this dialog.";

/// The words above the list of groups.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub heading: Heading,
    /// [`CLOSE_TIP`] while work is still going on, whatever the heading.
    pub tip: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heading {
    /// Some deletion records were never sent to the other computers and
    /// never will be: a warning band with its title and its explanation.
    NotSent { title: &'static str, text: String },
    /// A plain heading over the list.
    Plain(String),
    /// No group was checked, so the removal touched the registration alone
    /// and the registration-only words apply.
    NothingChosen,
}

/// The heading and tip for the results of the project named `project`.
/// The first rule that applies decides the heading.
pub fn summary(outcomes: &Outcomes, project: &str) -> Summary {
    let entries: Vec<&Entry> = outcomes.sections.iter().flat_map(|s| &s.entries).collect();
    if entries.is_empty() {
        return Summary {
            heading: Heading::NothingChosen,
            tip: None,
        };
    }
    let working = entries
        .iter()
        .flat_map(|e| &e.parts)
        .any(|p| !p.unconfirmed && unsettled(&p.state));
    let tip = working.then_some(CLOSE_TIP);
    let any = |test: fn(Mark) -> bool| entries.iter().any(|e| test(e.mark));
    // A group's mark counts only its issuer's records not sent, so each
    // group adds them once however many computers were to receive them.
    let not_sent = entries.iter().fold(0u64, |sum, e| match e.mark {
        Mark::NotSent(n) => sum.saturating_add(n),
        _ => sum,
    });
    let heading = if not_sent > 0 {
        let lead = match not_sent {
            1 => "One deletion".to_owned(),
            2 => "Two deletions".to_owned(),
            n => format!("{n} deletions"),
        };
        Heading::NotSent {
            title: "Check your other computers",
            text: format!(
                "{lead} couldn’t be sent and won’t be retried. If you still see {project} on \
                 another computer, remove it there too."
            ),
        }
    } else if any(|m| m == Mark::NotConfirmed) {
        Heading::Plain("Not all deletions were confirmed".into())
    } else if any(|m| matches!(m, Mark::Waiting | Mark::InProgress)) {
        Heading::Plain("Deleting selected records".into())
    } else {
        let kept_everything = outcomes
            .sections
            .iter()
            .filter(|s| !s.shared && s.entries.iter().all(kept_all))
            .count();
        Heading::Plain(match kept_everything {
            0 if any(|m| matches!(m, Mark::Kept | Mark::KeptSome(_))) => {
                "Some records were kept".into()
            }
            // Nothing deleted for at least one group, so no heading may say
            // that the selected records were removed; the registration was.
            0 if any(|m| m == Mark::NoDeletions) => "Project removed".into(),
            0 => "Selected records removed".into(),
            1 => "One computer kept its local records".into(),
            2 => "Two computers kept their local records".into(),
            n => format!("{n} computers kept their local records"),
        })
    };
    Summary { heading, tip }
}

/// A settled group that kept every record: nothing was deleted anywhere.
fn kept_all(entry: &Entry) -> bool {
    matches!(entry.mark, Mark::Kept | Mark::KeptSome(_))
        && entry.parts.iter().all(|p| deleted(&p.state) == 0)
}

fn deleted(state: &State) -> u64 {
    match state {
        State::Counted {
            counts: Counted::Items { deleted, .. },
            ..
        } => *deleted,
        State::Counted {
            counts: Counted::Records(totals),
            ..
        } => totals.deleted,
        _ => 0,
    }
}

/// The part may still change: nothing final has been reported for it.
fn unsettled(state: &State) -> bool {
    match state {
        State::NotRead | State::NoReceipt | State::Pending => true,
        State::Counted { settled, .. } => !settled,
        State::Expired | State::NotReviewed | State::Mismatch | State::NothingToReceive => false,
    }
}

/// The status line of one checked group: each computer's part in order,
/// the issuer first and then any receivers.
pub fn status(entry: &Entry) -> String {
    let facts_anywhere = entry.parts.iter().any(|p| !facts(entry, p).is_empty());
    let mut sentences: Vec<String> = Vec::new();
    // Whether some sentence already says which group the line is about.
    let mut named = false;
    for part in &entry.parts {
        match &part.state {
            // Nothing was sent to this receiver, so it has nothing to say.
            State::NothingToReceive => {}
            State::Counted { settled, .. } => {
                let facts = facts(entry, part);
                let reported = !facts.is_empty();
                named |= facts.iter().any(|f| f.named);
                sentences.extend(facts.into_iter().map(|f| f.text));
                if part.unconfirmed && reported {
                    // Some of the reviewed items are already reported, so
                    // only the rest is in doubt, never the reviewed count.
                    sentences.push(format!(
                        "{} hasn’t confirmed the final result.",
                        who(part, true)
                    ));
                } else if part.unconfirmed {
                    sentences.push(unconfirmed(entry, part));
                    named = true;
                } else if !settled && part.this_computer {
                    // Counts this computer already reported say what it has
                    // done; only with none yet does it say what it deletes.
                    if !reported {
                        sentences.push(still_deleting(entry));
                        named = true;
                    }
                } else if !settled {
                    sentences.push(format!("Waiting for {}.", who(part, false)));
                }
            }
            State::NotRead | State::NoReceipt | State::Pending if part.unconfirmed => {
                sentences.push(unconfirmed(entry, part));
                named = true;
            }
            // The computer serving the results is the one deleting, so it
            // isn't waited for: the line says what it is deleting.
            State::Pending if part.this_computer => {
                sentences.push(still_deleting(entry));
                named = true;
            }
            // Beside facts already reported, an outstanding computer is
            // only waited for.
            State::NotRead | State::NoReceipt | State::Pending if facts_anywhere => {
                sentences.push(format!("Waiting for {}.", who(part, false)));
            }
            State::NotRead => sentences.push(format!("Checking with {}…", who(part, false))),
            State::NoReceipt => {
                sentences.push(format!(
                    "{} hasn’t received the request to delete {} yet.",
                    who(part, true),
                    reviewed(entry)
                ));
                named = true;
            }
            State::Pending => sentences.push(format!("Waiting for {}.", who(part, false))),
            State::Expired => sentences.push(format!(
                "The review expired before {} received the request.",
                who(part, false)
            )),
            State::NotReviewed | State::Mismatch => {
                sentences.push(unconfirmed(entry, part));
                named = true;
            }
        }
    }
    if sentences.is_empty() {
        sentences.push("No deletions confirmed.".into());
    }
    let line = sentences.join(" ");
    if entry.labelled && !named {
        format!("{}: {line}", entry.name.label)
    } else {
        line
    }
}

/// How a sentence names a computer: "this computer" for the one serving the
/// results, otherwise its label from the review's list.
fn who(part: &Part, start: bool) -> String {
    match (part.this_computer, start) {
        (true, true) => "This computer".into(),
        (true, false) => "this computer".into(),
        (false, _) => part.label.clone(),
    }
}

fn unconfirmed(entry: &Entry, part: &Part) -> String {
    format!(
        "{} hasn’t confirmed whether it deleted {}.",
        who(part, true),
        reviewed(entry)
    )
}

/// What this computer is still deleting. A pending reply carries no counts,
/// so the sentence names the reviewed count and group, nothing more.
fn still_deleting(entry: &Entry) -> String {
    format!("Still deleting {}.", reviewed(entry))
}

/// The reviewed count and group, or just the group when the review holds
/// no single count in the group's unit.
fn reviewed(entry: &Entry) -> String {
    match entry.reviewed {
        Some(n) => count(&entry.name, n),
        None => format!("the {}", entry.name.many),
    }
}

/// A count in the group's unit. A group made of several kinds of rows
/// counts records; where its name isn't already a kind of record, the
/// records are named after the group.
fn count(name: &Name, n: u64) -> String {
    let one = n == 1;
    if name.records && !name.one.ends_with("record") {
        let records = if one { "record" } else { "records" };
        format!("{n} {} {records}", name.one)
    } else {
        format!("{n} {}", if one { name.one } else { name.many })
    }
}

struct Fact {
    text: String,
    /// The sentence names the group.
    named: bool,
}

/// The nonzero facts one computer reported, in the order deleted, already
/// gone, changed since the review, kept. For a shared group the first of
/// them says where: "here" for this computer, "on {label}" for any other.
fn facts(entry: &Entry, part: &Part) -> Vec<Fact> {
    let State::Counted { counts, .. } = &part.state else {
        return Vec::new();
    };
    let mut facts = Vec::new();
    let mut say = |text: String, named: bool| facts.push(Fact { text, named });
    match counts {
        Counted::Items {
            deleted,
            kept_changed,
            ..
        } => {
            if *deleted > 0 {
                say(format!("{} deleted", count(&entry.name, *deleted)), true);
            }
            let memories = matches!(
                entry.group,
                GroupId::MemoriesShared | GroupId::MemoriesLocal
            );
            match *kept_changed {
                0 => {}
                1 if memories => say("One edited memory was kept".into(), true),
                n => say(format!("{n} changed since the review"), false),
            }
        }
        Counted::Records(RecordTotals {
            none_removed,
            deleted,
            already_gone,
            changed,
            kept,
        }) => {
            if *deleted > 0 {
                say(format!("{} deleted", count(&entry.name, *deleted)), true);
            }
            if *already_gone > 0 {
                say(format!("{already_gone} already gone"), false);
            }
            if *none_removed {
                // Chat Views removes a chat's records only with the chat.
                say(
                    "The chats were kept, so their records stayed too".into(),
                    false,
                );
            } else {
                if *changed > 0 {
                    say(format!("{changed} changed since the review"), false);
                }
                if *kept > 0 {
                    say(format!("{kept} kept"), false);
                }
            }
        }
    }
    let place = match (entry.scope, part.this_computer) {
        (Scope::Local, _) => String::new(),
        (Scope::Shared, true) => " here".into(),
        (Scope::Shared, false) => format!(" on {}", part.label),
    };
    for (at, fact) in facts.iter_mut().enumerate() {
        if at == 0 {
            fact.text.push_str(&place);
        }
        fact.text.push('.');
    }
    facts
}
