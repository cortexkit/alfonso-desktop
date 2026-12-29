//! The built-in sample's chats, for the window that shows the design sample:
//! invented chats, one file for each state of the chat pane (`fixtures/rune-chat`,
//! whose README says what each shows).
//!
//! This reads what the chat column draws, and the headings a sample has over its
//! parts.

use serde_json::Value;

use super::items::{
    About, Action, Arrival, Arrivals, AskCard, AskReplyCard, Body, Call, ChangedFile, Changes,
    Entry, Item, Line, LineTone, Mark, Note, Notice, Opens, Party, Preview, Reasoning, Said,
    SaidBy, Sending, SendingKind, Sent, Sign, Sum, ThreadPlace, Tone, Trailing, User,
};
use super::levels::{Kind, Level};
use super::signs::picture;
use crate::icons;

/// One of the built-in sample's chats: the level its state shows it at, whether its
/// Alfonso works, and what it holds.
pub struct Sample {
    pub level: Option<Level>,
    pub live: bool,
    /// How long the Alfonso has worked, in words, while it works.
    pub elapsed: String,
    pub items: Vec<Item>,
    /// The sample's words for the call it shows running, which a live sample's line
    /// names as a real chat's line names the call its reader says runs. None when no
    /// call in it runs: the line then says the Alfonso thinks.
    pub doing: Option<String>,
}

/// The built-in sample's chats, by the name of their state.
const FILES: &[(&str, &str)] = &[
    ("whole", include_str!("../../fixtures/rune-chat/whole.json")),
    (
        "arrivals",
        include_str!("../../fixtures/rune-chat/arrivals.json"),
    ),
    ("asks", include_str!("../../fixtures/rune-chat/asks.json")),
    (
        "endings",
        include_str!("../../fixtures/rune-chat/endings.json"),
    ),
    ("marks", include_str!("../../fixtures/rune-chat/marks.json")),
    (
        "quotes",
        include_str!("../../fixtures/rune-chat/quotes.json"),
    ),
];

/// The built-in sample's chat for state `name`, or why its file can't be read.
pub fn named(name: &str) -> Result<Sample, String> {
    let (_, json) = FILES
        .iter()
        .find(|(state, _)| *state == name)
        .ok_or_else(|| format!("the design has no chat state named {name}"))?;
    let mut sample = read(json).map_err(|reason| format!("chat state {name}: {reason}"))?;
    if name == "asks" {
        // Keep the sample file unchanged; its last message now points to the ask whose
        // thread it was written in.
        let earlier = sample.items.iter().find_map(|item| match item {
            Item::Ask(card) if card.id == "a5" => {
                Some((card.question.clone(), card.opens.clone()?))
            }
            _ => None,
        });
        if let Some(item @ Item::Said(_)) = sample.items.last_mut()
            && let Item::Said(said) = item
        {
            *item = Item::AskReply(AskReplyCard {
                id: said.id.clone(),
                ask: earlier.as_ref().map(|(_, opens)| opens.ask.clone()),
                place: ThreadPlace {
                    text: Some(said.markdown.clone()),
                    ..ThreadPlace::default()
                },
                earlier,
            });
        }
    }
    Ok(sample)
}

/// The chat for state `name` as its file has it, with the curly apostrophes the
/// app's own words have.
pub(crate) fn curly(name: &str) -> Result<Sample, String> {
    let file = FILES.iter().find(|(state, _)| *state == name);
    let (_, json) = file.ok_or_else(|| format!("the design has no chat state named {name}"))?;
    read(&json.replace('\'', "\u{2019}"))
}

/// A thread long enough that opening at its entry is visible in a picture.
pub(crate) fn thread_example(ask: &mut alfonso_core::model::Ask, now: i64) -> ThreadPlace {
    use alfonso_core::model::ThreadEntry;
    const WRITTEN: &str =
        "Use the north gate. I checked the access list and added the new directions below.";
    ask.q = "Can we send the InternationalNeighbourhoodRestorationProgramme the updated access directions for the north gate, the delivery yard, and the overflow entrance before tomorrow morning?".into();
    ask.thread = (0..28)
        .map(|i| ThreadEntry {
            who: if i % 2 == 0 { "user" } else { "agent" }.into(),
            text: match i {
                19 => WRITTEN.into(),
                _ if i % 2 == 0 => format!(
                    "Can you double-check the access directions for group {}?",
                    i / 2 + 1
                ),
                _ => format!(
                    "I confirmed the arrival details for group {} with the site team.",
                    i / 2 + 1
                ),
            },
            at_ms: now - (28 - i) * 60_000,
            attachments: Vec::new(),
            delivered_ms: None,
        })
        .collect();
    ThreadPlace {
        text: Some(WRITTEN.into()),
        position: None,
        at_ms: ask.thread[19].at_ms,
    }
}

