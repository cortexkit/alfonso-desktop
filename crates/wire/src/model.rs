//! What the panes show: the fleet, and for each Alfonso its board, asks,
//! delegated work, timeline, cache, context and transcript.
//!
//! The model comes from one of two sources. Live, it holds what the daemon's
//! modules let this app read, and names every part it cannot fill and why.
//! As a sample, it holds the design mock's fleet, so screens can be built and
//! reviewed in full; only development builds offer it.
//!
//! `fixtures/sample.json` is exported from the mock's data. Its times are
//! moved forward at load so that its "now" is the real now, and every age the
//! screens show stays what the mock showed.

use std::collections::{HashMap, HashSet};

use crate::clock::Zone;
use crate::computer_labels::Machines;
use crate::phrases::and_list;
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod shared;

pub use shared::Shared;

const SAMPLE: &str = include_str!("../../../fixtures/sample.json");

/// Fields of the sample that hold epoch milliseconds.
const TIME_FIELDS: &[&str] = &["at", "since", "expires", "t", "last"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    Working,
    Waiting,
    Idle,
    Paused,
    /// No module this app may read says what the Alfonso is doing.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Agent {
    /// Stable: the agent id from the fleet identity when live, the name in
    /// the sample.
    pub id: String,
    /// What the person calls it. The sample has no separate name, so its
    /// loader copies the id here.
    #[serde(default)]
    pub name: String,
    /// The creature's pale body colour, from its genome, for the wash behind
    /// its card.
    pub tint: String,
    /// The creature's own background colour, `#rrggbb`, when its type has
    /// one. Its card and pane show it as it is, in place of `tint`.
    // The sample and data saved before backgrounds existed have none.
    #[serde(default)]
    pub ground: Option<String>,
    /// The repository it works in, and the harness it runs in.
    pub project: String,
    pub harness: String,
    /// Its project's id, when the fleet places it in a project, so the
    /// Alfonsos of one project can be kept together. The sample names no
    /// project ids, so none of its Alfonsos share one.
    #[serde(default)]
    pub project_id: Option<String>,
    /// Prefrontal's project facts for display-time issue and pull-request
    /// links. The sample data and older Prefrontal rows carry no
    /// repository facts.
    #[serde(default)]
    pub reference_project: Option<crate::references::Project>,
    /// The workspace it belongs to, when the fleet names one. The sample
    /// names none, so its rail has no workspace headings or picker.
    #[serde(default)]
    pub workspace: Option<Workspace>,
    /// Workspace reporting links from the fleet row, not from a details read.
    /// The sample fleet has neither link nor list.
    #[serde(default)]
    pub reporting: crate::wire::reporting::ReportingLinks,
    /// The Alfonso it reports to in its project, when it was hired into the
    /// project under one, as the fleet row's `supervisorAgentId` names it.
    /// Prefrontal leaves it out for every other Alfonso, a Prefrontal older
    /// than hiring sends none, and the sample fleet has none.
    #[serde(default)]
    pub project_supervisor: Option<String>,
    /// What it says it is doing now, in its words.
    pub status: String,
    /// A deep colour from the creature's hue, for what is active in this
    /// Alfonso's views.
    pub accent: String,
    /// The model and reasoning level it runs, as its harness reports them.
    pub model: String,
    /// Whether this Alfonso's harness runs Magic Context, which the context
    /// panes and the transcript's overlay need.
    pub mc: bool,
    pub state: AgentState,
    /// When `state` began, in epoch milliseconds. For an unknown state, when
    /// it last ran a model step, or 0 when no step of it is known.
    pub since: i64,
    /// What put the current turn on hold and when it may be tried again.
    #[serde(default)]
    pub paused: Option<crate::wire::residence::TurnPause>,
    /// How many of its asks wait on the person, as counted by the module that
    /// holds them, when that module can tell. The sample lists its asks
    /// instead, so it has none of these and the count comes from the list.
    #[serde(default)]
    pub pending: Option<u64>,
    /// The fingerprint of its creature, live, when it has one. The sample
    /// draws its creatures from files instead, so it has none of these.
    #[serde(default)]
    pub creature: Option<String>,
    /// Its board's lanes summed up, as Prefrontal's fleet row gives them for
    /// every Alfonso, when Prefrontal gives them. The sample has its boards
    /// whole, so its lanes are summed from them (see [`Model::lane_counts`]).
    #[serde(default)]
    pub lanes: Option<Vec<LaneCount>>,
    /// Its delegated work running now, as Prefrontal's fleet row counts it,
    /// when Prefrontal counts it. The sample's is counted from its work list.
    #[serde(default)]
    pub running: Option<Running>,
    /// The parts of its fleet row Prefrontal couldn't read last time, `board`,
    /// `asks` or `work`, whose figures above are the last ones read. The
    /// sample's rows are always whole, so it names none.
    #[serde(default)]
    pub unreadable: Vec<String>,
    /// Its do-not-disturb holds in force, as Prefrontal's fleet row lists them.
    /// The sample has none, and Prefrontal leaves them out when none applies.
    #[serde(default)]
    pub dnd: Vec<DndLayer>,
    /// Where it lives, as entorhinal's placement claim says, once entorhinal
    /// has answered. The sample has none.
    #[serde(default)]
    pub place: Option<Place>,
    /// A newer plan that waits for its runner to take it, as Prefrontal's
    /// fleet row says, while one waits. The sample has none.
    #[serde(default)]
    pub plan: Option<crate::wire::plan_change::Waiting>,
}

/// Where an Alfonso lives, from entorhinal's placement claim
/// (`agent.where_many`). An Alfonso that never moved between computers has
/// no claim (`unclaimed`); it lives where Prefrontal runs its session.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Place {
    pub agent_id: String,
    /// `unclaimed`, `held_here`, `held_elsewhere` or `archived`. Other status
    /// values are kept so they can be handled without losing the location.
    pub status: String,
    /// The display name of the computer that holds it, for showing only.
    pub holder_name: Option<String>,
    /// The holder's daemon box id; absent when Entorhinal doesn't know the box.
    #[serde(default)]
    pub holder_box: Option<String>,
    /// The archive named by the current location, not a holder computer.
    pub archive_id: Option<String>,
    /// Identifier of the computer that wrote the archive. It need not still have the file.
    pub archived_on: Option<String>,
    /// The recorded display name of the computer that wrote the archive.
    pub archived_on_name: Option<String>,
    /// This computer hasn't confirmed the claim with the others recently.
    pub stale: bool,
    /// A move between computers under way; absent when none is.
    pub moving: Option<Moving>,
}

impl Place {
    /// The same place with each computer in it called what `computers` calls
    /// it, so that whoever shows the place shows the name every page has.
    pub fn named(&self, computers: &Machines<'_>) -> Self {
        let label = |id: Option<&str>, name: &Option<String>| {
            computers.label(id.unwrap_or_default(), name.as_deref())
        };
        Self {
            holder_name: label(self.holder_box.as_deref(), &self.holder_name),
            archived_on_name: label(self.archived_on.as_deref(), &self.archived_on_name),
            moving: self.moving.as_ref().map(|moving| Moving {
                peer_name: label(moving.peer.as_deref(), &moving.peer_name),
                ..moving.clone()
            }),
            ..self.clone()
        }
    }

    pub fn is_archived(&self) -> bool {
        !self.stale && self.status == "archived"
    }
}

/// A move of an Alfonso between computers.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Moving {
    /// `source` while it leaves this computer, `receiver` while it comes to
    /// it.
    pub side: String,
    /// The other computer's daemon box id; absent when Entorhinal leaves it out.
    #[serde(default)]
    pub peer: Option<String>,
    /// The other computer's display name.
    pub peer_name: Option<String>,
}

/// One hold on an Alfonso. Do not disturb keeps its notices from reaching
/// the person until it ends; `move_hold` stops every delivery to the Alfonso
/// while its host moves or restarts, or while the person has put it to sleep.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct DndLayer {
    /// Who set it: `user_fleet` (the person, for every Alfonso),
    /// `user_agent` (the person, for this one), `agent_self` (the Alfonso
    /// itself) or `move_hold`; open, so a new kind of hold reaches the app.
    pub layer: String,
    /// When it ends, in epoch milliseconds. Absent for a hold with no end,
    /// which is what a sleep "until I wake it" and Do not disturb "until I
    /// turn it off" are; that is not the same as an end that has passed, so
    /// it has no stand-in value.
    pub until_ms: Option<i64>,
    /// Who holds a `move_hold`: one claim for each of the person, a restart
    /// window and a move. Prefrontal sends it only on that layer and leaves
    /// it out of the others, so absent means no claims to name.
    #[serde(default)]
    pub held_by: Vec<HoldClaim>,
}

/// One holder of a `move_hold`. The Alfonso stays held while any claim is
/// left, so ending the person's own claim doesn't end a restart window's.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct HoldClaim {
    /// `person`, `restart` or `move`; open, so a new holder reaches the app.
    pub claim: String,
    /// When this claim ends; absent for one with no end.
    pub until_ms: Option<i64>,
}

impl DndLayer {
    /// A hold that ends at `until_ms`, with no claims named.
    pub fn until(layer: &str, until_ms: i64) -> Self {
        Self {
            layer: layer.into(),
            until_ms: Some(until_ms),
            held_by: Vec::new(),
        }
    }
}

/// The harness an Alfonso runs in, as the person knows it, from the name
/// Prefrontal gives it: "OpenCode 2" for `opencode2`, and "Model Runner" for
/// `broca`, whose own name the person never sees. A name this app doesn't
/// know is shown as it is; none is empty.
pub fn harness_name(harness: &str) -> String {
    match harness {
        "opencode" => "OpenCode".into(),
        "opencode2" => "OpenCode 2".into(),
        "pi" => "Pi".into(),
        "omp" => "Oh My Pi".into(),
        "claude-code" | "claude_code" | "claude" => "Claude Code".into(),
        "codex" => "Codex".into(),
        "gemini" => "Gemini".into(),
        "antigravity" => "Antigravity".into(),
        "goose" => "Goose".into(),
        "kimi" => "Kimi".into(),
        "broca" => crate::module_names::BROCA.into(),
        other => other.into(),
    }
}

/// When a hold ending at `until_ms` ends, as a chip says it: "until 22:40"
/// on the day of `now_ms`, "until 24 Oct" on another, in the computer's time
/// zone.
pub fn until_phrase(until_ms: i64, now_ms: i64, zone: Zone) -> String {
    match (zone.at(until_ms), zone.at(now_ms)) {
        (Some(until), Some(now)) if until.date_naive() == now.date_naive() => {
            format!("until {}", until.format("%H:%M"))
        }
        (Some(until), _) => format!("until {}", until.format("%-d %b")),
        _ => String::new(),
    }
}

impl DndLayer {
    /// Who set the hold, as the person reads it in a tooltip.
    pub fn set_by(&self) -> &'static str {
        match self.layer.as_str() {
            "user_fleet" => "You held every Fonso's notices",
            "user_agent" => "You held this Fonso's notices",
            "agent_self" => "It held its own notices",
            "move_hold" => "It is asleep",
            _ => "Its notices are held",
        }
    }
}

impl Agent {
    /// The id of the Alfonso this one reports to: the one it was hired under
    /// in its project, or else the workspace head above it. A project hire
    /// answers to the project's head it was hired under, so that link wins
    /// when a row gives both. A link to itself is no link, so nothing that
    /// follows these links can go round on one Alfonso.
    pub fn supervisor(&self) -> Option<&str> {
        self.project_supervisor
            .as_deref()
            .or_else(|| {
                let link = self.reporting.reports_to.as_ref()?;
                Some(link.agent_id.as_str())
            })
            .filter(|id| *id != self.id)
    }

    /// What its computer chip says, and its tooltip, once entorhinal has
    /// answered. The words are None where they'd only say "this computer":
    /// the chip then shows its icon alone, so the rail names a computer only
    /// for an Alfonso that lives elsewhere, is moving, or isn't running. A
    /// claim says where it lives. One with no claim runs here while it has a
    /// session (Prefrontal runs only this computer's sessions; an Entorhinal
    /// older than 0.1.73 claimed only Alfonsos that moved), and isn't running
    /// without one. `here` is this computer's name, when it has one.
    pub fn computer_chip(&self, here: Option<&str>) -> Option<(Option<String>, String)> {
        let place = self.place.as_ref()?;
        let this = here.map_or_else(
            || "this computer".to_string(),
            |name| format!("{name}, this computer"),
        );
        if let Some(moving) = &place.moving {
            let peer = moving.peer_name.as_deref().unwrap_or("another computer");
            return Some(match moving.side.as_str() {
                "receiver" => (
                    Some(format!("Coming from {peer}")),
                    format!("Moving to {this} from {peer}."),
                ),
                _ => (
                    Some(format!("Moving to {peer}")),
                    format!("Moving from {this} to {peer}."),
                ),
            });
        }
        let unconfirmed = if place.stale {
            " Not confirmed with the other computers recently."
        } else {
            ""
        };
        match place.status.as_str() {
            "held_elsewhere" => {
                let name = place.holder_name.as_deref().unwrap_or("Another computer");
                Some((Some(name.into()), format!("Lives on {name}.{unconfirmed}")))
            }
            "held_here" => Some((None, format!("Lives on {this}.{unconfirmed}"))),
            // A session but no computer's claim: no chip, because the chip's
            // icon alone means this computer, and a session seen here
            // doesn't prove the Alfonso lives here.
            "unclaimed" if !self.harness.is_empty() => None,
            "unclaimed" => Some((Some("Not running".into()), "No session runs for it.".into())),
            _ => None,
        }
    }

    /// The hold in force that ends last, which is when its notices reach the
    /// person again. A hold with no end outlasts every other.
    pub fn dnd_until(&self) -> Option<&DndLayer> {
        self.dnd
            .iter()
            .max_by_key(|hold| hold.until_ms.unwrap_or(i64::MAX))
    }

    /// Sleep takes precedence over Do not disturb. Its chip shows the time
    /// of the claim the rail names, or just a moon if that claim has no end.
    /// Otherwise the chip says when the last hold ends ("until 22:40").
    pub fn dnd_chip(&self, now_ms: i64, zone: Zone) -> Option<(&DndLayer, String)> {
        if let Some(sleep) = self.sleep() {
            return Some((sleep.layer(), sleep.time(zone).unwrap_or_default()));
        }
        let last = self.dnd_until()?;
        Some((last, crate::dnd::hold_end(last, now_ms, zone)))
    }

    pub fn sleep(&self) -> Option<crate::dnd::Sleep<'_>> {
        crate::dnd::Sleep::in_layers(&self.dnd)
    }

    /// What to say about the parts Prefrontal couldn't read, when there are
    /// any: "Prefrontal couldn't read its board and asks just now."
    pub fn unreadable_note(&self) -> Option<String> {
        let parts: Vec<&str> = self
            .unreadable
            .iter()
            .filter_map(|group| match group.as_str() {
                "board" => Some("board"),
                "asks" => Some("asks"),
                "work" => Some("running work"),
                _ => None,
            })
            .collect();
        (!parts.is_empty()).then(|| {
            format!(
                "{} couldn\u{2019}t read its {} just now.",
                crate::module_names::PREFRONTAL,
                and_list(&parts)
            )
        })
    }
}

