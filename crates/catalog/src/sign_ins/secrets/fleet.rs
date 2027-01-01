//! The Secrets page once the vault takes its permissions from fleet records:
//! this computer's grants and their states, the copies of grants that serve
//! on the person's other computers, and the names only those computers hold.

use crate::wire::Request;
use crate::wire::secrets::{
    self, Copied, Entry, Fleet, FleetGrant, GrantState, Holder, SecretState,
};

use super::super::search::Query;
use super::super::state::Input;
use super::words::{
    CORRUPT, NONE_LISTED_HERE, flow_holder_of, flow_timing_of, last_used, listed_timing, timing_of,
};
use super::{State, authorize};
mod reported;
pub use reported::{REPORT_NOTE, REPORTS_HEADING, REPORTS_INCOMPLETE, ReportRow, waiting_note};

pub const CATCHING_UP: &str = "This computer is still catching up with your other computers. Permissions show here when it’s done.";
pub const NOT_ACTIVE: &str = "Not active yet";
pub const REMOVING: &str = "Removing…";
pub const MAY_DIFFER: &str = "May not be the same key as this computer’s";
/// The heading of the names this computer doesn't hold, in the capitals of
/// the kind headings beside it.
pub const ONLY_ELSEWHERE: &str = "ONLY ON OTHER COMPUTERS";
pub const UNPAIRED: &str = "A computer that isn’t paired here";

/// What the page says once a Fonso's access on this computer has ended.
pub const REVOKED_FONSO: &str = "Revoked. The Fonso has to ask again.";

/// What the page says once the vault took a revoke from `holder`, by the name
/// of the other computer the grant is on, if it's on one.
pub fn revoked(holder: &Holder, elsewhere: Option<&str>) -> String {
    match (elsewhere, holder) {
        (None, Holder::Agent { .. }) => REVOKED_FONSO.into(),
        (None, Holder::Flow(flow)) => {
            format!("Revoked for the automation {}.", flow.flow_id)
        }
        (Some(computer), _) => format!("The revoke is on its way to {computer}."),
    }
}

/// What the question before a revoke says, with `who` holding `grant`. An
/// automation goes on running: another permission may still cover what it needs,
/// and nothing asks for this one again by itself.
pub fn revoke_means(grant: &FleetGrant, who: &str, elsewhere: Option<&str>) -> String {
    if let Holder::Flow(flow) = &grant.holder {
        let when = elsewhere.map_or_else(
            || "the next time it needs it".to_owned(),
            |computer| format!("when it needs it after {computer} has heard of it"),
        );
        return format!(
            "The automation {} stays installed, but it may fail {when}. It gets access back only with a new approval.",
            flow.flow_id
        );
    }
    match elsewhere {
        None => format!("{who} will have to ask again."),
        Some(computer) => {
            format!("{who} will have to ask again once {computer} has heard of it.")
        }
    }
}

/// Where a grant the person may revoke is listed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Place {
    /// On this computer's secret.
    Own,
    /// A copy on another computer, by the vault's member id for it.
    Copy { computer: String },
}

/// One grant the person asked to revoke, as the page showed it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Revoke {
    pub name: String,
    pub place: Place,
    pub grant: FleetGrant,
}

impl State {
    /// What the last list said in fleet mode; none in forwarded mode.
    pub fn fleet(&self) -> Option<&Fleet> {
        self.fleet.as_ref()
    }

    /// The list is in fleet mode and this computer hasn't caught up with
    /// the others yet, so no fleet permission is shown.
    pub fn catching_up(&self) -> bool {
        self.fleet.as_ref().is_some_and(|fleet| !fleet.caught_up)
    }

    fn caught_up(&self) -> Option<&Fleet> {
        self.fleet.as_ref().filter(|fleet| fleet.caught_up)
    }

