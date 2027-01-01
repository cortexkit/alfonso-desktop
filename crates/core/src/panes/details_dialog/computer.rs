//! The Computer row of an Alfonso's details dialog: the computer it lives
//! on, choosing another of the person's computers to move it to, the move's
//! steps while it runs, and how it ended. Fonsos and Projects runs the move
//! ([`crate::wire::agent_move`]); every press here authorises
//! exactly one of its operations, once, and the computer's own check (Touch
//! ID or the password) follows, as Entorhinal asks it every time.
//!
//! The row looks and reads like the move to another harness in the same
//! dialog ([`super::harness`]), whose step lines it shares.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::harness::{Mark, StepLine, Tone, WAITING};
use crate::computer_labels::{Called, Machines};
use crate::gate::Operation;
use crate::model::Place;
use crate::panes::approval_key;
use crate::panes::flows::module_name;
use crate::phrases::capitalized;
use crate::wire::agent_details::Request;
use crate::wire::agent_move::{
    self as wire, ABORT_STUCK, CONTRACT_VIOLATION, Failure, HELD_AS_FORK, Hold, Move,
    OPTIONAL_ABSENT, SOURCE, Started,
};
use crate::wire::archive::{Target, TargetReason, Targets};
use crate::wire::health::ModuleNames;

pub const COMPUTER: &str = "Computer";
pub const MOVE: &str = "Move to another computer…";
/// A shorter Move label fits beside the name of the paired computer.
pub const MOVE_THERE: &str = "Move…";
pub const THIS_COMPUTER: &str = "This computer";
pub const HINT: &str = "Computer";
pub const READING: &str = "Reading your computers…";
pub const UNREAD: &str = "The list of computers can’t be read right now.";
pub const NONE_ELSE: &str = "There’s no other computer to move it to.";
pub const NO_NAME: &str = "A computer with no name";
/// The other computer in a sentence, when it has no name.
const ANOTHER: &str = "another computer";
pub const CAN_TAKE: &str = "Paired · can take it";
pub const STOPPING: &str = "Stopping the move…";
pub const STOPPED: &str = "The move stopped";
pub const LOSSES: &str = "Moved with losses";

/// How long the dialog trusts Entorhinal's location watch to say when a
/// move changes. Past it, with no notice, the move is read every
/// [`POLL_EVERY`] while the dialog shows it.
pub const QUIET_FOR: Duration = Duration::from_secs(10);
pub const POLL_EVERY: Duration = Duration::from_secs(2);

mod paired;
pub use paired::{At, Link, NOT_STARTED, Origin, holder_tiles, sentence_from};
use paired::{Check, Found};

/// What this computer is called in the row's words. It is "this computer"
/// on every system: the app's words never name the kind of computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Here {
    pub place: &'static str,
}

impl Here {
    pub fn this() -> Self {
        Self {
            place: "this computer",
        }
    }
}

/* -------------------------------------------------------------- picking */

/// A computer the Alfonso may move to, as its tile names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    /// Its 32-hex member id, which the move names it by.
    pub member: String,
    pub name: String,
    /// "Paired · can take it", why it can't yet, or that it isn't connected.
    pub line: String,
    /// Greyed when Entorhinal says it can't read the Alfonso's data yet.
    /// That is advice only: the move checks again when it starts.
    pub enabled: bool,
    /// It could take the Alfonso but isn't connected: a move there waits until
    /// it is.
    pub away: bool,
    /// When a computer that isn't connected was last heard from, under `line`.
    pub heard: Option<String>,
    /// The modules that don't run there, by name: what they keep for the
    /// Alfonso goes along and waits there for them.
    pub waits_for: Vec<String>,
}

impl Tile {
    /// The computer isn't connected now, which `words` and `heard` say as its
    /// row in Computers does. One that can't take the Alfonso keeps its own
    /// reason.
    pub fn isnt_connected(&mut self, words: String, heard: Option<String>) {
        if self.enabled {
            self.line = words;
            self.away = true;
            self.heard = heard;
        }
    }

    /// What a screen reader says, with the computer's whole name `whole`.
    pub fn spoken(&self, whole: &str) -> String {
        let parts = [Some(whole), Some(&self.line), self.heard.as_deref()];
        let parts: Vec<&str> = parts.into_iter().flatten().collect();
        parts.join(", ")
    }
}

/// This computer's member id, where the places Entorhinal answered agree on
/// it: each Alfonso held here names this computer as its holder.
pub fn this_member<'a>(places: impl IntoIterator<Item = &'a Place>) -> Option<&'a str> {
    let mut here = places
        .into_iter()
        .filter(|place| !place.stale && place.status == "held_here")
        .filter_map(|place| place.holder_box.as_deref());
    let first = here.next()?;
    here.all(|other| other == first).then_some(first)
}

/// The computers an Alfonso may move to: every member Entorhinal lists but
/// this one, which is known by its member id or, until that is known, by
/// its name.
pub fn tiles(
    targets: &Targets,
    this_member: Option<&str>,
    this_name: Option<&str>,
    computers: &Machines<'_>,
    names: &ModuleNames,
) -> Vec<Tile> {
    let called = called(targets, computers);
    targets
        .targets
        .iter()
        .filter(|target| match this_member {
            Some(member) => target.box_id != member,
            None => this_name.is_none() || target.name.as_deref() != this_name,
        })
        .map(|target| Tile {
            member: target.box_id.clone(),
            name: tile_name(&called, target),
            line: if target.can_take {
                CAN_TAKE.into()
            } else {
                cannot_take(target, names)
            },
            enabled: target.can_take,
            away: false,
            heard: None,
            waits_for: waits_for(target, names),
        })
        .collect()
}

/// What each computer of `targets` is called, by member id.
fn called(targets: &Targets, computers: &Machines<'_>) -> BTreeMap<String, Called> {
    let targets = targets.targets.iter();
    computers.list(targets.map(|target| (target.box_id.as_str(), target.name.as_deref())))
}

fn tile_name(called: &BTreeMap<String, Called>, target: &Target) -> String {
    called
        .get(&target.box_id)
        .map_or(NO_NAME, Called::label)
        .to_owned()
}

/// The modules a computer that can take the Alfonso doesn't run, by name.
fn waits_for(target: &Target, names: &ModuleNames) -> Vec<String> {
    let mut modules: Vec<String> = Vec::new();
    for reason in target.reasons.iter().filter(|_| target.can_take) {
        if let TargetReason::WaitsForModule { module } = reason {
            let name = module_name(names, module);
            if !modules.contains(&name) {
                modules.push(name);
            }
        }
    }
    modules
}

/// Why a computer can't take the Alfonso yet, from Entorhinal's first reason
/// that names one: a module there reads an older form of its data, or
/// doesn't run there.
fn cannot_take(target: &Target, names: &ModuleNames) -> String {
    let untested = target.reasons.iter().find_map(|reason| match reason {
        TargetReason::VersionPairUntested { module, .. } => Some(module),
        _ => None,
    });
    if let Some(module) = untested {
        return match module.as_str() {
            "magic-context" => "Can’t read its memory yet".into(),
            _ => format!("Can’t read its {} data yet", module_name(names, module)),
        };
    }
    let missing = target.reasons.iter().find_map(|reason| match reason {
        TargetReason::DifferentRunner { module } => Some(module),
        _ => None,
    });
    match missing {
        Some(module) => format!("Doesn’t run {}", module_name(names, module)),
        None => "Can’t take it yet".into(),
    }
}