/// A board lane summed up: how many of its items are in each state, and how
/// many of its blocked items wait on the person.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct LaneCount {
    pub title: String,
    pub pending: u32,
    pub active: u32,
    pub blocked: u32,
    pub done: u32,
    /// Counted among `blocked`.
    pub on_user: u32,
}

/// How many pieces of delegated work an Alfonso has running, by kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Running {
    pub masons: u32,
    pub sidekicks: u32,
    pub consults: u32,
    pub campaigns: u32,
}

/// A workspace, as the fleet names it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Workspace {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemState {
    Pending,
    Active,
    Blocked,
    Done,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Wait {
    /// Who must act: `you`, a seat's name, `ci` for a continuous-integration
    /// run, or `external`.
    pub on: String,
    pub at: i64,
    /// What ends the wait, such as `ask:<id>`, `work:<id>`, `peer:<agent>`
    /// or `external:<what, in the agent's words>`.
    pub reference: Option<String>,
    /// What the item waits on has finished, or the board judged the wait
    /// stale; the item names the wait until its agent clears it. Absent in
    /// the sample, where no wait has ended.
    #[serde(default)]
    pub ended: bool,
    /// When what it waited on finished, when the board says.
    pub ended_at: Option<i64>,
    /// The agent waited on, by id, and the board's name for it.
    pub agent: Option<String>,
    pub name: Option<String>,
    /// The wait ended because what it waited on was removed, not because it
    /// finished. Absent in the sample, where no wait has ended.
    #[serde(default)]
    pub removed: bool,
    /// Where the chain of waits ends, when the item waits on an Alfonso that
    /// itself waits on something: who or what must act for the whole chain
    /// to move. Live only: the sample's waits name no chain.
    #[serde(skip)]
    pub root: Option<WaitRoot>,
    /// The question the wait names is one the person kept for later
    /// ([`Model::mark_kept_waits`]). The board doesn't say this; the asks
    /// held do, so it is never read from a file.
    #[serde(skip)]
    pub kept: bool,
}

/// Where a chain of waits ends: the last wait in it, and since when.
#[derive(Clone, Debug, PartialEq)]
pub struct WaitRoot {
    pub end: WaitEnd,
    /// When the last wait of the chain began, when Prefrontal says.
    pub at: Option<i64>,
}

/// What the last wait of a chain waits on.
#[derive(Clone, Debug, PartialEq)]
pub enum WaitEnd {
    /// The person's answer to question `id`, which Alfonso `asker` put.
    /// `kept` when the person kept that question for later.
    Ask {
        id: String,
        asker: Option<String>,
        kept: bool,
    },
    /// Alfonso `agent`, whom the last Alfonso in the chain waits on.
    Peer { agent: String },
}

impl WaitRoot {
    /// The question the chain ends at, if it ends at one.
    pub fn ask(&self) -> Option<&str> {
        match &self.end {
            WaitEnd::Ask { id, .. } => Some(id),
            WaitEnd::Peer { .. } => None,
        }
    }
}

impl Wait {
    /// The ask the wait names, from its `ask:<id>` reference.
    pub fn ask(&self) -> Option<&str> {
        self.reference
            .as_deref()?
            .strip_prefix("ask:")
            .filter(|id| !id.is_empty())
    }

    /// What a wait on something outside the fleet waits for, in the agent's
    /// own words, from its `external:<text>` reference. Any `on` can carry
    /// one, so the reference decides.
    pub fn outside(&self) -> Option<&str> {
        self.reference
            .as_deref()?
            .strip_prefix("external:")
            .map(str::trim)
            .filter(|text| !text.is_empty())
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Item {
    /// The note belongs to this item, not its position in a changing lane.
    /// Older sample boards have no item ids.
    pub id: Option<String>,
    pub text: String,
    pub state: ItemState,
    pub wait: Option<Wait>,
    /// When the agent expects it finished.
    pub eta: Option<i64>,
    /// Whether Prefrontal derived [`Self::eta`] from a wait, including one
    /// whose target it couldn't find. The sample fleet's boards predate the
    /// mark, and their dates are the agents'.
    #[serde(default)]
    pub eta_from_wait: bool,
    /// What the agent will do when the wait ends, in its words.
    pub follow_up: Option<String>,
}

impl Item {
    /// Whether this item still waits on the person using the app: it waits
    /// on them, that wait has not ended, and they haven't kept its question
    /// for later. An ask they answered keeps the item blocked until its agent
    /// clears it, but it no longer needs them; one they kept waits on them,
    /// but not now.
    pub fn on_you(&self) -> bool {
        self.wait
            .as_ref()
            .is_some_and(|w| w.on == "you" && !w.ended && !w.kept)
    }

    /// Whether a question the person has neither answered nor kept for later
    /// holds this item: its own, or the one its chain of waits ends at.
    fn on_an_answer(&self) -> bool {
        self.on_you()
            || self.wait.as_ref().is_some_and(|wait| {
                let end = wait.root.as_ref().map(|root| &root.end);
                !wait.ended && matches!(end, Some(WaitEnd::Ask { kept: false, .. }))
            })
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Lane {
    pub id: String,
    pub title: String,
    pub status: String,
    pub items: Vec<Item>,
}

/// How far off a wait's date must be for its lane to fold into the board's
/// Later group: more than a day, so anything due by tomorrow stays in view.
pub const LATER_AFTER_MS: i64 = 24 * 60 * 60 * 1000;

impl Lane {
    /// When the lane needs nothing until a date more than [`LATER_AFTER_MS`]
    /// from `now`, the earliest such date. That holds when it has an
    /// unfinished item and every unfinished item is blocked on something
    /// whose date Prefrontal derived ([`Item::eta_from_wait`]) and which is
    /// that far off. A pending or active item, or a nearer date, brings
    /// it back. A question that waits for the person never lets it fold, also
    /// where it has a date after which its agent goes on without an answer.
    pub fn later(&self, now: i64) -> Option<i64> {
        let mut earliest: Option<i64> = None;
        for item in self.items.iter().filter(|i| i.state != ItemState::Done) {
            match item.eta {
                Some(eta)
                    if item.state == ItemState::Blocked
                        && item.eta_from_wait
                        && !item.on_an_answer()
                        && eta - now > LATER_AFTER_MS =>
                {
                    earliest = Some(earliest.map_or(eta, |e| e.min(eta)));
                }
                _ => return None,
            }
        }
        earliest
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskKind {
    Ask,
    Approval,
}

/// The reading order of ordinary asks. It does not affect approval deadlines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NeedsOrder {
    #[default]
    OldestFirst,
    NewestFirst,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AskOption {
    pub label: String,
    /// The option that grants an approval. Absent on every other option.
    #[serde(default)]
    pub grant: bool,
    /// The agent's recommended answer. Most options carry no mark.
    #[serde(default)]
    pub rec: bool,
    /// The id an answer to a live approval card names. Live only: the
    /// sample's approvals and every ask from Prefrontal answer by label.
    #[serde(skip)]
    pub id: Option<String>,
    /// A dangerous choice, such as using the whole computer: shown apart and
    /// never as the main choice. Live only.
    #[serde(skip)]
    pub danger: bool,
    /// What the option covers beyond its label. Live only.
    #[serde(skip)]
    pub detail: Option<String>,
}

/// Facts from the approval feed needed by the list and the message box.
/// Keeping them on the ask lets a change update only the affected chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalInfo {
    pub high_priority: bool,
    pub target: Option<String>,
    pub round: u64,
    /// Fingerprint of the computer that listed this card; absent for a local card.
    pub computer: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Ask {
    pub id: String,
    pub agent: String,
    pub kind: AskKind,
    /// The Fonso that the question went to instead of the person, or that had it
    /// when it ended. The person can read such a question and never answers it.
    /// Live only.
    #[serde(skip)]
    pub recipient: Option<Recipient>,
    pub at: i64,
    /// When an approval lapses unanswered.
    pub expires: Option<i64>,
    /// Only a live approval has a card that can open from its chat.
    #[serde(skip)]
    pub approval: Option<Box<ApprovalInfo>>,
    pub q: String,
    /// An approval card's short label, drawn small above its question,
    /// such as "Allow git fetch". Live only.
    #[serde(skip)]
    pub label: Option<String>,
    /// What an approval lets the agent do, as the tool will run it.
    pub will: Option<String>,
    /// The computer an approval acts on.
    pub machine: Option<String>,
    /// Background to the question, in the agent's words.
    pub context: Option<String>,
    /// Why the answer matters. The sample's asks give none.
    #[serde(default)]
    pub why: Option<String>,
    /// What the answer affects. The sample's asks give none.
    #[serde(default)]
    pub scope: Option<String>,
    /// Files and links the agent attached. Live only: the sample's asks
    /// have none.
    #[serde(skip)]
    pub attachments: Vec<Attachment>,
    /// The person's reviews of those files, newest first. Live only, and none
    /// from a Prefrontal older than naming them on the ask.
    #[serde(skip)]
    pub reviews: Vec<AskReview>,
    /// Older Prefrontals omit this capability; absent means false so the app
    /// does not offer a photo send they may refuse.
    #[serde(default)]
    pub answer_photos: bool,
    /// An unanswered ask, or an older saved sample, has no answer text.
    #[serde(default)]
    pub answer: Option<String>,
    /// Older Prefrontals and text-only answers omit photo artifact ids.
    #[serde(default)]
    pub answer_artifact_ids: Vec<String>,
    /// Older Prefrontals and text-only answers omit photo pointers.
    #[serde(default)]
    pub answer_attachments: Vec<Photo>,
    pub options: Vec<AskOption>,
    /// What happens if the person does not answer. The sample's asks name
    /// none, so a missing one reads as not said.
    #[serde(default)]
    pub default: Option<String>,
    /// The questions of a form; a single question has none. Live only: the
    /// sample has no forms.
    #[serde(skip)]
    pub form: Option<Form>,
    /// What the person asked the agent about the ask, and its replies,
    /// oldest first. Live only: the sample's asks have no thread.
    #[serde(skip)]
    pub thread: Vec<ThreadEntry>,
    /// What an approval card states about what it allows, as label and
    /// value. Live only.
    #[serde(skip)]
    pub facts: Vec<(String, String)>,
    /// What a flow or package card's author says changed and what it does,
    /// in that order, each as Prefrontal's label and the author's plain text.
    /// They are the author's claims, not facts anyone checked. Live only.
    #[serde(skip)]
    pub author_texts: Vec<(String, String)>,
    /// What a flow or package card lays out besides its author's texts:
    /// warnings, the comparison with the approved version, and what a new
    /// install can do. Live only.
    #[serde(skip)]
    pub laid_out: LaidOut,
    /// The text an approval card asks the person to type before it can be
    /// granted, such as a sudo password. Live only.
    #[serde(skip)]
    pub secret: Option<Secret>,
    /// What a vault card (an agent's or a flow's use of secrets, or a bot
    /// binding) asks, read from the vault's own statements. Live only.
    #[serde(skip)]
    pub vault: Option<crate::vault_view::VaultView>,
    /// What a head's proposal asks the person to decide: whom to hire, or
    /// whom to retire, from Prefrontal's `hireDecision`. Live only: the
    /// sample's asks propose nothing.
    #[serde(skip)]
    pub hire: Option<crate::wire::hire::Decision>,
    /// Set while the person keeps the question for later: it stays open and
    /// they can still answer it, but it no longer counts as waiting on them,
    /// and its Alfonso stops reminding them. Live only: the sample's asks
    /// are not kept.
    #[serde(skip)]
    pub kept: Option<KeptForLater>,
    #[serde(skip)]
    pub reopening: crate::wire::ask_reopen::History,
}

/// A question the person kept for later, from Prefrontal's `kept_for_later`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptForLater {
    /// The person's note on why, at most 200 characters; none when they
    /// kept it without one.
    pub note: Option<String>,
    /// When they kept it, when Prefrontal says.
    pub at: Option<i64>,
}

/// What a flow or package approval card lays out in its own sections, all of
/// it the requester's plain text, drawn as given.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LaidOut {
    /// What will actually happen that would change the decision, drawn
    /// right under the question.
    pub warnings: Vec<String>,
    pub comparison: Option<crate::wire::consent::Comparison>,
    pub capabilities: Vec<(String, String)>,
}

/// What an approval card asks the person to type, sealed so only the card's
/// requester can read it.
#[derive(Clone, Debug, PartialEq)]
pub enum Secret {
    /// A field to type into, with the card's label for it and the longest
    /// text it takes, in UTF-8 bytes.
    Field { label: String, max_bytes: usize },
    /// An input this app can't provide, such as one of a kind it doesn't
    /// know: the card can only be declined here.
    Unsupported,
}

/// A file or link attached to an ask.
#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    /// Its place among the ask's attachments as Prefrontal lists them, which
    /// names it when its bytes are read through the ask. An attachment this
    /// app leaves out keeps its place, so the places of the others don't move.
    pub index: usize,
    pub title: String,
    pub what: Attached,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Attached {
    /// A file artifact attached to the ask, with its type and size when
    /// known.
    File {
        artifact: String,
        mime: Option<String>,
        bytes: Option<u64>,
        /// Where Prefrontal read the file, when captured from disk. Not a path
        /// to reopen.
        source_path: Option<String>,
        /// Older attachments have no recorded attachment date.
        attached_at_ms: Option<i64>,
        /// Replaced files, oldest first; empty before Prefrontal recorded
        /// replacements.
        earlier: Vec<FileVersion>,
    },
    /// A web address.
    Link {
        url: String,
        /// A link need not carry an attachment time.
        attached_at_ms: Option<i64>,
    },
}

/// A review the person wrote on one of an ask's files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskReview {
    pub id: String,
    /// The version of the file that the notes are on. Agent Coordination leaves
    /// it out when the review was filed together with an ask of several files.
    pub artifact: Option<String>,
    /// When the asking Fonso last answered a note, if it has.
    pub answered_at: Option<i64>,
}

/// A stored file an ask's attachment replaced.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileVersion {
    #[serde(rename = "artifactId")]
    pub artifact: String,
    pub byte_count: u64,
    /// Files attached before Prefrontal hashed them have no digest.
    pub sha256: Option<String>,
    /// Files attached before Prefrontal recorded dates have no attachment date.
    pub attached_at_ms: Option<i64>,
}

/// A form: its open round of questions, and what earlier rounds answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    /// The ask's revision. An answer names it, so Prefrontal can tell the
    /// person answered the questions as they saw them.
    pub revision: u64,
    pub questions: Vec<Question>,
    /// Earlier rounds' questions, each with its answer.
    pub earlier: Vec<(Question, Answered)>,
}

/// One question of a form.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub kind: QuestionKind,
    /// The agent's recommended answer, in the kind's own value: an option id,
    /// a list of them, text or a number.
    pub recommended: Option<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum QuestionKind {
    /// One option, by id.
    Single(Vec<Choice>),
    /// Any number of options, by id.
    Multi(Vec<Choice>),
    /// Text of at most 200 characters.
    Text,
    /// Text of at most 2,000 characters.
    LongText,
    Number {
        min: f64,
        max: f64,
        integer: bool,
        step: Option<f64>,
        unit: Option<String>,
    },
    /// A kind this app does not recognize, such as one newer than it. The
    /// app sends no answer for it, so Prefrontal takes the recommended answer.
    Unknown(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub detail: Option<String>,
}

/// An earlier round's answer to a question.
#[derive(Clone, Debug, PartialEq)]
pub struct Answered {
    pub value: serde_json::Value,
    /// Prefrontal took the recommendation, as the person left the question out.
    pub recommended: bool,
}

/// One entry of an ask's clarification thread.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadEntry {
    /// "user" for the person, "agent" for the asking agent.
    pub who: String,
    pub text: String,
    pub at_ms: i64,
    /// Thread entries from before photo support carry text alone.
    #[serde(default)]
    pub attachments: Vec<Photo>,
    /// When the person's entry was confirmed in the asking Alfonso's chat,
    /// in epoch milliseconds. Prefrontal sets it only on the person's own
    /// entries, once that chat has the words. It is absent while they are
    /// on their way, when the Alfonso was only told that a question is
    /// waiting, and from Prefrontals that don't record it; a later read or
    /// watch notice can bring it.
    #[serde(default, deserialize_with = "crate::wire::asks::delivered_ms")]
    pub delivered_ms: Option<i64>,
}

/// Where an ask's clarification thread stands for the person, as its card
/// says it: the person can close an ask after asking the agent something and
/// come back once the agent has answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Thread {
    /// Nothing asked, or the agent's last reply was already seen.
    Quiet,
    /// The person's question is the thread's last entry: the agent hasn't
    /// answered it yet.
    Waiting,
    /// The agent answered after the ask was last open here: the reply's
    /// text.
    Replied(String),
}

