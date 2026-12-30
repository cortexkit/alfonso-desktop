//! Builds the model the fleet-level panes draw from what the modules last said.
//!
//! Each Alfonso's model steps come from Astrocyte's feed and its stored steps
//! for the home session Prefrontal names. A board belongs to its Alfonso and
//! is held by its id, and shows while the Alfonso has a session; asks can
//! also name the Alfonso they belong to directly.

use std::collections::{HashMap, HashSet};

use cortexkit_agent_identity::{FleetProject, FleetWorkspace, Presence};

use crate::computer_labels::Machines;
use crate::model::{
    Agent, AgentState, Ask, AskKind, AskOption, LaneCount, Model, Place, Running, Secret, Workspace,
};
use crate::panes::needs::{ReadState, pending_notice};
use crate::vault_view;
use crate::wire::asks::{Asks, Pending};
use crate::wire::board::Boards;
use crate::wire::consent::{Approvals, Card, served_time::Clock};
use crate::wire::details::AgentDetails;
use crate::wire::fleet::Fleet;
use crate::wire::health::ModuleNames;
use crate::wire::places::Places;
use crate::wire::residence::{Activity, Residence, Residences};
use crate::wire::steps::{Steps, history};

mod turns;

pub(crate) use turns::cache_turn;

/// How often the app updates the clock of an otherwise quiet live model.
pub const CLOCK_REFRESH: std::time::Duration = std::time::Duration::from_secs(60);

/// The latest readings used to build the live model.
pub struct Sources<'a> {
    pub fleet: &'a Fleet,
    pub residences: &'a Residences,
    pub places: &'a Places,
    pub steps: &'a Steps,
    pub stored_steps: &'a history::History,
    pub boards: &'a Boards,
    pub asks: &'a Asks,
    pub approvals: &'a Approvals,
    pub module_names: &'a ModuleNames,
    pub details: &'a AgentDetails,
    /// This computer's name, when known, for approval cards.
    pub this_computer: Option<&'a str>,
    /// What the app calls each paired computer whose list holds a fleet
    /// card, by its fingerprint. Only such a card's words read it, to say
    /// where it is: it is display text, never part of what is compared,
    /// signed or sent.
    pub paired_names: &'a HashMap<String, String>,
    /// What each computer is called, in an Alfonso's place and on a card.
    pub machines: &'a Machines<'a>,
    /// The fingerprint of the paired computer that a place names as its
    /// holder, if this computer is paired with it.
    pub holder: &'a dyn Fn(&Place) -> Option<String>,
    /// The Alfonsos read from another computer, by id, each with what its
    /// Cache steps are joined from there.
    pub read_elsewhere: &'a HashMap<String, Elsewhere<'a>>,
}

/// An Alfonso read from a paired computer, as its model steps are joined:
/// its home session there, once that computer names it, as a harness and
/// a session id, and that computer's step feed while the app follows it.
/// This computer's step feed is joined to none of these Alfonsos: a
/// session that moved away keeps its id, and the steps this computer kept
/// of it are from before it left. Each computer's Astrocyte holds only the
/// steps made there.
#[derive(Default)]
pub struct Elsewhere<'a> {
    pub home: Option<(String, String)>,
    pub steps: Option<&'a Steps>,
}

/// What one build of the live model leaves for the next: the parts that
/// needn't be made again while nothing they were made from changed.
#[derive(Default)]
pub struct Kept {
    turns: turns::Kept,
}

/// Builds the live model at `now`, in milliseconds since the Unix epoch.
pub fn build(sources: &Sources<'_>, now: i64) -> Model {
    build_again(&mut Kept::default(), sources, now)
}

/// [`build`], for a model that replaces an earlier one. A part of `kept` that
/// still stands is shared with that earlier model, so that comparing the two
/// ends at the pointer.
pub fn build_again(kept: &mut Kept, sources: &Sources<'_>, now: i64) -> Model {
    let residences = &sources.residences.rows;
    let cache = kept.turns.by_agent(
        sources.steps,
        sources.stored_steps,
        residences,
        sources.read_elsewhere,
    );
    let last_step: HashMap<&str, i64> = cache
        .iter()
        .filter_map(|(id, turns)| Some((id.as_str(), turns.last()?.t)))
        .collect();
    let places = &sources.places.by_agent;
    let agents = agents(
        sources.fleet,
        residences,
        places,
        sources.machines,
        &last_step,
    );
    let mut model = Model::live(now, agents, cache);
    let homes: HashMap<&str, &str> = residences
        .values()
        .filter_map(|r| {
            Some((
                r.residence.as_ref()?.session.as_deref()?,
                r.agent_id.as_str(),
            ))
        })
        .collect();
    model.boards.clone_from(&sources.boards.by_agent);
    // While one failed read is waited out, what the last good one said stays.
    model.asks_unread = pending_notice(model.source, &[ReadState::asks(sources.asks)])
        .filter(|_| !sources.asks.misses.waited_out())
        .map(str::to_owned);
    let mut left_behind = HashSet::new();
    model.asks = Vec::new();
    for pending in sources.asks.waiting() {
        let ask = place_ask(pending, &homes);
        if places
            .get(&ask.agent)
            .is_some_and(|place| moved_on(&ask.id, place, sources))
        {
            left_behind.insert(ask.id);
        } else {
            model.asks.push(ask);
        }
    }
    model.asks.extend({
        let names = CardNames::new(
            &model,
            sources.machines,
            sources.this_computer,
            sources.paired_names,
        );
        sources
            .approvals
            .cards
            .values()
            .map(|card| {
                approval(
                    card,
                    &names,
                    sources.module_names,
                    sources.approvals.computer_of(&card.id),
                    sources.approvals.clock_of(&card.id),
                )
            })
            .collect::<Vec<_>>()
    });
    model.end_answered_waits(|id| left_behind.contains(id) || sources.asks.over(id));
    model.mark_kept_waits();
    let all = sources.details;
    for (agent, details) in &all.by_agent {
        // A fleet row is authoritative, including removal of its project.
        // Details can supply the project before that row has arrived.
        if !residences.contains_key(agent)
            && let Some(row) = model.agents.iter_mut().find(|row| row.id == *agent)
        {
            row.reference_project.clone_from(&details.project);
        }
        // The first page and every older page read as the person scrolled.
        model.work.insert(agent.clone(), all.listed(agent));
        model
            .timeline
            .insert(agent.clone(), details.timeline.clone());
        let mut closed = all.closed_asks(agent);
        closed.retain(|row| {
            !model.asks.iter().any(|ask| {
                ask.agent == *agent
                    && ask.id == row.id
                    && (ask.reopening.previous.is_some() || ask.kept.is_some())
                    && row.revision.is_none_or(|revision| {
                        ask.reopening.revision.is_some_and(|open| open > revision)
                    })
            })
        });
        model.closed_asks.insert(agent.clone(), closed);
    }
    model
}

/// A number that changes whenever Prefrontal's fleet row says `row`'s board
/// did: its status line and each lane's title and item counts. A board is read
/// once per value.
///
/// The row's times are not enough. An item changing state moves neither the
/// board's `updatedAtMs`, which is when its status line was posted, nor the
/// row's `latestActivityMs`, so a board read only when they moved stayed as
/// it was while its lanes changed.
pub fn board_change(row: Option<&Residence>) -> i64 {
    // An ask answered changes the row's ask count and ends board waits on
    // it, which Prefrontal reports when the board is read again.
    change_of(&(
        row.and_then(|r| r.board.as_ref()),
        row.and_then(|r| r.pending_ask_count),
    ))
}

/// A number that changes whenever Prefrontal's fleet row says `row`'s delegated
/// work or timeline may have: its board (the timeline tells of board
/// changes), its running work, and its newest activity. A change of busy or
/// idle alone doesn't count, so a working Alfonso's details aren't read again
/// each time it turns.
pub fn details_change(row: Option<&Residence>) -> i64 {
    change_of(&(work_change(row), row.and_then(|r| r.latest_activity_ms)))
}

/// The part of [`details_change`] that is read at once: the board and the
/// delegated work. Activity alone changes with every step of a working
/// Alfonso, so it is read less often.
pub fn work_change(row: Option<&Residence>) -> i64 {
    change_of(&(board_change(row), row.and_then(|r| r.work)))
}

/// `value` as a number that differs when it does.
fn change_of(value: &impl std::hash::Hash) -> i64 {
    use std::hash::{BuildHasher, BuildHasherDefault};
    BuildHasherDefault::<std::hash::DefaultHasher>::default().hash_one(value) as i64
}

/// Why the delegated work and timeline of `agent` are not shown yet.
pub fn details_notice(agent: &str, details: &AgentDetails) -> String {
    match details.failed.get(agent) {
        Some(reason) => reason.clone(),
        None => "Reading\u{2026}".into(),
    }
}