fn read(json: &str) -> Result<Sample, String> {
    let file: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let data = &file["data"];
    let items = data["items"]
        .as_array()
        .ok_or("no items")?
        .iter()
        .enumerate()
        .filter_map(|(at, item)| item_of(item, at).transpose())
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Sample {
        level: data["level"].as_u64().and_then(|n| {
            Level::ALL
                .get(usize::try_from(n).ok()?.checked_sub(1)?)
                .copied()
        }),
        live: data["live"].as_bool().unwrap_or(false),
        elapsed: text(&data["elapsed"]),
        doing: running_call(&items),
        items,
    })
}

/// The sample's words for the newest call it marks running (`trailing` of kind
/// `running`), or none when it marks none so.
fn running_call(items: &[Item]) -> Option<String> {
    items
        .iter()
        .rev()
        .filter_map(|item| match item {
            Item::Work { entries, .. } => Some(entries),
            _ => None,
        })
        .flat_map(|entries| entries.iter().rev())
        .find_map(|entry| match entry {
            Entry::Call(call) if matches!(call.trailing, Some(Trailing::Running { .. })) => {
                Some(call.doing.as_ref().map(|doing| doing.words.clone()))
            }
            _ => None,
        })
        .flatten()
}

/// A string member, or nothing for one that is absent.
fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

fn optional(value: &Value) -> Option<String> {
    value.as_str().map(str::to_string)
}

/// A count, which a sample writes as a number or as its figures in a string
/// ("9,412").
fn count(value: &Value) -> u64 {
    match value {
        Value::Number(n) => n.as_u64().unwrap_or(0),
        Value::String(s) => s.replace(',', "").parse().unwrap_or(0),
        _ => 0,
    }
}

fn tone(value: &Value) -> Tone {
    match value.as_str() {
        Some("danger") => Tone::Danger,
        Some("warning") => Tone::Warning,
        Some("success") => Tone::Success,
        Some("plain") => Tone::Plain,
        _ => Tone::Muted,
    }
}

fn note(value: &Value) -> Option<Note> {
    value
        .is_object()
        .then(|| Note::new(text(&value["text"]), tone(&value["tone"])))
}

fn sign(name: &Value) -> Result<Option<Sign>, String> {
    match name.as_str() {
        None => Ok(None),
        Some(name) => icons::named(name)
            .and_then(|icon| {
                let mut signs = Sign::ALL.iter().copied();
                signs.find(|sign| std::ptr::eq(picture(*sign), icon))
            })
            .map(Some)
            .ok_or_else(|| format!("no row carries an icon named {name}")),
    }
}

fn id(value: &Value) -> Result<String, String> {
    value["id"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("an item with no id: {value}"))
}