/// Whether the agent changed `now` to ask something other than `shown`: its
/// question, options, form or the words around them. Its thread, answer and
/// files change without the person having to look at the question again.
pub fn asks_differently(shown: &Ask, now: &Ask) -> bool {
    shown.q != now.q
        || shown.options != now.options
        || shown.default != now.default
        || shown.form != now.form
        || shown.context != now.context
        || shown.why != now.why
        || shown.scope != now.scope
        || shown.will != now.will
        || shown.facts != now.facts
        || shown.author_texts != now.author_texts
        || shown.laid_out != now.laid_out
        || shown.vault != now.vault
}

impl Ask {
    /// Where this ask's thread stands, given the time of the newest entry
    /// that was on screen when the ask was last open here (`seen_ms`). With
    /// none recorded, a reply counts as not seen yet: an ask still waiting
    /// on the person may hold a reply they have never opened.
    pub fn thread_state(&self, seen_ms: Option<i64>) -> Thread {
        match self.thread.last() {
            None => Thread::Quiet,
            Some(last) if last.who == "user" => Thread::Waiting,
            Some(last) if seen_ms.is_none_or(|seen| last.at_ms > seen) => {
                Thread::Replied(last.text.clone())
            }
            Some(_) => Thread::Quiet,
        }
    }
}

/// A committed photo's artifact pointer, as served on an answer or thread.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Photo {
    pub artifact_id: String,
    /// Some pointers omit the title; their image chip is labeled “Photo”.
    #[serde(default)]
    pub title: String,
    pub mime: Option<String>,
    pub byte_count: Option<u64>,
    /// The picture's size in pixels as it is shown, a photo already turned,
    /// so its frame has its final size before the bytes are here. Prefrontal
    /// gives both or neither: neither for a file that is no PNG or JPEG or
    /// whose header is broken, one stored before it recorded sizes, and one
    /// that came with its Alfonso from another computer. [`Photo::pixels`]
    /// says which sizes count.
    #[serde(default, deserialize_with = "side")]
    pub width: Option<u32>,
    #[serde(default, deserialize_with = "side")]
    pub height: Option<u32>,
}

/// One side of a picture. Anything but a whole number of pixels is a side
/// not known, rather than an error that would leave out the whole question.
fn side<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<u32>, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(value.as_u64().and_then(|side| side.try_into().ok()))
}

impl Photo {
    /// The width and height Prefrontal gave. None when it gave no size, or
    /// one no picture the app draws can have: empty, or larger than the app
    /// shows at all.
    pub fn pixels(&self) -> Option<(u32, u32)> {
        use crate::attachments::{LARGEST_SIDE, MOST_PIXELS};
        self.width.zip(self.height).filter(|&(width, height)| {
            width.min(height) > 0
                && width.max(height) <= LARGEST_SIDE
                && u64::from(width) * u64::from(height) <= MOST_PIXELS
        })
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Work {
    /// Prefrontal's id for the work item, such as `wi_0123456789abcdef`, which
    /// an agent's text links to. Work with no id, such as the app's built-in
    /// sample work, has no link that opens it.
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub state: String,
    /// When it ended, or started while it runs; absent when not known.
    pub at: Option<i64>,
    pub model: Option<String>,
    pub note: Option<String>,
    /// A reported reason for failure, when the work reply includes one.
    pub failure: Option<String>,
    /// The id Prefrontal charts how it ran by, for an Athena consult or a spec
    /// campaign. The design sample's work is not a real run, so it has none.
    #[serde(default)]
    pub run: Option<String>,
    /// Only a registered model session may be opened from the work row.
    /// The design sample and work awaiting registration have none.
    #[serde(default)]
    pub session: Option<crate::wire::context::SessionRef>,
    /// Every model session the work ran in, retries and an Athena consult's
    /// seats included, each with the Broca runs it made. The design sample's
    /// work ran in none.
    #[serde(default)]
    pub executions: Vec<Execution>,
    /// The work that launched this one, such as a campaign for its slice's
    /// mason, or a mason for the sidekick it asked. Absent for work the
    /// Alfonso launched itself, and in the design sample, whose work is flat.
    #[serde(default)]
    pub parent: Option<WorkParent>,
    /// While its owner holds it paused: when, and why if the owner said.
    /// Its state then reads `paused`. Absent for work not paused.
    #[serde(default)]
    pub paused: Option<Paused>,
    /// Older workers have no recorded run evidence, so retain their lifecycle display.
    #[serde(default, rename = "runState")]
    pub run_state: Option<RunState>,
    /// State words from Agent Coordination's model-wait cause, if it reported one.
    #[serde(skip)]
    pub model_wait: Option<String>,
    /// Only sent while the runner is paused at a spending limit.
    #[serde(default, rename = "spendLimit")]
    pub spend_limit: Option<SpendLimitPause>,
    /// The worker's model variant, when the runner reports one.
    #[serde(default)]
    pub variant: Option<String>,
    /// Older replies omit pause accounting; absence does not claim a zero total.
    #[serde(default, rename = "pausedTotalMs")]
    pub paused_total_ms: Option<i64>,
    /// When it started and when it ended, each absent when Prefrontal didn't
    /// record it, as for some older campaigns.
    #[serde(default)]
    pub started_at: Option<i64>,
    #[serde(default)]
    pub ended_at: Option<i64>,
}

/// A runner pause that leaves the work open, rather than a pause by its owner.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SpendLimitPause {
    pub limit: SpendLimit,
    /// Only present while an approval card for the limit is open.
    #[serde(default)]
    pub card_id: Option<String>,
}

pub use crate::spend_pause::SpendLimit;
pub use alfonso_chat::ask_calls::{Closing, Recipient, WITH_FONSO};

/// A row in the Alfonso’s list of closed questions.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ClosedAsk {
    pub id: String,
    pub question: String,
    pub outcome: String,
    pub answer: Option<String>,
    pub closed_at: i64,
    pub revision: Option<u64>,
    pub reopenable: Option<bool>,
    pub reopen_blocked: Option<String>,
}

/// What an open worker is doing, independently of its lifecycle status.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RunState {
    pub state: String,
    #[serde(rename = "sinceMs")]
    pub since_ms: i64,
    /// Prefrontal omits the reason when it only knows that no model run
    /// is live.
    #[serde(default, rename = "waitingOn")]
    pub waiting_on: Option<String>,
}

impl RunState {
    pub fn shown_state<'a>(&'a self, fallback: &'a str) -> &'a str {
        use crate::work_phase::Phase;
        // A terminal lifecycle state is newer than evidence that the worker was open.
        if !Phase::of(fallback).over() && Phase::of(&self.state).session_open() {
            &self.state
        } else {
            fallback
        }
    }

    /// Unknown reasons stay plain waiting, rather than exposing wire vocabulary.
    pub fn waiting_words(&self, now_ms: i64, zone: Zone) -> Option<String> {
        (crate::work_phase::Phase::of(&self.state) == crate::work_phase::Phase::WorkerWaiting).then(
            || {
                let words = match self.waiting_on.as_deref() {
                    Some("research") => "Waiting on a sidekick",
                    Some("answer") => "Waiting for an answer",
                    _ => "Waiting",
                };
                since_words(words, self.since_ms, now_ms, zone)
            },
        )
    }
}

fn since_words(words: &str, at_ms: i64, now_ms: i64, zone: Zone) -> String {
    match (zone.at(at_ms), zone.at(now_ms)) {
        (Some(at), Some(now)) if at.date_naive() == now.date_naive() => {
            format!("{words} since {}", at.format("%H:%M"))
        }
        (Some(at), _) => format!("{words} since {}", at.format("%-d %b")),
        _ => words.into(),
    }
}

/// A pause an Alfonso holds on work it delegated.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Paused {
    pub at: i64,
    /// The owner's words, cut by Prefrontal to 200 characters; none when it
    /// gave none.
    pub reason: Option<String>,
}

impl Paused {
    /// Since when, as "Paused since 18:52" on the day of `now_ms` and
    /// "Paused since 24 Oct" on another, in the computer's time zone.
    pub fn since(&self, now_ms: i64, zone: Zone) -> String {
        since_words("Paused", self.at, now_ms, zone)
    }

    /// [`Self::since`], then the owner's reason when it gave one.
    pub fn words(&self, now_ms: i64, zone: Zone) -> String {
        match &self.reason {
            Some(reason) => format!("{}: {reason}", self.since(now_ms, zone)),
            None => self.since(now_ms, zone),
        }
    }
}

/// The work another piece of work was launched by, as Prefrontal names it on
/// the launched row.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WorkParent {
    pub id: String,
    /// In the same words as [`Work::kind`], so the two compare.
    pub kind: String,
    pub title: String,
}

/// One model session a piece of work ran in.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Execution {
    /// As Astrocyte records it for the session's runs, which a run in the
    /// Runs place is matched by: Broca's `alfonso:` label, or another
    /// runner's own session id.
    pub session: String,
    /// Prefrontal's background task id; omitted by older Prefrontals and null
    /// for a session that has no background task.
    #[serde(default, rename = "executionId")]
    pub execution_id: Option<String>,
    /// The unqualified session on the work list; wakes can name their
    /// execution by this value rather than by the runner's session label.
    #[serde(default)]
    pub raw_session: Option<String>,
    /// The Broca runs made in the session; empty for other runners, and for
    /// sessions Prefrontal kept no run ids for.
    pub run_ids: Vec<String>,
    /// The runner that holds the session, such as `broca`. Rows from older
    /// Prefrontals carry none, and a session without one can't be opened.
    #[serde(default)]
    pub runner: Option<String>,
    /// Older accounting records without a harness cannot identify a chat.
    pub harness: Option<String>,
    /// What the session was for, in one line: a sidekick task's own text.
    /// Rows from older Prefrontals carry none.
    #[serde(default)]
    pub label: Option<String>,
    /// The task's 1-based position in a sidekick call. Other executions and
    /// older sidekick rows may not record a task position.
    #[serde(default)]
    pub task: Option<u64>,
    /// Prefrontal omits this until the runner accepts release or reports the
    /// session absent.
    #[serde(default)]
    pub released: bool,
}

impl Execution {
    fn chat_route(&self) -> Option<(&str, &str)> {
        let runner = self.runner.as_deref()?;
        let harness = self.harness.as_deref()?;
        [runner, harness, &self.session]
            .iter()
            .all(|field| !field.trim().is_empty())
            .then_some((runner, harness))
    }
}

/// A model session a piece of work ran in that can be opened, and how to
/// name it beside the others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkTask {
    pub label: String,
    /// Chat Views and the step log use the harness and session.
    pub key: (String, String),
    /// Magic Context also needs the module that hosts the harness.
    pub runner: String,
    pub released: bool,
    attempt_suffix_start: usize,
}

impl WorkTask {
    fn new(
        mut label: String,
        key: (String, String),
        runner: String,
        released: bool,
        earlier: usize,
    ) -> Self {
        let attempt_suffix_start = label.len();
        if earlier > 0 {
            label.push_str(&format!(" · attempt {}", earlier + 1));
        }
        Self {
            label,
            key,
            runner,
            released,
            attempt_suffix_start,
        }
    }

    /// Keep the attempt visible when a long task label has to be shortened.
    pub fn label_parts(&self) -> (&str, &str) {
        self.label
            .split_at_checked(self.attempt_suffix_start)
            .unwrap_or((&self.label, ""))
    }
}

impl Work {
    pub fn shown_state(&self) -> &str {
        self.run_state
            .as_ref()
            .map_or(self.state.as_str(), |state| state.shown_state(&self.state))
    }

    /// The sessions a person can open for this work. A row that names one
    /// session gives that one. A row that ran several tasks, such as a
    /// sidekick call with several questions, names none; each task's own
    /// session is listed instead, by task position and label, with "attempt 2"
    /// and so on for a task that ran again. Older rows with no positions
    /// identify retries by equal labels. Incomplete bindings are left out.
    pub fn tasks(&self) -> Vec<WorkTask> {
        if let Some(session) = &self.session {
            return vec![WorkTask::new(
                self.title.clone(),
                session.chat_key(),
                session.runner.clone(),
                false,
                0,
            )];
        }
        // Only sidekick tasks report execution sessions after registering
        // their chats. Other work also lists unregistered runs for billing.
        if self.kind != "Sidekick" {
            return Vec::new();
        }
        let numbered = self
            .executions
            .iter()
            .any(|execution| execution.task.is_some());
        let mut tasks = Vec::new();
        for (index, execution) in self.executions.iter().enumerate() {
            let Some((runner, harness)) = execution.chat_route() else {
                continue;
            };
            let label = execution.label.as_deref().unwrap_or(&self.title);
            let earlier = self.executions[..index]
                .iter()
                .filter(|other| match execution.task {
                    Some(task) => other.task == Some(task),
                    None => {
                        !numbered && other.chat_route().is_some() && other.label == execution.label
                    }
                })
                .count();
            let label = execution
                .task
                .map_or_else(|| label.to_owned(), |task| format!("{task}. {label}"));
            tasks.push(WorkTask::new(
                label,
                (harness.to_owned(), execution.session.clone()),
                runner.to_owned(),
                execution.released,
                earlier,
            ));
        }
        tasks
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Event {
    pub at: i64,
    pub kind: String,
    pub text: String,
}

/// Why a turn's prompt cache missed.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Bust {
    pub cause: String,
    /// The Magic Context view the step was sent with, when Magic Context
    /// changing its view is what rewrote the prompt, so its reason for that
    /// view can be read. The design sample's busts (`fixtures/sample.json`)
    /// name none.
    #[serde(default)]
    pub view: Option<ViewRef>,
}

/// One version of the view Magic Context built for a session.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct ViewRef {
    pub harness: String,
    pub session: String,
    pub version: u64,
}