/// What the move does, as the person confirms it.
pub fn sentence(name: &str, to: &str) -> String {
    format!(
        "{name} stops here and continues on {to}. Its chats, memory, notes and settings move \
         with it, and it lives on {to} from then on. It moves only while it’s idle. You’ll \
         be asked to {}.",
        crate::panes::computer_check::VERIFY_MID
    )
}

/// What a move to the computer `to` means while that isn't connected, said
/// before the press that starts it.
fn away_words(name: &str, to: &str) -> String {
    format!(
        "{to} isn’t connected. Until it is, {name} can’t answer. You can stop the move at any time."
    )
}

/// What stays behind at first on the computer `to`, which doesn't run
/// `modules`, said before the press that starts the move.
fn waits_words(name: &str, to: &str, modules: &[String]) -> String {
    let (services, keep, until) = match modules {
        [first @ .., last] if !first.is_empty() => (
            format!("{} and {last}", first.join(", ")),
            "those services keep",
            "they do",
        ),
        _ => (modules.concat(), "that service keeps", "it does"),
    };
    format!("{to} doesn’t run {services}. What {keep} for {name} waits there until {until}.")
}

/// Words for what keeps an Alfonso busy, after "it can't move now:", for a
/// move from the computer called `place` in a sentence.
fn busy_words(failure: &Failure, place: &str, names: &ModuleNames) -> String {
    let busy = failure.busy();
    let code = busy.as_ref().and_then(|busy| busy.reason_code.as_deref());
    match code {
        Some("run_active") => "its chat is writing a reply".into(),
        Some("session_active") => "one of its chats is still open".into(),
        Some("liveness_unknown" | "busy_unknown") => {
            format!("{place} can’t tell yet whether its chats are idle")
        }
        _ => match busy.and_then(|busy| busy.participant) {
            Some(module) => format!("{} is still working for it", module_name(names, &module)),
            None => "something is still working for it".into(),
        },
    }
}

/// The computer `to` has no folder for `what`, where the Alfonso works.
fn folder_missing(what: &str, to: &str) -> String {
    format!(
        "{to} has no folder for {what} yet. Choose one there first: open Alfonso on {to}, then \
         Projects & Workspaces."
    )
}

/// Entorhinal's refusal of a start, or no answer, in the app's own words.
pub fn start_refusal(
    failure: &Failure,
    name: &str,
    to: &str,
    here: Here,
    names: &ModuleNames,
) -> String {
    start_refusal_at(failure, name, to, here.place, names)
}

/// The same, for a move from the computer called `place` in a sentence:
/// this one, or the paired computer that holds the Alfonso.
pub fn start_refusal_at(
    failure: &Failure,
    name: &str,
    to: &str,
    place: &str,
    names: &ModuleNames,
) -> String {
    let Some(code) = failure.code() else {
        return super::UNANSWERED.into();
    };
    let module = |member: &str| {
        failure
            .detail_text(member)
            .map(|module| module_name(names, module))
    };
    let capital = capitalized(place);
    match code {
        "agent_busy" => failure
            .busy()
            .and_then(|busy| busy.yours_to_settle(name, "try again"))
            .unwrap_or_else(|| {
                format!(
                    "{name} is busy, so it can’t move now: {}. Try again once it’s idle.",
                    busy_words(failure, place, names)
                )
            }),
        "not_holder" | "claim_integrity_failed" => {
            format!("{name} doesn’t live on {place} any more, so it can’t move from here.")
        }
        "unknown_member" => format!("{to} isn’t one of your computers any more."),
        "move_in_progress" => format!("{name} is already moving to another computer."),
        "move_cap" => format!(
            "{capital} is already moving four Fonsos. Try again once one of them has moved."
        ),
        "participant_unavailable" => match module("module_id") {
            Some(module) => format!("{module} isn’t ready, so {name} can’t move yet."),
            None => format!("Part of {name} can’t be moved yet."),
        },
        "project_not_checked_out" => match failure.detail_text("project_name") {
            Some(project) => folder_missing(&format!("the project {project}"), to),
            None => folder_missing("its project", to),
        },
        "workspace_not_checked_out" => match failure.detail_text("workspace_name") {
            Some(workspace) => folder_missing(&format!("the workspace {workspace}"), to),
            None => folder_missing("its workspace", to),
        },
        "receiver_format_unsupported" => match module("module") {
            Some(module) => format!("{to} can’t read what {module} keeps for {name} yet."),
            None => format!("{to} can’t read all of {name} yet."),
        },
        "live_ref_cap" => format!("{name} has more chats than one move can carry."),
        "operator_declined" => {
            format!("Verifying it’s you didn’t complete, so {name} didn’t move.")
        }
        "operator_presence_unavailable" => {
            format!("{capital} couldn’t ask you to verify it’s you, so {name} didn’t move.")
        }
        "hub_not_ready" => {
            "Your computers aren’t connected to each other yet. Try again in a moment.".into()
        }
        "identity_log_disabled" => {
            format!("Sharing between your computers is off, so {name} can’t move.")
        }
        "unknown_agent" | "gone" => format!("{name} isn’t on {place}."),
        _ => "The move couldn’t start.".into(),
    }
}

/* ----------------------------------------------------------- following */

/// Entorhinal's list of the computers, read when the person first opens the
/// choice in this opening of the dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Listing {
    #[default]
    Queued,
    InFlight,
    Read(Targets),
    Failed(Failure),
}

/// What the choice shows in place of tiles, and whether it offers to read
/// the list again.
pub fn listing_notice(listing: &Listing, name: &str) -> Option<(String, bool)> {
    match listing {
        Listing::Queued | Listing::InFlight => Some((READING.into(), false)),
        Listing::Read(_) => None,
        Listing::Failed(failure) if failure.code() == Some("claim_unavailable") => Some((
            format!("Where {name} lives isn’t confirmed yet. Try again in a moment."),
            true,
        )),
        Listing::Failed(_) => Some((UNREAD.into(), true)),
    }
}

/// The open choice of where to move an Alfonso: a computer's tile, and the
/// one press that starts the move.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picker {
    /// The tile picked, by member id, so a list read again keeps it.
    picked: Option<String>,
    sending: bool,
    /// The last start's refusal, and the name of the computer it named.
    failure: Option<(Failure, String)>,
    refusal_prompt: Option<crate::wire::settings::lifecycle::OperatorPrompt>,
    /// What the choice says about the last start when no refusal does: a
    /// start that was never sent.
    notice: Option<String>,
    /// A computer listed here wasn't connected at some time since the choice
    /// opened: the line that says so has its room from then on.
    away_seen: bool,
    /// A tile said when its computer was last heard from: each tile has the
    /// room for that line from then on.
    heard_seen: bool,
}