    /// The grants that serve on this computer for `entry`, in fleet mode
    /// once caught up. None when there's nothing to list or the vault left
    /// the member out.
    pub fn own_grants<'a>(&self, entry: &'a Entry) -> Option<&'a [FleetGrant]> {
        self.caught_up()?;
        entry.fleet_grants.as_deref()
    }

    /// Other computers' copies of grants on the secret `name`, by the
    /// vault's member id for each computer, in the vault's order. A copy
    /// with no grant left to list is left out.
    pub fn copies(&self, name: &str) -> Vec<(&str, &Copied)> {
        let Some(computers) = self
            .caught_up()
            .and_then(|fleet| fleet.other_computers.as_deref())
        else {
            return Vec::new();
        };
        computers
            .iter()
            .flat_map(|computer| {
                computer
                    .secrets
                    .iter()
                    .filter(move |copy| copy.name == name && !copy.fleet_grants.is_empty())
                    .map(move |copy| (computer.computer.as_str(), copy))
            })
            .collect()
    }

    /// The names of copies whose secret this computer doesn't hold, that
    /// `query` finds, sorted as the kind groups are.
    pub fn elsewhere(&self, query: &str) -> Vec<String> {
        let Some(computers) = self
            .caught_up()
            .and_then(|fleet| fleet.other_computers.as_deref())
        else {
            return Vec::new();
        };
        let query = Query::new(query);
        let mut names: Vec<String> = computers
            .iter()
            .flat_map(|computer| &computer.secrets)
            .filter(|copy| !copy.fleet_grants.is_empty())
            .map(|copy| copy.name.clone())
            .filter(|name| self.entry(name).is_none() && query.finds(name))
            .collect();
        names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
        names.dedup();
        names
    }

    /// The words under a secret's name that say who may use it. In
    /// forwarded mode they are today's; in fleet mode they count the grants
    /// that serve here, and say nothing while this computer catches up or
    /// when the vault left the grants out. A key the vault can't use says why
    /// under its name instead ([`super::state_line`]). The app's pairing list
    /// does not tell us whether this vault knows of every other copy.
    pub fn summary(&self, entry: &Entry, now_ms: i64) -> Option<String> {
        if super::unusable(entry).is_some() {
            return None;
        }
        if self.fleet.is_none() {
            return Some(super::who(entry, now_ms));
        }
        if entry.state == SecretState::Corrupt {
            return Some(CORRUPT.into());
        }
        let grants = self.own_grants(entry)?;
        let serving = grants
            .iter()
            .filter(|grant| grant.state == GrantState::Live && live(grant, now_ms));
        let (flows, agents): (Vec<_>, Vec<_>) =
            serving.partition(|grant| matches!(grant.holder, Holder::Flow(_)));
        Some(match (agents.as_slice(), flows.as_slice()) {
            ([], []) => NONE_LISTED_HERE.into(),
            ([], [flow]) => holder(flow, None),
            ([_], _) => "A Fonso may use it".into(),
            ([], flows) => format!("{} may use it", flows.len()),
            (agents, _) => format!("{} may use it", agents.len()),
        })
    }

    /// The vault took this revoke.
    pub fn took_revoke(&mut self, revoke: &Revoke) {
        if let Place::Copy { computer } = &revoke.place {
            let grant = revoke.grant.grant_id.clone();
            self.removing.insert((computer.clone(), grant), false);
        }
    }

    /// Whether `grant`, a copy on `computer`, is being removed and hasn't
    /// been reported gone yet: either the vault marks it `removing` (somebody
    /// removed it on any device), or this app had a revoke of it accepted by
    /// a vault that goes on listing the grant as it was. Until then it still
    /// counts for what the grant allows.
    pub fn is_removing(&self, computer: &str, grant: &FleetGrant) -> bool {
        grant.state != GrantState::Removed
            && (grant.removing
                || self
                    .removing
                    .keys()
                    .any(|(at, id)| at == computer && *id == grant.grant_id))
    }

    /// Lets go of the revokes whose grants a caught-up list says are gone, and
    /// of those the vault marked and then didn't any more: they failed, and may
    /// be started again.
    pub(super) fn forget_removed(&mut self) {
        let Some(fleet) = self.fleet.as_ref().filter(|fleet| fleet.caught_up) else {
            return;
        };
        let computers = fleet.other_computers.as_deref().unwrap_or_default();
        self.removing.retain(|(at, id), marked| {
            let there = computers.iter().filter(|other| other.computer == *at);
            let mut grants = there
                .flat_map(|other| &other.secrets)
                .flat_map(|copy| &copy.fleet_grants);
            let listed =
                grants.find(|grant| grant.grant_id == *id && grant.state != GrantState::Removed);
            let failed = *marked && listed.is_some_and(|grant| !grant.removing);
            *marked |= listed.is_some_and(|grant| grant.removing);
            listed.is_some() && !failed
        });
    }

    /// The revoke to send for `revoke`'s press, once: while the list can be
    /// written to, still shows that grant where the person saw it, the grant
    /// may still be revoked, and the gate allows the press. A copy is
    /// revoked by its grant id like this computer's own grants; the vault
    /// finds which computer holds it.
    pub fn revoke_fleet(&self, revoke: &Revoke, now_ms: i64, input: Input<'_>) -> Option<Request> {
        let shown = match &revoke.place {
            Place::Own => self
                .entry(&revoke.name)
                .and_then(|entry| self.own_grants(entry))
                .is_some_and(|grants| grants.contains(&revoke.grant)),
            Place::Copy { computer } => self.copies(&revoke.name).iter().any(|(at, copy)| {
                at == computer
                    && copy.fleet_grants.contains(&revoke.grant)
                    && !self.is_removing(at, &revoke.grant)
            }),
        };
        (self.writable()
            && shown
            && revocable(&revoke.grant, now_ms)
            && authorize(
                input,
                "admin.secret_revoke_grant",
                &revoke.grant.grant_id,
                &revoke.name,
            ))
        .then(|| secrets::revoke_request(&revoke.grant.grant_id))
    }
}