/// One model turn's prompt and how much of it came from the provider's cache.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Turn {
    pub turn: u64,
    /// The feed's run, when known. `fixtures/sample.json` omits run identifiers.
    #[serde(default)]
    pub run_id: Option<String>,
    /// When the turn ran, in epoch milliseconds.
    pub t: i64,
    /// Prompt tokens, and how many of them were read from cache. The sample's
    /// own `hit` share is left unread: it is `cached / input`, which the
    /// panes compute.
    pub input: u64,
    /// None when the turn's cache health cannot be judged, such as a
    /// session's first turn. The sample judges every turn.
    pub cached: Option<u64>,
    pub bust: Option<Bust>,
    /// The prompt includes a count the producer estimated, for a step that
    /// stopped before its provider reported its usage. The sample's turns
    /// are all measured, so it leaves this out and it reads false.
    #[serde(default)]
    pub prompt_estimated: bool,
    /// `cached` is the producer's estimate. False when `cached` is None, and
    /// for the sample's measured turns, which leave it out.
    #[serde(default)]
    pub cached_estimated: bool,
    /// Filled by the live step feed, not by the sample's cache counts.
    #[serde(skip)]
    pub service_tiers: crate::wire::steps::ServiceTiers,
}

impl Turn {
    /// The share of the prompt read from cache, when it can be judged.
    pub fn share(&self) -> Option<f64> {
        self.cached
            .filter(|_| self.input > 0)
            .map(|cached| cached as f64 / self.input as f64)
    }
}

/// The share of the prompt read from cache over `turns`, counting only the
/// turns that can be judged; None when none can.
pub fn hit_rate<'a>(turns: impl IntoIterator<Item = &'a Turn>) -> Option<f64> {
    let (input, cached) = turns
        .into_iter()
        .filter_map(|t| t.cached.map(|cached| (t.input, cached)))
        .fold((0u64, 0u64), |(i, c), (input, cached)| {
            (i + input, c + cached)
        });
    (input > 0).then(|| cached as f64 / input as f64)
}

/// Whether [`hit_rate`] over `turns` is built on an estimate: a turn it
/// counts, one that can be judged, whose prompt or cached count was
/// estimated. A turn left out of the rate never marks it.
pub fn hit_rate_estimated<'a>(turns: impl IntoIterator<Item = &'a Turn>) -> bool {
    turns
        .into_iter()
        .any(|t| t.cached.is_some() && (t.prompt_estimated || t.cached_estimated))
}

/// What fills an Alfonso's context window, by kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub tokens: f64,
    /// The kind's key, which picks its colour: `system`, `compart`, `memory`,
    /// `profile`, `conv`, `tools` or `defs`.
    pub kind: String,
    /// How many items of the kind, for compartments and memories.
    pub count: Option<u64>,
}

impl<'de> Deserialize<'de> for Part {
    /// Parts are stored as `[name, tokens, kind]` or `[name, tokens, kind, count]`.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Counted(String, f64, String, u64),
            Plain(String, f64, String),
        }
        Ok(match Raw::deserialize(d)? {
            Raw::Counted(name, tokens, kind, count) => Part {
                name,
                tokens,
                kind,
                count: Some(count),
            },
            Raw::Plain(name, tokens, kind) => Part {
                name,
                tokens,
                kind,
                count: None,
            },
        })
    }
}

/// Magic Context's state for one Alfonso's session.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Context {
    /// Tokens in the context window now, and the window's size.
    pub used: f64,
    pub window: f64,
    /// The share of the window at which queued drops execute.
    pub threshold: f64,
    /// The prompt cache's time to live, and when the last response reset it.
    pub ttl: i64,
    pub last: i64,
    pub version: String,
    pub historian: u64,
    pub pending: u64,
    pub tags_active: u64,
    pub tags_dropped: u64,
    pub hygiene: f64,
    pub protected_tags: u64,
    /// The context size at which the last reduction ran.
    pub reduce_at: f64,
    pub parts: Vec<Part>,
}

/// One cell of a rich UI table: how far a thing has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cell {
    Ok,
    Unknown,
    None,
    Waiting,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct RichRow {
    pub name: String,
    pub detail: String,
    pub cells: Vec<Cell>,
}

/// A piece of an agent's reply.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Piece {
    /// Markdown.
    Text { text: String },
    /// What the agent said to the person with its `say` tool: Markdown, drawn
    /// as reply text is. Kept apart from [`Piece::Text`], the agent's own
    /// prose, because the Simple view shows only what it said.
    Said { text: String },
    /// The person's words that a `say` answers, as prefrontal matched them,
    /// drawn above what it said.
    Quote { text: String },
    /// An image, video, file or link a `say` carries: its kind and the name
    /// it shows by, with the artifact it opens or the address it links to.
    Media {
        kind: String,
        label: String,
        artifact: Option<String>,
        url: Option<String>,
    },
    /// A change set a `say` carries (a pull request, a commit or a range of
    /// commits), drawn as a card that opens its changes.
    Changes(Box<crate::wire::transcript::SayMedia>),
    Tool {
        tool: String,
        label: String,
        /// The result's size.
        size: Amount,
        /// How long the call ran, when it was long enough to show.
        dur: Option<String>,
        /// Dropped from the live tail. Absent on every part that was not.
        #[serde(default)]
        dropped: bool,
        /// Stamped for removal: `queued` until the next drop pass, then
        /// `published` once the drop is sent.
        stamp: Option<String>,
        /// The call ended in an error. Every call in the sample succeeded,
        /// so it has none of these.
        #[serde(default)]
        failed: bool,
        /// Why the call ended without an answer, in words, such as
        /// "Interrupted". Every call in the sample was answered, so it has
        /// none of these.
        #[serde(default)]
        unanswered: Option<String>,
        /// The call's key, by which the notices that rode it are found.
        /// Occipital's pages carry one; Prefrontal's pages and the app's
        /// built-in sample transcript don't.
        #[serde(default)]
        call_key: Option<String>,
        /// The part's key within its message, by which Magic Context names a
        /// part it stamped or dropped. Occipital's pages carry one;
        /// Prefrontal's pages and the app's built-in sample transcript don't.
        #[serde(default)]
        part_key: Option<String>,
        /// The notices that rode the call: modules' messages to the agent,
        /// delivered with its result. None rode a call of the app's built-in
        /// sample transcript.
        #[serde(default)]
        notices: Vec<ToolNotice>,
        /// Whether the notices draw under the call, as the transcript's
        /// Notices switch says; when not, the call's chip only counts them.
        #[serde(default)]
        notices_shown: bool,
        /// Structured items from riding notices, merged in delivery order.
        /// These stay visible even when plain notices are hidden.
        #[serde(default)]
        wake: Option<crate::wire::wake::WakeRecord>,
        /// When the tool finished, if its source records that, for the
        /// arrival time of the notices delivered with its result.
        #[serde(default)]
        finished_at_ms: Option<u64>,
        /// The model's provider ran the call itself, such as a hosted web
        /// search, rather than this computer. No call of the app's built-in
        /// sample transcript is one.
        #[serde(default)]
        provider: bool,
        /// The call's input and facts, which its tool's row template, when
        /// its provider publishes one, is evaluated with. Only a stored call
        /// that names its tool's input schema has them; the sample
        /// transcript's calls have none.
        #[serde(skip)]
        call: Option<Box<crate::wire::tool_display::Call>>,
    },
    /// The model's reasoning, as Markdown.
    Reasoning {
        text: String,
        /// The part's key within its message, by which Magic Context names
        /// the reasoning it dropped. Occipital's pages carry one; Prefrontal's
        /// pages, a reply still being written and the app's built-in sample
        /// transcript don't.
        #[serde(default)]
        part_key: Option<String>,
        /// Dropped from the context, with what it took there before. None of
        /// the reasoning in the app's built-in sample transcript was.
        #[serde(default)]
        dropped: Option<Amount>,
    },
    /// A system notice after a call, separate from its result and the
    /// reply's own words.
    SystemNotice { from: String, text: String },
    /// A quiet marker for a part whose stored data could not be read.
    Unreadable,
    /// A table an agent drew with rich UI.
    Rich {
        title: String,
        columns: Vec<String>,
        rows: Vec<RichRow>,
    },
}

/// A notice that rode a tool call: who sent it, in words, and what it said,
/// and its sender's card for it when it has one this app draws.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct ToolNotice {
    pub from: String,
    pub text: String,
    /// The design sample's notices (`fixtures/sample.json`) are text; a
    /// card comes only from the record a live notice's sender wrote beside
    /// it.
    #[serde(skip)]
    pub card: Option<NoticeTrees>,
}

/// A module's notice as its own card (Occipital's notice records): its row
/// template's tree, and its page's when it has one this app draws.
#[derive(Clone, Debug, PartialEq)]
pub struct NoticeTrees {
    pub row: occipital_lang::Tree,
    pub page: Option<occipital_lang::Tree>,
}

/// How big a tool's result is, in the unit its source counts in: the sample
/// and Magic Context count tokens, the session reader counts bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Amount {
    Tokens(f64),
    /// Tokens Magic Context estimated rather than counted.
    AboutTokens(f64),
    Bytes(u64),
    /// The source does not say.
    Unknown,
}

/// The sample gives every size as a token count.
impl<'de> Deserialize<'de> for Amount {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        f64::deserialize(d).map(Amount::Tokens)
    }
}

/// One entry of a transcript, oldest first.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    /// Messages Magic Context replaced with a summary.
    Compartment {
        id: u64,
        title: String,
        /// The model turns it covers.
        from: u64,
        to: u64,
        at: i64,
        /// How many messages it replaced, and the summary's size in tokens.
        msgs: u64,
        tokens: f64,
        summary: String,
        original: Vec<Entry>,
    },
    /// Where the verbatim tail begins.
    Tail { tokens: f64, msgs: u64 },
    User {
        at: i64,
        text: String,
        /// How many images came with the message.
        attach: Option<u64>,
    },
    Agent {
        /// The model turns the reply took, first and last. Messages inside a
        /// compartment carry none.
        turns: Option<(u64, u64)>,
        parts: Vec<Piece>,
        /// Still being written. Absent on every finished reply.
        #[serde(default)]
        working: bool,
    },
}

/// Where the model's data comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    /// The design mock's fleet.
    #[default]
    Sample,
    /// The daemon's modules, as far as they let this app read.
    Live,
}

#[derive(Debug, Deserialize)]
pub struct Model {
    #[serde(skip)]
    pub source: Source,
    pub now: i64,
    pub agents: Vec<Agent>,
    pub boards: HashMap<String, Shared<Vec<Lane>>>,
    pub asks: Vec<Ask>,
    /// What to say in place of "nothing waits" while the open asks haven't
    /// been read, or couldn't be. It stands here so that an empty Asks pane
    /// needn't follow the asks themselves, whichever Fonso they are of.
    #[serde(skip)]
    pub asks_unread: Option<String>,
    pub work: HashMap<String, Vec<Work>>,
    pub timeline: HashMap<String, Vec<Event>>,
    /// Each Alfonso's closed asks, newest first, as far as they were read.
    /// The design mock's sample fleet (`fixtures/sample.json`) has none,
    /// since it was drawn before closed asks were shown.
    #[serde(default)]
    pub closed_asks: HashMap<String, Vec<ClosedAsk>>,
    pub cache: HashMap<String, Shared<Vec<Turn>>>,
    pub context: HashMap<String, Context>,
    pub transcripts: HashMap<String, Vec<Entry>>,
    /// The Alfonsos whose parts differ from the model this one replaced
    /// ([`Self::changed_since`]), so a pane about another Alfonso needn't
    /// draw again; an ask that names no Alfonso counts as the empty name.
    /// `None` when that isn't known, which every pane takes as a change.
    #[serde(skip)]
    pub changed: Option<HashSet<String>>,
}

/// How an Alfonso's creature looks: from its state, the asks waiting on the
/// person, how long since it last changed, and its board.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mood {
    Working,
    Waiting,
    Sleepy,
    Blocked,
    Neutral,
}

impl Mood {
    pub fn name(self) -> &'static str {
        match self {
            Mood::Working => "working",
            Mood::Waiting => "waiting",
            Mood::Sleepy => "sleepy",
            Mood::Blocked => "blocked",
            Mood::Neutral => "neutral",
        }
    }
}

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[cfg(test)]
mod changes_from_tests {
    use super::*;

    const NOW: i64 = 1_760_000_000_000;

    #[test]
    fn archived_creatures_rest_even_if_the_fleet_last_reported_work() {
        let model = Model::sample(NOW);
        let mut agent = model.agents[0].clone();
        agent.state = AgentState::Working;
        let mut place = Place {
            agent_id: agent.id.clone(),
            status: "archived".into(),
            holder_name: None,
            holder_box: None,
            archive_id: None,
            archived_on: None,
            archived_on_name: None,
            stale: true,
            moving: None,
        };
        agent.place = Some(place.clone());
        assert_eq!(model.mood(&agent), Mood::Working);
        place.stale = false;
        agent.place = Some(place);
        assert_eq!(model.mood(&agent), Mood::Sleepy);
    }

    #[test]
    fn model_contents_ignore_replacement_history() {
        let before = Model::sample(NOW);
        let mut after = Model::sample(NOW);
        after.changed = Some(HashSet::from([after.agents[0].id.clone()]));
        assert!(before.same_contents(&after));
        assert!(after.same_contents(&before));
    }

    #[test]
    fn model_changes_name_the_alfonso_for_each_scoped_member() {
        let before = Model::sample(NOW);
        let check = |after: Model, id: String, field: &str| {
            let want = (HashSet::from([id]), false);
            assert_eq!(after.changes_from(&before), want, "changed {field}");
            assert_eq!(before.changes_from(&after), want, "restored {field}");
        };
        macro_rules! removed {
            ($($field:ident),+ $(,)?) => {{$({
                let id = before.$field.keys().min().expect(stringify!($field)).clone();
                let mut after = Model::sample(NOW);
                after.$field.remove(&id);
                check(after, id, stringify!($field));
            })+}};
        }
        removed!(boards, work, timeline, cache, context, transcripts);
        let mut after = Model::sample(NOW);
        after.agents[0].tint.push('!');
        check(after, before.agents[0].id.clone(), "agents");
        let mut after = Model::sample(NOW);
        after.asks.remove(0);
        check(after, before.asks[0].agent.clone(), "asks");
        let mut after = Model::sample(NOW);
        let id = "not on the roster".to_owned();
        after.closed_asks.insert(id.clone(), vec![]);
        check(after, id, "closed_asks");
    }

    #[test]
    fn model_changes_classify_source_clock_and_roster_as_fleet_data() {
        let before = Model::sample(NOW);
        macro_rules! fleet_change {
            ($($edit:tt)+) => {{
                let mut after = Model::sample(NOW);
                ($($edit)+)(&mut after);
                assert_eq!(after.changes_from(&before), (HashSet::new(), true));
            }};
        }
        fleet_change!(|m: &mut Model| m.source = Source::Live);
        fleet_change!(|m: &mut Model| m.now += 1);
        fleet_change!(|m: &mut Model| m.asks_unread = Some("Reading\u{2026}".into()));
        fleet_change!(|m: &mut Model| m.agents.swap(0, 1));
        let mut after = Model::sample(NOW);
        let removed = after.agents.pop().unwrap();
        assert_eq!(
            after.changes_from(&before),
            (HashSet::from([removed.id]), true)
        );
        let mut after = Model::sample(NOW);
        let different = after
            .asks
            .iter()
            .position(|ask| ask.agent != after.asks[0].agent)
            .unwrap();
        // Moving an ask past other Alfonsos' asks leaves its own order intact.
        let ask = after.asks.remove(different);
        after.asks.insert(0, ask);
        assert_eq!(after.changes_from(&before), (HashSet::new(), true));
    }
}