impl Picker {
    /// The tile picked: the one the person picked while it can take the
    /// Alfonso, else the first that can.
    pub fn picked<'a>(&self, tiles: &'a [Tile]) -> Option<(usize, &'a Tile)> {
        let mut enabled = tiles.iter().enumerate().filter(|(_, tile)| tile.enabled);
        let first = enabled.clone().next();
        self.picked
            .as_ref()
            .and_then(|member| enabled.find(|(_, tile)| tile.member == *member))
            .or(first)
    }

    /// Picks `tile`; true when the pick changed.
    pub fn pick(&mut self, tiles: &[Tile], at: usize) -> bool {
        let Some(tile) = tiles.get(at).filter(|tile| tile.enabled) else {
            return false;
        };
        if self.sending || self.picked(tiles).map(|(now, _)| now) == Some(at) {
            return false;
        }
        self.picked = Some(tile.member.clone());
        self.failure = None;
        self.notice = None;
        true
    }

    /// ← and → step between the tiles that can take it, stopping at either
    /// end. The tile reached, when it is another.
    pub fn step(&mut self, tiles: &[Tile], by: isize) -> Option<usize> {
        let (now, _) = self.picked(tiles)?;
        let enabled: Vec<usize> = (0..tiles.len()).filter(|&at| tiles[at].enabled).collect();
        let here = enabled.iter().position(|&at| at == now)?;
        let next = enabled[here.saturating_add_signed(by).min(enabled.len() - 1)];
        self.pick(tiles, next).then_some(next)
    }

    /// Notes whether a computer among `tiles` isn't connected, so that the lines
    /// about it keep their room once they were drawn ([`Self::away_line`],
    /// [`Self::has_heard_line`]).
    pub fn note_away(&mut self, tiles: &[Tile]) {
        self.away_seen |= tiles.iter().any(|tile| tile.away);
        self.heard_seen |= tiles.iter().any(|tile| tile.heard.is_some());
    }

    /// Whether each tile has room for when its computer was last heard from,
    /// also one that has nothing to say there.
    pub fn has_heard_line(&self, tiles: &[Tile]) -> bool {
        self.heard_seen || tiles.iter().any(|tile| tile.heard.is_some())
    }

    /// The line over the button about a picked computer that isn't connected,
    /// and whether it is said now. While it isn't, its words only hold its
    /// room, so nothing moves when the computer comes or another tile is
    /// picked. None as long as every computer listed was connected.
    pub fn away_line(&self, name: &str, tiles: &[Tile]) -> Option<(String, bool)> {
        let (_, picked) = self.picked(tiles)?;
        (self.away_seen || tiles.iter().any(|tile| tile.away))
            .then(|| (away_words(name, &picked.name), picked.away))
    }

    /// The line over the button about services that the picked computer
    /// doesn't run, and whether it is said now. As with [`Self::away_line`],
    /// the words only hold its room while the picked computer runs them all.
    pub fn waits_line(&self, name: &str, tiles: &[Tile]) -> Option<(String, bool)> {
        let waiting = |tile: &&Tile| !tile.waits_for.is_empty();
        let (_, picked) = self.picked(tiles)?;
        let said = waiting(&picked);
        let shown = if said {
            picked
        } else {
            tiles.iter().find(waiting)?
        };
        Some((waits_words(name, &shown.name, &shown.waits_for), said))
    }

    pub fn sending(&self) -> bool {
        self.sending
    }

    pub fn can_start(&self, tiles: &[Tile]) -> bool {
        !self.sending && self.picked(tiles).is_some()
    }

    /// "Move to Test VM".
    pub fn button(&self, tiles: &[Tile]) -> String {
        match self.picked(tiles) {
            Some((_, tile)) => format!("Move to {}", tile.name),
            None => "Move".into(),
        }
    }

    /// The start the press on the button authorises: this Alfonso to the
    /// picked computer, under the key of the last try for that computer
    /// when it wasn't accepted, else a new one from `mint`.
    pub fn request(
        &self,
        follow: &Follow,
        agent: &str,
        tiles: &[Tile],
        mint: impl FnOnce() -> String,
    ) -> Option<(Operation, Request)> {
        if self.sending {
            return None;
        }
        let (_, tile) = self.picked(tiles)?;
        let key = follow
            .start_key
            .as_ref()
            .filter(|(member, _)| *member == tile.member)
            .map_or_else(mint, |(_, key)| key.clone());
        let req = wire::start(agent, &tile.member, &key);
        Some((req.operation(), req))
    }

    /// The press passed the gate and `request` is on its way to the
    /// computer `to`.
    pub fn start(&mut self, follow: &mut Follow, request: &Request, to: &str) {
        self.sending = true;
        self.failure = None;
        self.notice = None;
        let params = request.params();
        if let (Some(member), Some(key)) = (params["to"].as_str(), params["request_key"].as_str()) {
            follow.start_key = Some((member.into(), key.into()));
        }
        follow.starting = Some(to.into());
    }

    /// The refusal under the sentence, in the app's words.
    pub fn note(&self, name: &str, here: Here, names: &ModuleNames) -> Option<String> {
        self.note_at(name, here.place, names)
    }

    /// The same, for a move from the computer called `place` in a sentence.
    pub fn note_at(&self, name: &str, place: &str, names: &ModuleNames) -> Option<String> {
        match &self.failure {
            Some((failure, to)) => {
                let first = start_refusal_at(failure, name, to, place, names);
                Some(if failure.cannot_ask() {
                    crate::wire::projects::cannot_ask_words(&first, self.refusal_prompt.as_ref())
                        .into_owned()
                } else {
                    first
                })
            }
            None => self.notice.clone(),
        }
    }

    /// Whether the last move start failed because this computer could not ask.
    pub fn cannot_ask(&self) -> bool {
        self.failure
            .as_ref()
            .is_some_and(|(failure, _)| failure.cannot_ask())
    }

    /// The first sentence of that refusal, before service advice.
    pub fn cannot_ask_first(&self, name: &str, here: Here, names: &ModuleNames) -> Option<String> {
        if !self.cannot_ask() {
            return None;
        }
        self.failure
            .as_ref()
            .map(|(failure, to)| start_refusal_at(failure, name, to, here.place, names))
    }

    /// Drops that cannot-ask refusal once the service can ask again.
    pub fn clear_cannot_ask(&mut self) -> bool {
        if !self.cannot_ask() {
            return false;
        }
        self.failure = None;
        true
    }
}

/// What a press on Stop the move or Try again left, for one opening of the
/// dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Presses {
    /// A stop or a try is on its way; its control waits for the answer.
    pub sending: bool,
    /// The key of the last stop not yet accepted, sent again by the next
    /// press so a stop whose answer was lost isn't asked twice.
    key: Option<String>,
    /// Entorhinal answered a stop that the other computer has started
    /// taking the Alfonso over.
    pub not_stoppable: bool,
    /// A stop or a try that Entorhinal refused or didn't answer.
    pub failure: Option<Failure>,
    /// The move the last press was for, by its id.
    cut: Option<String>,
}

