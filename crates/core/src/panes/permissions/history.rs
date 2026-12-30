//! What the History tab of Permissions says of the answers that each
//! computer's Approvals keeps, and the question before they are deleted.

use std::collections::BTreeMap;

use crate::clock::Zone;
use crate::gate::Operation;
use crate::times;
use crate::wire::Op;
use crate::wire::answer_history::held::{At, Histories, List, Standing};
pub use crate::wire::answer_history::{By, Fact, Query};
use crate::wire::answer_history::{Deletion, DeviceKind, Entry, Failure, Place};

/// Whose answers the list shows, as the menu offers them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answers {
    #[default]
    You,
    YourFonsos,
    Everybody,
}

impl Answers {
    pub const ALL: [Self; 3] = [Self::You, Self::YourFonsos, Self::Everybody];

    pub fn label(self) -> &'static str {
        match self {
            Self::You => "You",
            Self::YourFonsos => "Your Fonsos",
            Self::Everybody => "Everybody",
        }
    }

    pub fn by(self) -> Option<By> {
        match self {
            Self::You => Some(By::Person),
            Self::YourFonsos => Some(By::Fonso),
            Self::Everybody => None,
        }
    }
}

pub const EMPTY: &str = "Nothing here yet. When you answer a request, it appears here.";
pub const NO_MATCHES: &str = "No answers here.";
pub const OLDER: &str = "Reading older answers…";
/// Under a list that ends because no more answers are kept in memory.
pub const CUT: &str = "Older answers aren't shown here.";
/// What the row that stays after a deletion is about, as Approvals names it.
const DELETED: &str = "history_deleted";
/// A Fonso whose name nobody knows any more.
const A_FONSO: &str = "A Fonso";

#[derive(Debug, PartialEq, Eq)]
pub enum Content {
    Reading,
    Failed(String),
    Empty,
    NoMatches,
    Rows(Vec<Row>),
}

/// What a list is drawn from.
pub struct Shown<'a> {
    pub query: &'a Query,
    /// The list is one of the person's choosing and not the one the tab
    /// starts with, so an empty one can be left for all answers.
    pub narrowed: bool,
    pub open: Option<&'a Key>,
    /// Every computer's name; this one's is its own, where it is known.
    pub computers: &'a BTreeMap<At, String>,
    /// This app's own fingerprint as a paired device, which another computer
    /// notes for an answer given to it from here.
    pub this_device: Option<&'a str>,
    /// The name the app has for a Fonso, for one a page came without.
    pub fonso: &'a dyn Fn(&str) -> Option<String>,
    pub now: i64,
    pub zone: Zone,
}

#[derive(Debug, PartialEq, Eq)]
pub struct View {
    /// What stands above the list: whose answers are missing, and why.
    pub notices: Vec<String>,
    pub reading_older: bool,
    pub cut: bool,
    pub content: Content,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    /// None for this computer, else the paired one's fingerprint.
    pub computer: At,
    pub entry: String,
    pub at_ms: i64,
}

/// The picture at the start of a row.
#[derive(Debug, PartialEq, Eq)]
pub enum Face {
    /// These Fonsos, and so many more.
    Fonsos {
        ids: Vec<String>,
        more: usize,
    },
    QuickSession,
    /// The plugin or service of this name, by its logo where there is one.
    Service(String),
    /// The history itself, which was deleted.
    Deleted,
    Nobody,
}

/// How many Fonsos stand side by side at the start of a row.
const FACES: usize = 2;

#[derive(Debug, PartialEq, Eq)]
pub struct Row {
    pub key: Key,
    pub day: Option<String>,
    pub summary: String,
    pub time: String,
    pub face: Face,
    /// The names of the Fonsos the answer concerns that didn't ask, which a
    /// screen reader says in place of their pictures.
    pub about: Vec<String>,
    /// Who asked; empty where nobody did.
    pub subject: String,
    pub job: Option<String>,
    /// Empty only where the summary says it.
    pub answer: String,
    pub who: String,
    /// The computer it was answered on, where there are several.
    pub computer: Option<String>,
    pub opened: Option<Opened>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Opened {
    pub prompt: String,
    pub facts: Vec<Fact>,
    pub details: Vec<Fact>,
    pub refused: Vec<Fact>,
    /// What stands over the answer: "Your answer" to a request, or "Your
    /// choice" for what the person set on a page by themselves.
    pub caption: &'static str,
    pub answer: String,
    /// What was selected on a request with lists.
    pub picked: Option<String>,
    pub when: String,
    pub verified: bool,
    /// The Fonso whose permissions a lasting answer leads to. None for an
    /// answer given on another computer: the permission is there, and the
    /// list of what is allowed is this computer's.
    pub permissions: Option<Whose>,
    pub shortened: bool,
}

/// The Fonso whose permissions the list of what is allowed can show alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Whose {
    pub id: String,
    pub name: String,
}