/// What a pane says when an Alfonso has no home session to read: that
/// Prefrontal has not said yet, or, once it has, that there is none.
pub fn no_session(residences: &Residences) -> String {
    if residences.read {
        "This Fonso has no session to read.".into()
    } else {
        "Reading\u{2026}".into()
    }
}

/// Why the board of `agent` has no lanes to show yet.
pub fn board_notice(agent: &str, boards: &Boards) -> String {
    match boards.failed.get(agent) {
        Some(reason) => reason.clone(),
        None => "Reading the board\u{2026}".into(),
    }
}

/// An ask placed on the Alfonso that asked: a worker's on the Alfonso it
/// works for, any other on the Alfonso whose session filed it, as Prefrontal
/// names it. Prefrontal names that Alfonso from the session's registration, so
/// the ask stays on it while it isn't running. An ask Prefrontal names no
/// Alfonso for goes on the Alfonso whose home session asked; one from a
/// session no Alfonso calls home belongs to none, and shows only where every
/// ask waiting on the person shows.
/// Whether ask `id` is only a leftover on a computer that its Fonso has left.
/// Its open asks went along, so once the computer that holds the Fonso now
/// answers and doesn't list it, it was answered there. The computer it left
/// can't say so while it is off, and would show it until it is on again.
fn moved_on(id: &str, place: &Place, sources: &Sources<'_>) -> bool {
    let asks = sources.asks;
    let Some(Some(lists_it)) = asks.computer_of(id) else {
        return false;
    };
    if asks.known_on(Some(lists_it)) || place.stale || place.moving.is_some() {
        return false;
    }
    match place.status.as_str() {
        "held_here" => asks.known_on(None),
        "held_elsewhere" => (sources.holder)(place)
            .is_some_and(|holder| holder != lists_it && asks.known_on(Some(&holder))),
        _ => false,
    }
}

fn place_ask(pending: &Pending, homes: &HashMap<&str, &str>) -> Ask {
    let mut ask = pending.ask.clone();
    let home = pending
        .asker_session
        .as_deref()
        .and_then(|session| homes.get(session));
    ask.agent = pending
        .head_agent
        .clone()
        .or_else(|| pending.asker_agent.clone())
        .or_else(|| home.map(|agent| agent.to_string()))
        .unwrap_or_default();
    ask
}

/// The names a vault card's statements refer to by id: the fleet's agents,
/// and the computers the Computers view has read.
struct CardNames<'a> {
    agents: HashMap<String, String>,
    computers: &'a Machines<'a>,
    this_computer: Option<String>,
    /// [`Sources::paired_names`], for the route of a fleet card alone.
    paired: HashMap<String, String>,
}

impl<'a> CardNames<'a> {
    #[cfg(any(test, feature = "test-support"))]
    fn nobody(computers: &'a Machines<'a>) -> Self {
        Self {
            agents: HashMap::new(),
            computers,
            this_computer: None,
            paired: HashMap::new(),
        }
    }

    fn new(
        model: &Model,
        computers: &'a Machines<'a>,
        this_computer: Option<&str>,
        paired: &HashMap<String, String>,
    ) -> Self {
        Self {
            agents: model
                .agents
                .iter()
                .map(|agent| (agent.id.clone(), agent.name.clone()))
                .collect(),
            computers,
            this_computer: this_computer.map(str::to_owned),
            paired: paired.clone(),
        }
    }
}

impl vault_view::Names for CardNames<'_> {
    fn agent(&self, id: &str) -> Option<String> {
        self.agents.get(id).cloned()
    }

    fn computer(&self, member_id: &str) -> Option<String> {
        let fingerprint = member_id.strip_prefix("fed-computer:")?;
        self.computers.label(fingerprint, None)
    }

    fn this_computer(&self) -> Option<String> {
        self.this_computer.clone()
    }
}

impl CardNames<'_> {
    /// What the app calls the paired computer whose list, held under this
    /// fingerprint, holds a fleet card.
    fn route_named(&self, fingerprint: &str) -> Option<&str> {
        self.paired.get(fingerprint).map(String::as_str)
    }
}

