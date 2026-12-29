//! What the Catalog shows of the tools a plugin's server lists through its
//! one Service Connections connection (`crate::wire::connections::tools`),
//! and what it lets the person change, without a window:
//!
//! - [`target`]: which connection a selected plugin's tool list is read
//!   through, if any.
//! - [`face`]: a listed tool's words and the controls its row offers, and
//!   [`Face::state_control`]: what its collapsed row shows for its state.
//! - [`find`]: which rows a search and the state and label filters leave.
//! - [`write`]: one change the person pressed for, as its request, its input
//!   gate operation, its call deadline and the words its result reads as.
//! - [`shared`]: the reads, the freshness of what they told, and the one
//!   write per tool at a time, shared by every window; and one window's open
//!   review or label editor, with the check a press must pass.
//! - [`approve_all`]: the dialog that approves many held tools at once: its
//!   groups, its ticks, and the one approval its button asks for.
//!
//! A row draws the server's words literally and this app's words beside
//! them. A value this app doesn't know never shows as written: it reads as
//! one of the "unavailable" words below, and its row offers nothing.

use crate::clock::Zone;
use crate::model::number;
use crate::wire::connections::ToolListChange;
use crate::wire::connections::tools::{
    HeldReason, Label, LabelSource, NotOffered, Status, Tag, Tool,
};

pub mod approve_all;
pub mod find;
pub mod shared;
pub mod target;
pub mod write;

// ---- Words

/// That the service `owner` changed its own list of tools: "Linear changed its
/// tools on 21 December: 135 new, 81 gone." The year stands with the day when
/// it isn't that of `now`. Only the counts there are stand in it. None when
/// there is no such count, or no such day.
pub fn list_changed(owner: &str, change: &ToolListChange, now: i64, zone: Zone) -> Option<String> {
    use chrono::Datelike as _;
    let counts: Vec<String> = [
        (change.added, "new"),
        (change.changed, "changed"),
        (change.removed, "gone"),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, what)| format!("{} {what}", number(count as f64)))
    .collect();
    if counts.is_empty() {
        return None;
    }
    let at = zone.at(change.at_ms)?;
    let this_year = zone.at(now).is_some_and(|now| now.year() == at.year());
    let day = at.format(if this_year { "%-d %B" } else { "%-d %B %Y" });
    Some(format!(
        "{owner} changed its tools on {day}: {}.",
        counts.join(", ")
    ))
}

/// A tool Alfonsos may use.
pub const ON: &str = "On";
/// A tool held until the person approves the version listed.
pub const NEEDS_APPROVAL: &str = "Needs approval";
/// A tool of a program that changed, until the program's own list was read.
pub const BEING_READ: &str = "Reading\u{2026}";
/// A tool of a program that changed, while the program's list can't be read.
pub const NOT_READ: &str = "Not read yet";
/// A tool held for good: it can return credentials.
pub const BLOCKED: &str = "Blocked";
/// A tool the person switched off.
pub const OFF: &str = "Off";
/// A tool that is on, but that no Fonso is offered.
pub const NOT_OFFERED: &str = "Can\u{2019}t be used";
/// A state this app doesn't know, or one that contradicts its reason.
pub const STATUS_UNAVAILABLE: &str = "Status unavailable";

pub const READ_ONLY: &str = "Read only";
pub const CHANGES_DATA: &str = "Changes data";
pub const DESTRUCTIVE: &str = "Destructive";
pub const NOT_CLASSIFIED: &str = "Not classified";
/// A label this app doesn't know, or none given.
pub const LABEL_UNAVAILABLE: &str = "Label unavailable";

pub const LABEL_FROM_SERVER: &str = "Label from server";
pub const REVIEWED_LABEL: &str = "Reviewed label";
pub const YOUR_LABEL: &str = "Your label";
/// A label source this app doesn't know, or none given.
pub const SOURCE_UNAVAILABLE: &str = "Source unavailable";

pub const REPEATABLE: &str = "Repeatable";
pub const EXTERNAL: &str = "External";
/// Said once on a row with a tag or a hold reason this app doesn't know.
pub const SOME_DETAILS_UNAVAILABLE: &str = "Some details are unavailable.";

/// Why a tool that can return credentials is blocked, or stays off.
pub const RETURNS_CREDENTIALS: &str =
    "This tool can return credentials. It can\u{2019}t be approved.";
/// An off tool still held for approval underneath: switching it on brings
/// it back held, not approved.
pub const HELD_UNDERNEATH: &str =
    "Turning this tool on won\u{2019}t approve it. You\u{2019}ll still need to review it.";

/// The review's sentence for a tool labelled destructive.
pub const DELETION_SENTENCE: &str = "This computer asks you to verify it\u{2019}s you. Each deletion still needs separate approval.";
/// The review's sentence for every other tool.
pub const CONFIRM_SENTENCE: &str = "This computer asks you to verify it\u{2019}s you. Using the tool may still need separate approval.";