impl Whose {
    /// The words of the button that leads there.
    pub fn button(&self) -> String {
        format!("{}'s permissions", self.name)
    }

    /// What stands over the list while it shows this Fonso's alone.
    pub fn only(&self) -> String {
        format!(
            "Only {}'s permissions",
            self.name.replacen(A_FONSO, "a Fonso", 1)
        )
    }

    /// What stands in the list's place while this Fonso has none. The page's
    /// own words for an empty list would say it of every Fonso.
    pub fn nothing(&self) -> String {
        format!(
            "{} has no standing permissions on this computer.",
            self.name
        )
    }
}

/// The Fonsos a list can be narrowed to: every one whose name came with an
/// answer, by name, and the one picked.
pub fn fonsos(held: &Histories, picked: Option<&str>) -> Vec<(String, String)> {
    let mut names: Vec<(String, String)> = held
        .names()
        .into_iter()
        .map(|(id, name)| (id.to_owned(), name.to_owned()))
        .collect();
    if let Some(picked) = picked
        && !names.iter().any(|(id, _)| id == picked)
    {
        names.push((picked.to_owned(), A_FONSO.into()));
    }
    names.sort_by(|(a_id, a), (b_id, b)| a.cmp(b).then_with(|| a_id.cmp(b_id)));
    names
}

/// The list as the tab shows it. None held yet reads as one being read.
pub fn view(list: Option<&List>, shown: &Shown) -> View {
    let Some(list) = list else {
        return View {
            notices: Vec::new(),
            reading_older: false,
            cut: false,
            content: Content::Reading,
        };
    };
    let rows = rows(list, shown);
    let content = if !rows.is_empty() {
        Content::Rows(rows)
    } else if let Some(content) = nothing(list) {
        content
    } else if shown.narrowed {
        Content::NoMatches
    } else {
        Content::Empty
    };
    // A failure that stands in the list's place isn't said above it too.
    let failed = matches!(content, Content::Failed(_));
    let reading = matches!(content, Content::Reading);
    View {
        notices: notices(list, shown, failed, reading),
        reading_older: list.reading_older(),
        cut: list.cut(),
        content,
    }
}

/// What stands in place of rows while no computer has said that it has none.
fn nothing(list: &List) -> Option<Content> {
    if list.reading_older() || list.computers().next().is_none() {
        return Some(Content::Reading);
    }
    if list.computers().any(|(_, held)| {
        !held.answered()
            && held.failed().is_none()
            && matches!(held.standing(), Standing::Unknown | Standing::Offered(_))
    }) {
        return Some(Content::Reading);
    }
    if list.computers().any(|(_, held)| held.answered()) {
        return None;
    }
    let reason = list.computers().find_map(|(at, held)| match held.failed() {
        Some(Failure::Failed(reason)) if at.is_none() => Some(reason.clone()),
        _ => None,
    });
    Some(Content::Failed(reason.unwrap_or_else(|| {
        "Your answers can't be read right now.".into()
    })))
}

fn name<'a>(shown: &'a Shown, at: &At) -> &'a str {
    shown
        .computers
        .get(at)
        .map_or("Another computer", String::as_str)
}

/// One line for each computer whose answers are missing or still come.
fn notices(list: &List, shown: &Shown, failed: bool, reading: bool) -> Vec<String> {
    list.computers()
        .filter_map(|(at, held)| {
            let name = name(shown, at);
            if held.needs_update() {
                return Some(format!("{name} needs an update to keep a history."));
            }
            if held.failed().is_some() || held.standing() == Standing::Unreachable {
                return (!(failed && at.is_none())).then(|| {
                    let which = if held.holds_any() { "some of " } else { "" };
                    format!(
                        "{name} can't be reached right now, so {which}its answers are missing here."
                    )
                });
            }
            (!held.answered() && !reading).then(|| format!("Reading the answers on {name}…"))
        })
        .collect()
}