/// An approval card as an approval ask, on the Alfonso it is for: the head
/// whose worker asks, or the agent itself. A card from a module with no
/// agent behind it belongs to no Alfonso and shows only where every ask
/// waiting on the person shows. Its options keep their ids, which an answer
/// names.
///
/// The ask stands among asks of other computers, so it ends in this
/// computer's time: `clock` is the clock of the computer that lists the
/// card. Its vault items keep their own computer's times, since rules that
/// look at this one card judge them by that clock.
fn approval(
    card: &Card,
    names: &CardNames,
    modules: &ModuleNames,
    computer: Option<&str>,
    clock: Clock,
) -> Ask {
    let expires = card.expires_at.map(|at| clock.our_time(at));
    use crate::vault_access_view as access;
    let approval = |target| {
        Some(Box::new(crate::model::ApprovalInfo {
            high_priority: card.high_priority,
            target,
            round: card.round,
            computer: computer.map(str::to_owned),
        }))
    };
    if let Some((title, service)) = card.grant_text() {
        // A retained ask can outlive its card. Keep only the verified summary
        // and no choices or input from the ordinary approval routes.
        return Ask {
            id: card.id.clone(),
            agent: String::new(),
            kind: AskKind::Approval,
            at: card.created_at,
            expires,
            approval: approval(None),
            q: title.to_owned(),
            label: None,
            will: service.map(str::to_owned),
            machine: None,
            context: None,
            why: None,
            scope: None,
            attachments: Vec::new(),
            reviews: Vec::new(),
            answer_photos: false,
            answer: None,
            answer_artifact_ids: Vec::new(),
            answer_attachments: Vec::new(),
            options: Vec::new(),
            default: None,
            form: None,
            thread: Vec::new(),
            facts: Vec::new(),
            recipient: None,
            author_texts: Vec::new(),
            laid_out: Default::default(),
            secret: None,
            vault: None,
            hire: None,
            kept: None,
            reopening: Default::default(),
        };
    }
    let is_access = card.kind == access::KIND;
    // A fleet card's two actions read as their option's id and effect say,
    // never as the card labels them.
    let shown = |choice: &crate::wire::consent::Choice| {
        // The labels of the buttons and the default answer must agree.
        // A project can keep the approved values without changing its file.
        if choice.id == "decline"
            && choice.effect == "decline"
            && let Some(plan) = &card.plan
        {
            return if plan.answer_note.is_some() {
                "Keep the approved ones"
            } else if plan.decline_does == crate::settings_card_approval::NoDoes::PutsBack {
                "Undo the change"
            } else {
                "Don’t use the new settings"
            }
            .to_owned();
        }
        card.fleet
            .as_ref()
            .and_then(|_| crate::fleet_secret_card::word(choice))
            .map_or_else(|| choice.label.clone(), str::to_owned)
    };
    let label = |id: &str| card.options.iter().find(|o| o.id == id).map(shown);
    // Who asks and what it acts on, as the card's second line.
    let will = [
        Some(card.requester.clone()).filter(|r| !r.is_empty()),
        card.target.clone(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" \u{b7} ");
    let vault = card.vault.as_ref().map(|vault| {
        // A fleet card names the computer whose list holds it.
        let route = match computer {
            None => vault_view::Route::Here,
            Some(fingerprint) => vault_view::Route::Paired(names.route_named(fingerprint)),
        };
        vault_view::view_on(vault, card.expires_at, card.agent.as_deref(), names, route)
            .with_job(card.worker_title.as_deref().filter(|_| card.via_worker))
    });
    let header = if is_access {
        Some(access::title(access::access(card.vault.as_ref()), modules).to_string())
    } else {
        vault.as_ref().and_then(|vault| vault.header.clone())
    };
    let heading = crate::panes::ask_dialog::approval::heading(card, header);
    // The vault's own request, which names no Fonso, belongs to none of
    // them, whatever head the card's subject hints at.
    let agent = if crate::fleet_secret_card::names_no_fonso(card) {
        String::new()
    } else {
        // An automation's verified Fonso id goes through the same Ask.agent
        // path as a permission card's subject id: the model groups, counts
        // and names it only when its fleet holds that Fonso, and places it
        // with the module's cards otherwise. Nothing signed reads it.
        card.agent
            .clone()
            .or_else(|| card.author_agent.clone())
            .unwrap_or_default()
    };
    Ask {
        id: card.id.clone(),
        agent,
        kind: AskKind::Approval,
        recipient: None,
        at: card.created_at,
        expires,
        approval: approval(card.target.clone()),
        q: heading.question,
        label: heading.label,
        will: if is_access {
            Some(access::REQUESTER.into())
        } else {
            Some(will).filter(|w| !w.is_empty())
        },
        machine: None,
        context: heading.context,
        why: None,
        scope: None,
        attachments: Vec::new(),
        reviews: Vec::new(),
        answer_photos: false,
        answer: None,
        answer_artifact_ids: Vec::new(),
        answer_attachments: Vec::new(),
        options: card
            .options
            .iter()
            .map(|choice| AskOption {
                label: shown(choice),
                grant: card.allows(choice),
                rec: false,
                id: Some(choice.id.clone()),
                danger: choice.danger,
                detail: choice.detail.clone(),
            })
            .collect(),
        default: card.default.as_deref().and_then(label),
        form: None,
        thread: Vec::new(),
        facts: card.facts.clone(),
        // What changed first, for a new version, then what it does, as the
        // flow-card design orders them and the phone draws them. A card that
        // compares versions row by row says what changed there instead: its
        // requester keeps `changes` only for readers that can't draw one.
        author_texts: [
            card.changes.as_ref().filter(|_| card.comparison.is_none()),
            card.explanation.as_ref(),
        ]
        .into_iter()
        .flatten()
        .map(|said| (said.label.clone(), said.text.clone()))
        .collect(),
        laid_out: crate::model::LaidOut {
            warnings: card.warnings.clone(),
            comparison: card.comparison.clone(),
            capabilities: card.capabilities.clone(),
        },
        secret: secret(card),
        vault,
        hire: None,
        // Approval cards come from cingulate; only a question is kept.
        kept: None,
        reopening: Default::default(),
    }
}

/// What `card` asks the person to type before it can be granted, if
/// anything: a field when this app can seal it, or else a mark that the card
/// can only be declined here.
fn secret(card: &Card) -> Option<Secret> {
    use crate::wire::consent::Input;
    let first = card.inputs.first()?;
    Some(match first {
        Input::SealedText(spec) if card.can_grant() => Secret::Field {
            label: spec.label.clone(),
            max_bytes: usize::from(spec.max_bytes),
        },
        _ => Secret::Unsupported,
    })
}

/// An approval as an ask without fleet or computer names, for view tests.
#[cfg(any(test, feature = "test-support"))]
pub fn tests_approval(card: &Card) -> Ask {
    approval(
        card,
        &CardNames::nobody(&Machines::default()),
        &ModuleNames::default(),
        None,
        Clock::default(),
    )
}

/// What an Alfonso is doing, and since when. A turn on hold is not working,
/// even if its session is still busy. Otherwise its own status word decides
/// between waiting on others and idle, timed from its session's last change.
/// With nothing known about its session, use the time of its last model step.
fn state(residence: Option<&Residence>, last_step: Option<i64>) -> (AgentState, i64) {
    let Some(residence) = residence else {
        return (AgentState::Unknown, last_step.unwrap_or(0));
    };
    if let Some(pause) = &residence.paused {
        return (AgentState::Paused, pause.since_ms);
    }
    let word = residence
        .board
        .as_ref()
        .and_then(|b| b.status_state.as_deref());
    let at = residence.activity_at_ms.unwrap_or(0);
    match residence.activity {
        Activity::Busy => (AgentState::Working, at),
        Activity::Idle if matches!(word, Some("waiting" | "blocked")) => (AgentState::Waiting, at),
        Activity::Idle => (AgentState::Idle, at),
        Activity::Unknown | Activity::Other(_) => (AgentState::Unknown, last_step.unwrap_or(0)),
    }
}

/// The fleet's agents as the panes show them. Every Alfonso Entorhinal lists
/// is one, a hire included: a hire is an Alfonso the person works with, in
/// the rail with the others.
fn agents(
    fleet: &Fleet,
    residences: &HashMap<String, Residence>,
    places: &HashMap<String, crate::model::Place>,
    machines: &Machines<'_>,
    last_step: &HashMap<&str, i64>,
) -> Vec<Agent> {
    fleet
        .agents
        .values()
        .map(|a| {
            let residence = residences.get(&a.agent_id);
            let (state, since) = state(residence, last_step.get(a.agent_id.as_str()).copied());
            Agent {
                id: a.agent_id.clone(),
                name: a.display_name.clone(),
                reference_project: residence.and_then(|r| r.project.clone()),
                reporting: residence.map(|r| r.reporting.clone()).unwrap_or_default(),
                project_supervisor: residence.and_then(|r| r.supervisor_agent_id.clone()),
                project: place(&a.project, &a.workspace),
                project_id: match &a.project {
                    Presence::Present(project) => Some(project.id.clone()),
                    _ => None,
                },
                workspace: match &a.workspace {
                    Presence::Present(workspace) => Some(Workspace {
                        id: workspace.id.clone(),
                        name: workspace.name.clone(),
                    }),
                    _ => None,
                },
                state,
                since,
                paused: residence.and_then(|r| r.paused.clone()),
                pending: residence.and_then(|r| r.pending_ask_count),
                creature: match &a.avatar {
                    Presence::Present(avatar) => Some(avatar.fingerprint.clone()),
                    _ => None,
                },
                lanes: residence
                    .and_then(|r| r.board.as_ref()?.lanes.as_ref())
                    .map(|lanes| {
                        lanes
                            .iter()
                            .map(|lane| LaneCount {
                                title: lane.title.clone(),
                                pending: lane.pending,
                                active: lane.active,
                                blocked: lane.blocked,
                                done: lane.done,
                                on_user: lane.on_user,
                            })
                            .collect()
                    }),
                running: residence.and_then(|r| r.work).map(|work| Running {
                    masons: work.masons,
                    sidekicks: work.sidekicks,
                    consults: work.consults,
                    campaigns: work.campaigns,
                }),
                status: residence
                    .and_then(|r| r.board.as_ref()?.status_text.clone())
                    .unwrap_or_default(),
                harness: residence
                    .and_then(|r| r.residence.as_ref())
                    .map(|s| s.harness.clone())
                    .unwrap_or_default(),
                // The front end supplies the creature's colours once it is
                // drawn; grey until then.
                tint: String::new(),
                ground: None,
                accent: String::new(),
                model: String::new(),
                mc: false,
                unreadable: residence
                    .map(|r| r.unavailable_groups.clone())
                    .unwrap_or_default(),
                dnd: residence.map(|r| r.dnd_layers.clone()).unwrap_or_default(),
                place: places.get(&a.agent_id).map(|place| place.named(machines)),
                plan: residence.and_then(|r| r.plan.clone()),
            }
        })
        .collect()
}

/// Where an agent works: its project, or failing that its workspace.
fn place(project: &Presence<FleetProject>, workspace: &Presence<FleetWorkspace>) -> String {
    // `Presence` may gain variants, so anything but a present value reads as
    // not said.
    let project = match project {
        Presence::Present(p) => Some(&p.name),
        _ => None,
    };
    let workspace = match workspace {
        Presence::Present(w) => Some(&w.name),
        _ => None,
    };
    project.or(workspace).cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::model::{Shared, Turn, ViewRef};

    fn turns_by_agent(
        steps: &Steps,
        stored: &history::History,
        residences: &HashMap<String, Residence>,
        read_elsewhere: &HashMap<String, Elsewhere<'_>>,
    ) -> HashMap<String, Shared<Vec<Turn>>> {
        turns::Kept::default().by_agent(steps, stored, residences, read_elsewhere)
    }

    #[test]
    fn a_board_is_read_again_when_its_lanes_change_though_its_times_stay() {
        use crate::wire::residence::Residence;
        let row = |blocked: u32, latest_activity: i64| -> Residence {
            serde_json::from_value(serde_json::json!({
                "agentId": "agent_a",
                "residence": null,
                "activity": "idle",
                "latestActivityMs": latest_activity,
                "board": {
                    "statusText": "Working",
                    "updatedAtMs": 100,
                    "truncated": false,
                    "lanes": [{
                        "laneId": "l1", "title": "Releases", "pending": 0,
                        "active": 1, "blocked": blocked, "done": 4, "onUser": 0
                    }]
                }
            }))
            .unwrap()
        };
        // As Prefrontal's watch can send it: a lane's counts changed while
        // the board's time and the row's newest activity stayed put.
        let (before, after) = (row(1, 100), row(3, 100));
        assert_ne!(board_change(Some(&before)), board_change(Some(&after)));
        assert_eq!(
            board_change(Some(&before)),
            board_change(Some(&row(1, 100)))
        );
        assert_ne!(details_change(Some(&before)), details_change(Some(&after)));
        // Newer activity reads the details again, and leaves the board.
        assert_ne!(
            details_change(Some(&before)),
            details_change(Some(&row(1, 200)))
        );
        assert_eq!(
            board_change(Some(&before)),
            board_change(Some(&row(1, 200)))
        );
        // Only the board and the work are read at once.
        assert_eq!(work_change(Some(&before)), work_change(Some(&row(1, 200))));
        assert_ne!(work_change(Some(&before)), work_change(Some(&after)));
    }
    use crate::wire::fleet::{Owner, Owners};
    use crate::wire::steps::{Bar, Health, Session, Step, Summary};

    fn bar(at_ms: u64, cached: Option<u64>, health: Health) -> Bar {
        feed_bar(at_ms, cached, health, None)
    }

    fn feed_bar(at_ms: u64, cached: Option<u64>, health: Health, run: Option<&str>) -> Bar {
        let verdict = match health {
            Health::ColdStart => "cold_start",
            Health::Stable => "stable",
            Health::Warning => "warning",
            Health::Bust => "bust",
            Health::FullBust => "full_bust",
            Health::Unknown => "unknown",
            Health::Other => "future_verdict",
        };
        Bar {
            step: Step::test_row(
                serde_json::from_value(serde_json::json!({
                    "cursor": "c1", "harness": "pi", "session": "ses",
                    "step_ref": format!("step_{at_ms}"), "source": "file",
                    "occurred_at_ms": at_ms, "prompt": 100, "verdict": verdict,
                    "prompt_dropped": false, "cache_read": cached, "run_id": run
                }))
                .unwrap(),
            ),
        }
    }

    #[test]
    fn cache_runs_survive_the_join_to_an_alfonso() {
        let step = feed_bar(1000, Some(90), Health::Stable, Some("run_cache_example"));
        let mut steps = Steps::default();
        steps.summary = Arc::new(Summary {
            sessions: vec![session("ses_cache", vec![step])],
        });
        let residences = HashMap::from([(
            "agent_cache".into(),
            residence(serde_json::json!({
                "agentId": "agent_cache", "activity": "idle",
                "residence": {"harness": "pi", "session": "ses_cache", "state": "active"}
            })),
        )]);
        assert_eq!(
            turns_by_agent(
                &steps,
                &history::History::default(),
                &residences,
                &HashMap::new()
            )["agent_cache"][0]
                .run_id
                .as_deref(),
            Some("run_cache_example")
        );
    }

    #[test]
    fn stored_cache_steps_keep_the_recorded_turn_without_guessing_a_missing_one() {
        let mut reply: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../fixtures/usage-cache-steps-v1/reply-row-every-member.json"
        ))
        .unwrap();
        let rows = reply["result"]["steps"].as_array_mut().unwrap();
        assert_eq!(rows.len(), 3);
        for row in &mut rows[..2] {
            row["run_id"] = serde_json::json!("run_first");
        }
        let answer = history::decode(&serde_json::to_vec(&reply).unwrap()).unwrap();
        let home = answer.session.clone();
        let residences = HashMap::from([(
            "agent".into(),
            residence(serde_json::json!({
                "agentId":"agent", "activity":"idle",
                "residence":{"harness":home.harness,"session":home.session,"state":"active"}
            })),
        )]);
        let mut stored = history::History::default();
        let read = stored.begin("agent".into(), home).unwrap();
        stored.finish(read, Ok(answer));
        let joined = turns_by_agent(&Steps::default(), &stored, &residences, &HashMap::new());
        let steps = crate::panes::cache::agent_steps(&joined["agent"], &HashMap::new());
        assert_eq!(
            steps
                .iter()
                .map(|s| s.run_id.as_deref())
                .collect::<Vec<_>>(),
            [Some("run_first"), Some("run_first"), None]
        );
    }

    /// The Tracker's live feed carries an Antigravity chat's requests under
    /// the chat's own id, so its Cache pane draws them. A failed request,
    /// which reported no counts, is no bar.
    #[test]
    fn an_antigravity_chat_draws_its_recorded_requests() {
        use crate::wire::steps::Event;
        let body = fixture_bytes!("usage-cache-steps-antigravity-v1/reply-steps-read.json");
        let feed: cortexkit_usage_steps::ReadReply = crate::wire::decode(body).unwrap();
        assert_eq!(feed.rows.len(), 3);
        let session = feed.rows[0].session.clone();
        let residences = HashMap::from([(
            "agent".into(),
            residence(serde_json::json!({
                "agentId": "agent", "activity": "idle",
                "residence": {"harness": "antigravity", "session": session, "state": "active"}
            })),
        )]);
        let mut steps = Steps::default();
        steps.apply(Event::Reply(feed));
        let stored = history::History::default();
        let turns = turns_by_agent(&steps, &stored, &residences, &HashMap::new());
        let drawn: Vec<_> = turns["agent"]
            .iter()
            .map(|turn| (turn.input, turn.bust.is_some()))
            .collect();
        assert_eq!(drawn, [(42_000, false), (43_500, true)]);

        let kept = history::decode(fixture_bytes!(
            "usage-cache-steps-antigravity-v1/reply-cache-steps.json"
        ))
        .unwrap();
        assert_eq!(
            (kept.session.harness.as_str(), kept.steps.len()),
            ("antigravity", 3)
        );
        // The library knows Antigravity as a feed host, so the stored read
        // goes out for such a chat, under the names its reply gives.
        assert_eq!(
            history::Session::for_chat("antigravity", &kept.session.session),
            Some(kept.session)
        );
    }

    #[test]
    fn stored_cache_steps_join_with_feed_by_harness_and_step_with_feed_winning() {
        use crate::wire::steps::Event;
        let body =
            include_bytes!("../../../fixtures/usage-cache-causes-v1.1/reply-cache-steps.json");
        let answer = history::decode(body).unwrap();
        let home = answer.session.clone();
        let residences = HashMap::from([(
            "agent".into(),
            residence(serde_json::json!({
                "agentId": "agent", "activity": "idle",
                "residence": {"harness": home.harness, "session": home.session, "state": "active"}
            })),
        )]);
        let mut stored = history::History::default();
        let read = stored.begin("agent".into(), home.clone()).unwrap();
        stored.finish(read, Ok(answer));
        let elsewhere = HashMap::new();
        let mut steps = Steps::default();
        let joined = turns_by_agent(&steps, &stored, &residences, &elsewhere);
        let old = joined
            .get("agent")
            .expect("stored steps must draw without any feed rows");
        assert_eq!(old.len(), 15);
        assert!(
            steps.summary.sessions.is_empty(),
            "stored history is not the live feed"
        );
        let view_bust = old[7].bust.as_ref().unwrap();
        assert_eq!(
            view_bust.cause,
            "Nothing read from cache: Magic Context changed what the model sees"
        );
        assert_eq!(
            view_bust.view,
            Some(ViewRef {
                harness: "pi".into(),
                session: home.session.clone(),
                version: 2
            })
        );

        let feed = include_bytes!("../../../fixtures/usage-cache-causes-v1.1/reply-feed-read.json");
        let mut feed: cortexkit_usage_steps::ReadReply = crate::wire::decode(feed).unwrap();
        // Change the prompt in the feed's copy so we can tell which copy won.
        feed.rows
            .retain(|row| matches!(row.step_ref.as_str(), "cause-view_changed" | "baseline-0"));
        for row in &mut feed.rows {
            if row.step_ref == "cause-view_changed" {
                row.prompt = 731;
            } else {
                // Same reference, different harness: a separate step.
                row.harness = "codex".into();
                row.occurred_at_ms += 1;
            }
        }
        steps.apply(Event::Reply(feed));
        let feed_only = turns_by_agent(
            &steps,
            &history::History::default(),
            &residences,
            &elsewhere,
        );
        assert_eq!(feed_only["agent"].len(), 2);
        let merged = turns_by_agent(&steps, &stored, &residences, &elsewhere);
        let turns = &merged["agent"];
        assert_eq!(
            turns.len(),
            16,
            "merge only matching harness and step references"
        );
        assert_eq!(turns[8].input, 731, "the feed's copy must win");
        assert!(turns.windows(2).all(|pair| pair[0].t <= pair[1].t));
    }

    /// Older steps read later stay out of the model, which the Cache pane
    /// joins them to, but for those a long day of the feed reaches back over:
    /// they stand among its rows, the feed's own copy winning. All replies
    /// here are made up.
    #[test]
    fn older_stored_steps_join_the_model_only_among_the_feeds_rows() {
        use crate::wire::steps::Event;
        let page = |numbers: std::ops::Range<i64>, earlier: bool| {
            let steps: Vec<_> = numbers
                .map(|n| {
                    serde_json::json!({
                        "cursor": n, "step_ref": format!("attempt-{n}"), "run_id": null,
                        "occurred_at_ms": n * 1000, "prompt": 100, "cache_read": 90,
                        "verdict": "stable", "prompt_dropped": false, "retention": null
                    })
                })
                .collect();
            let reply = serde_json::json!({
                "harness": "broca", "session": "alfonso:head",
                "earlier_steps": earlier, "undated_steps": 0, "steps": steps
            });
            history::decode(reply.to_string().as_bytes())
        };
        let feed: Vec<_> = [15, 17, 22]
            .iter()
            .map(|n| {
                serde_json::json!({
                    "cursor": format!("c{n}"), "harness": "broca", "source": "runner",
                    "step_ref": format!("attempt-{n}"), "session": "alfonso:head",
                    "occurred_at_ms": n * 1000, "prompt": 731, "prompt_dropped": false,
                    "verdict": "stable"
                })
            })
            .collect();
        let feed = serde_json::json!({"rows": feed, "through": "c22"});
        let mut steps = Steps::default();
        steps.apply(Event::Reply(serde_json::from_value(feed).unwrap()));
        let residences = HashMap::from([(
            "agent".into(),
            residence(serde_json::json!({
                "agentId": "agent", "activity": "idle",
                "residence": {"harness": "broca", "session": "alfonso:head", "state": "active"}
            })),
        )]);
        let home = residences["agent"].residence.as_ref().unwrap();
        let home = history::Session::for_home(home).expect("Model Runner's steps are stored");
        let mut stored = history::History::default();
        let read = stored.begin("agent".into(), home).unwrap();
        stored.finish(read, page(20..23, true));
        let read = stored.begin_older("agent").unwrap();
        stored.finish(read, page(10..20, false));
        let joined = turns_by_agent(&steps, &stored, &residences, &HashMap::new());
        let turns: Vec<_> = joined["agent"]
            .iter()
            .map(|turn| (turn.t / 1000, turn.input))
            .collect();
        assert_eq!(
            turns,
            [
                (15, 731),
                (16, 100),
                (17, 731),
                (18, 100),
                (19, 100),
                (20, 100),
                (21, 100),
                (22, 731)
            ]
        );
        let loaded = stored.held("agent").unwrap();
        let ledger = crate::panes::cache::Ledger::live(
            None,
            loaded.older().clone(),
            crate::panes::cache::agent_steps(&joined["agent"], &HashMap::new()),
            Some(loaded.edge()),
        );
        let times: Vec<_> = (0..ledger.len()).map(|at| ledger.time(at) / 1000).collect();
        assert_eq!(times, (10..23).collect::<Vec<_>>(), "each step once");
        assert_eq!(ledger.step(12).place, Some(13));
    }

    /// A stopped step's estimate marks reach an Alfonso's cache turns from
    /// stored history and from the feed, and through them its Cache pane
    /// and Fleet card. A fall in the prompt is a reduction only when both
    /// sides were measured, and the newest turns' rate is approximate only
    /// when a turn it counts was estimated.
    #[test]
    fn estimate_marks_reach_an_alfonsos_turns_reductions_and_rate() {
        use crate::panes::{cache, fleet};
        use crate::wire::steps::Event;

        let home_of = |harness: &str, session: &str| {
            HashMap::from([(
                "agent".to_string(),
                residence(serde_json::json!({
                    "agentId": "agent", "activity": "idle",
                    "residence": {"harness": harness, "session": session, "state": "active"}
                })),
            )])
        };
        // Stored history: a cold start, a stable step, then a measured fall
        // of 28,098 tokens to a full bust. `marks` names each step's
        // estimated counts.
        let stored_turns = |marks: [&[&str]; 3]| {
            let mut reply: serde_json::Value = serde_json::from_slice(include_bytes!(
                "../../../fixtures/usage-cache-steps-v1/reply-row-every-member.json"
            ))
            .unwrap();
            let rows = reply["result"]["steps"].as_array_mut().unwrap();
            for (row, names) in rows.iter_mut().zip(marks) {
                if !names.is_empty() {
                    row["estimated"] = serde_json::json!(names);
                }
            }
            let answer = history::decode(&serde_json::to_vec(&reply).unwrap()).unwrap();
            let home = answer.session.clone();
            let residences = home_of(&home.harness, &home.session);
            let mut stored = history::History::default();
            let read = stored.begin("agent".into(), home).unwrap();
            stored.finish(read, Ok(answer));
            turns_by_agent(&Steps::default(), &stored, &residences, &HashMap::new())
                .remove("agent")
                .unwrap()
        };
        let fall =
            |turns: &[Turn]| cache::reduction_at(&cache::agent_steps(turns, &HashMap::new()), 2);
        let measured = stored_turns([&[], &[], &[]]);
        assert_eq!(fall(&measured), Some(28_098), "a measured fall");
        let to = stored_turns([&[], &[], &["input"]]);
        assert_eq!(
            (to[1].prompt_estimated, to[2].prompt_estimated),
            (false, true)
        );
        assert_eq!(fall(&to), None, "a fall to an estimate");
        let from = stored_turns([&[], &["input"], &[]]);
        assert_eq!(
            (from[1].prompt_estimated, from[2].prompt_estimated),
            (true, false)
        );
        assert_eq!(fall(&from), None, "a fall from an estimate");

        // The rate counts the stable step and the bust, never the cold start.
        let plain = fleet::recent_hit(&measured);
        assert_eq!(plain, "93.1%");
        assert_eq!(
            fleet::recent_hit(&stored_turns([&["input"], &[], &[]])),
            plain,
            "an estimate the rate leaves out leaves it measured"
        );
        assert_eq!(fleet::recent_hit(&from), "≈93.1%");
        let read = stored_turns([&[], &["cache_read"], &[]]);
        assert!(read[1].cached_estimated && !read[2].cached_estimated);
        assert_eq!(fleet::recent_hit(&read), "≈93.1%");

        // Spending Tracker's pinned stopped steps, read from the feed.
        let mut feed = crate::wire::steps::estimated_sample();
        feed.next = None;
        let residences = home_of("pi", &feed.rows[0].session.clone());
        let mut steps = Steps::default();
        steps.apply(Event::Reply(feed));
        let joined = turns_by_agent(
            &steps,
            &history::History::default(),
            &residences,
            &HashMap::new(),
        );
        let turns = &joined["agent"];
        assert_eq!(
            turns
                .iter()
                .map(|t| (t.prompt_estimated, t.cached_estimated))
                .collect::<Vec<_>>(),
            [(false, false), (false, false), (true, false)]
        );
        let shown = cache::agent_steps(turns, &HashMap::new());
        let crash = cache::tip(&shown[2], "Step", 0, None, None);
        assert!(crash.contains("\nContext about 64\n"), "{crash}");
        assert_eq!(fleet::recent_hit(turns), "–", "no turn can be judged");
    }

    fn session(id: &str, bars: Vec<Bar>) -> Arc<Session> {
        Arc::new(Session {
            harness: "pi".into(),
            session: id.into(),
            model: None,
            provider: None,
            bars,
        })
    }

    /// The chart is the head's own session: a worker or sidekick session the
    /// Alfonso launched, which entorhinal names it the owner of, stays out,
    /// even when its steps fall between the head's.
    #[test]
    fn an_alfonsos_chart_is_its_home_sessions_steps_not_its_workers() {
        let mut steps = Steps::default();
        steps.summary = Arc::new(Summary {
            sessions: vec![
                session("worker", vec![bar(15, Some(5), Health::FullBust)]),
                session(
                    "home",
                    vec![
                        bar(10, None, Health::ColdStart),
                        bar(20, Some(5), Health::FullBust),
                        bar(30, Some(90), Health::Stable),
                    ],
                ),
                session("other", vec![bar(15, Some(100), Health::Stable)]),
            ],
        });
        let residences = HashMap::from([(
            "agent_1".to_string(),
            residence(serde_json::json!({
                "agentId": "agent_1", "activity": "idle",
                "residence": {"harness": "pi", "session": "home", "state": "active"},
            })),
        )]);
        let by_agent = turns_by_agent(
            &steps,
            &history::History::default(),
            &residences,
            &HashMap::new(),
        );
        assert_eq!(
            by_agent.len(),
            1,
            "a session no Fonso calls home is no one's chart"
        );
        // Read from another computer, the Alfonso's home is no longer the
        // session this computer's feed kept steps of.
        let elsewhere = HashMap::from([("agent_1".to_string(), Elsewhere::default())]);
        assert!(
            turns_by_agent(
                &steps,
                &history::History::default(),
                &residences,
                &elsewhere
            )
            .is_empty()
        );
        // Its chart is the paired computer's feed's steps in the home that
        // computer names, and never this computer's.
        let mut there = Steps::default();
        there.summary = steps.summary.clone();
        let read_there = HashMap::from([(
            "agent_1".to_string(),
            Elsewhere {
                home: Some(("pi".into(), "home".into())),
                steps: Some(&there),
            },
        )]);
        let joined = turns_by_agent(
            &Steps::default(),
            &history::History::default(),
            &residences,
            &read_there,
        );
        assert_eq!(joined["agent_1"].len(), 3);
        let unread_there = HashMap::from([(
            "agent_1".to_string(),
            Elsewhere {
                home: Some(("pi".into(), "home".into())),
                steps: None,
            },
        )]);
        assert!(
            turns_by_agent(
                &steps,
                &history::History::default(),
                &residences,
                &unread_there
            )
            .is_empty(),
            "until its computer's feed is read, this computer's is not used"
        );
        let shape: Vec<_> = by_agent["agent_1"]
            .iter()
            .map(|t| (t.t, t.cached, t.bust.is_some()))
            .collect();
        // The worker's step at 15 is left out, and the first step stays
        // unjudged rather than counting as a miss.
        assert_eq!(
            shape,
            [
                (10, None, false),
                (20, Some(5), true),
                (30, Some(90), false)
            ]
        );
    }

    #[test]
    fn the_rail_lists_every_alfonso_a_hire_included_and_says_where_each_works() {
        let identity = |id: &str, role: &str, extra: serde_json::Value| {
            let mut row = serde_json::json!({
                "agentId": id, "displayName": id.to_uppercase(), "tag": "", "labels": [], "role": role,
            });
            row.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            (id.to_string(), serde_json::from_value(row).unwrap())
        };
        let fleet = Fleet {
            agents: HashMap::from([
                identity(
                    "head",
                    "head",
                    serde_json::json!({"project": {"id": "p", "name": "bakery-orders"}}),
                ),
                identity(
                    "lead",
                    "workspace_head",
                    serde_json::json!({"workspace": {"id": "w", "name": "Bakehouse"}}),
                ),
                identity(
                    "hired",
                    "hiree",
                    serde_json::json!({"project": {"id": "p", "name": "bakery-orders"}}),
                ),
            ]),
            ..Default::default()
        };
        let last_active = HashMap::from([("head", 42)]);
        let mut agents = agents(
            &fleet,
            &HashMap::new(),
            &HashMap::new(),
            &crate::computer_labels::Machines::default(),
            &last_active,
        );
        agents.sort_by(|a, b| a.id.cmp(&b.id));
        let shape: Vec<_> = agents
            .iter()
            .map(|a| (a.name.as_str(), a.project.as_str(), a.since, a.state))
            .collect();
        assert_eq!(
            shape,
            [
                ("HEAD", "bakery-orders", 42, AgentState::Unknown),
                ("HIRED", "bakery-orders", 0, AgentState::Unknown),
                ("LEAD", "Bakehouse", 0, AgentState::Unknown)
            ]
        );
        // The ids that keep a project's Alfonsos together and a workspace's
        // Alfonsos apart from another's.
        assert_eq!(
            (
                agents[0].project_id.as_deref(),
                agents[0].workspace.as_ref()
            ),
            (Some("p"), None)
        );
        assert_eq!(agents[1].project_id.as_deref(), Some("p"));
        assert_eq!(agents[2].project_id, None);
        assert_eq!(
            agents[2].workspace,
            Some(Workspace {
                id: "w".into(),
                name: "Bakehouse".into()
            })
        );
    }

    fn residence(json: serde_json::Value) -> Residence {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn paused_fleet_turn_rests_and_still_counts_what_needs_you() {
        use crate::model::Mood;
        use serde_json::{Value, json};

        let sample: Value =
            serde_json::from_str(fixture!("fleet-paused-0115-pretag/response.paused.json"))
                .unwrap();
        let mut paused = sample["agents"][0].clone();
        // A session can still be in a turn even though it has stopped working.
        paused["activity"] = json!("busy");
        let mut busy = paused.clone();
        busy["agentId"] = json!("agent-b");
        busy.as_object_mut().unwrap().remove("paused");
        let fleet = Fleet {
            agents: ["agent-a", "agent-b"]
                .into_iter()
                .map(|id| {
                    (
                        id.into(),
                        serde_json::from_value(json!({
                            "agentId": id, "displayName": id, "tag": "", "labels": [],
                            "role": "workspace_head",
                        }))
                        .unwrap(),
                    )
                })
                .collect(),
            ..Default::default()
        };
        let make_model = |paused| {
            Model::live(
                1_700_000_030_000,
                agents(
                    &fleet,
                    &HashMap::from([
                        ("agent-a".into(), residence(paused)),
                        ("agent-b".into(), residence(busy.clone())),
                    ]),
                    &HashMap::new(),
                    &Default::default(),
                    &HashMap::new(),
                ),
                Default::default(),
            )
        };
        let model = make_model(paused.clone());
        let rests = model.agent("agent-a").unwrap();
        assert_eq!(rests.state, AgentState::Paused);
        assert_eq!(rests.since, 1_700_000_000_000);
        assert_eq!(
            rests.paused.as_ref().and_then(|pause| pause.next_ms),
            Some(1_700_000_060_000)
        );
        assert_eq!(model.mood(rests), Mood::Sleepy);
        assert_eq!(model.by_need()[0].id, "agent-b");

        paused["pendingAskCount"] = json!(1);
        let model = make_model(paused);
        let needs = model.agent("agent-a").unwrap();
        assert_eq!(model.needs(&needs.id), 1);
        assert_eq!(model.mood(needs), Mood::Waiting);
        assert_eq!(model.by_need()[0].id, "agent-a");
    }

    #[test]
    fn fleet_reporting_links_reach_the_alfonso_model() {
        use crate::wire::reporting::ReportLink;
        use serde_json::{Value, json};

        let sample: Value = serde_json::from_str(fixture!("hire-app-v1/samples.json")).unwrap();
        let id = "agent_00000011";
        let row = sample["fleet-hired-agents"]["reply"]["result"]["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agentId"] == id)
            .unwrap();
        let fleet = Fleet {
            agents: HashMap::from([(
                id.into(),
                serde_json::from_value(json!({
                    "agentId": id, "displayName": "reports-to", "tag": "", "labels": [],
                    "role": "workspace_head",
                }))
                .unwrap(),
            )]),
            ..Default::default()
        };
        let residences = HashMap::from([(id.into(), residence(row.clone()))]);
        let model = Model::live(
            0,
            agents(
                &fleet,
                &residences,
                &HashMap::new(),
                &crate::computer_labels::Machines::default(),
                &HashMap::new(),
            ),
            HashMap::new(),
        );
        let reporting = &model.agent(id).unwrap().reporting;
        assert_eq!(
            reporting.reports_to,
            Some(ReportLink {
                agent_id: "agent_00000003".into(),
                name: "workspace-head".into()
            })
        );
        assert_eq!(reporting.reports, None);
    }

    /// A hire's project head comes from the fleet row as Prefrontal sends it
    /// live, wrapped in `result`, and reaches the Alfonso's model.
    #[test]
    fn a_hires_project_supervisor_reaches_the_alfonso_model() {
        use serde_json::{Value, json};

        let sample: Value = serde_json::from_str(fixture!("hire-app-v1/samples.json")).unwrap();
        let rows = sample["fleet-hired-agents"]["reply"]["result"]["agents"]
            .as_array()
            .unwrap();
        let row = |id: &str| rows.iter().find(|row| row["agentId"] == id).unwrap();
        let ids = ["agent_00000002", "agent_00000004"];
        let fleet = Fleet {
            agents: ids
                .iter()
                .map(|id| {
                    let entry = json!({"agentId": id, "displayName": id, "tag": "", "labels": [], "role": "hiree"});
                    (id.to_string(), serde_json::from_value(entry).unwrap())
                })
                .collect(),
            ..Default::default()
        };
        let residences: HashMap<String, Residence> = ids
            .iter()
            .map(|id| (id.to_string(), residence(row(id).clone())))
            .collect();
        let model = Model::live(
            0,
            agents(
                &fleet,
                &residences,
                &HashMap::new(),
                &crate::computer_labels::Machines::default(),
                &HashMap::new(),
            ),
            HashMap::new(),
        );
        let hire = model.agent("agent_00000004").unwrap();
        assert_eq!(hire.project_supervisor.as_deref(), Some("agent_00000002"));
        assert_eq!(hire.supervisor(), Some("agent_00000002"));
        assert_eq!(model.supervisor_name(hire), Some("agent_00000002"));
        let head = model.agent("agent_00000002").unwrap();
        assert_eq!(
            (head.project_supervisor.as_deref(), head.supervisor()),
            (None, None)
        );
    }

    #[test]
    fn project_information_is_kept_on_the_alfonso_model() {
        let sample: serde_json::Value =
            serde_json::from_str(fixture!("project-information-v1/github.json")).unwrap();
        let id = sample["agentId"].as_str().unwrap();
        let fleet = Fleet {
            agents: HashMap::from([(
                id.to_string(),
                serde_json::from_value(serde_json::json!({
                    "agentId": id, "displayName": "Alfonso", "tag": "", "labels": [], "role": "head",
                }))
                .unwrap(),
            )]),
            ..Default::default()
        };
        let residences = HashMap::from([(id.to_string(), residence(sample["fleet"].clone()))]);
        let model = Model::live(
            0,
            agents(
                &fleet,
                &residences,
                &HashMap::new(),
                &crate::computer_labels::Machines::default(),
                &HashMap::new(),
            ),
            HashMap::new(),
        );
        let project = model.agent(id).unwrap().reference_project.as_ref().unwrap();
        assert_eq!(project.id, "pj-github");
        assert_eq!(project.repository.as_ref().unwrap().name, "example-project");
        let without = HashMap::from([(
            id.to_string(),
            residence(serde_json::json!({
                "agentId": id, "activity": "unknown",
            })),
        )]);
        let after = Model::live(
            0,
            agents(
                &fleet,
                &without,
                &HashMap::new(),
                &crate::computer_labels::Machines::default(),
                &HashMap::new(),
            ),
            HashMap::new(),
        );
        assert!(after.agent(id).unwrap().reference_project.is_none());
        assert!(after.changed_since(&model).contains(id));
    }

    /// The newer plan a fleet row says waits, which the message box and the
    /// Alfonso pane mark, reaches the Alfonso's model; once the row no longer
    /// has it, the Alfonso has none.
    #[test]
    fn a_waiting_plan_on_the_fleet_row_reaches_the_alfonso() {
        let sample: serde_json::Value =
            serde_json::from_str(fixture!("plan-change-view-v1/fleet-status.json")).unwrap();
        let row = sample["replies"][0]["agents"][0].clone();
        let id = row["agentId"].as_str().unwrap().to_owned();
        let fleet = Fleet {
            agents: HashMap::from([(
                id.clone(),
                serde_json::from_value(serde_json::json!({
                    "agentId": id, "displayName": "Alfonso", "tag": "", "labels": [], "role": "head",
                }))
                .unwrap(),
            )]),
            ..Default::default()
        };
        let model = |row: serde_json::Value| {
            let residences = HashMap::from([(id.clone(), residence(row))]);
            Model::live(
                0,
                agents(
                    &fleet,
                    &residences,
                    &HashMap::new(),
                    &crate::computer_labels::Machines::default(),
                    &HashMap::new(),
                ),
                HashMap::new(),
            )
        };
        let waiting = model(row.clone());
        let plan = waiting.agent(&id).unwrap().plan.as_ref();
        assert_eq!(plan.map(|plan| plan.pending), Some(1));
        let mut cleared = row;
        cleared.as_object_mut().unwrap().remove("plan");
        let applied = model(cleared);
        assert_eq!(applied.agent(&id).unwrap().plan, None);
        assert!(applied.changed_since(&waiting).contains(id.as_str()));
    }

    #[test]
    fn the_session_core_names_as_home_is_the_alfonsos_even_unowned_in_entorhinal() {
        let mut steps = Steps::default();
        steps.summary = Arc::new(Summary {
            sessions: vec![Arc::new(Session {
                harness: "opencode".into(),
                session: "ses_home".into(),
                model: None,
                provider: None,
                bars: vec![bar(10, Some(90), Health::Stable)],
            })],
        });
        let mut owners = Owners::default();
        // Entorhinal cannot name OpenCode sessions yet.
        owners
            .by_session
            .insert(("opencode".into(), "ses_home".into()), Owner::Unknown);
        let residences = HashMap::from([(
            "agent_1".to_string(),
            residence(serde_json::json!({
                "agentId": "agent_1", "activity": "idle",
                "residence": {"harness": "opencode", "session": "ses_home", "state": "active"},
            })),
        )]);
        let by_agent = turns_by_agent(
            &steps,
            &history::History::default(),
            &residences,
            &HashMap::new(),
        );
        assert_eq!(by_agent.get("agent_1").map(|turns| turns.len()), Some(1));
    }

    /// A session moved to an OpenCode 2 runner: Prefrontal names its
    /// harness `opencode2`, while the feed labels its steps `opencode`, before
    /// the move and after. Both join it by the session's id.
    #[test]
    fn a_moved_sessions_steps_join_by_its_id_whatever_the_feed_calls_it() {
        let session = |harness: &str, at: u64| {
            Arc::new(Session {
                harness: harness.into(),
                session: "ses_moved".into(),
                model: None,
                provider: None,
                bars: vec![bar(at, Some(90), Health::Stable)],
            })
        };
        let mut steps = Steps::default();
        steps.summary = Arc::new(Summary {
            sessions: vec![session("opencode", 10), session("opencode2", 20)],
        });
        let residences = HashMap::from([(
            "agent_1".to_string(),
            residence(serde_json::json!({
                "agentId": "agent_1", "activity": "idle",
                "residence": {"harness": "opencode2", "session": "ses_moved", "state": "active"},
            })),
        )]);
        let by_agent = turns_by_agent(
            &steps,
            &history::History::default(),
            &residences,
            &HashMap::new(),
        );
        assert_eq!(by_agent.get("agent_1").map(|turns| turns.len()), Some(2));
    }

    #[test]
    fn busy_is_working_and_an_idle_session_takes_its_alfonsos_own_word() {
        let row = |activity: &str, word: &str| {
            residence(serde_json::json!({
                "agentId": "a", "activity": activity, "activityAtMs": 5, "residence": null,
                "board": {"statusState": word},
            }))
        };
        assert_eq!(
            state(Some(&row("busy", "waiting")), None),
            (AgentState::Working, 5)
        );
        assert_eq!(
            state(Some(&row("idle", "blocked")), None),
            (AgentState::Waiting, 5)
        );
        // An idle session whose status still says working is idle: Prefrontal
        // saw its turn end.
        assert_eq!(
            state(Some(&row("idle", "working")), None),
            (AgentState::Idle, 5)
        );
        // Unknown activity is never shown as idle, and is timed by its steps.
        let unknown = residence(
            serde_json::json!({"agentId": "a", "activity": "unknown", "residence": null}),
        );
        assert_eq!(state(Some(&unknown), Some(9)), (AgentState::Unknown, 9));
        assert_eq!(state(None, None), (AgentState::Unknown, 0));
    }
}