/// One item of a chat, or nothing for a kind the chat column doesn't draw.
/// `at` is its place in the file, which names an item the file gives no id.
fn item_of(v: &Value, at: usize) -> Result<Option<Item>, String> {
    let kind = v["kind"].as_str().unwrap_or_default();
    Ok(Some(match kind {
        "user" => Item::User(User {
            id: id(v)?,
            text: text(&v["text"]),
            quote: optional(&v["quote"]),
            changed_by: Vec::new(),
            about: about(v),
            photos: usize::try_from(count(&v["photos"])).unwrap_or(0),
            files: Vec::new(),
            sending: v["sending"].is_object().then(|| Sending {
                kind: match v["sending"]["kind"].as_str() {
                    Some("unconfirmed") => SendingKind::Unconfirmed,
                    Some("failed") => SendingKind::Failed,
                    _ => SendingKind::Floating,
                },
                text: text(&v["sending"]["text"]),
                reason: None,
                actions: strings(&v["sending"]["actions"])
                    .into_iter()
                    .map(|label| Action { label, does: None })
                    .collect(),
                press: None,
                tip: None,
            }),
            time: text(&v["time"]),
        }),
        "said" => Item::Said(Said {
            id: id(v)?,
            markdown: markdown(&text(&v["html"])),
            rich: None,
            quote: optional(&v["quote"]),
            about: about(v),
            time: text(&v["time"]),
        }),
        "reply" => Item::Reply(Said {
            id: id(v)?,
            markdown: text(&v["text"]),
            rich: None,
            quote: optional(&v["quote"]),
            about: None,
            time: text(&v["end"]),
        }),
        "commentary" => Item::Commentary {
            id: id(v)?,
            text: text(&v["text"]),
        },
        "work" => Item::Work {
            id: id(v)?,
            entries: v["entries"]
                .as_array()
                .ok_or("a block of work with no entries")?
                .iter()
                .map(entry)
                .collect::<Result<_, _>>()?,
        },
        "arrivals" => Item::Arrivals(Arrivals {
            id: id(v)?,
            // Only this sample stores a formatted caption rather
            // than a delivery kind and a separate clock.
            delivery: match v["caption"]["text"].as_str() {
                Some(line) => {
                    use super::items::Delivery;
                    let (kind, rest) = line.split_once(" at ").ok_or("missing sample clock")?;
                    let (time, _) = rest.split_once(" · ").ok_or("missing sample count")?;
                    Some(match kind {
                        "Woken" => Delivery::Woken(time.into()),
                        "Arrived" => match time.strip_suffix(" with a result") {
                            Some(clock) => Delivery::WithResult(clock.into()),
                            None => Delivery::Arrived(time.into()),
                        },
                        _ => return Err("unknown sample delivery".into()),
                    })
                }
                _ => None,
            },
            rows: v["rows"]
                .as_array()
                .ok_or("arrivals with no rows")?
                .iter()
                .map(arrival)
                .collect::<Result<_, _>>()?,
        }),
        "message" => Item::Message(arrival(v)?),
        "ask" => Item::Ask(AskCard {
            wake_words: None,
            recipient: None,
            id: id(v)?,
            // The sample's cards name asks the sample doesn't hold, so each
            // opens read only, as an answered ask whose row isn't listed.
            opens: Some(Opens {
                ask: id(v)?,
                outcome: "answered".into(),
                answer: v["answers"][0]["answer"].as_str().map(str::to_string),
                closed_at: 0,
            }),
            question: text(&v["question"]),
            stub: v["stub"].as_bool().unwrap_or(false),
            count: optional(&v["count"]),
            answers: v["answers"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|one| (optional(&one["question"]), text(&one["answer"])))
                .collect(),
            open: v["open"].as_bool(),
            stands: text(&v["stands"]),
        }),
        "changes" => Item::Changes(Changes {
            id: id(v)?,
            media: None,
            repo: text(&v["repo"]),
            change: text(&v["change"]),
            added: count(&v["added"]),
            removed: count(&v["removed"]),
            files: v["files"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|file| ChangedFile {
                    letter: optional(&file["letter"]).unwrap_or_else(|| "M".into()),
                    path: text(&file["path"]),
                    added: count(&file["added"]),
                    removed: count(&file["removed"]),
                })
                .collect(),
            more: optional(&v["more"]),
        }),
        "media" => Item::Media {
            id: id(v)?,
            items: v["items"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|one| Sent {
                    media: alfonso_core::wire::transcript::SayMedia {
                        kind: text(&one["kind"]),
                        name: optional(&one["name"]),
                        title: optional(&one["name"]),
                        ..Default::default()
                    },
                    note: optional(&one["note"]),
                    message: None,
                    stored_chat: None,
                })
                .collect(),
        },
        "line" => Item::Line(Line {
            cancelled: v["cancelled"].as_bool().unwrap_or(false),
            id: id(v)?,
            tone: match v["tone"].as_str() {
                Some("failed") => LineTone::Failed,
                Some("waiting") => LineTone::Waiting,
                Some("stopped") => LineTone::Stopped,
                Some("model") => LineTone::Model,
                _ => LineTone::Quiet,
            },
            icon: sign(&v["icon"])?,
            text: text(&v["text"]),
            countdown: false,
            more: optional(&v["more"]),
            actions: strings(&v["actions"]),
            said: v["said"].is_object().then(|| SaidBy {
                from: text(&v["said"]["from"]),
                text: text(&v["said"]["text"]),
                open: v["said"]["open"].as_bool().unwrap_or(false),
            }),
            models: None,
        }),
        "caption" => Item::Caption {
            id: format!("caption-{at}"),
            text: text(&v["text"]),
        },
        // Forms the sample data holds that no chat draws as items. A line that says the
        // Alfonso works is drawn from whether it works, not from an item.
        "boxed" | "thought" | "working" => return Ok(None),
        other => return Err(format!("no chat item of kind {other:?}")),
    }))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|one| one.as_str().map(str::to_string))
        .collect()
}

fn about(v: &Value) -> Option<About> {
    optional(&v["label"]).map(|label| About {
        label,
        asked: v["asked"].as_bool().unwrap_or(false),
    })
}