/// The controls a row may offer.
pub const REVIEW: &str = "Review\u{2026}";
pub const APPROVE: &str = "Approve\u{2026}";
pub const TURN_OFF: &str = "Turn off";
pub const TURN_ON: &str = "Turn on\u{2026}";
pub const CHANGE_LABEL: &str = "Change label\u{2026}";

/// The words for a tool's label.
pub fn label_words(label: Label) -> &'static str {
    match label {
        Label::Read => READ_ONLY,
        Label::Write => CHANGES_DATA,
        Label::Destructive => DESTRUCTIVE,
        Label::Unclassified => NOT_CLASSIFIED,
        Label::Unknown => LABEL_UNAVAILABLE,
    }
}

/// The words for who gave a tool its label.
pub fn source_words(source: LabelSource) -> &'static str {
    match source {
        LabelSource::Server => LABEL_FROM_SERVER,
        LabelSource::Reviewed => REVIEWED_LABEL,
        LabelSource::You => YOUR_LABEL,
        LabelSource::Unknown => SOURCE_UNAVAILABLE,
    }
}

/// Why no Fonso can use a tool, whether it is on or not.
pub fn not_offered_words(reason: NotOffered) -> &'static str {
    match reason {
        NotOffered::NameTaken => "No Fonso can use this tool: another tool has the same name.",
        NotOffered::InvalidName => "No Fonso can use this tool: its name can\u{2019}t be used.",
        NotOffered::InvalidSchema => {
            "No Fonso can use this tool: it describes its arguments in a form that can\u{2019}t be used."
        }
        NotOffered::TooLarge => "No Fonso can use this tool: this server lists too much at once.",
        NotOffered::Unknown => "No Fonso can use this tool.",
    }
}

/// The words for a tag; none for one this app doesn't know, which the row
/// covers with [`SOME_DETAILS_UNAVAILABLE`] instead.
pub fn tag_words(tag: Tag) -> Option<&'static str> {
    match tag {
        Tag::Repeatable => Some(REPEATABLE),
        Tag::External => Some(EXTERNAL),
        Tag::Unknown => None,
    }
}

/// The sentence the inline review of `tool` shows above Approve….
pub fn review_sentence(tool: &Tool) -> &'static str {
    if tool.label == Label::Destructive {
        DELETION_SENTENCE
    } else {
        CONFIRM_SENTENCE
    }
}

// ---- A row

/// The controls a row offers. Approve… is reached from Review…, so a row
/// that offers Review… offers Approve… inside it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    pub review: bool,
    pub turn_off: bool,
    pub turn_on: bool,
    /// The label editor, behind Change label….
    pub label: bool,
}

impl Offer {
    /// Whether the row offers nothing: a view-only row.
    pub fn none(self) -> bool {
        self == Self::default()
    }
}

/// A listed tool's row as the Catalog shows it: this app's words for its
/// state, label, label source and tags, the lines under them, and the
/// controls it offers. The tool's own title, description and name are the
/// server's, drawn as written beside these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub status: &'static str,
    pub label: &'static str,
    pub source: &'static str,
    /// The tags this app knows, each once, in the server's order.
    pub tags: Vec<&'static str>,
    /// Lines under the row's facts, in order.
    pub notes: Vec<&'static str>,
    /// What switching on would do, shown only in the opened details.
    pub detail_note: Option<&'static str>,
    pub offer: Offer,
}