#[cfg(test)]
mod ask_tests {
    use std::collections::HashMap;

    use super::place_ask;
    use crate::wire::asks::pending;

    #[test]
    fn an_ask_goes_to_the_alfonso_a_worker_works_for_or_that_filed_it() {
        let file: serde_json::Value =
            serde_json::from_str(fixture!("ask-head-agent-v1/records.json")).unwrap();
        let body =
            serde_json::to_vec(&serde_json::json!({ "result": file["list_pending_for_user"] }))
                .unwrap();
        let (mut asks, _) = pending(&body).unwrap();
        // The head's ask names its Alfonso though that Alfonso has no running
        // session, so no home session leads to it.
        let homes = HashMap::new();
        let placed: Vec<String> = asks.iter().map(|p| place_ask(p, &homes).agent).collect();
        assert_eq!(placed, ["agent_head_vector", "agent_head_vector"]);
        // An ask Prefrontal names no Alfonso for goes on the Alfonso whose home
        // session asked, and belongs to none without one.
        asks[1].asker_agent = None;
        let homes = HashMap::from([("ses_parent", "agent_parent")]);
        assert_eq!(place_ask(&asks[1], &homes).agent, "agent_parent");
        assert_eq!(place_ask(&asks[1], &HashMap::new()).agent, "");
    }