fn rows(list: &List, shown: &Shown) -> Vec<Row> {
    let several = shown.computers.len() > 1;
    let today = shown.zone.at(shown.now).map(|at| at.date_naive());
    let mut previous_day = None;
    let mut rows = Vec::new();
    for (computer, entry) in list.shown() {
        let at = shown.zone.at(entry.answered_at_ms);
        let date = at.as_ref().map(|at| at.date_naive());
        let day = (rows.is_empty() || previous_day != date).then(|| {
            match (at.as_ref(), date.zip(today)) {
                (Some(at), Some((date, today))) => match times::days_from(today, date) {
                    0 => "Today".into(),
                    -1 => "Yesterday".into(),
                    _ => at.format("%A, %-d %B").to_string(),
                },
                (Some(at), None) => at.format("%A, %-d %B").to_string(),
                (None, _) => "Date unavailable".into(),
            }
        });
        previous_day = date;
        let names = Names {
            list,
            computer,
            shown,
        };
        let who = names.answerer(entry);
        let key = Key {
            computer: computer.clone(),
            entry: entry.id.clone(),
            at_ms: entry.answered_at_ms,
        };
        let opened = (Some(&key) == shown.open).then(|| {
            let date = at.as_ref().map_or_else(
                || "—".into(),
                |at| at.format("%-d %B %Y, %H:%M:%S").to_string(),
            );
            Opened {
                prompt: entry.prompt.clone(),
                facts: entry.facts.clone(),
                details: entry.details.clone(),
                refused: entry.refused.clone(),
                caption: if entry.answered_by.command {
                    "Choice"
                } else if entry.is_choice() {
                    "Your choice"
                } else {
                    "Your answer"
                },
                answer: entry.answer_label.as_ref().unwrap_or(&entry.answer).clone(),
                picked: (!entry.picked.is_empty()).then(|| entry.picked.join(", ")),
                when: match &who.origin {
                    Some(origin) => format!("{date} · {origin}"),
                    None => date,
                },
                verified: entry.answered_by.verified,
                permissions: whose(entry)
                    .filter(|_| entry.standing && computer.is_none())
                    .map(|id| {
                        let name = match entry.subject.fonso() {
                            Some(_) => names.asker(entry),
                            None => names.fonso(id),
                        };
                        Whose {
                            id: id.to_owned(),
                            name,
                        }
                    }),
                shortened: entry.shortened,
            }
        });
        rows.push(Row {
            key,
            day,
            summary: entry.summary.clone(),
            time: at
                .as_ref()
                .map_or_else(|| "—".into(), |at| at.format("%H:%M").to_string()),
            face: face(entry),
            about: entry.about.iter().map(|id| names.fonso(id)).collect(),
            subject: names.subject(entry),
            job: entry.subject.worker_title.clone(),
            // "History deleted" says it already.
            answer: if entry.kind == DELETED {
                String::new()
            } else {
                entry.answer.clone()
            },
            // Who answered at that very computer already names it.
            computer: (several && !who.names_computer)
                .then(|| format!("on {}", name(shown, computer))),
            who: who.who,
            opened,
        });
    }
    rows
}

/// The one Fonso an answer gave something to: the one that asked, or for a
/// permission nobody asked for the only one it is about.
fn whose(entry: &Entry) -> Option<&str> {
    entry.subject.fonso().or(match entry.about.as_slice() {
        [only] => Some(only),
        _ => None,
    })
}

fn face(entry: &Entry) -> Face {
    if entry.kind == DELETED {
        return Face::Deleted;
    }
    if entry.subject.quick_session {
        return Face::QuickSession;
    }
    let asker = entry.subject.fonso().map(str::to_owned);
    let ids: Vec<String> = match asker {
        Some(id) => vec![id],
        None => entry.about.clone(),
    };
    if !ids.is_empty() {
        let more = ids.len().saturating_sub(FACES);
        return Face::Fonsos {
            ids: ids.into_iter().take(FACES).collect(),
            more,
        };
    }
    match &entry.service {
        Some(name) => Face::Service(name.clone()),
        None => Face::Nobody,
    }
}

/// Who answered, for the row, and where, for the opened answer.
struct Who {
    who: String,
    origin: Option<String>,
    names_computer: bool,
}

/// The names one computer's answers are shown with.
struct Names<'a> {
    list: &'a List,
    computer: &'a At,
    shown: &'a Shown<'a>,
}