/// The move to another computer that one opening of the details dialog
/// follows: the one a press here started, or one already under way when it
/// opened, and the presses on its controls.
#[derive(Clone, Debug, Default)]
pub struct Follow {
    targets: Listing,
    /// The member and key of the last start not yet accepted.
    start_key: Option<(String, String)>,
    /// The computer a start from the choice is on its way to, by name.
    starting: Option<String>,
    /// The computer the move goes to, by name, until its record names it.
    to: Option<String>,
    cut_id: Option<String>,
    /// The step a start's answer named, until the move is first read.
    started: Option<String>,
    record: Option<Move>,
    find_due: bool,
    finding: bool,
    status_due: bool,
    reading: bool,
    /// How many notices of the location watch this dialog has acted on.
    resyncs: u64,
    /// When the dialog first looked, or last heard a notice.
    heard_at: Option<Instant>,
    read_at: Option<Instant>,
    pub presses: Presses,
    /// The computer that holds the Alfonso, when the list's read said it
    /// lives on another: its member id and the name that came with it.
    elsewhere: Option<[Option<String>; 2]>,
    /// The paired computer the followed move started on; none for a move
    /// that started on this computer, which is read here as before.
    origin: Option<Origin>,
    /// The generation of the origin's new link a fresh status read goes
    /// over, after its link was replaced. Stop stays off until it answers.
    relinking: Option<u64>,
    /// The origin's link is gone, or the computer there was paired again:
    /// nothing is read from it or sent to it.
    origin_lost: bool,
    /// The origin's link, the captured one or a new one, has no known
    /// offers yet: nothing is read over it until it has.
    origin_waiting: bool,
    /// A stop's answer was taken while a status read was on its way: that
    /// read was asked before it, so its answer is dropped.
    superseded: bool,
    /// The paired holder's own list of moves, read when a fresh opening
    /// shows its Alfonso and each time its choice opens.
    check: Check,
    /// Which list a fresh opening found the followed move in.
    found_in: Option<Found>,
    /// A fresh opening found the move in both lists, more than once, or
    /// near rows this app can't read: nothing is offered for it.
    ambiguous: bool,
    /// A start this app sent to a paired computer went unanswered, and no
    /// list read since has shown it started: that computer's list is read
    /// for it, and only its own record ends this.
    lost: bool,
    /// That list's read is due, or on its way.
    origin_find_due: bool,
    origin_finding: bool,
}

/// The move leaving this computer that `place` shows, by its id and the
/// other computer's name.
fn leaving(place: Option<&Place>) -> Option<&crate::model::Moving> {
    place?
        .moving
        .as_ref()
        .filter(|moving| moving.side == SOURCE)
}

impl Follow {
    /// A dialog that follows `record`, as one opened while it was under way.
    pub fn showing(record: Move) -> Self {
        Self {
            cut_id: Some(record.cut_id.clone()),
            record: Some(record),
            ..Self::default()
        }
    }

    pub fn listing(&self) -> &Listing {
        &self.targets
    }

    pub fn record(&self) -> Option<&Move> {
        self.record.as_ref()
    }

    pub fn refusal_message(&self) -> Option<&str> {
        self.record()?.refusal()?.message
    }

    /// Whether the dialog follows a move, ended or not.
    pub fn following(&self) -> bool {
        self.cut_id.is_some()
    }

    /// Whether a start from the choice waits for its answer.
    pub fn starting(&self) -> bool {
        self.starting.is_some()
    }

    /// Whether the row shows a move that hasn't ended.
    pub fn shows_open(&self) -> bool {
        self.following() && self.record.as_ref().is_none_or(Move::open)
    }

    /// The tiles of the list once read, without this computer.
    pub fn tiles(
        &self,
        this_member: Option<&str>,
        this_name: Option<&str>,
        computers: &Machines<'_>,
        names: &ModuleNames,
    ) -> Vec<Tile> {
        match &self.targets {
            Listing::Read(targets) => tiles(targets, this_member, this_name, computers, names),
            _ => Vec::new(),
        }
    }

    /// A press on Try again under a list that couldn't be read.
    pub fn read_list_again(&mut self) -> bool {
        if !matches!(self.targets, Listing::Failed(_)) {
            return false;
        }
        self.targets = Listing::Queued;
        true
    }

    /// Takes in what changed since the last poll: the Alfonso's place, and
    /// how many notices the location watch has sent. Each notice reads the
    /// followed move again, or looks for one when the place says a move
    /// leaves; with no notice for [`QUIET_FOR`], a move shown is read every
    /// [`POLL_EVERY`].
    pub fn observe(&mut self, place: Option<&Place>, resyncs: u64, now: Instant) {
        let first = self.heard_at.is_none();
        let notice = resyncs != self.resyncs;
        if first || notice {
            self.heard_at = Some(now);
            self.resyncs = resyncs;
        }
        if self.following() {
            if notice {
                self.status_due = true;
            }
        } else if (first || notice) && leaving(place).is_some() {
            self.find_due = true;
        }
        // A start whose answer was lost is looked for again at each notice
        // that something moved.
        if notice && self.lost && !self.following() {
            self.origin_find_due = true;
        }
        let quiet = self
            .heard_at
            .is_some_and(|heard| now.saturating_duration_since(heard) >= QUIET_FOR);
        let rested = self
            .read_at
            .is_none_or(|read| now.saturating_duration_since(read) >= POLL_EVERY);
        if self.shows_open() && quiet && rested {
            self.status_due = true;
        }
    }

    /// When the move shown is next read without a notice, if it is shown
    /// and no read of it is due or on its way; never now or before.
    pub fn next_poll(&self, now: Instant) -> Option<Duration> {
        if !self.shows_open() || self.reading || self.status_due {
            return None;
        }
        let quiet = self.heard_at? + QUIET_FOR;
        let at = self
            .read_at
            .map_or(quiet, |read| quiet.max(read + POLL_EVERY));
        Some(at.saturating_duration_since(now)).filter(|wait| !wait.is_zero())
    }

    /// Whether [`reads`](Self::reads) has anything to send.
    pub fn reads_due(&self, picking: bool) -> bool {
        (self.find_due && !self.finding)
            || matches!(self.check, Check::Queued(_))
            || (self.status_due && !self.reading && !self.origin_unread() && self.cut_id.is_some())
            || (self.origin_find_due
                && !self.origin_finding
                && self.origin.is_some()
                && !self.origin_unread())
            || (picking && self.targets == Listing::Queued)
    }

    /// The reads due now, each marked as on its way.
    pub fn reads(&mut self, agent: &str, picking: bool, now: Instant) -> Vec<Request> {
        self.reads_at(agent, picking, false, now)
            .into_iter()
            .map(|(read, _)| read)
            .collect()
    }