    #[test]
    fn an_ask_from_an_alfonso_that_isnt_running_stays_on_it() {
        let file: serde_json::Value = serde_json::from_str(fixture!(
            "desktop-operator-v1/ask-list-without-residence.json"
        ))
        .unwrap();
        let body = serde_json::to_vec(&file["reply"]).unwrap();
        let (asks, unreadable) = pending(&body).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(
            place_ask(&asks[0], &HashMap::new()).agent,
            "agent_desktop_unresident"
        );
    }

    /// What the live model says in place of asks that weren't read.
    fn asks_unread(asks: &crate::wire::asks::Asks) -> Option<String> {
        use super::{Sources, build};

        let sources = Sources {
            fleet: &Default::default(),
            residences: &Default::default(),
            places: &Default::default(),
            steps: &Default::default(),
            stored_steps: &Default::default(),
            boards: &Default::default(),
            asks,
            approvals: &Default::default(),
            module_names: &Default::default(),
            details: &Default::default(),
            machines: &crate::computer_labels::Machines::default(),
            this_computer: None,
            paired_names: &HashMap::new(),
            holder: &|_| None,
            read_elsewhere: &HashMap::new(),
        };
        build(&sources, 0).asks_unread
    }

    /// The model says so while the asks were never read or can't be, and no
    /// longer once they were, however many there are.
    #[test]
    fn a_live_model_knows_whether_its_asks_were_read() {
        use crate::wire::asks::Asks;

        let said = asks_unread;
        let mut asks = Asks::default();
        assert_eq!(said(&asks).as_deref(), Some("Reading\u{2026}"));
        asks.pending.failed = Some("Refused.".into());
        assert_eq!(said(&asks).as_deref(), Some("Refused."));
        asks.pending.failed = None;
        asks.pending.read = true;
        assert_eq!(said(&asks), None);
    }