fn party(v: &Value) -> Option<Party> {
    if let Some(name) = v["name"].as_str() {
        return Some(Party::Alfonso {
            name: name.to_string(),
            id: None,
        });
    }
    let mark = match v["mark"].as_str()? {
        "rooms" => Mark::Rooms,
        "worker" => Mark::Worker,
        "worker-asks" => Mark::WorkerAsks,
        "sidekick" => Mark::Sidekick,
        "approval" => Mark::Approval,
        "flow" => Mark::Flow,
        "ask" => Mark::Ask,
        "command" => Mark::Command,
        _ => Mark::Notice,
    };
    Some(Party::Mark(mark, optional(&v["label"])))
}

fn arrival(v: &Value) -> Result<Arrival, String> {
    Ok(Arrival {
        id: id(v)?,
        reading: Default::default(),
        from: party(&v["from"]).unwrap_or(Party::Mark(Mark::Notice, None)),
        to: party(&v["to"]),
        subject: optional(&v["subject"]),
        lead: optional(&v["lead"]),
        text: text(&v["text"]),
        time: text(&v["time"]),
        urgent: v["urgent"].as_bool().unwrap_or(false),
        ended: note(&v["ended"]),
        status: note(&v["status"]),
    })
}

fn entry(v: &Value) -> Result<Entry, String> {
    Ok(match v["kind"].as_str() {
        Some("reasoning") => Entry::Reasoning(Reasoning {
            id: id(v)?,
            text: text(&v["text"]),
            dropped: v["dropped"].is_object().then(|| {
                let tokens = count(&v["dropped"]["tokens"]);
                if tokens > 0 {
                    alfonso_core::wire::context::DroppedReasoning::Tokens(tokens)
                } else {
                    alfonso_core::wire::context::DroppedReasoning::Unknown
                }
            }),
        }),
        Some("notice") => Entry::Notice(Notice {
            id: id(v)?,
            from: text(&v["from"]),
            text: text(&v["text"]),
            whole: text(&v["text"]).into(),
            time: String::new(),
            woke: None,
        }),
        Some("call") => Entry::Call(call(v)?),
        other => return Err(format!("no entry of kind {other:?}")),
    })
}

fn call(v: &Value) -> Result<Call, String> {
    use super::tools::Did;
    let trailing = &v["trailing"];
    let preview = &v["preview"];
    let sum = &v["sum"];
    Ok(Call {
        id: id(v)?,
        group: match v["group"].as_str() {
            Some("shell") => Kind::Shell,
            Some("edits") => Kind::Edits,
            Some("reads") => Kind::Reads,
            Some("workers") => Kind::Workers,
            Some("housekeeping") => Kind::Housekeeping,
            _ => Kind::Other,
        },
        icon: sign(&v["icon"])?.unwrap_or(Sign::Wrench),
        title: text(&v["title"]),
        subtitle: text(&v["subtitle"]),
        mono: v["mono"].as_bool().unwrap_or(false),
        cut_middle: v["truncate"].as_str() == Some("middle"),
        failed: v["failed"].as_bool().unwrap_or(false),
        stamped: v["stamped"].as_bool().unwrap_or(false),
        dropped: v["dropped"].as_bool().unwrap_or(false),
        not_sent: v["not_sent"].as_bool().unwrap_or(false),
        trailing: match trailing["kind"].as_str() {
            Some("changes") => Some(Trailing::Changes {
                added: count(&trailing["added"]),
                removed: count(&trailing["removed"]),
            }),
            Some("running") => Some(Trailing::Running {
                elapsed: optional(&trailing["elapsed"]),
            }),
            Some("background") => Some(Trailing::Background {
                elapsed: optional(&trailing["elapsed"]),
            }),
            Some("text") => note(trailing).map(Trailing::Text),
            _ => None,
        },
        body: v["body"].is_object().then(|| Body {
            text: text(&v["body"]["text"]),
            serif: v["body"]["serif"].as_bool().unwrap_or(false),
            chips: strings(&v["body"]["chips"]),
            note: optional(&v["body"]["note"]),
        }),
        preview: if let Some(waiting) = preview["waiting"].as_str() {
            Some(Preview::Waiting(waiting.to_string()))
        } else {
            preview["lines"].as_array().map(|lines| {
                Preview::Lines(
                    lines
                        .iter()
                        .map(|line| {
                            (
                                text(&line["text"]),
                                line["error"].as_bool().unwrap_or(false),
                            )
                        })
                        .collect(),
                )
            })
        },
        took: text(&v["took"]),
        // A sample gives a result's cost as a number, as its figures in words, or as both.
        tokens: {
            let tokens = match &v["tok"] {
                Value::Null => count(&v["tokens"]),
                number => count(number),
            };
            (tokens > 0).then_some(alfonso_core::wire::context::TokenCount {
                tokens,
                estimated: false,
            })
        },
        at: v["at"].as_i64().unwrap_or(0),
        end: v["end"].as_i64().unwrap_or(0),
        sum: sum["key"].as_str().map(|key| Sum {
            key: key.to_string(),
            did: match key {
                "bash" => Did::RunCommands,
                "edit" => Did::EditFiles,
                "read" => Did::ReadFiles,
                "search" => Did::Search,
                "stamp" => Did::OutputsStamp,
                "board" => Did::BoardUpdate,
                "worker-answer" => Did::WorkOther,
                other => Did::Unknown(other.to_owned()),
            },
            once: sum["once"].as_bool().unwrap_or(false),
            thing: optional(&sum["thing"]),
        }),
        doing: optional(&v["doing"]).map(|words| super::items::Doing {
            key: None,
            words,
            only_names: false,
        }),
        resumed: None,
        pinned: None,
    })
}