    /// The same, each with where it goes. `holder_paired` is whether a
    /// paired computer holds the Alfonso, whose list of computers is read
    /// there.
    pub fn reads_at(
        &mut self,
        agent: &str,
        picking: bool,
        holder_paired: bool,
        now: Instant,
    ) -> Vec<(Request, At)> {
        let mut reads = Vec::new();
        if self.find_due && !self.finding {
            self.find_due = false;
            self.finding = true;
            reads.push((wire::moves(agent), At::Here));
        }
        if let Check::Queued(holder) = &self.check {
            self.check = Check::InFlight(holder.clone());
            reads.push((wire::moves(agent), At::Holder));
        }
        if self.status_due
            && !self.reading
            && !self.origin_unread()
            && let Some(cut_id) = &self.cut_id
        {
            self.status_due = false;
            self.reading = true;
            self.read_at = Some(now);
            reads.push((wire::status(agent, cut_id), self.status_at()));
        }
        if self.origin_find_due
            && !self.origin_finding
            && self.origin.is_some()
            && !self.origin_unread()
        {
            self.origin_find_due = false;
            self.origin_finding = true;
            reads.push((wire::moves(agent), self.status_at()));
        }
        if picking && self.targets == Listing::Queued {
            self.targets = Listing::InFlight;
            let at = if holder_paired { At::Holder } else { At::Here };
            reads.push((wire::targets(agent), at));
        }
        reads
    }

    /// Entorhinal's list of the moves it holds: the one taking `agent` away
    /// is followed, when the dialog follows none yet.
    pub fn found(&mut self, agent: &str, result: Result<Vec<Move>, Failure>) -> bool {
        self.finding = false;
        let Ok(moves) = result else { return false };
        if self.following() {
            return false;
        }
        let Some(record) = wire::leaving(&moves, agent) else {
            return false;
        };
        self.cut_id = Some(record.cut_id.clone());
        self.record = Some(record.clone());
        self.found_in = Some(Found::Here);
        true
    }

    /// A read of the followed move.
    pub fn read(&mut self, result: Result<Move, Failure>) -> bool {
        self.read_status(result, None, None)
    }

    /// The move as Entorhinal now gives it, when it is the one followed. An
    /// ending is never replaced: no later read undoes it.
    fn take(&mut self, record: Move) -> bool {
        if self.cut_id.as_deref() != Some(record.cut_id.as_str())
            || self.record.as_ref() == Some(&record)
            || self.record.as_ref().is_some_and(|held| !held.open())
        {
            return false;
        }
        self.started = None;
        self.record = Some(record);
        true
    }

    /// Entorhinal's list of computers. An answer that the Alfonso lives on
    /// another computer takes the move away from this row.
    pub fn listed(&mut self, result: Result<Targets, Failure>) {
        self.targets = match result {
            Ok(targets) => Listing::Read(targets),
            Err(failure) => {
                if failure.code() == Some("held_elsewhere") {
                    let said = |member| failure.detail_text(member).map(str::to_owned);
                    self.elsewhere = Some(["holder", "holder_name"].map(said));
                }
                Listing::Failed(failure)
            }
        };
    }

    /// Whether the list's read said the Alfonso lives on another computer.
    pub fn held_elsewhere(&self) -> bool {
        self.elsewhere.is_some()
    }

    /// Entorhinal's answer to a start from `picker`. True when the move
    /// started: the dialog then follows it and reads it at once.
    pub fn started(
        &mut self,
        picker: Option<&mut Picker>,
        result: Result<Started, Failure>,
    ) -> bool {
        self.started_with_prompt(picker, result, None)
    }

    pub fn started_with_prompt(
        &mut self,
        picker: Option<&mut Picker>,
        result: Result<Started, Failure>,
        prompt: Option<crate::wire::settings::lifecycle::OperatorPrompt>,
    ) -> bool {
        let to = self.starting.take();
        match result {
            Ok(started) => {
                if let Some(picker) = picker {
                    picker.sending = false;
                }
                self.start_key = None;
                self.to = to;
                self.cut_id = Some(started.cut_id);
                self.started = Some(started.step);
                self.record = None;
                self.status_due = true;
                self.presses = Presses::default();
                true
            }
            Err(failure) => {
                if let Some(picker) = picker {
                    picker.sending = false;
                    picker.failure = Some((failure, to.unwrap_or_else(|| ANOTHER.into())));
                    picker.refusal_prompt = prompt;
                }
                false
            }
        }
    }

    /// The stop a press on Stop the move authorises: while this computer's
    /// side can still stop, before the other computer starts taking the
    /// Alfonso over.
    pub fn stop(
        &self,
        agent: &str,
        handed: bool,
        mint: impl FnOnce() -> String,
    ) -> Option<(Operation, Request)> {
        let record = self.record.as_ref()?;
        if self.presses.sending || self.presses.not_stoppable || !stoppable(record, handed) {
            return None;
        }
        Some(self.abort(agent, record, mint))
    }

    /// The retry a press on Try again authorises: only while stopping the
    /// move is stuck, and only of a move from this computer. A paired computer
    /// refuses it to every app but its own.
    pub fn retry(
        &self,
        agent: &str,
        mint: impl FnOnce() -> String,
    ) -> Option<(Operation, Request)> {
        let record = self.record.as_ref()?;
        if self.presses.sending || self.origin().is_some() || record.held() != Some(ABORT_STUCK) {
            return None;
        }
        Some(self.abort(agent, record, mint))
    }

    fn abort(
        &self,
        agent: &str,
        record: &Move,
        mint: impl FnOnce() -> String,
    ) -> (Operation, Request) {
        let key = self.presses.key.clone().unwrap_or_else(mint);
        let req = wire::abort(agent, &record.cut_id, &key);
        (req.operation(), req)
    }

    /// A stop or a try passed the gate and `request` is on its way.
    pub fn pressed(&mut self, request: &Request) {
        self.presses = Presses {
            sending: true,
            key: request.params()["request_key"].as_str().map(str::to_owned),
            not_stoppable: self.presses.not_stoppable,
            failure: None,
            cut: request.params()["cut_id"].as_str().map(str::to_owned),
        };
    }

    /// Entorhinal's answer to a stop or a try. Too late to stop reads the
    /// move once more, so the steps show where it got to.
    pub fn stopped(&mut self, result: Result<Move, Failure>) {
        self.presses.sending = false;
        match result {
            Ok(record) => {
                self.presses.key = None;
                // A status read still on its way was asked before this
                // answer, so it can only show the move as it was before.
                self.superseded = self.reading;
                self.take(record);
            }
            Err(failure) if failure.code() == Some("invalid_state") => {
                self.presses.not_stoppable = true;
                self.status_due = true;
            }
            Err(failure) => self.presses.failure = Some(failure),
        }
    }
}

/* --------------------------------------------------------------- moving */

/// The line of the five a source step belongs to, or past the last when the
/// move has finished here. `handed` is whether the other computer holds the
/// Alfonso already, which Entorhinal's place says before the step changes.
/// None for a step this app doesn't know.
fn line_at(step: &str, handed: bool) -> Option<usize> {
    match step {
        "preparing" | "exported" => Some(0),
        "sealed" => Some(1),
        "published" if handed => Some(3),
        "published" => Some(2),
        "releasing" => Some(4),
        "released" => Some(5),
        _ => None,
    }
}

/// Whether this computer's side of `record` can still stop: it leaves from
/// here, nobody has asked it to stop, nothing holds it, and the other
/// computer hasn't started taking the Alfonso over. Entorhinal refuses a
/// later stop (`invalid_state`).
pub fn stoppable(record: &Move, handed: bool) -> bool {
    record.side == SOURCE
        && record.open()
        && record.abort_requested.is_none()
        && record.held().is_none()
        && line_at(&record.step, handed).is_some_and(|at| at <= 2)
}