    /// The pane goes on saying that nothing waits after one failed read of
    /// asks that were read before: the next one often answers. It gives the
    /// reason once a second one in a row fails, or none has answered for half
    /// a minute.
    #[test]
    fn a_live_model_waits_out_one_failed_read_of_its_asks() {
        use std::time::Instant;

        use crate::wire::asks::Asks;
        use crate::wire::misses::ONE_MISS;
        use crate::wire::snapshot::Update;

        let failed = || Update::Failed("Refused.".into());
        let read = || Update::All {
            rows: Vec::new(),
            at: None,
        };
        let mut asks = Asks::default();
        asks.apply(failed());
        assert_eq!(asks_unread(&asks).as_deref(), Some("Refused."));
        asks.apply(read());
        asks.apply(failed());
        assert_eq!(asks_unread(&asks), None, "it failed once");
        assert!(asks.apply(failed()), "the same reason again");
        assert_eq!(asks_unread(&asks).as_deref(), Some("Refused."));

        asks.apply(read());
        asks.apply(failed());
        let now = Instant::now();
        assert_eq!(asks.misses.look(now), Some(ONE_MISS));
        assert_eq!(asks_unread(&asks), None);
        assert_eq!(asks.misses.look(now + ONE_MISS), None);
        assert_eq!(asks_unread(&asks).as_deref(), Some("Refused."));
    }