/// How many asks and approvals of one Alfonso wait on the person, from
/// Prefrontal's count of its asks, if Prefrontal sent one, and the asks and
/// approval cards the app holds for it: `asks` waiting, and `kept` that the
/// person kept for later, which don't wait on them now. Prefrontal's count
/// can include asks the app hasn't listed yet; a count below the asks held is
/// taken as the asks held, since each of those waits on the person. Its count
/// is of open asks, so it takes in the kept ones, which come off it. Approval
/// cards come from cingulate, which Prefrontal doesn't count.
fn need(pending: Option<u64>, asks: usize, kept: usize, approvals: usize) -> usize {
    match pending {
        Some(pending) => (pending as usize).saturating_sub(kept).max(asks) + approvals,
        None => asks + approvals,
    }
}

fn map_changes<T: PartialEq>(
    changed: &mut HashSet<String>,
    before: &HashMap<String, T>,
    after: &HashMap<String, T>,
) {
    for (id, old) in before {
        if after.get(id) != Some(old) {
            changed.insert(id.clone());
        }
    }
    for id in after.keys().filter(|id| !before.contains_key(*id)) {
        changed.insert(id.clone());
    }
}

impl Model {
    /// The design sample, with its times moved so that its "now" is `now_ms`.
    pub fn sample(now_ms: i64) -> Self {
        let mut value: Value = serde_json::from_str(SAMPLE).expect("the sample parses");
        let then = value["now"].as_i64().expect("the sample records its now");
        shift_times(&mut value, now_ms - then);
        value["now"] = now_ms.into();
        let mut model: Model = serde_json::from_value(value).expect("the sample matches its types");
        for agent in &mut model.agents {
            agent.name.clone_from(&agent.id);
        }
        model
    }

    /// A live model holding `agents` and their `cache`, with nothing yet for
    /// the parts no readable module serves.
    pub fn live(now: i64, agents: Vec<Agent>, cache: HashMap<String, Shared<Vec<Turn>>>) -> Self {
        Self {
            source: Source::Live,
            now,
            agents,
            boards: HashMap::new(),
            asks: Vec::new(),
            asks_unread: None,
            work: HashMap::new(),
            timeline: HashMap::new(),
            closed_asks: HashMap::new(),
            cache,
            context: HashMap::new(),
            transcripts: HashMap::new(),
            changed: None,
        }
    }

    /// Whether these models have the same source, clock and pane data.
    /// `changed` describes a previous replacement, not the model itself.
    pub fn same_contents(&self, other: &Self) -> bool {
        let (agents, fleet) = self.changes_from(other);
        agents.is_empty() && !fleet
    }

    /// Whether each Alfonso is called and placed as in `before`, which holds
    /// the same Alfonsos in the same order: its name, project and workspace.
    pub fn places_as(&self, before: &Self) -> bool {
        fn place(agent: &Agent) -> (&str, &str, &str, Option<&str>, Option<&Workspace>) {
            let project = agent.project_id.as_deref();
            let workspace = agent.workspace.as_ref();
            (&agent.id, &agent.name, &agent.project, project, workspace)
        }
        let before = before.agents.iter().map(place);
        self.agents.iter().map(place).eq(before)
    }

    /// Compares the displayed data with `before`. Returns the Alfonsos whose
    /// own data changed and whether data not scoped to one Alfonso changed.
    pub fn changes_from(&self, before: &Self) -> (HashSet<String>, bool) {
        // Classify every member explicitly: a new field must be accounted for
        // before any pane can keep drawing from the old value.
        let Self {
            source,
            now,
            agents,
            boards,
            asks,
            asks_unread,
            work,
            timeline,
            closed_asks,
            cache,
            context,
            transcripts,
            changed: _,
        } = self;
        let mut changes = HashSet::new();
        let roster = agents.iter().map(|a| a.id.as_str());
        let old_roster = before.agents.iter().map(|a| a.id.as_str());
        let roster_changed = roster.ne(old_roster);
        let mut fleet = *source != before.source
            || *now != before.now
            || *asks_unread != before.asks_unread
            || roster_changed;
        if roster_changed {
            for agent in agents.iter().chain(&before.agents) {
                if self.agent(&agent.id) != before.agent(&agent.id) {
                    changes.insert(agent.id.clone());
                }
            }
        } else {
            for (old, new) in before.agents.iter().zip(agents) {
                if old != new {
                    changes.insert(new.id.clone());
                }
            }
        }
        if *asks != before.asks {
            fn by_agent(asks: &[Ask]) -> HashMap<String, Vec<&Ask>> {
                let mut groups = HashMap::<_, Vec<_>>::new();
                for ask in asks {
                    groups.entry(ask.agent.clone()).or_default().push(ask);
                }
                groups
            }
            // A reorder across Alfonsos can change the whole list without
            // changing any one Alfonso's slice of it. Compare the order of
            // the asks that survived, so adding or removing one stays scoped.
            let ids: HashSet<_> = asks.iter().map(|ask| &ask.id).collect();
            let old_ids: HashSet<_> = before.asks.iter().map(|ask| &ask.id).collect();
            fleet |= asks
                .iter()
                .filter(|ask| old_ids.contains(&ask.id))
                .map(|ask| &ask.agent)
                .ne(before
                    .asks
                    .iter()
                    .filter(|ask| ids.contains(&ask.id))
                    .map(|ask| &ask.agent));
            map_changes(&mut changes, &by_agent(&before.asks), &by_agent(asks));
        }
        map_changes(&mut changes, &before.boards, boards);
        map_changes(&mut changes, &before.work, work);
        map_changes(&mut changes, &before.timeline, timeline);
        map_changes(&mut changes, &before.closed_asks, closed_asks);
        map_changes(&mut changes, &before.cache, cache);
        map_changes(&mut changes, &before.context, context);
        map_changes(&mut changes, &before.transcripts, transcripts);
        (changes, fleet)
    }