/// A step's words: what the move does on that line.
pub fn step_words(at: usize, name: &str, to: &str, here: Here) -> String {
    step_words_at(at, name, to, here.place)
}

/// The same, for a move from the computer called `place` in a sentence.
pub fn step_words_at(at: usize, name: &str, to: &str, place: &str) -> String {
    match at {
        0 => format!("Pausing {name} and gathering what moves"),
        1 => "Sealing it for the trip".into(),
        2 => format!("Waiting for {to} to take it"),
        3 => format!("Handing {name} over to {to}"),
        _ => format!("Clearing its copy on {place}"),
    }
}

/// Why a waiting step is paused, shown below its name. `to` is the computer
/// the Fonso goes to.
fn hold_note(hold: &Hold, to: &str, names: &ModuleNames) -> String {
    match (&hold.module_id, hold.code.as_str()) {
        // The other computer's own reason, which tries again by itself. It names
        // the service that relays it, which isn't what the move waits for.
        (_, "receiver_disk_full") => format!(
            "{to} doesn’t have enough free disk space. The move goes on once there is room."
        ),
        // The last service to ask for a retry needn't be the one causing
        // the delay. Only a final refusal identifies a failed step.
        (Some(module), "unavailable") => format!(
            "Waiting for {} to get ready. Trying again…",
            crate::module_names::plain(module)
                .map(str::to_owned)
                .unwrap_or_else(|| module_name(names, module))
        ),
        (Some(module), _) => format!("Waiting for {}", module_name(names, module)),
        (None, "door_unavailable") => "Can’t reach it".into(),
        // A cause this app doesn't know is no proof that nobody answers.
        (None, _) => WAITING.into(),
    }
}

/// The five lines of a move at `step` from the computer called `place`,
/// the line it is on marked `current`.
fn step_lines(
    step: &str,
    handed: bool,
    current: (Mark, Option<String>, Tone),
    name: &str,
    to: &str,
    place: &str,
) -> Vec<StepLine> {
    let at = line_at(step, handed);
    (0..5)
        .map(|line| {
            let (mark, note, tone) = match at {
                Some(at) if line < at => (Mark::Done, None, Tone::Quiet),
                Some(at) if line == at => current.clone(),
                _ => (Mark::NotStarted, None, Tone::Quiet),
            };
            StepLine {
                words: step_words_at(line, name, to, place),
                mark,
                note,
                why: None,
                tone,
                bar: None,
            }
        })
        .collect()
}

/// The control or sentence under a move's steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Stop,
    /// In place of Stop once the other computer has started taking it over.
    Late(String),
    /// A stop was accepted and runs.
    Stopping,
    /// In place of Stop while this computer can't tell whether the move may
    /// still be stopped: its computer is being checked, can't be reached, or
    /// the move was found in more than one place.
    Paused(String),
}

/// One amber box under a finished move: what it couldn't carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub key: &'static str,
    pub first: String,
    pub second: String,
}

/// What the Computer row shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    /// No move is shown: the computer it lives on, and whether Move to
    /// another computer… is offered there.
    Rest {
        title: String,
        line: Option<String>,
        movable: bool,
    },
    /// A move runs, waits or holds.
    Moving {
        title: String,
        /// Over the steps while a hold stops the move.
        alert: Option<String>,
        steps: Vec<StepLine>,
        action: Option<Action>,
        note: Option<String>,
    },
    /// Stopping the move got stuck; Try again asks once more.
    Stuck {
        title: String,
        first: String,
        second: String,
        /// For a move that a paired computer leaves: where to try again, which
        /// stands in place of the button.
        there: Option<String>,
        note: Option<String>,
    },
    /// The move arrived; this shows until the dialog closes.
    Done {
        title: String,
        banner: String,
        notices: Vec<Notice>,
        kept_copy: Option<String>,
    },
    /// The move stopped before the other computer took it over; Move to
    /// another computer… shows again under it.
    Stopped {
        title: String,
        first: String,
        second: String,
    },
    /// A fresh opening couldn't tell whether a move is under way, or a
    /// start's answer was lost and no list has shown it started: the
    /// computer it lives on, why, and whether Move… is offered there for an
    /// explicit try of that same start.
    Unsure {
        title: String,
        note: String,
        movable: bool,
    },
}

/// What the Computer row shows for an Alfonso called `name`, from where it
/// lives and the move the dialog follows.
pub struct Row<'a> {
    pub name: &'a str,
    pub here: Here,
    /// This computer's display name, when it has one.
    pub this_name: Option<&'a str>,
    /// What each computer is called, by its member id.
    pub computers: Machines<'a>,
    /// This computer's member id, when the places agree on it.
    pub this_member: Option<&'a str>,
    pub place: Option<&'a Place>,
    pub follow: &'a Follow,
    /// The computer the followed move goes to isn't connected. False while
    /// that isn't known.
    pub away: bool,
    pub names: &'a ModuleNames,
}

/// Whether the other computer holds the Alfonso already, as its confirmed
/// place says: the move has passed the point where this computer can stop it.
pub fn handed(place: Option<&Place>) -> bool {
    place.is_some_and(|place| !place.stale && place.status == "held_elsewhere")
}

/// Where a move stands between its two computers, as the Alfonso's
/// confirmed place says, relative to the computer it started on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transfer {
    /// The computer it started on still holds the Alfonso.
    Before,
    /// The computer it goes to holds it now.
    Handed,
    /// No confirmed place says which computer holds it.
    Uncertain,
}