    /// A question that only a silent computer still lists goes once its Fonso
    /// is confirmed on another computer that answers, and stays in every
    /// other case.
    #[test]
    fn a_question_left_on_a_silent_computer_goes_with_its_fonso() {
        use super::{Sources, build};
        use crate::wire::asks::{Asks, Pending};
        use crate::wire::places::Places;
        use crate::wire::snapshot::Update;

        let sample: serde_json::Value = serde_json::from_str(fixture!(
            "desktop-operator-v1/ask-list-pending-for-user.json"
        ))
        .unwrap();
        let reply = serde_json::to_vec(&sample["reply"]).unwrap();
        let (rows, _) = pending(&reply).unwrap();
        let mut row = rows[0].clone();
        row.head_agent = Some("agent_baker".into());
        let list = |rows: &[Pending]| Update::All {
            rows: rows.to_vec(),
            at: None,
        };
        let shown = |place: serde_json::Value, silent: bool, answers: bool| {
            let mut asks = Asks::default();
            asks.apply(list(&[]));
            asks.apply_there("studio", list(std::slice::from_ref(&row)));
            if silent {
                asks.apply_there("studio", Update::Failed("offline".into()));
            }
            asks.apply_there("workshop", list(&[]));
            if !answers {
                asks.apply_there("workshop", Update::Failed("offline".into()));
            }
            let mut places = Places::default();
            places
                .by_agent
                .insert("agent_baker".into(), serde_json::from_value(place).unwrap());
            let sources = Sources {
                fleet: &Default::default(),
                residences: &Default::default(),
                places: &places,
                steps: &Default::default(),
                stored_steps: &Default::default(),
                boards: &Default::default(),
                asks: &asks,
                approvals: &Default::default(),
                module_names: &Default::default(),
                details: &Default::default(),
                machines: &crate::computer_labels::Machines::default(),
                this_computer: None,
                paired_names: &HashMap::new(),
                holder: &|place| place.holder_name.as_deref().map(str::to_lowercase),
                read_elsewhere: &HashMap::new(),
            };
            build(&sources, 0).asks.len()
        };
        let place = |status: &str, holder: Option<&str>, stale: bool| {
            serde_json::json!({
                "agent_id": "agent_baker",
                "status": status,
                "holder_name": holder,
                "stale": stale,
            })
        };
        let workshop = || place("held_elsewhere", Some("Workshop"), false);
        assert_eq!(shown(workshop(), true, true), 0);
        assert_eq!(shown(place("held_here", None, false), true, true), 0);
        // The computer that lists it answers, so it may be asked there.
        assert_eq!(shown(workshop(), false, true), 1);
        // Nobody who could know answers.
        assert_eq!(shown(workshop(), true, false), 1);
        // The place isn't confirmed, or is the silent computer itself.
        let unsure = place("held_elsewhere", Some("Workshop"), true);
        assert_eq!(shown(unsure, true, true), 1);
        let still = place("held_elsewhere", Some("Studio"), false);
        assert_eq!(shown(still, true, true), 1);
        assert_eq!(shown(place("unclaimed", None, false), true, true), 1);
    }