    /// The Alfonsos whose parts differ between `before` and this model: an
    /// Alfonso's own row (its status, colour and counts), board, asks, work,
    /// timeline, cache or context. An ask that names no Alfonso counts as the
    /// empty name.
    pub fn changed_since(&self, before: &Model) -> HashSet<String> {
        let mut ids: HashSet<&str> = self.agents.iter().map(|a| a.id.as_str()).collect();
        ids.extend(before.agents.iter().map(|a| a.id.as_str()));
        ids.extend(self.asks.iter().map(|a| a.agent.as_str()));
        ids.extend(before.asks.iter().map(|a| a.agent.as_str()));
        fn asks<'a>(model: &'a Model, id: &str) -> Vec<&'a Ask> {
            model.asks.iter().filter(|a| a.agent == id).collect()
        }
        ids.into_iter()
            .filter(|id| {
                self.agent(id) != before.agent(id)
                    || self.boards.get(*id) != before.boards.get(*id)
                    || asks(self, id) != asks(before, id)
                    || self.work.get(*id) != before.work.get(*id)
                    || self.timeline.get(*id) != before.timeline.get(*id)
                    || self.closed_asks.get(*id) != before.closed_asks.get(*id)
                    || self.cache.get(*id) != before.cache.get(*id)
                    || self.context.get(*id) != before.context.get(*id)
            })
            .map(str::to_string)
            .collect()
    }

    pub fn agent(&self, id: &str) -> Option<&Agent> {
        self.agents.iter().find(|a| a.id == id)
    }

    /// The name of the Alfonso `agent` reports to (see
    /// [`Agent::supervisor`]), when it can be named: the fleet's name for it,
    /// or else, for a workspace head the fleet doesn't list, the name its
    /// workspace link carries. A project supervisor the fleet doesn't list
    /// has no name here; neither has a blank one.
    pub fn supervisor_name<'a>(&'a self, agent: &'a Agent) -> Option<&'a str> {
        let id = agent.supervisor()?;
        let name = match self.agent(id) {
            Some(supervisor) => supervisor.name.as_str(),
            None => agent
                .reporting
                .reports_to
                .as_ref()
                .filter(|link| link.agent_id == id)?
                .name
                .as_str(),
        };
        (!name.trim().is_empty()).then_some(name)
    }

    /// The workspaces the Alfonsos belong to, each once, in the order the
    /// Alfonsos most in need first name them.
    pub fn workspaces(&self) -> Vec<&Workspace> {
        let mut seen: Vec<&Workspace> = Vec::new();
        for agent in self.by_need() {
            if let Some(workspace) = &agent.workspace
                && !seen.iter().any(|w| w.id == workspace.id)
            {
                seen.push(workspace);
            }
        }
        seen
    }

    /// Ends every board wait on an ask that `over` says no longer waits on
    /// the person. Prefrontal marks such a wait ended only when the board is
    /// read again, so until then an item kept asking for the answer the person
    /// had just given. When it ended is left to Prefrontal's next read to say.
    /// A chain that ends at such an ask no longer ends there, so the item
    /// stops naming that end too.
    pub fn end_answered_waits(&mut self, over: impl Fn(&str) -> bool) {
        let own = |wait: &Wait| !wait.ended && wait.ask().is_some_and(&over);
        let root = |wait: &Wait| {
            wait.root
                .as_ref()
                .and_then(WaitRoot::ask)
                .is_some_and(&over)
        };
        self.change_waits(
            |wait| own(wait) || root(wait),
            |wait| {
                wait.ended |= own(wait);
                if root(wait) {
                    wait.root = None;
                }
            },
        );
    }

    /// Marks each board wait whose question, its own or the one its chain
    /// ends at, the person kept for later, and unmarks the rest. The board
    /// doesn't say which questions are kept; the asks held do.
    pub fn mark_kept_waits(&mut self) {
        let kept: HashSet<String> = self
            .asks
            .iter()
            .filter(|ask| ask.kept.is_some())
            .map(|ask| ask.id.clone())
            .collect();
        let own = |wait: &Wait| wait.ask().is_some_and(|id| kept.contains(id));
        let end = |wait: &Wait| match &wait.root {
            Some(WaitRoot {
                end: WaitEnd::Ask { id, kept: end, .. },
                ..
            }) => Some((*end, kept.contains(id.as_str()))),
            _ => None,
        };
        self.change_waits(
            |wait| wait.kept != own(wait) || end(wait).is_some_and(|(is, now)| is != now),
            |wait| {
                wait.kept = own(wait);
                let now = end(wait).is_some_and(|(_, now)| now);
                if let Some(WaitRoot {
                    end: WaitEnd::Ask { kept, .. },
                    ..
                }) = &mut wait.root
                {
                    *kept = now;
                }
            },
        );
    }

    /// Makes `change` to each board wait it is `due` for. A board none of
    /// whose waits changes stays the one Prefrontal's read gave, uncopied.
    fn change_waits(&mut self, due: impl Fn(&Wait) -> bool, change: impl Fn(&mut Wait)) {
        for lanes in self.boards.values_mut() {
            let mut waits = lanes
                .iter()
                .flat_map(|lane| &lane.items)
                .filter_map(|item| item.wait.as_ref());
            if !waits.any(&due) {
                continue;
            }
            lanes
                .iter_mut()
                .flat_map(|lane| &mut lane.items)
                .filter_map(|item| item.wait.as_mut())
                .filter(|wait| due(wait))
                .for_each(&change);
        }
    }

    pub fn board(&self, id: &str) -> &[Lane] {
        self.boards.get(id).map_or(&[], |lanes| lanes.as_slice())
    }

    /// `id`'s lanes in the order its board shows them: the lanes that need
    /// nothing for more than a day ([`Lane::later`]) last, each part in
    /// Prefrontal's order.
    pub fn board_shown(&self, id: &str) -> Vec<Lane> {
        let (later, now): (Vec<&Lane>, Vec<&Lane>) = self
            .board(id)
            .iter()
            .partition(|lane| lane.later(self.now).is_some());
        now.into_iter().chain(later).cloned().collect()
    }

    /// `agent`'s board lanes summed up: Prefrontal's summary when its fleet row
    /// gives one, else summed from the board itself when the app holds it,
    /// as the sample always does.
    pub fn lane_counts(&self, agent: &Agent) -> Vec<LaneCount> {
        if let Some(lanes) = &agent.lanes {
            return lanes.clone();
        }
        self.board(&agent.id)
            .iter()
            .map(|lane| {
                let count = |state: ItemState| {
                    lane.items.iter().filter(|i| i.state == state).count() as u32
                };
                LaneCount {
                    title: lane.title.clone(),
                    pending: count(ItemState::Pending),
                    active: count(ItemState::Active),
                    blocked: count(ItemState::Blocked),
                    done: count(ItemState::Done),
                    on_user: lane
                        .items
                        .iter()
                        .filter(|i| i.state == ItemState::Blocked && i.on_you())
                        .count() as u32,
                }
            })
            .collect()
    }

    /// `agent`'s delegated work running now: Prefrontal's count when its fleet
    /// row gives one, the sample's counted from its work list, and none when
    /// Prefrontal gives no count, which is not the same as none running.
    pub fn running(&self, agent: &Agent) -> Option<Running> {
        if agent.running.is_some() || self.source == Source::Live {
            return agent.running;
        }
        let work = self.work.get(&agent.id).map_or(&[][..], Vec::as_slice);
        let count = |kind: &str| {
            work.iter()
                .filter(|w| {
                    w.kind == kind
                        && crate::work_phase::Phase::of(&w.state)
                            == crate::work_phase::Phase::Running
                })
                .count() as u32
        };
        Some(Running {
            masons: count("Mason"),
            sidekicks: count("Sidekick"),
            consults: count("Athena"),
            campaigns: count("Spec"),
        })
    }

    pub fn turns(&self, id: &str) -> &[Turn] {
        self.cache.get(id).map_or(&[], |turns| turns.as_slice())
    }

    pub fn transcript(&self, id: &str) -> &[Entry] {
        self.transcripts.get(id).map_or(&[], Vec::as_slice)
    }

    /// The asks waiting on the person: approvals first, by when they lapse (or
    /// when they were asked, without a deadline), then asks oldest first.
    /// `agent` narrows them to one Alfonso.
    pub fn open_asks(&self, agent: Option<&str>) -> Vec<&Ask> {
        let mut asks: Vec<&Ask> = self
            .asks
            .iter()
            .filter(|q| agent.is_none_or(|id| q.agent == id))
            .collect();
        asks.sort_by_key(|q| match q.kind {
            AskKind::Approval => (0, q.expires.unwrap_or(q.at)),
            AskKind::Ask => (1, q.at),
        });
        asks
    }

    /// How many asks and approvals of `agent` wait on the person. Live,
    /// Prefrontal counts its asks, which may be more than the app holds; a
    /// count below the asks the app holds for it is taken as the asks held,
    /// since each of those waits on the person whatever the count says.
    /// Approval cards come from cingulate, so they are counted as listed.
    /// Without a count from Prefrontal, everything listed counts. A question
    /// the person kept for later doesn't count: they chose to answer it
    /// later, so it doesn't wait on them now.
    pub fn needs(&self, agent: &str) -> usize {
        let listed = |kind: AskKind, kept: bool| {
            self.asks
                .iter()
                .filter(|q| q.agent == agent && q.kind == kind && q.kept.is_some() == kept)
                .count()
        };
        let pending = self.agent(agent).and_then(|a| a.pending);
        need(
            pending,
            listed(AskKind::Ask, false),
            listed(AskKind::Ask, true),
            listed(AskKind::Approval, false),
        )
    }

    /// [`Self::needs`] for every Alfonso, by id, from one pass over the asks.
    /// Drawing the rail, its order or its counts asks this for every Alfonso,
    /// and asking each one in turn reads every ask once per Alfonso, on every
    /// frame.
    pub fn need_counts(&self) -> HashMap<&str, usize> {
        self.count_waiting(true)
    }

    /// The count of ordinary asks for each Alfonso, including asks counted
    /// by Prefrontal but not yet listed in the app.
    pub fn ask_counts(&self) -> HashMap<&str, usize> {
        self.count_waiting(false)
    }

    fn count_waiting(&self, include_approvals: bool) -> HashMap<&str, usize> {
        // Asks waiting, asks kept for later, and approvals, by Alfonso.
        let mut listed: HashMap<&str, (usize, usize, usize)> = HashMap::new();
        for q in &self.asks {
            let (asks, kept, approvals) = listed.entry(q.agent.as_str()).or_default();
            match q.kind {
                AskKind::Ask if q.kept.is_some() => *kept += 1,
                AskKind::Ask => *asks += 1,
                AskKind::Approval if include_approvals => *approvals += 1,
                AskKind::Approval => {}
            }
        }
        self.agents
            .iter()
            .map(|a| {
                let (asks, kept, approvals) =
                    listed.get(a.id.as_str()).copied().unwrap_or_default();
                (a.id.as_str(), need(a.pending, asks, kept, approvals))
            })
            .collect()
    }

    /// How many asks and approvals wait on the person: every Alfonso's, and
    /// those from no Alfonso. Questions kept for later don't count.
    pub fn needs_total(&self) -> usize {
        let counts = self.need_counts();
        let unplaced = self
            .asks
            .iter()
            .filter(|q| q.kept.is_none() && !counts.contains_key(q.agent.as_str()))
            .count();
        counts.values().sum::<usize>() + unplaced
    }

    /// Everything that waits for an answer in Asks, including ordinary asks
    /// from no Alfonso. Approvals are counted by their own panel. Questions
    /// kept for later stay listed but don't count: they don't wait on the
    /// person now.
    pub fn asks_total(&self) -> usize {
        let counts = self.ask_counts();
        let unplaced = self
            .asks
            .iter()
            .filter(|q| {
                q.kind == AskKind::Ask && q.kept.is_none() && !counts.contains_key(q.agent.as_str())
            })
            .count();
        counts.values().sum::<usize>() + unplaced
    }

    /// The asks and approval cards the app holds, by Alfonso: Alfonsos with
    /// cards in most-needed-first order, approvals by deadline and ordinary
    /// asks in `order`, then the cards from no Alfonso under `None`. Live, an
    /// Alfonso's count from Prefrontal can include asks not yet listed here.
    pub fn needs_by_alfonso(&self, order: NeedsOrder) -> Vec<(Option<&Agent>, Vec<&Ask>)> {
        let mut groups: Vec<(Option<&Agent>, Vec<&Ask>)> = self
            .by_need()
            .into_iter()
            .map(|agent| (Some(agent), self.open_asks(Some(&agent.id))))
            .filter(|(_, asks)| !asks.is_empty())
            .collect();
        let unplaced: Vec<&Ask> = self
            .open_asks(None)
            .into_iter()
            .filter(|q| self.agent(&q.agent).is_none())
            .collect();
        if !unplaced.is_empty() {
            groups.push((None, unplaced));
        }
        for (_, asks) in &mut groups {
            // Only ordinary asks reverse: approvals keep their deadline order
            // so changing the reading order never hides an imminent expiry.
            if order == NeedsOrder::NewestFirst {
                let first_ask = asks.partition_point(|q| q.kind == AskKind::Approval);
                asks[first_ask..].reverse();
            }
        }
        groups
    }

    /// The asks and approval cards the app holds, in the order the Needs pane
    /// shows them and its arrow keys move through them.
    pub fn needs_in_order(&self, order: NeedsOrder) -> Vec<&Ask> {
        self.needs_by_alfonso(order)
            .into_iter()
            .flat_map(|(_, asks)| asks)
            .collect()
    }

    /// The Asks page keeps the fleet's Alfonso order but drops approvals
    /// and any group left without a listed ask.
    pub fn asks_by_alfonso(&self, order: NeedsOrder) -> Vec<(Option<&Agent>, Vec<&Ask>)> {
        let mut groups = self.needs_by_alfonso(order);
        groups.retain_mut(|(_, asks)| {
            asks.retain(|ask| ask.kind == AskKind::Ask);
            !asks.is_empty()
        });
        groups
    }

    pub fn asks_in_order(&self, order: NeedsOrder) -> Vec<&Ask> {
        self.asks_by_alfonso(order)
            .into_iter()
            .flat_map(|(_, asks)| asks)
            .collect()
    }

    /// Every Alfonso, most in need of the person first: by asks waiting, then
    /// working before waiting before idle, then the most recent change, then
    /// by name, so Alfonsos alike in all else keep one order.
    pub fn by_need(&self) -> Vec<&Agent> {
        let mut agents: Vec<&Agent> = self.agents.iter().collect();
        let rank = |s: AgentState| match s {
            AgentState::Working => 0,
            AgentState::Waiting => 1,
            AgentState::Idle | AgentState::Paused => 2,
            AgentState::Unknown => 3,
        };
        let counts = self.need_counts();
        let needs = |a: &Agent| counts.get(a.id.as_str()).copied().unwrap_or(0);
        agents.sort_by(|a, b| {
            needs(b)
                .cmp(&needs(a))
                .then(rank(a.state).cmp(&rank(b.state)))
                .then(b.since.cmp(&a.since))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        agents
    }

    pub fn mood(&self, agent: &Agent) -> Mood {
        if agent.place.as_ref().is_some_and(Place::is_archived) {
            return Mood::Sleepy;
        }
        if agent.state == AgentState::Working {
            return Mood::Working;
        }
        if self.needs(&agent.id) > 0 {
            return Mood::Waiting;
        }
        if agent.state == AgentState::Paused {
            return Mood::Sleepy;
        }
        // `since` is 0 when no time is known, which says nothing about how
        // long the Alfonso has been still.
        if agent.since != 0 && self.now - agent.since > DAY_MS {
            return Mood::Sleepy;
        }
        let items: Vec<&Item> = self
            .board(&agent.id)
            .iter()
            .flat_map(|l| &l.items)
            .collect();
        let active = items.iter().any(|i| i.state == ItemState::Active);
        // A wait that has ended leaves nothing to wait for.
        let blocked_on_others = items.iter().any(|i| {
            i.state == ItemState::Blocked
                && i.wait.as_ref().is_some_and(|w| !w.ended && w.on != "you")
        });
        if !active && blocked_on_others {
            Mood::Blocked
        } else {
            Mood::Neutral
        }
    }
}

fn shift_times(value: &mut Value, delta: i64) {
    match value {
        Value::Object(map) => {
            for (key, field) in map.iter_mut() {
                match field.as_i64() {
                    Some(ms) if TIME_FIELDS.contains(&key.as_str()) => *field = (ms + delta).into(),
                    _ => shift_times(field, delta),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| shift_times(item, delta)),
        _ => {}
    }
}

/// A compact token count: below 1,000 as it is, and thousands, millions and
/// billions with k, m and b, such as "870", "12k", "1.2m" or "2.3b". A count
/// that rounds to a thousand of one unit reads as one of the next: 999,999 is
/// "1m", not "1000k".
pub fn tokens(n: f64) -> String {
    match n {
        n if n >= 999.95e6 => format!("{:.1}b", n / 1e9).replace(".0b", "b"),
        n if n >= 999.5e3 => format!("{:.1}m", n / 1e6).replace(".0m", "m"),
        n if n >= 999.5 => format!("{:.0}k", n / 1e3),
        n => format!("{n:.0}"),
    }
}

/// A share as a whole percentage, such as "98%". A share short of either end
/// never rounds onto it: 0.3% reads "<1%", not "0%", so a memory that holds
/// a little of the context or a quota with a little left never reads as
/// none, and 99.6% reads ">99%", not "100%", so a cache hit rate with a miss
/// in it never reads as perfect. A share past the whole, such as a context
/// over its window, shows as it is, or ">100%" if the excess would round away.
pub fn percent(share: f64) -> String {
    let value = share * 100.;
    if value > 0. && value < 0.5 {
        "<1%".into()
    } else if value == 0.5 {
        // Half-to-even formatting would show zero for this nonzero share.
        "1%".into()
    } else if (99.5..100.).contains(&value) {
        ">99%".into()
    } else if share > 1. && value <= 100.5 {
        ">100%".into()
    } else {
        format!("{value:.0}%")
    }
}

/// A cache share always has one decimal, without rounding a partial hit to
/// either none or all. Other percentages retain their whole-number format.
pub fn cache_percent(share: f64) -> String {
    let value = share * 100.;
    let value = if share > 0. && share < 1. {
        value.clamp(0.1, 99.9)
    } else {
        value
    };
    format!("{value:.1}%")
}

#[cfg(test)]
mod cache_percent_tests {
    #[test]
    fn cache_percent_keeps_one_decimal_without_false_none_or_all() {
        assert_eq!(super::cache_percent(0.9996), "99.9%");
        assert_eq!(super::cache_percent(1.), "100.0%");
        assert_eq!(super::cache_percent(0.0004), "0.1%");
        assert_eq!(super::cache_percent(0.), "0.0%");
        assert_eq!(super::cache_percent(0.97), "97.0%");
    }
}

/// A whole number with thousands separators, such as "313,000".
pub fn number(n: f64) -> String {
    let digits = format!("{:.0}", n.abs());
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0. { format!("-{out}") } else { out }
}

pub use crate::clock::{clock, clock_seconds, day, written_at, written_at_seconds};

/// How many days before `now` the day of `then` is on the calendar of
/// `zone`: 1 for any time yesterday, whether that is 2 hours ago or 40.
pub fn calendar_days(now: i64, then: i64, zone: Zone) -> i64 {
    match (zone.at(now), zone.at(then)) {
        (Some(now), Some(then)) => (now.date_naive() - then.date_naive()).num_days(),
        _ => (now - then) / 86_400_000,
    }
}

/// When a card's last activity happened: how long ago in the last 24 hours,
/// then by the calendar, and as a local date once a month has passed.
pub fn last_activity(now: i64, then: i64, zone: Zone) -> String {
    let seconds = (now - then).max(0) / 1000;
    match seconds {
        s if s < 60 => return "just now".into(),
        s if s < 3_600 => return format!("{} min ago", s / 60),
        s if s < 86_400 => return format!("{} h ago", s / 3_600),
        _ => {}
    }
    match calendar_days(now, then, zone) {
        // A day an hour longer than 24, when the clocks go back.
        ..=0 => format!("{} h ago", seconds / 3_600),
        1 => "yesterday".into(),
        days if days < 7 => format!("{days} days ago"),
        days if days < 14 => "last week".into(),
        days if days < 30 => format!("{} weeks ago", days / 7),
        _ => day(then, zone),
    }
}

/// A short age such as "4m", "3h" or "2d", or "now" under a minute. For a
/// label that already reads as a time; in a sentence, use [`ago_phrase`] or
/// [`left_phrase`], which word the first minute properly.
pub fn ago(now: i64, then: i64) -> String {
    let seconds = (now - then).max(0) / 1000;
    match seconds {
        s if s < 60 => "now".into(),
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86_400),
    }
}

/// How long ago `then` was, as a phrase: "4m ago", or "just now".
pub fn ago_phrase(now: i64, then: i64) -> String {
    match ago(now, then).as_str() {
        "now" => "just now".into(),
        short => format!("{short} ago"),
    }
}

/// How long remains until `until`, or "Expired" once the deadline is reached.
pub fn left_phrase(until: i64, now: i64) -> String {
    if until <= now {
        return "Expired".into();
    }
    match ago(until, now).as_str() {
        "now" => "under 1m left".into(),
        short => format!("{short} left"),
    }
}

#[cfg(test)]
mod mood_tests {
    use super::*;

    const NOW: i64 = 1_760_000_000_000;

    /// An Alfonso with nothing waiting on the person and no board.
    fn quiet(model: &Model) -> Agent {
        let mut agent = model.agents[0].clone();
        agent.id = "agent_quiet".into();
        agent.state = AgentState::Unknown;
        agent
    }

    #[test]
    fn sleepy_needs_a_known_time_over_a_day_old() {
        let model = Model::sample(NOW);
        let mut agent = quiet(&model);
        agent.since = 0;
        assert_eq!(model.mood(&agent), Mood::Neutral, "no time is known");
        agent.since = NOW - DAY_MS - 1;
        assert_eq!(model.mood(&agent), Mood::Sleepy);
        agent.since = NOW - DAY_MS + 1;
        assert_eq!(model.mood(&agent), Mood::Neutral);
    }
}

#[cfg(test)]
mod chip_tests {
    use super::{harness_name, until_phrase};

    #[test]
    fn a_legacy_sleep_has_its_own_time_and_dnd_still_says_when_it_ends() {
        use super::{Agent, DndLayer};
        let mut agent: Agent = serde_json::from_value(serde_json::json!({
            "id": "a", "tint": "", "project": "", "harness": "", "status": "",
            "accent": "", "model": "", "mc": false, "state": "idle", "since": 0
        }))
        .unwrap();
        let hold = DndLayer::until;
        assert!(
            agent.dnd_chip(0, crate::clock::Zone::Local).is_none(),
            "no hold, no chip"
        );
        agent.dnd = vec![hold("user_agent", 5_000), hold("agent_self", 9_000)];
        let (last, said) = agent.dnd_chip(1_000, crate::clock::Zone::Local).unwrap();
        assert_eq!(last.layer, "agent_self", "the hold that ends last");
        assert!(said.starts_with("until "), "{said}");
        agent.dnd.push(hold("move_hold", 2_000));
        assert_eq!(
            agent.dnd_chip(1_000, crate::clock::Zone::Utc).unwrap().1,
            "00:00"
        );
        assert_eq!(
            agent.sleep().unwrap().words(crate::clock::Zone::Utc),
            "asleep until 00:00"
        );
        // A hold with no end outlasts every timed one, and still has a chip.
        agent.dnd = vec![
            hold("agent_self", i64::MAX - 1),
            DndLayer {
                layer: "move_hold".into(),
                until_ms: None,
                held_by: Vec::new(),
            },
        ];
        assert_eq!(agent.dnd_until().unwrap().layer, "move_hold");
        assert_eq!(
            agent.dnd_chip(1_000, crate::clock::Zone::Local).unwrap().1,
            ""
        );
    }

    #[test]
    fn dnd_sleep_chip_picks_the_claim_not_the_last_deadline() {
        use super::{DndLayer, HoldClaim};
        use crate::clock::Zone;
        let mut agent = crate::dnd::test_agent();
        agent.dnd = vec![DndLayer::until("user_agent", 9_000_000)];
        let mut sleep = DndLayer::until("move_hold", 8_000_000);
        for (claim, until_ms, chip, words) in [
            ("future", Some(7_200_000), "02:00", "asleep"),
            ("move", Some(3_600_000), "01:00", "moving"),
            (
                "restart",
                Some(60_000),
                "00:01",
                "paused while CortexKit restarts, until 00:01",
            ),
            ("person", None, "", "asleep until you wake it"),
        ] {
            sleep.held_by.push(HoldClaim {
                claim: claim.into(),
                until_ms,
            });
            agent.dnd.truncate(1);
            agent.dnd.push(sleep.clone());
            let (layer, said) = agent.dnd_chip(0, Zone::Utc).unwrap();
            assert_eq!(layer.layer, "move_hold");
            assert_eq!(said, chip);
            assert_eq!(agent.sleep().unwrap().words(Zone::Utc), words);
        }
    }

    #[test]
    fn the_computer_chip_follows_entorhinal_s_claim_and_the_session() {
        use super::{Agent, Moving, Place};
        let mut agent: Agent = serde_json::from_value(serde_json::json!({
            "id": "a", "tint": "", "project": "", "harness": "opencode2", "status": "",
            "accent": "", "model": "", "mc": false, "state": "idle", "since": 0
        }))
        .unwrap();
        let place = |status: &str, holder: Option<&str>| Place {
            agent_id: "a".into(),
            status: status.into(),
            holder_name: holder.map(str::to_string),
            holder_box: None,
            archive_id: None,
            archived_on: None,
            archived_on_name: None,
            stale: false,
            moving: None,
        };
        let words = |agent: &Agent, here| agent.computer_chip(here).unwrap().0;
        assert!(agent.computer_chip(None).is_none(), "no answer, no chip");
        agent.place = Some(place("held_here", None));
        assert_eq!(
            words(&agent, None),
            None,
            "this computer shows the icon alone"
        );
        assert_eq!(
            agent.computer_chip(Some("Studio")).unwrap().1,
            "Lives on Studio, this computer.",
            "this computer by its name once known"
        );
        agent.place = Some(place("unclaimed", None));
        assert!(
            agent.computer_chip(Some("Studio")).is_none(),
            "a session with no claim names no computer"
        );
        agent.harness = String::new();
        assert_eq!(words(&agent, None).as_deref(), Some("Not running"));
        agent.place = Some(place("held_elsewhere", Some("Other machine")));
        assert_eq!(words(&agent, None).as_deref(), Some("Other machine"));
        agent.place.as_mut().unwrap().stale = true;
        assert!(
            agent
                .computer_chip(None)
                .unwrap()
                .1
                .contains("Not confirmed")
        );
        agent.place.as_mut().unwrap().moving = Some(Moving {
            side: "source".into(),
            peer: None,
            peer_name: Some("Other machine".into()),
        });
        assert_eq!(
            words(&agent, None).as_deref(),
            Some("Moving to Other machine")
        );
    }

    #[test]
    fn harnesses_are_named_as_the_person_knows_them() {
        assert_eq!(harness_name("opencode2"), "OpenCode 2");
        assert_eq!(harness_name("opencode"), "OpenCode");
        assert_eq!(harness_name("pi"), "Pi");
        assert_eq!(harness_name("antigravity"), "Antigravity");
        assert_eq!(harness_name("broca"), "Model Runner");
        assert_eq!(harness_name("hermes"), "hermes", "an unknown one as it is");
        assert_eq!(harness_name(""), "");
    }

    #[test]
    fn a_hold_ending_today_shows_its_time_and_a_later_one_its_day() {
        use chrono::{Local, TimeZone as _};
        let at = |d: u32, h: u32, m: u32| {
            Local
                .with_ymd_and_hms(2026, 11, d, h, m, 0)
                .unwrap()
                .timestamp_millis()
        };
        assert_eq!(
            until_phrase(at(5, 22, 40), at(5, 21, 0), crate::clock::Zone::Local),
            "until 22:40"
        );
        assert_eq!(
            until_phrase(at(6, 9, 0), at(5, 21, 0), crate::clock::Zone::Local),
            "until 6 Nov"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "yesterday" is the day before on the calendar, not a day's length ago:
    /// on Wednesday evening, Monday at 23:00 is two days ago.
    #[test]
    fn last_activity_counts_days_by_the_calendar() {
        use chrono::TimeZone;
        let at = |day, hour| {
            chrono::Utc
                .with_ymd_and_hms(2026, 12, day, hour, 0, 0)
                .unwrap()
                .timestamp_millis()
        };
        let wednesday = at(23, 22);
        for (then, said) in [
            (at(23, 1), "21 h ago"),
            (at(22, 23), "23 h ago"),
            (at(22, 21), "yesterday"),
            (at(22, 0), "yesterday"),
            (at(21, 23), "2 days ago"),
            (at(17, 0), "6 days ago"),
            (at(16, 23), "last week"),
            (at(10, 0), "last week"),
            (at(9, 23), "2 weeks ago"),
        ] {
            assert_eq!(last_activity(wednesday, then, Zone::Utc), said);
        }
    }

    /// A project hire answers to the head it was hired under even when a
    /// workspace link names another. A supervisor the fleet lists is named
    /// as the fleet names it; a workspace head it doesn't list, from its
    /// link; a project head it doesn't list, not at all.
    #[test]
    fn the_project_supervisor_wins_and_is_named_where_known() {
        use crate::wire::reporting::ReportLink;

        let mut model = Model::sample(0);
        let (listed, other) = (model.agents[0].id.clone(), model.agents[1].id.clone());
        let link = |id: &str| ReportLink {
            agent_id: id.into(),
            name: "Ocean head".into(),
        };
        model.agents[2].reporting.reports_to = Some(link(&other));
        assert_eq!(model.agents[2].supervisor(), Some(other.as_str()));
        model.agents[2].project_supervisor = Some(listed.clone());
        assert_eq!(model.agents[2].supervisor(), Some(listed.as_str()));
        assert_eq!(
            model.supervisor_name(&model.agents[2]),
            Some(listed.as_str()),
            "the fleet's own name"
        );
        model.agents[2].project_supervisor = None;
        model.agents[2].reporting.reports_to = Some(link("unlisted"));
        assert_eq!(model.supervisor_name(&model.agents[2]), Some("Ocean head"));
        model.agents[2].project_supervisor = Some("unlisted-hire-head".into());
        assert_eq!(model.supervisor_name(&model.agents[2]), None);
        model.agents[2].project_supervisor = Some(model.agents[2].id.clone());
        assert_eq!(
            model.agents[2].supervisor(),
            None,
            "a link to itself is no link"
        );
    }

    /// A lane folds into Later only while every unfinished item is blocked on
    /// a date Prefrontal derived from its wait and more than a day off; it
    /// comes back with a pending item, a nearer date, or a date the agent set.
    #[test]
    fn a_lane_waiting_only_on_far_dates_goes_last() {
        const HOUR: i64 = 60 * 60 * 1000;
        let item = |state: ItemState, eta: Option<i64>, from_wait: bool| Item {
            text: "t".into(),
            state,
            wait: None,
            eta,
            id: None,
            eta_from_wait: from_wait,
            follow_up: None,
        };
        let lane = |id: &str, items: Vec<Item>| Lane {
            id: id.into(),
            title: id.into(),
            status: String::new(),
            items,
        };
        let now = 1_000 * HOUR;
        let far = |at: i64| item(ItemState::Blocked, Some(now + at * HOUR), true);
        let waiting = lane(
            "waiting",
            vec![far(72), far(30), item(ItemState::Done, None, false)],
        );
        assert_eq!(
            waiting.later(now),
            Some(now + 30 * HOUR),
            "the earliest date"
        );
        assert_eq!(lane("near", vec![far(72), far(20)]).later(now), None);
        assert_eq!(
            lane(
                "set",
                vec![item(ItemState::Blocked, Some(now + 72 * HOUR), false)]
            )
            .later(now),
            None,
            "a date the Fonso set doesn't fold"
        );
        assert_eq!(
            lane("busy", vec![far(72), item(ItemState::Pending, None, false)]).later(now),
            None
        );
        assert_eq!(
            lane("done", vec![item(ItemState::Done, None, false)]).later(now),
            None
        );

        // A question's date says when its agent goes on without an answer.
        // Until then the person can give one, unless they kept it for later.
        let asked = |on: &str, kept: bool, ended: bool, root: Option<bool>| {
            let mut asked = far(72);
            asked.wait = Some(Wait {
                on: on.into(),
                at: now,
                reference: None,
                ended,
                ended_at: None,
                agent: None,
                name: None,
                removed: false,
                root: root.map(|kept| WaitRoot {
                    end: WaitEnd::Ask {
                        id: "ask_1".into(),
                        asker: None,
                        kept,
                    },
                    at: None,
                }),
                kept,
            });
            lane("asked", vec![asked, far(48)]).later(now)
        };
        assert_eq!(asked("you", false, false, None), None, "an open question");
        let first = Some(now + 48 * HOUR);
        assert_eq!(asked("you", true, false, None), first, "kept for later");
        assert_eq!(asked("you", false, true, None), first, "answered");
        assert_eq!(asked("agent_y", false, false, Some(false)), None, "a chain");
        assert_eq!(asked("agent_y", false, false, Some(true)), first);

        let mut model = Model::sample(0);
        model.now = now;
        model.boards.insert(
            "agent_x".into(),
            vec![
                waiting,
                lane("busy", vec![item(ItemState::Active, None, false)]),
            ]
            .into(),
        );
        let order: Vec<String> = model
            .board_shown("agent_x")
            .into_iter()
            .map(|lane| lane.id)
            .collect();
        assert_eq!(order, ["busy", "waiting"]);
    }

    /// Only the Alfonsos whose parts differ count as changed, and an ask
    /// that names no Alfonso counts as the empty name.
    #[test]
    fn a_change_names_only_the_alfonsos_it_touches() {
        let before = Model::sample(0);
        let same = Model::sample(0);
        assert!(same.changed_since(&before).is_empty());
        let mut after = Model::sample(0);
        let first = after.agents[0].id.clone();
        after.boards.entry(first.clone()).or_default().clear();
        let mut ask = after.asks[0].clone();
        ask.agent = String::new();
        ask.id = "nobodys".into();
        after.asks.push(ask);
        let changed = after.changed_since(&before);
        assert!(changed.contains(&first), "{changed:?}");
        assert!(changed.contains(""), "{changed:?}");
        assert_eq!(changed.len(), 2, "{changed:?}");
    }

    /// The note names the parts Prefrontal couldn't read, in the person's
    /// words, and there is none when every part was read.
    #[test]
    fn the_note_names_the_parts_core_couldnt_read() {
        let mut agent = Model::sample(0).agents[0].clone();
        assert_eq!(agent.unreadable_note(), None);
        agent.unreadable = vec!["board".into()];
        assert_eq!(
            agent.unreadable_note().as_deref(),
            Some("Agent Coordination couldn\u{2019}t read its board just now.")
        );
        agent.unreadable = vec!["board".into(), "asks".into(), "work".into()];
        assert_eq!(
            agent.unreadable_note().as_deref(),
            Some(
                "Agent Coordination couldn\u{2019}t read its board, asks and running work just now."
            )
        );
        // A part this app doesn't know isn't named.
        agent.unreadable = vec!["timeline".into()];
        assert_eq!(agent.unreadable_note(), None);
    }

    #[test]
    fn the_sample_loads_and_its_times_follow_the_real_now() {
        let then = serde_json::from_str::<Value>(SAMPLE).unwrap()["now"]
            .as_i64()
            .unwrap();
        let later = Model::sample(then + 1000 * DAY_MS);
        let earlier = Model::sample(then);
        assert_eq!(later.agents.len(), 10);
        for (a, b) in later.agents.iter().zip(&earlier.agents) {
            // Ages stay the same: each time moved by exactly the change of now.
            assert_eq!(later.now - a.since, earlier.now - b.since, "{}", a.id);
        }
    }

    #[test]
    fn a_wait_on_an_answered_ask_ends_before_the_board_is_read_again() {
        let wait = |ask: &str| Wait {
            on: "you".into(),
            at: 0,
            reference: Some(format!("ask:{ask}")),
            ended: false,
            ended_at: None,
            agent: None,
            name: None,
            removed: false,
            root: None,
            kept: false,
        };
        let item = |ask: &str| Item {
            text: format!("Waits on {ask}"),
            state: ItemState::Blocked,
            wait: Some(wait(ask)),
            eta: None,
            id: None,
            eta_from_wait: false,
            follow_up: None,
        };
        // An item waiting on another Alfonso whose chain ends at the
        // answered ask.
        let mut chained = item("other");
        chained.wait.as_mut().unwrap().on = "Milo".into();
        chained.wait.as_mut().unwrap().root = Some(WaitRoot {
            end: WaitEnd::Ask {
                id: "answered".into(),
                asker: None,
                kept: false,
            },
            at: None,
        });
        let mut model = Model::sample(0);
        model.boards.insert(
            "agent_x".into(),
            vec![Lane {
                id: "ln".into(),
                title: "Lane".into(),
                status: String::new(),
                items: vec![item("answered"), item("open"), chained],
            }]
            .into(),
        );
        let read = model.boards["agent_x"].clone();
        model.end_answered_waits(|_| false);
        model.mark_kept_waits();
        assert!(
            model.boards["agent_x"].same(&read),
            "a board whose waits all stand is still the one that was read"
        );
        model.end_answered_waits(|id| id == "answered");
        let items = &model.board("agent_x")[0].items;
        assert!(
            !items[0].on_you(),
            "the answered ask still waits on the person"
        );
        assert!(
            items[1].on_you(),
            "an open ask stopped waiting on the person"
        );
        assert_eq!(
            items[2].wait.as_ref().unwrap().root,
            None,
            "a chain still ends at an answered ask"
        );
    }

    /// A question the person keeps for later stays listed, but no longer
    /// waits on them: it leaves every count of what waits on the person, and
    /// a board item waiting on it, directly or at the end of a chain, says
    /// so. Stopping keeping it brings it back.
    #[test]
    fn a_question_kept_for_later_leaves_the_counts_and_marks_its_waits() {
        let mut model = Model::sample(0);
        let ask = model
            .asks
            .iter()
            .find(|ask| ask.kind == AskKind::Ask)
            .expect("the sample holds a question")
            .clone();
        let wait = Wait {
            on: "you".into(),
            at: 0,
            reference: Some(format!("ask:{}", ask.id)),
            ended: false,
            ended_at: None,
            agent: None,
            name: None,
            removed: false,
            root: None,
            kept: false,
        };
        let chained = Wait {
            on: "Milo".into(),
            reference: Some("item:Milo/it_1".into()),
            root: Some(WaitRoot {
                end: WaitEnd::Ask {
                    id: ask.id.clone(),
                    asker: Some(ask.agent.clone()),
                    kept: false,
                },
                at: None,
            }),
            ..wait.clone()
        };
        let item = |wait: Wait| Item {
            text: "An item".into(),
            state: ItemState::Blocked,
            wait: Some(wait),
            eta: None,
            id: None,
            eta_from_wait: false,
            follow_up: None,
        };
        model.boards.insert(
            "agent_x".into(),
            vec![Lane {
                id: "ln".into(),
                title: "Lane".into(),
                status: String::new(),
                items: vec![item(wait), item(chained)],
            }]
            .into(),
        );
        let (needs, total, asks) = (
            model.needs(&ask.agent),
            model.needs_total(),
            model.asks_total(),
        );
        let rail = model.need_counts()[ask.agent.as_str()];
        assert_eq!(rail, needs);

        let held = model.asks.iter_mut().find(|q| q.id == ask.id).unwrap();
        held.kept = Some(KeptForLater {
            note: Some("Waits on the pricing decision.".into()),
            at: None,
        });
        model.mark_kept_waits();
        assert_eq!(model.needs(&ask.agent), needs - 1);
        assert_eq!(model.need_counts()[ask.agent.as_str()], rail - 1);
        assert_eq!(model.needs_total(), total - 1);
        assert_eq!(model.asks_total(), asks - 1);
        assert!(
            model.open_asks(None).iter().any(|q| q.id == ask.id),
            "a kept question left the list of open asks"
        );
        let items = &model.board("agent_x")[0].items;
        assert!(
            !items[0].on_you(),
            "a kept question still waits on the person"
        );
        assert!(items[0].wait.as_ref().unwrap().kept);
        assert!(matches!(
            items[1].wait.as_ref().unwrap().root,
            Some(WaitRoot {
                end: WaitEnd::Ask { kept: true, .. },
                ..
            })
        ));

        // Prefrontal's count of the Alfonso's asks takes in the kept one.
        let listed = model
            .asks
            .iter()
            .filter(|q| q.agent == ask.agent && q.kind == AskKind::Ask)
            .count() as u64;
        let agent = model.agents.iter_mut().find(|a| a.id == ask.agent).unwrap();
        agent.pending = Some(listed + 2);
        assert_eq!(model.needs(&ask.agent), needs - 1 + 2);

        model.asks.iter_mut().find(|q| q.id == ask.id).unwrap().kept = None;
        model.mark_kept_waits();
        assert_eq!(model.needs(&ask.agent), needs + 2);
        assert!(model.board("agent_x")[0].items[0].on_you());
    }

    #[test]
    fn lanes_and_running_work_come_from_core_else_from_what_the_app_holds() {
        let mut model = Model::sample(0);
        let id = model
            .agents
            .iter()
            .find(|a| !model.board(&a.id).is_empty())
            .unwrap()
            .id
            .clone();
        let agent = model.agent(&id).unwrap().clone();
        // The sample's board, summed: every item counted once by its state.
        let summed = model.lane_counts(&agent);
        let items: usize = model.board(&id).iter().map(|l| l.items.len()).sum();
        let counted: u32 = summed
            .iter()
            .map(|l| l.pending + l.active + l.blocked + l.done)
            .sum();
        assert_eq!(counted as usize, items);
        assert_eq!(summed.len(), model.board(&id).len());
        // Prefrontal's summary wins over the board the app holds.
        let core = vec![LaneCount {
            title: "From core".into(),
            done: 2,
            ..LaneCount::default()
        }];
        let mut summarised = agent.clone();
        summarised.lanes = Some(core.clone());
        assert_eq!(model.lane_counts(&summarised), core);
        // Running work: Prefrontal's count wins; live without one is unknown,
        // not none; the sample counts its work list.
        summarised.running = Some(Running {
            masons: 2,
            ..Running::default()
        });
        assert_eq!(model.running(&summarised).map(|r| r.masons), Some(2));
        assert!(model.running(&agent).is_some());
        model.source = Source::Live;
        assert_eq!(model.running(&agent), None);
    }

    #[test]
    fn needs_group_by_alfonso_neediest_first_with_unplaced_last() {
        let mut model = Model::sample(0);
        let mut stray = model.asks[0].clone();
        stray.id = "stray".into();
        stray.agent = String::new();
        model.asks.push(stray);
        let groups = model.needs_by_alfonso(NeedsOrder::OldestFirst);
        let ids: Vec<Option<&str>> = groups
            .iter()
            .map(|(agent, _)| agent.map(|a| a.id.as_str()))
            .collect();
        let neediest: Vec<Option<&str>> = model
            .by_need()
            .into_iter()
            .filter(|a| !model.open_asks(Some(&a.id)).is_empty())
            .map(|a| Some(a.id.as_str()))
            .chain([None])
            .collect();
        assert_eq!(ids, neediest, "Fonsos by need, then what comes from none");
        assert_eq!(
            groups
                .last()
                .unwrap()
                .1
                .iter()
                .map(|q| q.id.as_str())
                .collect::<Vec<_>>(),
            ["stray"]
        );
        // The flat order is the groups' order, which the arrow keys follow.
        let flat: Vec<&str> = model
            .needs_in_order(NeedsOrder::OldestFirst)
            .iter()
            .map(|q| q.id.as_str())
            .collect();
        let grouped: Vec<&str> = groups
            .iter()
            .flat_map(|(_, asks)| asks.iter().map(|q| q.id.as_str()))
            .collect();
        assert_eq!(flat, grouped);
        assert_eq!(
            model.needs_total(),
            model.asks.len(),
            "an ask from no Fonso still counts"
        );
    }

    /// An ask's card says the person's question waits on the agent, or that
    /// the agent replied since the ask was last open, from the thread's last
    /// entry and when the person last had the ask open.
    #[test]
    fn an_asks_thread_waits_then_replies_until_seen() {
        let mut ask = Model::sample(0).asks[0].clone();
        let entry = |who: &str, text: &str, at_ms: i64| ThreadEntry {
            who: who.into(),
            text: text.into(),
            at_ms,
            attachments: Vec::new(),
            delivered_ms: None,
        };
        assert_eq!(ask.thread_state(None), Thread::Quiet, "nothing asked");
        ask.thread.push(entry("user", "How does this fix it?", 10));
        assert_eq!(ask.thread_state(None), Thread::Waiting);
        assert_eq!(ask.thread_state(Some(10)), Thread::Waiting, "seen or not");
        ask.thread.push(entry("agent", "It quotes the code.", 20));
        assert_eq!(
            ask.thread_state(None),
            Thread::Replied("It quotes the code.".into()),
            "a reply never opened here"
        );
        assert_eq!(
            ask.thread_state(Some(10)),
            Thread::Replied("It quotes the code.".into()),
            "the ask was last open before the reply"
        );
        assert_eq!(
            ask.thread_state(Some(20)),
            Thread::Quiet,
            "the reply was seen"
        );
    }

    #[test]
    fn needs_order_reverses_only_asks_and_flattening_matches_groups() {
        let mut model = Model::sample(0);
        let template = model.asks[0].clone();
        let agent = model.agents[0].id.clone();
        let other = model.agents[1].id.clone();
        model.asks = [
            ("new", agent.as_str(), AskKind::Ask, 30, None),
            (
                "later-approval",
                agent.as_str(),
                AskKind::Approval,
                0,
                Some(90),
            ),
            ("old", agent.as_str(), AskKind::Ask, 10, None),
            (
                "soon-approval",
                agent.as_str(),
                AskKind::Approval,
                1,
                Some(50),
            ),
            ("middle", agent.as_str(), AskKind::Ask, 20, None),
            ("other", other.as_str(), AskKind::Ask, 40, None),
            ("stray", "", AskKind::Ask, 50, None),
        ]
        .into_iter()
        .map(|(id, agent, kind, at, expires)| Ask {
            id: id.into(),
            agent: agent.into(),
            kind,
            at,
            expires,
            ..template.clone()
        })
        .collect();
        for (order, expected) in [
            (
                NeedsOrder::OldestFirst,
                ["soon-approval", "later-approval", "old", "middle", "new"],
            ),
            (
                NeedsOrder::NewestFirst,
                ["soon-approval", "later-approval", "new", "middle", "old"],
            ),
        ] {
            let groups = model.needs_by_alfonso(order);
            let own = groups
                .iter()
                .find(|(a, _)| a.is_some_and(|a| a.id == agent))
                .unwrap();
            assert_eq!(
                own.1.iter().map(|q| q.id.as_str()).collect::<Vec<_>>(),
                expected
            );
            let flattened: Vec<_> = groups
                .iter()
                .flat_map(|(_, asks)| asks.iter().map(|q| q.id.as_str()))
                .collect();
            assert_eq!(
                model
                    .needs_in_order(order)
                    .iter()
                    .map(|q| q.id.as_str())
                    .collect::<Vec<_>>(),
                flattened
            );
        }
        let group_ids = |order| {
            model
                .needs_by_alfonso(order)
                .into_iter()
                .map(|(a, _)| a.map(|a| a.id.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            group_ids(NeedsOrder::OldestFirst),
            group_ids(NeedsOrder::NewestFirst)
        );
    }

    #[test]
    fn live_an_alfonsos_need_is_cores_count_and_its_approval_cards() {
        let mut model = Model::sample(0);
        let agent = model.agents[0].id.clone();
        model.asks.retain(|q| q.agent != agent);
        model.agents[0].pending = Some(2);
        let mut card = model
            .asks
            .iter()
            .find(|q| q.kind == AskKind::Approval)
            .unwrap()
            .clone();
        card.agent = agent.clone();
        model.asks.push(card);
        assert_eq!(
            model.needs(&agent),
            3,
            "Prefrontal's two asks and one approval card"
        );
    }

    #[test]
    fn live_a_count_below_the_asks_held_counts_the_asks_held() {
        let mut model = Model::sample(0);
        let agent = model.agents[0].id.clone();
        model.asks.retain(|q| q.agent != agent);
        let ask = model
            .asks
            .iter()
            .find(|q| q.kind == AskKind::Ask)
            .unwrap()
            .clone();
        for id in ["one", "two"] {
            model.asks.push(Ask {
                id: id.into(),
                agent: agent.clone(),
                ..ask.clone()
            });
        }
        // Prefrontal says none wait, while the app holds two of its asks.
        model.agents[0].pending = Some(0);
        assert_eq!(model.needs(&agent), 2);
        assert_eq!(
            model.needs_total(),
            model.asks.len(),
            "every ask held is counted once"
        );
        // A count above the asks held is Prefrontal's, which knows asks
        // not listed.
        model.agents[0].pending = Some(5);
        assert_eq!(model.needs(&agent), 5);
    }

    #[test]
    fn the_counts_for_every_alfonso_match_asking_each_one() {
        let mut model = Model::sample(0);
        // Prefrontal's count above, below and without the asks held.
        model.agents[0].pending = Some(9);
        model.agents[1].pending = Some(0);
        model.agents[2].pending = None;
        let counts = model.need_counts();
        assert_eq!(counts.len(), model.agents.len());
        for agent in &model.agents {
            assert_eq!(
                counts[agent.id.as_str()],
                model.needs(&agent.id),
                "{}",
                agent.id
            );
        }
        assert!(counts.values().any(|n| *n > 0), "the sample holds asks");
    }

    #[test]
    fn approvals_come_before_asks_and_the_neediest_alfonso_first() {
        let sample = Model::sample(0);
        let asks = sample.open_asks(None);
        let first_ask = asks
            .iter()
            .position(|q| q.kind == AskKind::Ask)
            .unwrap_or(asks.len());
        assert!(
            asks[..first_ask]
                .iter()
                .all(|q| q.kind == AskKind::Approval)
        );
        assert!(asks[first_ask..].iter().all(|q| q.kind == AskKind::Ask));
        let order = sample.by_need();
        assert!(
            order
                .windows(2)
                .all(|w| sample.needs(&w[0].id) >= sample.needs(&w[1].id))
        );
    }

    #[test]
    fn numbers_read_the_way_the_panes_print_them() {
        assert_eq!(tokens(870.), "870");
        assert_eq!(tokens(313_000.), "313k");
        assert_eq!(tokens(1_000_000.), "1m");
        assert_eq!(tokens(1_250_000.), "1.2m");
        // Counts in the billions, as the Runs place's totals reach.
        assert_eq!(tokens(193_209_600_000.), "193.2b");
        assert_eq!(tokens(9_000_000_000.), "9b");
        // A count that rounds to a thousand of its unit takes the next one.
        for (count, words) in [
            (999.4, "999"),
            (999.6, "1k"),
            (999_499., "999k"),
            (999_500., "1m"),
            (999_999., "1m"),
            (999_949_999., "999.9m"),
            (999_950_000., "1b"),
            (999_999_999., "1b"),
        ] {
            assert_eq!(tokens(count), words, "{count} tokens");
        }
        assert_eq!(percent(0.982), "98%");
        assert_eq!(percent(0.), "0%");
        assert_eq!(percent(0.003), "<1%");
        assert_eq!(percent(0.996), ">99%");
        assert_eq!(percent(1.), "100%");
        assert_eq!(percent(1.05), "105%");
        assert_eq!(number(313_000.), "313,000");
        assert_eq!(number(999.), "999");
        assert_eq!(number(1_234_567.), "1,234,567");
    }

    #[test]
    fn whole_percent_reserves_zero_and_one_hundred_for_exact_shares() {
        for (share, expected) in [
            (0., "0%"),
            (0.00101010101010101, "<1%"),
            (0.00499, "<1%"),
            (0.005, "1%"),
            (0.0051, "1%"),
            (0.025, "2%"),
            (0.32, "32%"),
            (0.99499, "99%"),
            (0.995, ">99%"),
            (0.99999, ">99%"),
            (1., "100%"),
            (1.001, ">100%"),
            (1.005, ">100%"),
            (1.006, "101%"),
            (1.2, "120%"),
        ] {
            assert_eq!(percent(share), expected, "{share}");
        }
    }

    #[test]
    fn every_alfonso_with_magic_context_has_its_state_in_the_sample() {
        let sample = Model::sample(0);
        for agent in sample.agents.iter().filter(|a| a.mc) {
            let context = &sample.context[&agent.id];
            assert!(
                context
                    .parts
                    .iter()
                    .any(|p| p.kind == "compart" && p.count.is_some()),
                "{}",
                agent.id
            );
        }
    }

    #[test]
    fn ages_read_in_the_largest_whole_unit() {
        assert_eq!(ago(10_000, 0), "now");
        assert_eq!(ago(5 * 60_000, 0), "5m");
        assert_eq!(ago(3 * 3_600_000 + 1, 0), "3h");
        assert_eq!(ago(2 * DAY_MS, 0), "2d");
        assert_eq!(ago_phrase(10_000, 0), "just now");
        assert_eq!(ago_phrase(5 * 60_000, 0), "5m ago");
        assert_eq!(left_phrase(30_000, 0), "under 1m left");
        assert_eq!(left_phrase(5 * 60_000, 0), "5m left");
    }

    #[test]
    fn a_deadline_reads_expired_once_reached() {
        assert_eq!(left_phrase(1_000, 999), "under 1m left");
        assert_eq!(left_phrase(1_000, 1_000), "Expired");
        assert_eq!(left_phrase(1_000, 1_001), "Expired");
    }
}

/// An amount of money in nanos, such as "$1.23", "<$0.01" or "EUR 4.10".
pub fn money(currency: &str, nanos: i64) -> String {
    let sign = if nanos < 0 { "\u{2212}" } else { "" };
    let magnitude = nanos.unsigned_abs();
    let amount = magnitude as f64 / 1e9;
    let symbol = match currency {
        "USD" => "$".to_string(),
        other => format!("{other} "),
    };
    if amount > 0. && amount < 0.01 {
        return format!("{sign}<{symbol}0.01");
    }
    // The cents form reaches 1,000 at half a cent below it.
    let whole = if magnitude >= 999_995_000_000 {
        number(amount)
    } else {
        format!("{amount:.2}")
    };
    format!("{sign}{symbol}{whole}")
}

#[cfg(test)]
#[test]
fn money_groups_amounts_that_round_up_to_a_thousand() {
    assert_eq!(money("USD", 999_994_000_000), "$999.99");
    assert_eq!(money("USD", 999_995_000_000), "$1,000");
    assert_eq!(money("USD", 999_999_000_000), "$1,000");
    assert_eq!(money("USD", -999_995_000_000), "\u{2212}$1,000");
    assert_eq!(money("EUR", 999_995_000_000), "EUR 1,000");
    assert_eq!(money("USD", 9_999_999), "<$0.01");
}