/// The sample writes a message's words as markup already made from its Markdown,
/// with these few tags. This puts them back as Markdown, which is what the chat
/// column draws.
fn markdown(html: &str) -> String {
    html.replace("<p>", "")
        .replace("</p>", "\n\n")
        .replace("<ul>", "")
        .replace("</ul>", "\n")
        .replace("<li>", "- ")
        .replace("</li>", "\n")
        .replace("<strong>", "**")
        .replace("</strong>", "**")
        .replace("<code>", "`")
        .replace("</code>", "`")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every state's file reads whole: a kind or an icon the reader doesn't know is an
    // error, so a sample file that adds an unknown one fails here.
    #[test]
    fn every_sample_chat_reads() {
        for (name, _) in FILES {
            let sample = named(name).unwrap_or_else(|reason| panic!("{reason}"));
            assert!(!sample.items.is_empty(), "{name} holds no items");
        }
    }

    #[test]
    fn the_whole_chat_is_the_one_the_levels_are_drawn_from() {
        let whole = named("whole").unwrap();
        assert_eq!(whole.level, Some(Level::Everything));
        assert!(whole.live);
        assert_eq!(whole.elapsed, "2 m 14 s");
        assert_eq!(whole.items.len(), 20);
        let Item::Work { entries, .. } = &whole.items[1] else {
            panic!("the second item is the first block of work")
        };
        let Entry::Call(read) = &entries[1] else {
            panic!("its second entry is a call")
        };
        assert_eq!(read.title, "orders_view.rs");
        assert_eq!(read.group, Kind::Reads);
        assert_eq!(read.tokens.unwrap().tokens, 8_760);
        assert_eq!(read.took, "12 ms");
        assert!(read.cut_middle);
        assert_eq!(
            read.sum.as_ref().and_then(|sum| sum.thing.as_deref()),
            Some("src/orders_view.rs")
        );
        let Item::Said(list) = &whole.items[8] else {
            panic!("the ninth item is what the Fonso said")
        };
        assert!(list.markdown.contains("- **Day by day:** two days"));
        assert!(list.markdown.contains("`n` on the page opens"));
    }

    /// A live sample's line names the call its sample marks running, as a real chat's
    /// names the call its reader says runs. Without one the Alfonso thinks.
    #[test]
    fn a_live_samples_line_names_the_call_its_sample_marks_running() {
        use crate::chat::pane::Chat;
        let whole = named("whole").unwrap();
        // The call marked running stands before the person's queued message,
        // which doesn't end the turn.
        assert_eq!(
            whole.doing.as_deref(),
            Some("Run the order check on three tills")
        );
        let chat = Chat::from_sample(whole, Level::Conversation);
        assert!(chat.shows_doing("Run the order check on three tills"));
        let mut quiet = named("whole").unwrap();
        for item in &mut quiet.items {
            if let Item::Work { entries, .. } = item {
                for entry in entries {
                    if let Entry::Call(call) = entry
                        && matches!(call.trailing, Some(Trailing::Running { .. }))
                    {
                        call.trailing = None;
                    }
                }
            }
        }
        quiet.doing = running_call(&quiet.items);
        assert_eq!(quiet.doing, None);
        let chat = Chat::from_sample(quiet, Level::Conversation);
        assert!(chat.shows_doing("Thinking"));
    }
}