impl Row<'_> {
    /// Where the followed move stands. A move from this computer has handed
    /// over once its place says another computer holds it, as before; one
    /// from a paired computer once the confirmed holder is the computer it
    /// goes to, this one or a third.
    fn transfer(&self, record: Option<&Move>) -> Transfer {
        let Some(origin) = self.follow.origin() else {
            return if handed(self.place) {
                Transfer::Handed
            } else {
                Transfer::Before
            };
        };
        let Some(place) = self.place.filter(|place| !place.stale) else {
            return Transfer::Uncertain;
        };
        let holder = match place.status.as_str() {
            "held_here" => self.this_member,
            "held_elsewhere" => place.holder_box.as_deref(),
            _ => None,
        };
        match holder {
            Some(holder) if holder == origin.link.pair.member => Transfer::Before,
            Some(holder) if record.and_then(|record| record.peer.as_deref()) == Some(holder) => {
                Transfer::Handed
            }
            _ => Transfer::Uncertain,
        }
    }

    /// The computer the move leaves, in a sentence: this one, or the paired
    /// computer it started on.
    fn source(&self) -> &str {
        self.follow.origin().map_or(self.here.place, Origin::named)
    }

    /// Why Stop can't be offered now whatever the move's step, in place of
    /// it: the move's computer is being checked or can't be reached, or a
    /// fresh opening found it in more than one place.
    fn paused(&self) -> Option<String> {
        let follow = self.follow;
        let source = self.source();
        if follow.origin_lost {
            Some(approval_key::watch_closed(source))
        } else if follow.relinking.is_some() || follow.origin_waiting {
            Some(approval_key::checking(source))
        } else if follow.ambiguous {
            Some(paired::unsure(follow, self.holder_named().as_deref()))
        } else {
            None
        }
    }

    /// The holding computer's name, when another computer holds the
    /// Alfonso.
    fn holder_named(&self) -> Option<String> {
        self.place
            .filter(|place| !place.stale && place.status == "held_elsewhere")
            .map(|place| {
                place
                    .holder_name
                    .clone()
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| NO_NAME.into())
            })
    }

    /// Whether Stop the move may be pressed under the followed move now: the
    /// row shows it, and a press finds the same.
    pub fn can_stop(&self) -> bool {
        let Some(record) = self.follow.record.as_ref() else {
            return false;
        };
        if self.follow.presses.not_stoppable
            || record.abort_requested.is_some()
            || self.paused().is_some()
        {
            return false;
        }
        match (self.follow.origin(), self.transfer(Some(record))) {
            (None, transfer) => stoppable(record, transfer == Transfer::Handed),
            (Some(_), Transfer::Before) => stoppable(record, false),
            (Some(_), Transfer::Handed | Transfer::Uncertain) => false,
        }
    }

    /// The other computer's name: the move's own, else the tile's.
    fn to(&self) -> String {
        self.follow
            .record
            .as_ref()
            .and_then(|record| {
                let peer = record.peer.as_deref().unwrap_or_default();
                self.computers.label(peer, record.peer_name.as_deref())
            })
            .or_else(|| self.follow.to.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| ANOTHER.into())
    }

    fn module(&self, module: Option<&str>) -> Option<String> {
        module.map(|module| module_name(self.names, module))
    }

    pub fn shown(&self) -> Shown {
        self.shown_with_prompt(None)
    }

    pub fn shown_with_prompt(
        &self,
        prompt: Option<&crate::wire::settings::lifecycle::OperatorPrompt>,
    ) -> Shown {
        let follow = self.follow;
        let Some(record) = follow.record.as_ref() else {
            if follow.following() || (follow.starting() && follow.origin().is_some()) {
                let to = self.to();
                let title = format!("Moving to {to}");
                // Nothing about the move is shown until its computer has
                // answered over the link it is read through now.
                if let Some(words) = self.paused() {
                    return Shown::Moving {
                        title,
                        alert: None,
                        steps: Vec::new(),
                        action: Some(Action::Paused(words)),
                        note: None,
                    };
                }
                if follow.started.is_none() && follow.origin().is_some() {
                    // Found again by this opening; its first read is on
                    // its way.
                    return Shown::Moving {
                        title,
                        alert: None,
                        steps: Vec::new(),
                        action: Some(Action::Paused(approval_key::checking(self.source()))),
                        note: None,
                    };
                }
                // Started here; the first read is on its way.
                let step = follow.started.as_deref().unwrap_or("preparing");
                let current = (Mark::Running, None, Tone::Quiet);
                return Shown::Moving {
                    title,
                    alert: None,
                    steps: step_lines(step, false, current, self.name, &to, self.source()),
                    action: None,
                    note: None,
                };
            }
            if let Some(moving) = leaving(self.place) {
                // Under way, but not yet read.
                let to = moving.peer_name.as_deref().unwrap_or(ANOTHER);
                return Shown::Moving {
                    title: format!("Moving to {to}"),
                    alert: None,
                    steps: Vec::new(),
                    action: None,
                    note: None,
                };
            }
            if follow.ambiguous {
                return Shown::Unsure {
                    title: self.rest_title(),
                    note: paired::unsure(follow, self.holder_named().as_deref()),
                    movable: false,
                };
            }
            if follow.lost {
                let origin = follow.origin().map_or(ANOTHER, Origin::named);
                return Shown::Unsure {
                    title: self.rest_title(),
                    note: if follow.origin_finding || follow.origin_find_due {
                        approval_key::checking(origin)
                    } else {
                        super::UNANSWERED.into()
                    },
                    movable: true,
                };
            }
            return self.rest();
        };
        let to = self.to();
        match record.step.as_str() {
            "released" | "done" | "taken_over" => self.done(record, &to),
            "aborted" => {
                if let Some(refusal) = record.refusal() {
                    let service = match refusal.module {
                        Some(id) => crate::module_names::plain(id)
                            .map(str::to_owned)
                            .unwrap_or_else(|| module_name(self.names, id)),
                        None => "A service".into(),
                    };
                    // The service's own explanation stays in Details. Only
                    // its structured result determines the short summary.
                    let second = match refusal.divergence {
                        Some(wire::Divergence::Advanced) => {
                            format!("{service} has newer data for {} on {to}.", self.name)
                        }
                        Some(wire::Divergence::Unknown) => {
                            format!("{service} couldn’t verify {}’s data on {to}.", self.name)
                        }
                        None if refusal.code == Some("not_exportable") => format!(
                            "{service} couldn’t prepare {}’s data for the move.",
                            self.name
                        ),
                        None => format!("{service} refused the move to {to}."),
                    };
                    Shown::Stopped {
                        title: STOPPED.into(),
                        first: format!("{} stays on {}.", self.name, self.source()),
                        second,
                    }
                } else {
                    Shown::Stopped {
                        title: STOPPED.into(),
                        first: format!(
                            "{} stays on {} and works as before.",
                            self.name,
                            self.source()
                        ),
                        second: if record.reason.as_deref() == Some("operator") {
                            format!("You stopped the move before {to} took it over.")
                        } else {
                            format!("It couldn’t finish, so it stopped before {to} took it over.")
                        },
                    }
                }
            }
            _ => self.moving(
                record,
                &to,
                prompt.filter(|_| self.follow.origin().is_none()),
            ),
        }
    }

    /// The other computer that holds the Alfonso, as the list's read or its
    /// place says.
    fn elsewhere_named(&self) -> Option<String> {
        let said = self.follow.elsewhere.as_ref().map(|[member, name]| {
            let member = member.as_deref().unwrap_or_default();
            let named = self.computers.label(member, name.as_deref());
            named.unwrap_or_else(|| NO_NAME.into())
        });
        said.or_else(|| self.holder_named())
    }

    /// The computer the row names at rest.
    fn rest_title(&self) -> String {
        self.elsewhere_named()
            .unwrap_or_else(|| self.this_name.unwrap_or(THIS_COMPUTER).to_owned())
    }

    fn rest(&self) -> Shown {
        match self.elsewhere_named() {
            Some(holder) => Shown::Rest {
                title: holder,
                line: None,
                // Whether a move can start from here for an Alfonso on
                // another computer is the one rule `elsewhere::taker` keeps.
                movable: super::elsewhere::taker(super::elsewhere::Change::Computer)
                    != super::elsewhere::Taker::Holder,
            },
            None => Shown::Rest {
                title: self.this_name.unwrap_or(THIS_COMPUTER).to_owned(),
                line: self.this_name.map(|_| THIS_COMPUTER.to_owned()),
                movable: true,
            },
        }
    }

    fn moving(
        &self,
        record: &Move,
        to: &str,
        prompt: Option<&crate::wire::settings::lifecycle::OperatorPrompt>,
    ) -> Shown {
        let source = self.source();
        let transfer = self.transfer(Some(record));
        let handed = transfer == Transfer::Handed;
        let failure_note = self.follow.presses.failure.as_ref().map(|failure| {
            let first = stop_refusal_at(failure, self.name, source);
            if failure.cannot_ask() {
                crate::wire::projects::cannot_ask_words(&first, prompt).into_owned()
            } else {
                first
            }
        });
        let module = self.module(
            record
                .hold
                .as_ref()
                .and_then(|hold| hold.module_id.as_deref()),
        );
        if record.held() == Some(ABORT_STUCK) {
            let there = (self.follow.origin())
                .map(|_| format!("Once it’s fixed, try again in Alfonso on {source}."));
            return Shown::Stuck {
                title: format!("Moving to {to}"),
                first: format!(
                    "Stopping the move is stuck, so {} stays paused on {source}.",
                    self.name
                ),
                second: match (module, there.is_some()) {
                    (Some(module), false) => {
                        format!("{module} wouldn’t undo its part. Once it’s fixed, try again.")
                    }
                    (None, false) => {
                        "Part of the move wouldn’t undo itself. Once it’s fixed, try again.".into()
                    }
                    (Some(module), true) => format!("{module} wouldn’t undo its part."),
                    (None, true) => "Part of the move wouldn’t undo itself.".into(),
                },
                there,
                note: self.paused().or(failure_note),
            };
        }
        let at = line_at(&record.step, handed);
        // A module that asks for more time is a wait of its own; any other
        // hold here says the same less plainly, and only after a while.
        let waits = self.away
            && at == Some(2)
            && record.held().is_none()
            && record.abort_requested.is_none()
            && module.is_none();
        let (current, alert) = match record.held() {
            Some(held) => (
                (
                    Mark::Failed,
                    Some(super::harness::DIDNT_FINISH.into()),
                    Tone::Failed,
                ),
                Some(held_words(held, module.as_deref(), self.name, to)),
            ),
            None if waits => (
                (
                    Mark::Waiting,
                    Some(format!(
                        "It isn’t connected, and {} can’t answer until it is.",
                        self.name
                    )),
                    Tone::Waiting,
                ),
                None,
            ),
            None => match &record.hold {
                Some(hold) if record.abort_requested.is_none() => (
                    (
                        Mark::Waiting,
                        Some(hold_note(hold, to, self.names)),
                        Tone::Waiting,
                    ),
                    None,
                ),
                _ => ((Mark::Running, None, Tone::Quiet), None),
            },
        };
        let action = if record.held().is_some() {
            None
        } else if record.abort_requested.is_some() {
            Some(Action::Stopping)
        } else if let Some(words) = self.paused() {
            Some(Action::Paused(words))
        } else if self.can_stop() {
            Some(Action::Stop)
        } else if transfer == Transfer::Uncertain {
            None
        } else {
            Some(Action::Late(format!(
                "It can’t be stopped now: {to} has started taking it over. It finishes on {to}."
            )))
        };
        let mut steps = step_lines(&record.step, handed, current, self.name, to, source);
        if waits {
            steps[2].words = format!("Waiting for {to}");
        }
        Shown::Moving {
            title: format!("Moving to {to}"),
            alert,
            steps,
            action,
            note: failure_note,
        }
    }

    fn done(&self, record: &Move, to: &str) -> Shown {
        let source = self.source();
        let mut notices = Vec::new();
        let lost: Vec<String> = losses(record)
            .into_iter()
            .map(|(module, reason, count)| {
                let module = module_name(self.names, module);
                if reason == OPTIONAL_ABSENT {
                    format!(
                        "{to} doesn’t run {module}, so {module}’s part of {} stayed on {source}. \
                         It goes with {} if it comes back here, or once {to} runs {module}.",
                        self.name, self.name
                    )
                } else {
                    format!("{module} on {to} couldn’t carry {count} of what it keeps for it.")
                }
            })
            .collect();
        if !lost.is_empty() {
            notices.push(Notice {
                key: "details-computer-losses",
                first: LOSSES.into(),
                second: lost.join(" "),
            });
        }
        // A warning such as `release_not_enforced` (a module on the old
        // computer couldn't lock its old copy) is for whoever runs the
        // modules, not an instruction to the person: the apps reach a Fonso
        // wherever it lives, so they never write to the old copy. The move
        // record keeps it, and the app shows none.
        Shown::Done {
            title: format!("Moved to {to}"),
            banner: format!("{} now lives on {to}.", self.name),
            notices,
            kept_copy: (record.kept_chat_copy
                && record.side == SOURCE
                && self.follow.origin().is_none())
            .then(|| {
                format!(
                    "{} kept its own copy of the chats, because it had changed.",
                    self.this_name.unwrap_or("This computer")
                )
            }),
        }
    }
}