impl Names<'_> {
    fn known(&self, id: &str) -> Option<String> {
        self.list
            .name(self.computer, id)
            .map(str::to_owned)
            .or_else(|| (self.shown.fonso)(id))
    }

    fn fonso(&self, id: &str) -> String {
        self.known(id).unwrap_or_else(|| A_FONSO.into())
    }

    /// The Fonso that asked, or else whoever did. The name kept with the
    /// answer can be an id, which is never shown.
    fn asker(&self, entry: &Entry) -> String {
        let subject = &entry.subject;
        let ids = [&subject.head, &subject.agent];
        if let Some(name) = ids.iter().find_map(|id| self.known(id.as_deref()?)) {
            return name;
        }
        let label = subject
            .label
            .as_ref()
            .filter(|label| !ids.contains(&&subject.label) && !looks_like_an_id(label));
        match label {
            Some(label) => label.clone(),
            None if subject.fonso().is_some() => A_FONSO.into(),
            None => String::new(),
        }
    }

    fn subject(&self, entry: &Entry) -> String {
        let asker = self.asker(entry);
        if entry.subject.via_worker && !asker.is_empty() {
            format!("{asker}'s worker")
        } else {
            asker
        }
    }

    fn answerer(&self, entry: &Entry) -> Who {
        let by = &entry.answered_by;
        let who = |who: &str, origin: Option<String>, names_computer| Who {
            who: who.into(),
            origin,
            names_computer,
        };
        if by.by == Some(By::Fonso) {
            let name = by.agent.as_deref().map(|id| self.fonso(id));
            let name = name.unwrap_or_else(|| "a Fonso".into());
            let words = format!("by {}", name.replacen(A_FONSO, "a Fonso", 1));
            return who(&words, Some(words.clone()), false);
        }
        if by.command {
            let host = match by.place {
                Some(Place::ThisComputer) if self.computer.is_none() => Some("this computer"),
                Some(Place::ThisComputer) => Some(name(self.shown, self.computer)),
                Some(Place::PairedComputer) => Some("a paired computer"),
                Some(Place::Phone) | None => None,
            };
            let words = match host {
                Some(host) => format!("command on {host}"),
                None => "command".to_owned(),
            };
            let names_computer = by.place == Some(Place::ThisComputer);
            return who(
                &format!("A {words}"),
                Some(format!("with a {words}")),
                names_computer,
            );
        }
        let in_hand = by.device.is_some() && by.device.as_deref() == self.shown.this_device;
        if in_hand || (by.at_computer && self.computer.is_none()) {
            return who("This computer", Some("on this computer".into()), !in_hand);
        }
        if by.at_computer {
            let app = format!("Alfonso on {}", name(self.shown, self.computer));
            return who(&app, Some(format!("in {app}")), true);
        }
        let Some(name) = &by.device_name else {
            return match (&by.device, by.device_removed) {
                (Some(_), true) => who(
                    "A device that's no longer paired",
                    Some("on a device that's no longer paired".into()),
                    false,
                ),
                (Some(_), false) => who("Another device", Some("on another device".into()), false),
                (None, _) => match by.place {
                    Some(Place::ThisComputer) if self.computer.is_none() => {
                        who("This computer", Some("on this computer".into()), true)
                    }
                    Some(Place::ThisComputer) => {
                        // The service knows where the press came from, not
                        // whether it was in Alfonso or another program.
                        let host = name(self.shown, self.computer);
                        who(host, Some(format!("on {host}")), true)
                    }
                    Some(Place::PairedComputer) => who(
                        "A paired computer",
                        Some("on a paired computer".into()),
                        false,
                    ),
                    Some(Place::Phone) => who("A phone", Some("on a phone".into()), false),
                    None => who("", None, false),
                },
            };
        };
        let (words, origin) = match by.device_kind {
            Some(DeviceKind::Computer) => {
                let app = format!("Alfonso on {name}");
                (app.clone(), format!("in {app}"))
            }
            _ => (name.clone(), format!("on {name}")),
        };
        let origin = if by.device_removed {
            format!("{origin}, no longer paired")
        } else {
            origin
        };
        who(&words, Some(origin), false)
    }
}

/// Whether a name from the time of a request is an id: a prefix the modules
/// give their ids, and no space.
fn looks_like_an_id(label: &str) -> bool {
    !label.contains(char::is_whitespace)
        && ["agent-", "agent_", "agent:", "ses_"]
            .iter()
            .any(|prefix| label.starts_with(prefix))
}

pub const DELETE: &str = "Delete history…";
pub const DELETE_TITLE: &str = "Delete the history of answers?";
pub const DELETE_CONFIRM: &str = "Delete history";
pub const DELETING: &str = "Deleting…";
/// While the computer waits for its own check of the person.
pub const CHECKING: &str = "Verify it’s you to delete the history.";

/// What deleting does, for the computer named `computer`.
pub fn delete_words(computer: &str) -> String {
    format!(
        "All answers kept on {computer} are deleted. Permissions stay as they are. Backups keep \
         them until newer backups replace them."
    )
}

/// What a press on Delete history authorises: deleting the whole history on
/// this one computer, once.
pub fn delete_operation(at: &At) -> Operation {
    Operation {
        kind: Op::ConsentHistoryDelete.name(),
        target: at.clone().unwrap_or_else(|| "this_computer".into()),
        choice: "all".into(),
    }
}

/// What the question says of a deletion that didn't go through; none for one
/// that did. When no answer came, the list below tells.
pub fn delete_failed(outcome: &Deletion) -> Option<String> {
    match outcome {
        Deletion::Deleted => None,
        Deletion::Declined => {
            Some("Verifying it’s you didn’t complete, so nothing was deleted.".into())
        }
        Deletion::Refused(reason) => Some(format!("Nothing was deleted. {reason}")),
        Deletion::Unknown => Some(
            "No answer came, so it isn't known whether the history was deleted. The list is read \
             again."
                .into(),
        ),
    }
}

#[cfg(test)]
mod tests;