fn live(grant: &FleetGrant, now_ms: i64) -> bool {
    grant.expires_at_ms.is_none_or(|expires| expires > now_ms)
}

/// Whether the page offers Revoke on `grant`: not on one whose removal has
/// started, and not on one that has ended.
pub fn revocable(grant: &FleetGrant, now_ms: i64) -> bool {
    grant.state != GrantState::Removed && !grant.removing && live(grant, now_ms)
}

/// Who loses access with Revoke on `grant`, inside a sentence: "the automation
/// nightly-deploy", or as [`holder`] names a Fonso.
pub fn loses(grant: &FleetGrant, agent: Option<&str>) -> String {
    match &grant.holder {
        Holder::Agent { .. } => holder(grant, agent),
        Holder::Flow(flow) => format!("the automation {}", flow.flow_id),
    }
}

/// Who holds `grant`, with `agent` the app's name for its agent if known.
pub fn holder(grant: &FleetGrant, agent: Option<&str>) -> String {
    match &grant.holder {
        Holder::Agent { workers, .. } => {
            let who = agent.unwrap_or("A Fonso");
            if *workers {
                format!("{who} and its workers")
            } else {
                who.into()
            }
        }
        Holder::Flow(flow) => flow_holder_of(flow),
    }
}

/// The same in a list whose heading already asks who may use the key.
pub fn listed_holder(grant: &FleetGrant, agent: Option<&str>) -> String {
    match &grant.holder {
        Holder::Agent { .. } => holder(grant, agent),
        Holder::Flow(flow) => format!("The automation {}", flow.flow_id),
    }
}

/// What a row of that list says under the holder.
pub fn listed_use(grant: &FleetGrant, place: &Place, now_ms: i64) -> String {
    let only = (matches!(grant.holder, Holder::Agent { .. }) && !grant.methods.is_empty())
        .then(|| format!("{} only", grant.methods.join(", ")));
    let timing = listed_timing(&permission_line(grant, place, now_ms));
    only.into_iter()
        .chain((!timing.is_empty()).then_some(timing))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The scope of a saved login belongs to the permission, even on a copy
/// whose computer has not yet confirmed that it is active.
pub fn permission_line(grant: &FleetGrant, place: &Place, now_ms: i64) -> String {
    let timing = timing(grant, place, now_ms);
    if grant.sign_in && matches!(grant.holder, Holder::Agent { .. }) {
        format!("Fill in and sign in · {timing}")
    } else {
        timing
    }
}

/// How long `grant` lasts and, for one of this computer's, when it was last
/// used. This computer's vault never learns when a key was used on another
/// computer, so a copy without that time may well have been used, and its row
/// says nothing about it.
pub fn timing(grant: &FleetGrant, place: &Place, now_ms: i64) -> String {
    match &grant.holder {
        Holder::Agent { .. } => timing_of(
            &grant.duration,
            grant.expires_at_ms,
            (*place == Place::Own || grant.last_use_ms.is_some())
                .then(|| last_used(grant.last_use_ms, now_ms)),
            now_ms,
        ),
        Holder::Flow(flow) => flow_timing_of(flow, &grant.methods, grant.last_use_ms, now_ms),
    }
}

/// The line under a grant of this computer's that doesn't serve yet or any
/// longer; none for one that serves.
pub fn own_state(state: GrantState) -> Option<&'static str> {
    match state {
        GrantState::Held => Some(NOT_ACTIVE),
        GrantState::Removed => Some(REMOVING),
        GrantState::Live | GrantState::Unconfirmed => None,
    }
}

/// The line under a copy's grant, with `computer` the paired name of the
/// computer that holds it, if it has one, and `removing` as
/// [`State::is_removing`] says. A copy being removed says `Removing…` in place
/// of the state its computer still reports; the vault says `removed` of a copy
/// only once its computer has reported it gone.
pub fn copy_state(state: GrantState, removing: bool, computer: Option<&str>) -> String {
    let computer = computer_in_sentence(computer);
    match state {
        GrantState::Removed => format!("Removed on {computer}"),
        _ if removing => REMOVING.to_owned(),
        GrantState::Live => format!("Allowed on {computer}"),
        GrantState::Held => format!("Not active yet on {computer}"),
        GrantState::Unconfirmed => format!("Not confirmed by {computer}"),
    }
}

/// The computer that holds a copy, as it stands inside a sentence.
pub fn computer_in_sentence(computer: Option<&str>) -> String {
    computer.map_or_else(|| in_sentence(UNPAIRED), str::to_owned)
}

/// The heading over one computer's copies.
pub fn computer_heading(computer: Option<&str>) -> String {
    computer.unwrap_or(UNPAIRED).to_owned()
}

/// `words` inside a sentence, its first letter in lower case.
fn in_sentence(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(chars).collect()
    })
}

#[cfg(test)]
mod tests;