/// A move's losses by module and reason, with their counts added up, in
/// Entorhinal's order.
fn losses(record: &Move) -> Vec<(&str, &str, u64)> {
    let mut summed: Vec<(&str, &str, u64)> = Vec::new();
    for loss in &record.losses {
        match summed
            .iter_mut()
            .find(|(module, reason, _)| *module == loss.participant && *reason == loss.reason)
        {
            Some((_, _, count)) => *count = count.saturating_add(loss.count),
            None => summed.push((&loss.participant, &loss.reason, loss.count)),
        }
    }
    summed
}

/// Words over the steps for a hold that waits for someone to repair a
/// module.
fn held_words(held: &str, module: Option<&str>, name: &str, to: &str) -> String {
    match (held, module) {
        (HELD_AS_FORK, Some(module)) => format!(
            "The move is stuck: {module} on {to} couldn’t take {name} over, so it waits for a \
             repair."
        ),
        (CONTRACT_VIOLATION, Some(module)) => format!(
            "The move is stuck: {module} answered in a way it shouldn’t, so it waits for a repair."
        ),
        _ => "The move is stuck and waits for a repair.".into(),
    }
}

/// Entorhinal's refusal of a stop or a try, or no answer, in the app's own
/// words.
pub fn stop_refusal(failure: &Failure, name: &str, here: Here) -> String {
    stop_refusal_at(failure, name, here.place)
}

/// The same, for a move from the computer called `place` in a sentence:
/// this one, or the paired computer it started on.
pub fn stop_refusal_at(failure: &Failure, name: &str, place: &str) -> String {
    match failure.code() {
        None => super::UNANSWERED.into(),
        Some("operator_declined") => {
            "Verifying it’s you didn’t complete, so nothing changed.".into()
        }
        Some("operator_presence_unavailable") => format!(
            "{} couldn’t ask you to verify it’s you, so nothing changed.",
            capitalized(place)
        ),
        Some("unknown_move") => format!("{} has no move of {name} any more.", capitalized(place)),
        Some(_) => "The move couldn’t be stopped.".into(),
    }
}

/// The rail's second line for an Alfonso leaving this computer, from its
/// place alone, as the move to another harness has.
pub fn rail_line(place: Option<&Place>) -> Option<String> {
    let moving = leaving(place)?;
    Some(format!(
        "Moving to {}",
        moving
            .peer_name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(ANOTHER)
    ))
}

#[cfg(test)]
mod tests;