/// The row of `tool`.
///
/// Only a row whose every value this app knows, whose state agrees with its
/// hold reason, whose name no other row shares and whose description key is
/// there offers controls. Its state and reason decide which:
///
/// | state and reason | words | controls |
/// |---|---|---|
/// | on, no reason | On | Turn off, label editor |
/// | on, but offered to no Fonso | Can't be used, and why | Turn off, label editor |
/// | held for a new or changed tool | Needs approval | Review… (to Approve…), Turn off, label editor |
/// | held until a changed program's list was read | Reading… | Turn off |
/// | held, returns credentials | Blocked, and why | Turn off |
/// | off, no reason | Off | Turn on…, label editor |
/// | off, held for a new or changed tool underneath | Off, and that switching on won't approve it | Turn on…, label editor |
/// | off, returns credentials | Off, and why | none |
///
/// Held with no reason or one this app doesn't know, and on with any
/// reason, contradict themselves: they read as "Status unavailable". Off
/// stays Off whatever its reason. A tag or a reason this app doesn't know
/// adds "Some details are unavailable." once. No raw value is ever shown.
/// A tool that isn't on says why no Fonso could use it as well, so nobody
/// approves one or turns it on for nothing.
pub fn face(tool: &Tool) -> Face {
    let offers = |review, turn_off, turn_on, label| Offer {
        review,
        turn_off,
        turn_on,
        label,
    };
    let none = Offer::default();
    let mut notes = Vec::new();
    let mut detail_note = None;
    let (status, offer) = match (tool.status, tool.held_reason) {
        (Status::Active, None) => (
            // A switch that stands on would say the tool works.
            tool.not_offered.map_or(ON, |_| NOT_OFFERED),
            offers(false, true, false, true),
        ),
        (Status::Held, Some(HeldReason::NewTool | HeldReason::Changed)) => {
            (NEEDS_APPROVAL, offers(true, true, false, true))
        }
        // The list says in a few seconds whether there is anything to approve.
        (Status::Held, Some(HeldReason::ListUnread)) => {
            (BEING_READ, offers(false, true, false, false))
        }
        // The service reads the list again by itself.
        (Status::Held, Some(HeldReason::ListFailed)) => {
            (NOT_READ, offers(false, true, false, false))
        }
        (Status::Held, Some(HeldReason::ReturnsCredentials)) => {
            notes.push(RETURNS_CREDENTIALS);
            (BLOCKED, offers(false, true, false, false))
        }
        (Status::Off, None) => (OFF, offers(false, false, true, true)),
        (
            Status::Off,
            Some(
                HeldReason::NewTool
                | HeldReason::Changed
                | HeldReason::ListUnread
                | HeldReason::ListFailed,
            ),
        ) => {
            detail_note = Some(HELD_UNDERNEATH);
            (OFF, offers(false, false, true, true))
        }
        (Status::Off, Some(HeldReason::ReturnsCredentials)) => {
            notes.push(RETURNS_CREDENTIALS);
            (OFF, none)
        }
        (Status::Off, Some(HeldReason::Unknown)) => (OFF, none),
        (Status::Held, None | Some(HeldReason::Unknown))
        | (Status::Active, Some(_))
        | (Status::Unknown, _) => (STATUS_UNAVAILABLE, none),
    };
    notes.extend(tool.not_offered.map(not_offered_words));
    let unknown_detail =
        tool.tags.contains(&Tag::Unknown) || tool.held_reason == Some(HeldReason::Unknown);
    if unknown_detail {
        notes.push(SOME_DETAILS_UNAVAILABLE);
    }
    let mut tags = Vec::new();
    for words in tool.tags.iter().copied().filter_map(tag_words) {
        if !tags.contains(&words) {
            tags.push(words);
        }
    }
    let view_only = tool.view_only
        || unknown_detail
        || tool.label == Label::Unknown
        || tool.label_source == LabelSource::Unknown;
    Face {
        status,
        label: label_words(tool.label),
        source: source_words(tool.label_source),
        tags,
        notes,
        detail_note,
        offer: if view_only { none } else { offer },
    }
}

/// What a collapsed row shows at its end for its tool's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateControl {
    /// On or Off beside a switch. A press on it asks for Turn off when on
    /// and Turn on… when off, but only where the row offers that change
    /// (`pressable`); otherwise the switch only shows the state.
    Switch { on: bool, pressable: bool },
    /// Review…, which opens the inline review of a tool awaiting approval.
    Review,
    /// The state's words alone, with no control: a blocked tool, one
    /// awaiting approval whose row offers nothing, or a state this app
    /// can't read.
    Words(&'static str),
}

impl Face {
    /// What the row's collapsed line shows for the tool's state.
    pub fn state_control(&self) -> StateControl {
        match self.status {
            ON => StateControl::Switch {
                on: true,
                pressable: self.offer.turn_off,
            },
            OFF => StateControl::Switch {
                on: false,
                pressable: self.offer.turn_on,
            },
            NEEDS_APPROVAL if self.offer.review => StateControl::Review,
            status => StateControl::Words(status),
        }
    }

    /// Whether the row's Turn off stands among its details: it is offered,
    /// and no switch on the collapsed line carries it (a tool awaiting
    /// approval, or a blocked one).
    pub fn turn_off_in_details(&self) -> bool {
        self.offer.turn_off && !matches!(self.state_control(), StateControl::Switch { .. })
    }
}

// ---- The label editor's choices

/// A label the person may give a tool. Not classified is never one: only
/// the server or a review leaves a tool unclassified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Read,
    Write,
    Destructive,
}

/// The label editor's choices, in the order it lists them.
pub const CHOICES: [Choice; 3] = [Choice::Read, Choice::Write, Choice::Destructive];

impl Choice {
    /// The label this choice gives the tool.
    pub fn label(self) -> Label {
        match self {
            Self::Read => Label::Read,
            Self::Write => Label::Write,
            Self::Destructive => Label::Destructive,
        }
    }

    pub fn words(self) -> &'static str {
        label_words(self.label())
    }

    /// The choice that stands for `label`; none for a tool not classified,
    /// or labelled in a way this app doesn't know.
    pub fn of(label: Label) -> Option<Self> {
        CHOICES.into_iter().find(|choice| choice.label() == label)
    }
}

#[cfg(test)]
mod tests;