    #[test]
    fn a_paired_permission_keeps_the_listing_computer_but_not_an_ordinary_target() {
        use super::{Approvals, Sources, build};
        use crate::wire::consent::{Update, card_from_bytes};

        let suite: serde_json::Value =
            serde_json::from_str(fixture!("bot-grants-served-v1/cases.json")).unwrap();
        let cases = suite["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 2);
        for case in cases {
            let mut raw = case["paired_desktop_get"]["reply"].clone();
            for urgency in ["high", "normal"] {
                raw["result"]["urgency"] = serde_json::json!(urgency);
                let card = card_from_bytes(&serde_json::to_vec(&raw).unwrap()).unwrap();
                assert!(card.grant_review().is_some());
                let mut approvals = Approvals::default();
                assert!(approvals.apply_there("filing-computer", Update::All(vec![card])));
                let model = build(
                    &Sources {
                        fleet: &Default::default(),
                        residences: &Default::default(),
                        places: &Default::default(),
                        steps: &Default::default(),
                        stored_steps: &Default::default(),
                        boards: &Default::default(),
                        asks: &Default::default(),
                        approvals: &approvals,
                        module_names: &Default::default(),
                        details: &Default::default(),
                        machines: &crate::computer_labels::Machines::default(),
                        this_computer: Some("reviewing-computer"),
                        paired_names: &HashMap::new(),
                        holder: &|_| None,
                        read_elsewhere: &HashMap::new(),
                    },
                    0,
                );
                let [ask] = model.asks.as_slice() else {
                    panic!("expected one permission")
                };
                let info = ask.approval.as_deref().unwrap();
                assert_eq!(info.computer.as_deref(), Some("filing-computer"));
                assert_eq!(info.high_priority, urgency == "high");
                assert!(info.target.is_none() && ask.options.is_empty());
            }
        }
    }

    #[test]
    fn an_approval_card_is_an_approval_on_its_alfonso_with_its_options_ids() {
        let ask = super::approval(
            &crate::wire::consent::tests::app_control_card(),
            &super::CardNames::nobody(&super::Machines::default()),
            &super::ModuleNames::default(),
            None,
            super::Clock::default(),
        );
        assert_eq!(
            (ask.kind, ask.agent.as_str()),
            (crate::model::AskKind::Approval, "agent-alf")
        );
        // The prompt is the question and the title its short label, as
        // Cingulate's contract for card filers says; the prompt is not
        // repeated as context below the question.
        assert_eq!(ask.q, "Covers reading and acting inside this application.");
        assert_eq!(ask.label.as_deref(), Some("Allow access to Editor?"));
        assert_eq!(ask.context, None);
        // The module goes by its plain name, as the person knows it.
        assert_eq!(
            ask.will.as_deref(),
            Some("Browser and Computer Use \u{b7} Editor")
        );
        let options: Vec<_> = ask
            .options
            .iter()
            .map(|o| (o.id.as_deref(), o.grant, o.danger))
            .collect();
        assert_eq!(
            options,
            [
                (Some("allow_30m"), true, false),
                (Some("computer_30m"), true, true),
                (Some("deny"), false, false)
            ]
        );
        // The option used when the person does not answer, by its label.
        assert_eq!(ask.default.as_deref(), Some("Don't allow"));
    }
}
