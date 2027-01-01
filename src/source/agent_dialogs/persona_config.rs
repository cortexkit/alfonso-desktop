//! What Alfonsos are made of, for every configuration page and details
//! dialog the windows hold open: one `agent.configuration` read per
//! Alfonso, made again after each hint of its `agent.configuration_watch`
//! and each time its configuration page opens, and the page's Save
//! (`agent.configure`), which one press sends once.
//! For an open configuration page, also the role each kind of worker the
//! Alfonso starts runs (`worker.roles`), read when the page opens and with
//! each read of the configuration made again; and the plugins installed on
//! the computer that holds it which it may use (`plugin_access.list`, over
//! a paired computer's own link and offers for one held there), read when
//! the page opens, when that link or those offers change, and after Save
//! switched one (`plugin_access.grant`,
//! `plugin_access.revoke`). The app follows no event of Service
//! Connections', so nothing else reads the plugins again. Likewise the
//! abilities installed on the computer that holds it which it may use
//! (`ability_access.list`, over the same link and offers for a paired
//! one), and what each that is on, or that the person ticks, may reach
//! (`ability_access.choices`), read again after Save changed one
//! (`ability_access.grant`, `ability_access.revoke`), and every while for as
//! long as one turned off isn't confirmed yet (`unconfirmed`).
//! What a reply means is core's ([`alfonso_core::wire::agent_configuration`],
//! [`alfonso_core::wire::plugin_access`], [`alfonso_core::wire::ability_access`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use alfonso_core::panes::persona_config::Route as Connection;
use alfonso_core::panes::persona_config::abilities::{
    AbilityCall, BatchBefore, Change, Checked, ChoicesRead, Unconfirmed,
};
use alfonso_core::panes::persona_config::plugins::Switch;
use alfonso_core::panes::revisit::Revisit;
use alfonso_core::wire::ability_access::{
    self as abilities_wire, Ability, GrantItems, GrantResult, Listing, Refusal as AbilityRefusal,
    State as AbilityState, Switched,
};
use alfonso_core::wire::agent_configuration::{self as wire, Configuration, Configured, Refused};
use alfonso_core::wire::agent_details::Request;
use alfonso_core::wire::plugin_access::{self as plugins_wire, Access, Refusal, State};
use alfonso_core::wire::worker_roles::{self as roles_wire, Contract};
use alfonso_core::wire::{
    REOPEN_AFTER,
    conn::{CancelWrite, Conn},
    retry_wait,
};
use subc_client_rs::{CallError, SubcConsumer};
use tokio::task::JoinHandle;

use crate::shown::Shown;
use crate::source::reach::Reached;
use crate::source::{Data, Live};
use crate::state::{App, Which};

mod currency;
mod paired;
mod signed;
mod unconfirmed;

pub(crate) use currency::ReadStamp;
use currency::{Currency, Route, WatchSignal};

pub(crate) use paired::{
    AbilityPlace, AccessAt, PairedAccess, PluginPlace, abilities_at, ability_place,
    changes_configuration, not_shared, plugin_place, plugins_at,
};
pub(crate) use signed::{HeldSave, SignedSave, grant_signed, prepare};
pub(crate) use unconfirmed::{check_again, checking_withdrawal, note_ended, read_waiting_again};

/// Why a read failed whose answer names no revision, or an older one than
/// is already known: nothing can be saved over it. The same words as for an
/// answer that can't be decoded.
pub(crate) const UNUSABLE: &str = "The answer about what it is made of couldn\u{2019}t be read.";

/// What the windows hold of each followed Alfonso's configuration.
#[derive(Default)]
pub(crate) struct Held {
    pub reads: HashMap<String, Followed>,
    parked: Revisit<String, Followed>,
    /// The watch of each followed Alfonso, once it could start. Dropping one
    /// ends its watch.
    watches: HashMap<String, Subscription>,
    /// Read and send identities are never reused, even after parking or
    /// forgetting a binding. The reads of plugins, abilities and choices are
    /// numbered here too, so any two of them can be told apart by which
    /// started first.
    serial: u64,
    /// Keep the highest revision known for each Alfonso and holder even
    /// after closing its read and watch: reconnecting may replay an old read.
    revisions: HashMap<(String, Option<String>), u64>,
    /// An admitted write can outlive the editor or the watched read.
    configuring: HashMap<u64, (String, Route)>,
    /// The changes on their way to a paired computer, each stopped before
    /// it leaves when its place stops being the Fonso's.
    sending: Vec<paired::Sending>,
    /// The abilities revokes answered are off but not confirmed yet, by
    /// Alfonso and computer. Kept, like the revisions, after a page closes
    /// and its list is let go, until a later list ends each.
    unconfirmed: HashMap<unconfirmed::Holder, Unconfirmed>,
}

/// One Alfonso's configuration as last read.
#[derive(Default)]
pub(crate) struct Followed {
    /// The last good read. A failed read keeps it.
    pub read: Option<Configuration>,
    /// Why the last read failed, while it did.
    pub failed: Option<String>,
    currency: Currency,
    /// Which role each kind of worker it starts runs, as last read for its
    /// configuration page. A failed read keeps it.
    pub roles: Option<Vec<Contract>>,
    /// A read of the roles waits for the page to be open: on first sight,
    /// when the page opens, and whenever the configuration is due again.
    roles_due: bool,
    roles_in_flight: bool,
    /// The plugins the Alfonso's computer has installed and the Alfonso's
    /// access to each, as Service Connections last listed them for its
    /// configuration page. A failed read keeps it.
    pub plugins: Option<Vec<Access>>,
    /// Where `plugins` was read: this computer, or the paired computer
    /// that holds the Alfonso over one link and set of offers. The page
    /// switches nothing over a list read anywhere else than where its
    /// plugins are now.
    pub plugins_at: Option<AccessAt>,
    /// Why the last read of the plugins failed, while it did.
    pub plugins_failed: Option<String>,
    /// Where that read was made.
    pub plugins_failed_at: Option<AccessAt>,
    /// A read of the plugins waits for the page to be open: on first
    /// sight, when the page opens, and after Save switched one.
    plugins_due: bool,
    plugins_in_flight: bool,
    /// Where the last read of the plugins was made. Once the plugins are
    /// somewhere else, they are read there, whatever else is due.
    plugins_tried: Option<AccessAt>,
    /// The number of the last read of the plugins started, so an answer to
    /// a read an added server made out of date is passed over.
    plugins_asked: u64,
    /// The number of the read that gave `plugins`.
    pub plugins_read: u64,
    /// The abilities installed on the Alfonso's computer and the Alfonso's
    /// access to each, as Browser and Computer Use last listed them for its
    /// configuration page. A failed read keeps it.
    pub abilities: Option<Vec<Ability>>,
    /// What the same list said of grants of several abilities
    /// (`grant_items`); none before a list has answered.
    pub grant_items: Option<GrantItems>,
    /// Where `abilities` was read: this computer, or the paired computer
    /// that holds the Alfonso over one link and set of offers. Nothing is
    /// changed, nor any choices read, over a list read anywhere else than
    /// where its abilities are now.
    pub abilities_at: Option<AccessAt>,
    /// Why the last read of the abilities failed, while it did.
    pub abilities_failed: Option<String>,
    /// Where that read was made.
    pub abilities_failed_at: Option<AccessAt>,
    /// A read of the abilities waits for the page to be open: on first
    /// sight, when the page opens, and after Save changed one.
    abilities_due: bool,
    abilities_in_flight: bool,
    /// The number the last read of the abilities was started as, from
    /// [`Held::serial`], so its answer is told from one that began before
    /// an ability was turned off.
    abilities_asked: u64,
    /// The number of the read that gave `abilities`.
    pub abilities_read: u64,
    /// When the last read of the abilities ended.
    abilities_ended: unconfirmed::Ended,
    /// Where the last read of the abilities was made. Once they are
    /// somewhere else, they are read there, whatever else is due.
    abilities_tried: Option<AccessAt>,
    /// Lost grants to check with the next list, keyed by their dialog openings.
    grant_checks: BTreeMap<String, GrantCheck>,
    /// What each ability may reach, by ability, as last read where
    /// `abilities_at` says. Only an ability that is on is read by itself,
    /// since reading one that isn't may ask the person on this computer to
    /// let it in; one the person ticks is read when ticked.
    pub choices: BTreeMap<String, ChoicesRead>,
    /// The number of the read that gave each ability's choices.
    pub choices_read: BTreeMap<String, u64>,
    /// The abilities whose choices wait to be read.
    choices_due: BTreeSet<String>,
    /// The abilities whose choices are being read, each with the number its
    /// read was started under. An answer lands only while its number is
    /// still here: a list that says the ability stopped running, no longer
    /// names it, or names another version of it, takes the number away,
    /// since the answer may then describe a version that offers other
    /// choices than the one installed now. An Alfonso set aside when no
    /// window shows it any more, and followed again later, starts with
    /// none.
    choices_in_flight: BTreeMap<String, u64>,
    /// The abilities whose choices answered for a version other than the
    /// one the list gives, waiting for a read of the list to settle which
    /// is installed; meanwhile no choices are read for them. `true` while a
    /// read of the list that was already on its way when the choices
    /// answered has yet to land: it may predate them, so the next one
    /// settles it.
    unsettled: BTreeMap<String, bool>,
    /// The abilities whose choices already had the list read again for a
    /// version mismatch since the person last asked for them or a read of
    /// them last landed. Another mismatch then says the ability changed
    /// rather than read the list again, so a module that keeps changing
    /// can't keep the page reading.
    rechecked: BTreeSet<String>,
}

impl Followed {
    /// One just come into sight, whose first read waits to start.
    fn due() -> Self {
        Self {
            currency: Currency::due(),
            roles_due: true,
            plugins_due: true,
            abilities_due: true,
            ..Self::default()
        }
    }
}

struct Subscription {
    signal: Arc<WatchSignal>,
    task: JoinHandle<()>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        // Dropping the task drops the stream, even while it waits to reopen.
        self.task.abort();
    }
}

impl Held {
    /// Forgets what was read and watched for `agent`; true when anything
    /// was. Its next sight reads it again, through the link it is read
    /// through then.
    pub(crate) fn forget(&mut self, agent: &str) -> bool {
        let read = self.reads.remove(agent).is_some();
        let parked = self.parked.take(agent).is_some();
        let watched = self.watches.remove(agent).is_some();
        read || parked || watched
    }

    /// `agent` is read over another link to the same computer: its watch and
    /// the reads under way were stopped with the old one, and each of those
    /// reads is due again. What was read stays. True when any was under way.
    pub(crate) fn relink(&mut self, agent: &str) -> bool {
        self.watches.remove(agent);
        let Some(held) = self.reads.get_mut(agent) else {
            return false;
        };
        let reading = held.currency.reading.is_some() && held.currency.refresh();
        let (roles, plugins, abilities) = (
            std::mem::take(&mut held.roles_in_flight),
            std::mem::take(&mut held.plugins_in_flight),
            std::mem::take(&mut held.abilities_in_flight),
        );
        held.roles_due |= roles;
        held.plugins_due |= plugins;
        held.abilities_due |= abilities;
        let choices = std::mem::take(&mut held.choices_in_flight);
        let any = reading || roles || plugins || abilities || !choices.is_empty();
        held.choices_due.extend(choices.into_keys());
        any
    }

    /// Whether a read or a watch of `agent` is waited for.
    #[cfg(test)]
    pub(crate) fn waits(&self, agent: &str) -> bool {
        self.watches.contains_key(agent)
            || self.reads.get(agent).is_some_and(|held| {
                held.currency.reading.is_some()
                    || held.roles_in_flight
                    || held.plugins_in_flight
                    || held.abilities_in_flight
                    || !held.choices_in_flight.is_empty()
            })
    }

    /// Marks each kind of read of `agent` as under way.
    #[cfg(test)]
    pub(crate) fn begin_for_test(&mut self, agent: &str) {
        let held = self.reads.entry(agent.to_owned()).or_default();
        held.currency.start_read(1);
        held.roles_in_flight = true;
        held.plugins_in_flight = true;
        held.abilities_in_flight = true;
        held.choices_in_flight.insert("camera".into(), 2);
    }

    /// Whether anything is held for `agent`.
    pub(crate) fn holds(&self, agent: &str) -> bool {
        self.reads.contains_key(agent)
            || self.watches.contains_key(agent)
            || self.parked.get(agent).is_some()
    }

    /// The configuration held for `agent`, as last read.
    pub(crate) fn of(&self, agent: &str) -> Option<&Followed> {
        self.reads.get(agent).or_else(|| self.parked.get(agent))
    }

    /// Every Alfonso's configuration as last read, in no order.
    pub(crate) fn reads(&self) -> impl Iterator<Item = &Configuration> {
        self.reads
            .values()
            .filter_map(|followed| followed.read.as_ref())
    }

    /// Sets what a read gave, for a picture drawn with no link.
    pub(crate) fn set(&mut self, agent: &str, read: Result<Configuration, String>) {
        let held = self
            .reads
            .entry(agent.to_owned())
            .or_insert_with(Followed::due);
        held.currency = Currency::default();
        land(held, read);
    }

    /// Sets which role each kind of worker `agent` starts runs, for a
    /// picture drawn with no link.
    pub(crate) fn set_roles(&mut self, agent: &str, read: Vec<Contract>) {
        let held = self
            .reads
            .entry(agent.to_owned())
            .or_insert_with(Followed::due);
        held.roles_due = false;
        land_roles(held, Ok(read));
    }

    /// Sets what a read of `agent`'s plugins on this computer gave, for a
    /// picture drawn with no link.
    pub(crate) fn set_plugins(&mut self, agent: &str, read: Result<Vec<Access>, String>) {
        self.set_plugins_at(agent, AccessAt::Here, read);
    }

    /// Sets what a read of `agent`'s plugins made at `at` gave, for a
    /// picture drawn with no link.
    pub(crate) fn set_plugins_at(
        &mut self,
        agent: &str,
        at: AccessAt,
        read: Result<Vec<Access>, String>,
    ) {
        let held = self
            .reads
            .entry(agent.to_owned())
            .or_insert_with(Followed::due);
        self.serial += 1;
        held.plugins_read = self.serial;
        held.plugins_due = false;
        held.plugins_tried = Some(at.clone());
        land_plugins(held, at, read);
    }

    /// Sets what a read of `agent`'s abilities on this computer gave, and
    /// what each ability may reach, for a picture drawn with no link. A
    /// bare list of abilities says nothing of grants of several.
    pub(crate) fn set_abilities(
        &mut self,
        agent: &str,
        read: Result<impl Into<Listing>, String>,
        choices: BTreeMap<String, ChoicesRead>,
    ) {
        self.set_abilities_at(agent, AccessAt::Here, read, choices);
    }

    /// The same for abilities read at `at`, such as a picture's paired
    /// computer.
    pub(crate) fn set_abilities_at(
        &mut self,
        agent: &str,
        at: AccessAt,
        read: Result<impl Into<Listing>, String>,
        choices: BTreeMap<String, ChoicesRead>,
    ) {
        let held = self
            .reads
            .entry(agent.to_owned())
            .or_insert_with(Followed::due);
        self.serial += 1;
        held.abilities_read = self.serial;
        held.abilities_due = false;
        held.abilities_tried = Some(at.clone());
        land_abilities(held, at, read);
        held.choices = choices;
    }
}

fn land(held: &mut Followed, read: Result<Configuration, String>) -> bool {
    match read {
        Ok(read) => {
            let changed = held.read.as_ref() != Some(&read) || held.failed.is_some();
            held.read = Some(read);
            held.failed = None;
            changed
        }
        Err(reason) => {
            alfonso_core::log_line!("configuration read: {reason}");
            let changed = held.failed.as_ref() != Some(&reason);
            held.failed = Some(reason);
            changed
        }
    }
}

/// Takes a read's answer for `agent`, still followed. An answer to an
/// earlier read, or to one made over a connection since replaced, is passed
/// over. One that nothing can be saved over counts as a failed read: the
/// last good read stays in sight, and so does the revision known before.
fn apply(data: &mut Data, agent: &str, serial: u64, read: Result<Configuration, String>) {
    let route = Route::of(data, agent);
    Shown::apply(&mut data.configurations, |held| {
        let Some(followed) = held.reads.get_mut(agent) else {
            return false;
        };
        if followed.currency.reading != Some(serial)
            || followed.currency.route.as_ref() != Some(&route)
        {
            return false;
        }
        followed.currency.reading = None;
        let key = revision_key(agent, &route);
        let floor = held.revisions.get(&key).copied();
        let read = read.and_then(|read| {
            let usable = read.revision.is_some() && read.revision >= floor;
            usable.then_some(read).ok_or_else(|| UNUSABLE.to_owned())
        });
        if let Ok(read) = &read {
            learn(&mut held.revisions, key, read.revision);
            followed.currency.read_succeeded(serial, read.revision);
        }
        land(followed, read);
        // Even the same failure again ends the wait for this read, which
        // the page's Check again shows.
        true
    });
}

fn revision_key(agent: &str, route: &Route) -> (String, Option<String>) {
    (agent.to_owned(), route.holder().map(str::to_owned))
}

fn learn(
    revisions: &mut HashMap<(String, Option<String>), u64>,
    key: (String, Option<String>),
    revision: Option<u64>,
) {
    if let Some(revision) = revision {
        let floor = revisions.entry(key).or_insert(revision);
        *floor = (*floor).max(revision);
    }
}

fn land_roles(held: &mut Followed, read: Result<Vec<Contract>, String>) -> bool {
    held.roles_in_flight = false;
    match read {
        Ok(read) => {
            let changed = held.roles.as_ref() != Some(&read);
            held.roles = Some(read);
            changed
        }
        // The rows keep the last good read, or say they aren't read yet;
        // the page has no words of its own for a failed read.
        Err(reason) => {
            alfonso_core::log_line!("worker roles read: {reason}");
            false
        }
    }
}

/// Takes a read of the worker roles for `agent`, still followed.
fn apply_roles(data: &mut Data, agent: &str, read: Result<Vec<Contract>, String>) {
    Shown::apply(&mut data.configurations, |held| {
        held.reads
            .get_mut(agent)
            .is_some_and(|followed| land_roles(followed, read))
    });
}

fn land_plugins(held: &mut Followed, at: AccessAt, read: Result<Vec<Access>, String>) -> bool {
    held.plugins_in_flight = false;
    match read {
        Ok(read) => {
            let changed = held.plugins.as_ref() != Some(&read)
                || held.plugins_at.as_ref() != Some(&at)
                || held.plugins_failed.is_some();
            held.plugins = Some(read);
            held.plugins_at = Some(at);
            held.plugins_failed = None;
            held.plugins_failed_at = None;
            changed
        }
        // The section keeps the last good list; with none, it says why.
        Err(reason) => {
            alfonso_core::log_line!("plugin access read: {reason}");
            let changed = held.plugins_failed.as_ref() != Some(&reason)
                || held.plugins_failed_at.as_ref() != Some(&at);
            held.plugins_failed = Some(reason);
            held.plugins_failed_at = Some(at);
            changed
        }
    }
}

/// Takes a read of the plugins made at `at` for `agent`, still followed,
/// when it is the read numbered `asked`, or any read for `None`, and the
/// last read started was made there too. An older read's answer is passed
/// over: a server added since may be missing from it, or it was made over
/// a link or offers since replaced.
fn apply_plugins(
    data: &mut Data,
    agent: &str,
    asked: Option<u64>,
    at: AccessAt,
    read: Result<Vec<Access>, String>,
) {
    Shown::apply(&mut data.configurations, |held| {
        held.reads.get_mut(agent).is_some_and(|followed| {
            if asked.is_some_and(|asked| asked != followed.plugins_asked)
                || followed.plugins_tried.as_ref() != Some(&at)
            {
                return false;
            }
            if read.is_ok() {
                followed.plugins_read = asked.unwrap_or(followed.plugins_asked);
            }
            land_plugins(followed, at, read)
        })
    });
}

/// A server may have been added to Service Connections, which lists it for
/// every Alfonso, picked or not: every plugin list held or on its way is
/// out of date. An answer to a read sent before now is passed over, and the
/// list of each open configuration page is read again at the next poll; an
/// Alfonso no page shows is read when one opens, never before.
pub(crate) fn plugins_stale(s: &mut App) {
    Shown::apply(&mut s.data.configurations, |held| {
        let mut changed = false;
        held.serial += 1;
        for followed in held.reads.values_mut() {
            followed.plugins_asked = held.serial;
            followed.plugins_in_flight = false;
            followed.plugins_due = true;
            changed = true;
        }
        changed
    });
    s.wake_for_poll();
}

/// Takes a read of the abilities made at `at`. A bare list of abilities
/// says nothing of grants of several, as an older Browser and Computer
/// Use's.
fn land_abilities(
    held: &mut Followed,
    at: AccessAt,
    read: Result<impl Into<Listing>, String>,
) -> bool {
    held.abilities_in_flight = false;
    held.abilities_ended.now();
    match read.map(Into::into) {
        Ok(Listing {
            abilities: read,
            grant_items,
        }) => {
            // A list from another computer, binding, link or set of offers
            // is another list: nothing read or asked of the one before
            // belongs to it.
            let moved = held.abilities_at.as_ref() != Some(&at);
            if moved {
                forget_all_choices(held);
            }
            let changed = moved
                || held.abilities.as_ref() != Some(&read)
                || held.grant_items != Some(grant_items)
                || held.abilities_failed.is_some();
            // What was read of an ability that ran and now doesn't, is
            // gone, or was replaced by another version, may not hold any
            // more: an update can change what it offers, and can come with
            // no list between that says it is being replaced.
            let stale: Vec<String> = held
                .abilities
                .iter()
                .flatten()
                .filter(|was| was.unavailable.is_none() && !runs_as(&read, was))
                .map(|was| was.ability.clone())
                .collect();
            for ability in &stale {
                forget_choices(held, ability);
            }
            held.abilities = Some(read);
            held.grant_items = Some(grant_items);
            held.abilities_at = Some(at);
            held.abilities_failed = None;
            held.abilities_failed_at = None;
            settle(held) | changed
        }
        // The section keeps the last good list; with none, it says why.
        // A failed read says nothing of what stopped running.
        Err(reason) => {
            alfonso_core::log_line!("ability access read: {reason}");
            let changed = held.abilities_failed.as_ref() != Some(&reason)
                || held.abilities_failed_at.as_ref() != Some(&at);
            held.abilities_failed = Some(reason);
            held.abilities_failed_at = Some(at);
            settle(held) | changed
        }
    }
}

/// Whether `list` names `ability` as able to run on this computer.
fn runs(list: &[Ability], ability: &str) -> bool {
    list.iter()
        .any(|listed| listed.ability == ability && listed.unavailable.is_none())
}

/// Whether `list` names `was` as able to run on this computer, at the same
/// version.
fn runs_as(list: &[Ability], was: &Ability) -> bool {
    list.iter().any(|listed| {
        listed.ability == was.ability
            && listed.unavailable.is_none()
            && listed.version == was.version
    })
}

/// Forgets what was read of `ability`'s choices and any read of them due or
/// waiting for the list, and makes the answer of a read on its way count
/// for nothing. If it runs again with a saved grant, its choices are read
/// afresh, as for any ability that is on. Whether the list was already
/// read again for a mismatch stays, so the read that follows a replacement
/// can't start another round.
fn forget_choices(held: &mut Followed, ability: &str) {
    held.choices.remove(ability);
    held.choices_read.remove(ability);
    held.choices_due.remove(ability);
    held.choices_in_flight.remove(ability);
    held.unsettled.remove(ability);
}

/// Forgets every ability's choices, every read of them due, on its way or
/// waiting for the list, and every mismatch noted: what follows starts
/// afresh, reading only the choices of what is on and what is asked for.
fn forget_all_choices(held: &mut Followed) {
    held.choices.clear();
    held.choices_read.clear();
    held.choices_due.clear();
    held.choices_in_flight.clear();
    held.unsettled.clear();
    held.rechecked.clear();
}

/// A list read already in flight at the mismatch may predate it, so wait
/// for the next one. A replacement has already cleared the mismatch by
/// this point. If the list stayed the same or the recheck failed, show
/// that the ability changed and wait for the person to ask again.
fn settle(held: &mut Followed) -> bool {
    let mut settled = false;
    held.unsettled.retain(|ability, early| {
        if std::mem::take(early) {
            return true;
        }
        held.choices.insert(ability.clone(), ChoicesRead::Outdated);
        settled = true;
        false
    });
    settled
}

/// Takes a read of the abilities made at `at` for `agent`, started as
/// number `number`, still followed, when the last read started was made
/// there too. An older read's answer is passed over: it was made over a
/// link or offers since replaced.
fn apply_abilities(
    data: &mut Data,
    agent: &str,
    (at, number): (AccessAt, u64),
    mut read: Result<Listing, String>,
    checks: BTreeMap<String, GrantCheck>,
) {
    for (opening, check) in checks {
        let list = read.as_ref().ok().filter(|_| check.at == at);
        let outcome = check
            .before
            .checked(list.map(|list| list.abilities.as_slice()));
        data.agent_dialogs
            .replies
            .push(reply(&opening, Answer::GrantChecked(check.at, outcome)));
    }
    Shown::apply(&mut data.configurations, |held| {
        let wanted = held
            .reads
            .get(agent)
            .is_some_and(|followed| followed.abilities_tried.as_ref() == Some(&at));
        if !wanted {
            return false;
        }
        if let Ok(listing) = &mut read {
            held.listed(agent, &at, number, listing);
        }
        held.reads.get_mut(agent).is_some_and(|followed| {
            if read.is_ok() {
                followed.abilities_read = number;
            }
            land_abilities(followed, at, read)
        })
    });
}

/// Takes a read of `ability`'s choices started as number `read_number`.
/// Says whether anything changed: what the page shows, or a read due.
fn land_choices(
    followed: &mut Followed,
    ability: &str,
    read_number: u64,
    read: Result<abilities_wire::Choices, AbilityRefusal>,
) -> bool {
    if followed.choices_in_flight.get(ability) != Some(&read_number) {
        // A list since said the ability stopped running, was gone or was
        // replaced, even if it runs again now: the answer may be the old
        // version's.
        return false;
    }
    followed.choices_in_flight.remove(ability);
    if let Ok(choices) = &read
        && other_version(followed, ability, choices)
    {
        return mismatched(followed, ability);
    }
    followed.rechecked.remove(ability);
    if read.is_ok() {
        followed
            .choices_read
            .insert(ability.to_owned(), read_number);
    }
    let now = match read {
        Ok(choices) => ChoicesRead::Read(choices),
        Err(refusal) => ChoicesRead::Refused(refusal),
    };
    // The same refusal again still ends the check that its row shows.
    let checked = matches!(now, ChoicesRead::Refused(_));
    let changed = followed.choices.get(ability) != Some(&now);
    followed.choices.insert(ability.to_owned(), now);
    changed || checked
}

/// Whether `choices` name a version of `ability` other than the one the
/// list gives. Choices that name none, as recorded replies may, are taken
/// as the list's.
fn other_version(followed: &Followed, ability: &str, choices: &abilities_wire::Choices) -> bool {
    let Some(version) = &choices.version else {
        return false;
    };
    followed
        .abilities
        .iter()
        .flatten()
        .find(|listed| listed.ability == ability)
        .is_some_and(|listed| listed.version != *version)
}

/// Takes choices that answered for a version the list doesn't give: they
/// are never shown. The first time since the person last asked, or a read
/// last landed, the list is read again, once, to settle which version is
/// installed; after that, the row says the ability changed. A read of the
/// list already on its way may predate the answer, so the one after it
/// settles it.
fn mismatched(followed: &mut Followed, ability: &str) -> bool {
    // A refresh can contradict choices already on screen. Don't offer
    // those choices, or replay a queued refresh, while checking the list.
    forget_choices(followed, ability);
    if followed.rechecked.insert(ability.to_owned()) {
        followed
            .unsettled
            .insert(ability.to_owned(), followed.abilities_in_flight);
        followed.abilities_due = true;
    } else {
        followed
            .choices
            .insert(ability.to_owned(), ChoicesRead::Outdated);
    }
    true
}

/// Ignore replies once we stop following the agent or a newer read starts,
/// and replies read anywhere else than where the list held was read.
/// A version mismatch invalidates the old choices without installing new ones.
fn apply_choices(
    data: &mut Data,
    agent: &str,
    ability: &str,
    read_number: u64,
    at: &AccessAt,
    read: Result<abilities_wire::Choices, AbilityRefusal>,
) {
    Shown::apply(&mut data.configurations, |held| {
        held.reads.get_mut(agent).is_some_and(|followed| {
            followed.abilities_at.as_ref() == Some(at)
                && land_choices(followed, ability, read_number, read)
        })
    });
}

/// A recorded call has no live watch. Tests can deliver a hint separately.
#[cfg(test)]
pub(crate) fn hinted(data: &mut Data, hint: &wire::Hint) {
    watch_event(data, &hint.agent, None, 0, Some(hint));
}

fn watch_event(
    data: &mut Data,
    agent: &str,
    signal: Option<&Arc<WatchSignal>>,
    receipt: u64,
    hint: Option<&wire::Hint>,
) {
    let route = Route::of(data, agent);
    Shown::apply(&mut data.configurations, |held| {
        if signal.is_some_and(|signal| {
            held.watches
                .get(agent)
                .is_none_or(|watch| !Arc::ptr_eq(&watch.signal, signal))
        }) {
            return false;
        }
        let Some(followed) = held.reads.get_mut(agent) else {
            return false;
        };
        let currency = &mut followed.currency;
        if !currency
            .route
            .as_ref()
            .is_some_and(|watched| watched.same_connection(&route))
        {
            return false;
        }
        currency.receipt = receipt;
        let changed = match hint {
            Some(hint) => {
                learn(
                    &mut held.revisions,
                    revision_key(agent, &route),
                    hint.revision,
                );
                if hint.kind == wire::HintKind::Resync {
                    held.serial += 1;
                    currency.watch = Some(held.serial);
                }
                currency.hinted(hint)
            }
            None if currency.watch.take().is_some() => {
                currency.refresh();
                true
            }
            None => false,
        };
        followed.roles_due |= changed;
        changed
    });
}

/// The read both editors save against, while Save may send: the [`fresh`]
/// one, with no change of `agent`'s still on its way to the computer that
/// holds it.
pub(crate) fn current(s: &App, agent: &str) -> Option<ReadStamp> {
    let route = Route::of(&s.data, agent);
    fresh(s, agent).filter(|_| {
        !Shown::peek(&s.data.configurations)
            .configuring
            .values()
            .any(|(id, at)| id == agent && at.holder() == route.holder())
    })
}

/// The read the person may make changes over: the last one made since the
/// page opened, a hint came or the connection changed. It may back a change
/// while Save still waits for an earlier one to be answered. The page that
/// edits persona capabilities, flows and skills can use an ordinary read
/// even if the service doesn't keep a configuration watch open.
pub(crate) fn fresh(s: &App, agent: &str) -> Option<ReadStamp> {
    let route = Route::of(&s.data, agent);
    if !super::details::connected(s)
        || !route.ready()
        || s.live
            .as_ref()
            .and_then(|live| live.consumer.get())
            .is_some_and(|consumer| {
                s.data
                    .sign_ins_transport_epoch
                    .is_some_and(|epoch| epoch != consumer.current_epoch())
            })
    {
        return None;
    }
    let held = &*s.data.configurations;
    let followed = held.reads.get(agent)?;
    let currency = &followed.currency;
    let read = currency.read?;
    (currency.route.as_ref() == Some(&route)
        && followed.failed.is_none()
        && read.watch == currency.watch
        && held
            .watches
            .get(agent)
            .is_none_or(|watch| watch.signal.current(currency.receipt)))
    .then_some(read)
}

/// The connection `agent` is read and changed over now, for what a page
/// sends over it.
pub(crate) fn connection(data: &Data, agent: &str) -> Connection {
    Route::of(data, agent).connection()
}

/// Whether a read of what `agent` is made of is due or on its way.
pub(crate) fn reading(data: &Data, agent: &str) -> bool {
    data.configurations
        .reads
        .get(agent)
        .is_some_and(|followed| followed.currency.due || followed.currency.reading.is_some())
}

/// Whether the app runs with no connection of its own, as it does to draw a
/// picture: nothing is read or sent then.
pub(crate) fn pictured(s: &App) -> bool {
    #[cfg(test)]
    if s.data.agent_dialogs.calls.is_some() {
        return false;
    }
    s.live.is_none()
}

/// The number of the last read started: any read started later has a higher
/// one.
pub(crate) fn last_read(data: &Data) -> u64 {
    Shown::peek(&data.configurations).serial
}

/// Reserves the shared revision for one admitted operation. The caller
/// must settle it even if the request cannot be sent.
pub(super) fn begin_configure(s: &mut App, agent: &str, drawn: ReadStamp) -> Option<u64> {
    if current(s, agent) != Some(drawn) {
        return None;
    }
    let mut serial = None;
    let route = Route::of(&s.data, agent);
    Shown::apply(&mut s.data.configurations, |held| {
        held.serial += 1;
        serial = Some(held.serial);
        held.configuring
            .insert(held.serial, (agent.to_owned(), route));
        true
    });
    serial
}

/// Applies the revision information before the UI reply reaches any
/// window. It still matters if the sending editor has closed. Says whether
/// the attempt went out over the connection `agent` is on now: the answer to
/// any other only frees the holder for the next change. It says nothing of
/// what is read over the new connection, even from the same computer.
pub(super) fn finish_configure(
    data: &mut Data,
    agent: &str,
    serial: u64,
    result: &Result<Configured, Refused>,
) -> Option<bool> {
    let route = Route::of(data, agent);
    let mut accepted = None;
    Shown::apply(&mut data.configurations, |held| {
        if !held
            .configuring
            .get(&serial)
            .is_some_and(|(id, _)| id == agent)
        {
            return false;
        }
        let (_, sent) = held.configuring.remove(&serial).unwrap();
        let here = sent.same_connection(&route);
        accepted = Some(here);
        if here && let Some(revision) = currency::changed(result) {
            learn(&mut held.revisions, revision_key(agent, &sent), revision);
            if let Some(followed) = held.reads.get_mut(agent) {
                followed.currency.refresh();
                followed.roles_due = true;
            }
        }
        true
    });
    accepted
}

/// Makes a read of what `agent` is made of due, as the person asks for one:
/// nothing can be saved until it lands. Whatever the last read gave, or why
/// it failed, stays in sight until then.
pub(crate) fn read_again(data: &mut Data, agent: &str) {
    Shown::apply(&mut data.configurations, |held| {
        held.reads
            .get_mut(agent)
            .is_some_and(|followed| followed.currency.refresh())
    });
}

/// Makes a read of what `agent` is made of due, and of its worker roles, its
/// plugins and its abilities, and of the choices of each ability read before
/// that can still run on this computer, as its configuration page opens.
/// Opening it is the person asking afresh. What another dialog read before
/// shows meanwhile but can't be saved over. Where an ability's choices
/// answered for another version than the list of abilities gives, that list
/// may be read again once more. One not followed yet reads them on first
/// sight. An Alfonso on a paired computer starts this visit with none of the
/// choices read or asked for before: only those of what is on there, and
/// what the person asks for now, are read.
pub(crate) fn read_page_again(data: &mut Data, agent: &str) {
    read_again(data, agent);
    let paired = matches!(abilities_at(data, agent), Some(AccessAt::Paired(_)));
    Shown::apply(&mut data.configurations, |held| {
        held.reads.get_mut(agent).is_some_and(|followed| {
            let was = followed.roles_due && followed.plugins_due && followed.abilities_due;
            followed.roles_due = true;
            followed.plugins_due = true;
            followed.abilities_due = true;
            if paired {
                let held = !followed.choices.is_empty()
                    || !followed.choices_due.is_empty()
                    || !followed.choices_in_flight.is_empty();
                forget_all_choices(followed);
                return !was || held;
            }
            let read: Vec<String> = followed
                .choices
                .keys()
                .filter(|ability| readable(followed, ability))
                .cloned()
                .collect();
            followed.choices_due.extend(read);
            let mismatches = !followed.rechecked.is_empty() || !followed.unsettled.is_empty();
            followed.rechecked.clear();
            followed.unsettled.clear();
            !was || mismatches
        })
    });
}

/// Makes a read of the abilities of `agent` due, after Save changed one.
pub(crate) fn read_abilities_again(data: &mut Data, agent: &str) {
    Shown::apply(&mut data.configurations, |held| {
        held.reads.get_mut(agent).is_some_and(|followed| {
            let was = followed.abilities_due;
            followed.abilities_due = true;
            !was
        })
    });
}

#[derive(Clone)]
struct GrantCheck {
    at: AccessAt,
    before: BatchBefore,
}

/// A lost grant is checked by one list read started after the loss, on the
/// same route the grant went to. A list already on its way can't settle it.
pub(crate) fn check_grant(
    data: &mut Data,
    agent: &str,
    opening: String,
    at: AccessAt,
    before: BatchBefore,
) -> bool {
    if abilities_at(data, agent).as_ref() != Some(&at)
        || !Shown::peek(&data.configurations).reads.contains_key(agent)
    {
        return false;
    }
    Shown::apply(&mut data.configurations, |held| {
        let Some(followed) = held.reads.get_mut(agent) else {
            return false;
        };
        followed
            .grant_checks
            .insert(opening, GrantCheck { at, before });
        followed.abilities_due = true;
        true
    });
    true
}

/// Makes a read of what `ability` may reach for `agent` due: the person
/// ticked it, or its choices changed. Until it answers, an ability with no
/// choices read, or whose read was refused or answered for another
/// version, shows it is being read. None is made for an ability the last
/// list doesn't name as able to run on this computer. A version mismatch
/// left from before reads the list again once more if it recurs.
pub(crate) fn read_choices(data: &mut Data, agent: &str, ability: &str) {
    choices_due(data, agent, ability, false);
}

/// As [`read_choices`], for a person who asks again while the row says why the
/// last read was refused. The refusal stands until the answer replaces it, so
/// the row and its buttons keep their place meanwhile.
pub(crate) fn check_choices(data: &mut Data, agent: &str, ability: &str) {
    choices_due(data, agent, ability, true);
}

/// Whether a read of what `ability` may reach is on its way, or due.
pub(crate) fn choices_checking(followed: &Followed, ability: &str) -> bool {
    followed.choices_due.contains(ability) || followed.choices_in_flight.contains_key(ability)
}

fn choices_due(data: &mut Data, agent: &str, ability: &str, keeps_refusal: bool) {
    Shown::apply(&mut data.configurations, |held| {
        held.reads.get_mut(agent).is_some_and(|followed| {
            if !readable(followed, ability) {
                return false;
            }
            let mut changed = followed.choices_due.insert(ability.to_owned());
            changed |= followed.rechecked.remove(ability);
            changed |= followed.unsettled.remove(ability).is_some();
            let stands = match followed.choices.get(ability) {
                Some(ChoicesRead::Read(_)) => true,
                Some(ChoicesRead::Refused(_)) => keeps_refusal,
                _ => false,
            };
            if !stands {
                changed |= followed
                    .choices
                    .insert(ability.to_owned(), ChoicesRead::Reading)
                    .as_ref()
                    != Some(&ChoicesRead::Reading);
            }
            changed
        })
    });
}

/// Makes a read of the plugins of `agent` due, after Save switched one.
pub(crate) fn read_plugins_again(data: &mut Data, agent: &str) {
    Shown::apply(&mut data.configurations, |held| {
        held.reads.get_mut(agent).is_some_and(|followed| {
            let was = followed.plugins_due;
            followed.plugins_due = true;
            !was
        })
    });
}

/// Whether the last list of abilities names `ability` as able to run on
/// this computer. The choices of any other are never read: nothing may be
/// granted from them, and reading them may ask the person on this computer
/// to let it in.
fn readable(followed: &Followed, ability: &str) -> bool {
    followed
        .abilities
        .as_deref()
        .is_some_and(|list| runs(list, ability))
}

/// The abilities whose choices a poll reads for `followed`: those the
/// person asked for, and those of an ability that is on with none held,
/// such as one whose saved grant runs again after a list said it stopped,
/// or was replaced. Reading one that is off may ask the person on this
/// computer to let it in, so none is read by itself. None is read while a
/// read of it is on its way, while a version mismatch waits for the list,
/// or for an ability that can't run or isn't listed.
fn choices_to_read(followed: &Followed) -> BTreeSet<String> {
    let on = followed
        .abilities
        .iter()
        .flatten()
        .filter(|ability| ability.state == AbilityState::Granted)
        .map(|ability| &ability.ability)
        .filter(|ability| !followed.choices.contains_key(*ability));
    followed
        .choices_due
        .iter()
        .chain(on)
        .filter(|ability| !followed.choices_in_flight.contains_key(*ability))
        .filter(|ability| !followed.unsettled.contains_key(*ability))
        .filter(|ability| readable(followed, ability))
        .cloned()
        .collect()
}

/// The Alfonsos every window shows the configuration of: in a details
/// dialog or on the configuration page, shown or kept under another dialog.
/// The second set is those on a configuration page, which also shows the
/// worker roles.
fn wanted(s: &App) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut wanted = BTreeSet::new();
    let mut pages = BTreeSet::new();
    for window in s.windows.ids() {
        wanted.extend(
            crate::dialog::details::held_agents(s, window)
                .into_iter()
                .map(str::to_owned),
        );
        pages.extend(crate::dialog::persona_config::held_agents(s, window));
    }
    wanted.extend(pages.iter().cloned());
    (wanted, pages)
}

/// Starts the reads and watches what the windows show wants, and ends those
/// of Alfonsos no longer in sight. A window drawn for a picture with no link
/// holds the state it was given, and reads nothing. True when what the
/// window holds changed.
pub(crate) fn poll(s: &mut App) -> bool {
    paired::sweep(s);
    let connected = super::details::connected(s);
    if !connected && Shown::peek(&s.data.configurations).reads.is_empty() {
        return false;
    }
    let (wanted, pages) = wanted(s);
    // Resolve each new route before giving reads and watches their route
    // identity. Reaching an undecided Alfonso can itself bind it.
    if let Some(live) = s.live.as_ref().filter(|_| connected) {
        for agent in &wanted {
            if s.data.binding_number(agent).is_none() && !s.data.waiting_to_write(agent) {
                live.reach(&mut s.data, agent);
            }
        }
    }
    let routes: Vec<_> = wanted
        .iter()
        .map(|agent| (agent, Route::of(&s.data, agent)))
        .collect();
    let mut changed = false;
    Shown::apply(&mut s.data.configurations, |held| {
        for (agent, route) in routes {
            let Some(followed) = held.reads.get_mut(agent) else {
                continue;
            };
            let old = &followed.currency.route;
            if old.as_ref() == Some(&route) && (connected || !route.ready()) {
                continue;
            }
            if connected && old.as_ref().is_some_and(|old| old.same_connection(&route)) {
                // The paired computer said again what it shares, as it does
                // when it connects anew, so what was read before counts no
                // more. The watch goes on, and ends by itself if that is so.
                followed.currency.route = Some(route);
                changed |= followed.currency.refresh();
                continue;
            }
            if old
                .as_ref()
                .is_some_and(|old| old.holder() != route.holder())
            {
                followed.read = None;
                followed.failed = None;
            }
            if old.is_some() || connected {
                held.watches.remove(agent);
                followed.currency = Currency::due();
                followed.currency.route = connected.then_some(route);
                changed = true;
            }
        }
        changed
    });
    if !connected {
        return changed;
    }
    let held = Shown::peek(&s.data.configurations);
    let left: Vec<String> = held
        .reads
        .keys()
        .filter(|agent| !wanted.contains(*agent))
        .cloned()
        .collect();
    // An Alfonso on another computer is read from there, once that
    // computer's link has answered.
    let readable = |agent: &str| Route::of(&s.data, agent).ready();
    let came: Vec<(String, Route)> = wanted
        .iter()
        .filter(|agent| !held.reads.contains_key(*agent) && readable(agent))
        .map(|agent| (agent.clone(), Route::of(&s.data, agent)))
        .collect();
    let due: Vec<String> = held
        .reads
        .iter()
        .filter(|(agent, followed)| {
            followed.currency.due && wanted.contains(*agent) && readable(agent)
        })
        .map(|(agent, _)| agent.clone())
        .chain(came.iter().map(|(agent, _)| agent.clone()))
        .collect();
    let watch_due: Vec<String> = due
        .iter()
        .filter(|agent| !held.watches.contains_key(*agent))
        .cloned()
        .collect();
    // An Alfonso read from another computer starts its workers there, and
    // this computer's Prefrontal refuses to answer for it: its page reads no
    // roles until it is back.
    let roles_due: Vec<String> = pages
        .iter()
        .filter(|agent| {
            held.reads
                .get(*agent)
                .is_none_or(|followed| followed.roles_due && !followed.roles_in_flight)
        })
        .filter(|agent| !s.data.elsewhere(agent))
        .cloned()
        .collect();
    // The plugins are those of the computer that holds the Alfonso, read
    // there: this computer's for one it holds, a paired computer's over
    // that computer's own link and offers. Once they are somewhere else
    // than the last read was made, they are read there afresh; an
    // Alfonso whose computer can't be read now reads none anywhere.
    let plugins_due: Vec<(String, AccessAt)> = pages
        .iter()
        .filter_map(|agent| {
            let at = plugins_at(&s.data, agent)?;
            let due = held.reads.get(agent).is_none_or(|followed| {
                followed.plugins_tried.as_ref() != Some(&at)
                    || (followed.plugins_due && !followed.plugins_in_flight)
            });
            due.then(|| (agent.clone(), at))
        })
        .collect();
    // The abilities, like the plugins, are those of the computer that
    // holds the Alfonso, read there. Their choices are read as
    // `choices_to_read` says, only over the list read where the abilities
    // are now, and only while that computer shares them beside the list.
    let abilities_due: Vec<(String, AccessAt)> = pages
        .iter()
        .filter_map(|agent| {
            let at = abilities_at(&s.data, agent)?;
            let due = held.reads.get(agent).is_none_or(|followed| {
                followed.abilities_tried.as_ref() != Some(&at)
                    || (followed.abilities_due && !followed.abilities_in_flight)
            });
            due.then(|| (agent.clone(), at))
        })
        .collect();
    let choices_due: Vec<(String, String, AccessAt)> = pages
        .iter()
        .filter_map(|agent| {
            let place = ability_place(&s.data, agent).filter(|place| place.choices)?;
            let followed = held.reads.get(agent)?;
            // After a grant says its choices changed, let the new list
            // decide which of those abilities can still be read.
            (followed.abilities_at.as_ref() == Some(&place.at)
                && !followed.abilities_due
                && !followed.abilities_in_flight)
                .then_some((agent, followed, place.at))
        })
        .flat_map(|(agent, followed, at)| {
            choices_to_read(followed)
                .into_iter()
                .map(move |ability| (agent.clone(), ability, at.clone()))
        })
        .collect();
    if left.is_empty()
        && came.is_empty()
        && due.is_empty()
        && roles_due.is_empty()
        && plugins_due.is_empty()
        && abilities_due.is_empty()
        && choices_due.is_empty()
    {
        return changed;
    }
    // Nothing drawn says a list of abilities is being read, so a poll that
    // starts only that changes nothing in sight: a list read every few
    // seconds while an ability turned off isn't confirmed builds nothing
    // again until an answer differs.
    let shows = !(left.is_empty()
        && came.is_empty()
        && due.is_empty()
        && roles_due.is_empty()
        && plugins_due.is_empty()
        && choices_due.is_empty());
    let before = crate::shown::write_stamp();
    let mut started = Vec::new();
    let mut reading = Vec::new();
    Shown::apply(&mut s.data.configurations, |held| {
        for (agent, route) in came {
            let mut followed = held.parked.take(&agent).unwrap_or_else(Followed::due);
            if followed
                .currency
                .route
                .as_ref()
                .is_some_and(|old| old.holder() != route.holder())
            {
                followed = Followed::due();
            }
            followed.currency.route = Some(route);
            held.reads.insert(agent, followed);
        }
        for agent in &left {
            if let Some(old) = held.reads.remove(agent)
                && (old.read.is_some() || old.roles.is_some())
            {
                held.parked.save(
                    agent.clone(),
                    Followed {
                        read: old.read,
                        roles: old.roles,
                        currency: Currency::parked(old.currency.route),
                        // The configuration edits name their starting revision;
                        // plugin permissions instead need a fresh inventory.
                        ..Followed::due()
                    },
                );
            }
            held.watches.remove(agent);
        }
        for agent in due {
            if let Some(followed) = held.reads.get_mut(&agent) {
                held.serial += 1;
                followed.currency.start_read(held.serial);
                reading.push((agent, held.serial));
            }
        }
        for agent in &roles_due {
            if let Some(followed) = held.reads.get_mut(agent) {
                followed.roles_due = false;
                followed.roles_in_flight = true;
            }
        }
        for (agent, at) in &plugins_due {
            if let Some(followed) = held.reads.get_mut(agent) {
                held.serial += 1;
                followed.plugins_asked = held.serial;
                followed.plugins_due = false;
                followed.plugins_in_flight = true;
                followed.plugins_tried = Some(at.clone());
            }
        }
        for (agent, at) in &abilities_due {
            if let Some(followed) = held.reads.get_mut(agent) {
                held.serial += 1;
                followed.abilities_asked = held.serial;
                followed.abilities_due = false;
                followed.abilities_in_flight = true;
                followed.abilities_tried = Some(at.clone());
            }
        }
        for (agent, ability, at) in &choices_due {
            if let Some(followed) = held.reads.get_mut(agent) {
                held.serial += 1;
                followed.choices_due.remove(ability);
                followed
                    .choices_in_flight
                    .insert(ability.clone(), held.serial);
                started.push((agent.clone(), ability.clone(), held.serial, at.clone()));
            }
        }
        shows
    });
    for agent in watch_due {
        watch(s, agent);
    }
    for (agent, serial) in reading {
        read(s, agent, serial);
    }
    for agent in roles_due {
        read_roles(s, agent);
    }
    for (agent, at) in plugins_due {
        read_plugins(s, agent, at);
    }
    for (agent, at) in abilities_due {
        read_abilities(s, agent, at);
    }
    for (agent, ability, read_number, at) in started {
        read_ability_choices(s, agent, ability, read_number, at);
    }
    changed || crate::shown::write_stamp() != before
}

/// A move cancels the read and invalidates even a reply already queued for
/// the window. Local lists cannot describe another computer's configuration.
fn read_bound<T, F>(
    s: &mut App,
    agent: &str,
    here_only: bool,
    read: impl FnOnce(Conn) -> F,
    land: impl FnOnce(&mut Data, &str, T) + Send + 'static,
) -> bool
where
    T: Send + 'static,
    F: std::future::Future<Output = T> + Send + 'static,
{
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let Some(reached) = live.reach(&mut s.data, agent) else {
        return false;
    };
    if here_only && !matches!(reached.conn, Conn::Here(_)) {
        return false;
    }
    let (out, held) = (live.out.clone(), reached.clone());
    let read = read(reached.conn.clone());
    live.spawn_reached(&mut s.data, &reached, async move {
        let result = read.await;
        out.change(move |data| {
            if held.current(data)
                && let Some(agent) = held.agent()
            {
                land(data, agent, result);
            }
        });
    });
    true
}

/// Reads what `agent` is made of, from the computer that holds it; the
/// answer lands in [`Held`].
fn read(s: &mut App, agent: String, serial: u64) {
    let request = wire::read(&agent);
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let result = wire::agent_configuration_reply(calls(request.op(), request.params().clone()));
        configuration_answer_for_test(&mut s.data, request.op(), move |data| {
            apply(data, &agent, serial, result)
        });
        return;
    }
    let sent = read_bound(
        s,
        &agent,
        false,
        |conn| async move {
            let reply = conn
                .call(request.op(), request.params(), request.options())
                .await;
            wire::agent_configuration_reply(reply)
        },
        move |data, agent, result| apply(data, agent, serial, result),
    );
    if !sent
        && let Some(followed) = Shown::quiet(&mut s.data.configurations)
            .reads
            .get_mut(&agent)
    {
        followed.currency.refresh();
    }
}

/// Reads which role each kind of worker `agent` starts runs; the answer
/// lands in [`Held`].
fn read_roles(s: &mut App, agent: String) {
    let request = roles_wire::read(&agent);
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let result = roles_wire::roles_reply(calls(request.op(), request.params().clone()));
        apply_roles(&mut s.data, &agent, result);
        return;
    }
    read_bound(
        s,
        &agent,
        true,
        |conn| async move {
            roles_wire::roles_reply(
                conn.call(request.op(), request.params(), request.options())
                    .await,
            )
        },
        apply_roles,
    );
}

/// Reads the plugins installed where `at` says and `agent`'s access to
/// each; the answer lands in [`Held`].
fn read_plugins(s: &mut App, agent: String, at: AccessAt) {
    let request = plugins_wire::list(&agent);
    let asked = Shown::peek(&s.data.configurations)
        .reads
        .get(&agent)
        .map(|followed| followed.plugins_asked);
    let sent = match at {
        AccessAt::Paired(at) => paired::read(s, agent.clone(), at, asked),
        AccessAt::Here => {
            #[cfg(test)]
            if let Some(calls) = &mut s.data.agent_dialogs.calls {
                let result =
                    plugins_wire::list_reply(calls(request.op(), request.params().clone()));
                apply_plugins(&mut s.data, &agent, asked, AccessAt::Here, result);
                return;
            }
            read_bound(
                s,
                &agent,
                true,
                |conn| async move {
                    plugins_wire::list_reply(
                        conn.call(request.op(), request.params(), request.options())
                            .await,
                    )
                },
                move |data, agent, read| apply_plugins(data, agent, asked, AccessAt::Here, read),
            )
        }
    };
    // A read that couldn't start waits for the next reason to read: the
    // page opening again, a save, or the plugins being somewhere else.
    if !sent
        && let Some(followed) = Shown::quiet(&mut s.data.configurations)
            .reads
            .get_mut(&agent)
    {
        followed.plugins_in_flight = false;
    }
}

/// Reads the abilities installed where `at` says and `agent`'s access to
/// each; the answer lands in [`Held`].
fn read_abilities(s: &mut App, agent: String, at: AccessAt) {
    let request = abilities_wire::list(&agent);
    let (number, checks) = Shown::quiet(&mut s.data.configurations)
        .reads
        .get_mut(&agent)
        .map(|followed| {
            (
                followed.abilities_asked,
                std::mem::take(&mut followed.grant_checks),
            )
        })
        .unwrap_or_default();
    let checking = checks.clone();
    let sent = match &at {
        AccessAt::Paired(at) => paired::read_abilities(s, &agent, (at.clone(), number), checking),
        AccessAt::Here => {
            #[cfg(test)]
            if let Some(calls) = &mut s.data.agent_dialogs.calls {
                let result =
                    abilities_wire::listing_reply(calls(request.op(), request.params().clone()));
                let from = (AccessAt::Here, number);
                configuration_answer_for_test(&mut s.data, request.op(), move |data| {
                    apply_abilities(data, &agent, from, result, checks)
                });
                return;
            }
            read_bound(
                s,
                &agent,
                true,
                |conn| async move {
                    abilities_wire::listing_reply(
                        conn.call(request.op(), request.params(), request.options())
                            .await,
                    )
                },
                move |data, agent, read| {
                    apply_abilities(data, agent, (AccessAt::Here, number), read, checking)
                },
            )
        }
    };
    if !sent {
        for (opening, check) in checks {
            s.data.agent_dialogs.replies.push(reply(
                &opening,
                Answer::GrantChecked(check.at, Checked::Unknown),
            ));
        }
        if let Some(followed) = Shown::quiet(&mut s.data.configurations)
            .reads
            .get_mut(&agent)
        {
            followed.abilities_in_flight = false;
            followed.abilities_ended.now();
        }
    }
}

/// Reads what `ability` may reach for `agent` where `at` says, which may
/// wait while this computer asks the person to let the ability in; the
/// answer lands in [`Held`] while the read, number `read_number`, is still
/// on its way there.
fn read_ability_choices(
    s: &mut App,
    agent: String,
    ability: String,
    read_number: u64,
    at: AccessAt,
) {
    let request = abilities_wire::choices(&agent, &ability);
    if let AccessAt::Paired(at) = at {
        paired::read_choices(s, agent, ability, read_number, at);
        return;
    }
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let result = abilities_wire::choices_reply(calls(request.op(), request.params().clone()));
        let apply = move |data: &mut Data| {
            apply_choices(data, &agent, &ability, read_number, &AccessAt::Here, result)
        };
        match &mut s.data.agent_dialogs.held_choices {
            Some(held) => held.push(Box::new(apply)),
            None => apply(&mut s.data),
        }
        return;
    }
    read_bound(
        s,
        &agent,
        true,
        |conn| async move {
            abilities_wire::choices_reply(
                conn.call(request.op(), request.params(), request.options())
                    .await,
            )
        },
        move |data, agent, result| {
            apply_choices(data, agent, &ability, read_number, &AccessAt::Here, result)
        },
    );
}

/// Opens `agent`'s watch, whose hints make a read due, on the computer that
/// holds it; a change of binding closes it. Recorded calls in a test stand
/// for no watch: a test gives hints through [`hinted`].
fn watch(s: &mut App, agent: String) {
    #[cfg(test)]
    if s.data.agent_dialogs.calls.is_some() {
        return;
    }
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let Some(reached) = live.reach(&mut s.data, &agent) else {
        return;
    };
    let signal = Arc::new(WatchSignal::default());
    let task = follow(live, reached.clone(), agent.clone(), Arc::clone(&signal));
    live.close_with(&mut s.data, &reached, task.abort_handle());
    Shown::quiet(&mut s.data.configurations)
        .watches
        .insert(agent, Subscription { signal, task });
}

fn follow(
    live: &Live,
    reached: Reached,
    agent: String,
    signal: Arc<WatchSignal>,
) -> JoinHandle<()> {
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let mut failures = 0u32;
        let notify = |hint: Option<wire::Hint>| {
            let receipt = signal.publish();
            let reached = reached.clone();
            let agent = agent.clone();
            let signal = Arc::clone(&signal);
            out.change(move |data| {
                if reached.current(data) {
                    watch_event(data, &agent, Some(&signal), receipt, hint.as_ref());
                }
            })
        };
        loop {
            let mut active = false;
            let ended = match wire::watch(&reached.conn, &agent).await {
                Ok(mut watch) => loop {
                    match watch.next().await {
                        Ok(Some(mut hint)) if hint.agent == agent => {
                            failures = 0;
                            if !active {
                                active = true;
                                hint.kind = wire::HintKind::Resync;
                            }
                            if !notify(Some(hint)) {
                                return;
                            }
                        }
                        Ok(Some(_)) => continue,
                        Ok(None) => break Ok(()),
                        Err(error) => break Err(error),
                    }
                },
                Err(error) => Err(error),
            };
            if active && !notify(None) {
                return;
            }
            // A clean end reopens after a pause, so a watch that ends at
            // once can't spin; a refusal or failure waits longer each time.
            let delay = match ended {
                Ok(()) => {
                    failures = 0;
                    REOPEN_AFTER
                }
                Err(error) => {
                    if failures == 0 {
                        alfonso_core::log_line!("configuration: the watch ended: {error}");
                    }
                    failures = failures.saturating_add(1);
                    retry_wait(failures)
                }
            };
            tokio::time::sleep(delay).await;
        }
    })
}

/// The answer to one call of a Save, for the page that opened as
/// `opening`.
pub(crate) struct Reply {
    pub opening: String,
    pub answer: Answer,
}

pub(crate) enum Answer {
    /// Prefrontal's answer to the batch of the page's changes.
    Configure(Request, Result<Configured, Refused>),
    /// Service Connections' answer to one plugin's switch, made over the
    /// list read where the first member says.
    Plugin(AccessAt, Switch, Result<State, Refusal>),
    /// What Service Connections says would be signed for the plugins a Save
    /// switches on, with that Save, which waits for it.
    Prepared(
        Box<HeldSave>,
        alfonso_core::permission_sign::plugins::Sorted,
    ),
    Ability(AccessAt, Change, Result<Switched, AbilityRefusal>),
    Grant(AccessAt, Vec<Change>, GrantResult),
    GrantChecked(AccessAt, Checked),
}

fn reply(opening: &str, answer: Answer) -> super::Reply {
    super::Reply::PersonaConfig(Box::new(Reply {
        opening: opening.to_owned(),
        answer,
    }))
}

/// Takes the answer to Save's `agent.configure` and hands it to the page
/// that opened as `opening`. One that comes after `agent` moved, or after its
/// connection was replaced, is not handed on: the page has read the Alfonso
/// afresh since, and whether that change was saved is for that read to say,
/// not for a refusal or a success of an earlier one.
fn configure_answer(
    data: &mut Data,
    opening: &str,
    agent: &str,
    serial: u64,
    request: Request,
    mut result: Result<Configured, Refused>,
) {
    name_move_refusal(data, agent, serial, &mut result);
    let finished = finish_configure(data, agent, serial, &result);
    match finished {
        Some(false) if matches!(result, Err(Refused::Move(..))) => data
            .agent_dialogs
            .replies
            .push(reply(opening, Answer::Configure(request, result))),
        Some(true) => data
            .agent_dialogs
            .replies
            .push(reply(opening, Answer::Configure(request, result))),
        Some(false) => alfonso_core::log_line!(
            "persona config: an answer to a save over an earlier connection passed over"
        ),
        None => {}
    }
}

pub(super) fn name_move_refusal(
    data: &mut Data,
    agent: &str,
    serial: u64,
    result: &mut Result<Configured, Refused>,
) {
    if let Err(Refused::Move(refusal, words)) = result {
        if matches!(
            refusal,
            alfonso_core::wire::change_move::Refusal::Moved { .. }
        ) {
            data.refresh_holder(agent);
        }
        let from = Shown::peek(&data.configurations)
            .configuring
            .get(&serial)
            .and_then(|(_, route)| route.computer());
        *words = Some(data.change_move_words(agent, refusal, from));
    }
}

/// One call of a Save that goes after the batch, one after another.
pub(super) enum Call {
    /// A plugin's switch, made over the list read where the first member
    /// says.
    Switch(AccessAt, Switch),
    /// One ability's change, or the grants of several in one call, made
    /// over the list read where the first member says.
    Ability(AccessAt, AbilityCall),
}

impl Call {
    /// Where the list it was made over was read.
    fn at(&self) -> &AccessAt {
        match self {
            Self::Switch(at, _) | Self::Ability(at, _) => at,
        }
    }

    fn request(&self, agent: &str) -> Request {
        match self {
            Self::Switch(_, switch) => switch.request(agent),
            Self::Ability(_, call) => call.request(agent),
        }
    }

    fn answer(self, sent: Result<Vec<u8>, CallError>, op: alfonso_core::wire::Op) -> Answer {
        match self {
            Self::Switch(at, switch) if switch.signed.is_some() => {
                Answer::Plugin(at, switch, plugins_wire::signed_reply(sent))
            }
            Self::Switch(at, switch) => {
                Answer::Plugin(at, switch, plugins_wire::switch_reply(op, sent))
            }
            Self::Ability(at, AbilityCall::One(change)) => {
                Answer::Ability(at, change, abilities_wire::switch_answer(op, sent))
            }
            Self::Ability(at, AbilityCall::Grants(changes)) => {
                let asked: Vec<&str> = changes
                    .iter()
                    .map(|change| change.ability.as_str())
                    .collect();
                let result = abilities_wire::grant_items_reply(&asked, sent);
                Answer::Grant(at, changes, result)
            }
        }
    }
}

/// The plugin switches of one press on Save, with where the list they were
/// made over was read: they go there and nowhere else.
pub(crate) struct PluginSwitches {
    pub(crate) at: AccessAt,
    pub(crate) switches: Vec<Switch>,
}

/// The ability changes of one press on Save, with what they were made
/// over: where the list was read, the list and what it said of grants of
/// several abilities, and every ability's choices as the page held them.
/// They go there and nowhere else, and only while the list, what it said
/// and the choices held there are still exactly those.
pub(crate) struct AbilityChanges {
    pub(crate) at: AccessAt,
    pub(crate) list: Option<Vec<Ability>>,
    pub(crate) grant_items: Option<GrantItems>,
    pub(crate) choices: BTreeMap<String, ChoicesRead>,
    /// The calls, as [`alfonso_core::panes::persona_config::abilities::plan`]
    /// made them from the changes.
    pub(crate) calls: Vec<AbilityCall>,
}

/// Sends what the input gate let through for one press on Save, once:
/// Prefrontal's batch (`configure`), each plugin switch and the abilities'
/// calls for `agent`. For an Alfonso on another computer the batch goes
/// over the pairing, and each plugin switch and ability call over that
/// computer's own link and the offers its list was read under
/// (`save_there`). A lost answer is reported, never sent again.
///
/// `drawn` is the read the press was made over. Says whether the press was
/// sent. When that read is out of date, or a list a change was made over is
/// no longer where that change goes, no part of the press goes and none is
/// answered: the page marks what it sent only once this says so, which
/// leaves an earlier attempt of its own as it was. A window driven by a
/// script, or drawn for a picture, sends nothing.
///
/// The switches and the ability calls go one after another: turning a
/// plugin or an ability on waits for the person to answer this computer's
/// check, and one check at a time is what the person can answer. Where
/// Browser and Computer Use takes the grants of several abilities in one
/// call, they come in one check.
pub(crate) fn save(
    s: &mut App,
    which: impl Which,
    agent: &str,
    (drawn, configure): (ReadStamp, Option<Request>),
    plugins: PluginSwitches,
    abilities: AbilityChanges,
    opening: String,
) -> bool {
    if s.windows.get(which).gate.looks_only() {
        return false;
    }
    #[cfg(test)]
    if let Some(happens) = s.data.agent_dialogs.before_save.take() {
        happens(s);
    }
    if current(s, agent) != Some(drawn)
        || !bound(&s.data, agent, configure.is_some(), &plugins, &abilities)
    {
        alfonso_core::log_line!("persona config: a save over what changed since was not sent");
        return false;
    }
    let configure = match configure {
        Some(request) => match begin_configure(s, agent, drawn) {
            Some(serial) => Some((serial, request)),
            None => return false,
        },
        None => None,
    };
    let calls: Vec<Call> = plugins
        .switches
        .into_iter()
        .map(|switch| Call::Switch(plugins.at.clone(), switch))
        .chain(
            abilities
                .calls
                .into_iter()
                .map(|call| Call::Ability(abilities.at.clone(), call)),
        )
        .collect();
    if s.data.elsewhere(agent) {
        save_there(s, agent, configure, calls, &opening);
        return true;
    }
    #[cfg(test)]
    if let Some(record) = &mut s.data.agent_dialogs.calls {
        let batch = configure.map(|(serial, request)| {
            let result = wire::configure_reply(record(request.op(), request.params().clone()));
            (serial, request, result)
        });
        let mut answers = Vec::new();
        for call in calls {
            let request = call.request(agent);
            let sent = record(request.op(), request.params().clone());
            answers.push(call.answer(sent, request.op()));
        }
        if let Some((serial, request, result)) = batch {
            let agent = agent.to_owned();
            let opening = opening.clone();
            configuration_answer_for_test(&mut s.data, request.op(), move |data| {
                configure_answer(data, &opening, &agent, serial, request, result)
            });
        }
        for answer in answers {
            unconfirmed::answered(&mut s.data, agent, &opening, answer);
        }
        return true;
    }
    let consumer = s
        .live
        .as_ref()
        .and_then(|live| live.consumer.get().map(Arc::clone));
    let Some(consumer) = consumer else {
        let unsent = alfonso_core::wire::no_link;
        if let Some((serial, request)) = configure {
            let result = wire::configure_reply(Err(unsent()));
            configure_answer(&mut s.data, &opening, agent, serial, request, result);
        }
        for call in calls {
            let op = call.request(agent).op();
            let answer = call.answer(Err(unsent()), op);
            s.data.agent_dialogs.replies.push(reply(&opening, answer));
        }
        return true;
    };
    // A call can wait for the one before it while the person passes this
    // computer's check. If the Alfonso is no longer here by then, it isn't
    // made: nothing of it is this computer's to change.
    let cancel = Arc::<CancelWrite>::default();
    s.data.cancel_on_rebind(agent, &cancel);
    let live = s.live.as_ref().expect("a link is held");
    // A press permits one call of each: even a busy refusal needs another
    // press.
    if let Some((serial, request)) = configure {
        let (out, consumer, opening) = (live.out.clone(), Arc::clone(&consumer), opening.clone());
        let (agent, cancel) = (agent.to_owned(), Arc::clone(&cancel));
        live.runtime.spawn(async move {
            let result = wire::configure_reply(send_here(&consumer, &cancel, &request).await);
            out.change(move |data| {
                configure_answer(data, &opening, &agent, serial, request, result)
            });
        });
    }
    if calls.is_empty() {
        return true;
    }
    spawn_calls(s, consumer, cancel, agent, calls, opening);
    true
}

/// Sends `calls` for `agent` over this computer's own connection, one after
/// another and each once, for the page that opened as `opening`.
fn spawn_calls(
    s: &App,
    consumer: Arc<SubcConsumer>,
    cancel: Arc<CancelWrite>,
    agent: &str,
    calls: Vec<Call>,
    opening: String,
) {
    let live = s.live.as_ref().expect("a link is held");
    let (out, agent) = (live.out.clone(), agent.to_owned());
    live.runtime.spawn(async move {
        for call in calls {
            let request = call.request(&agent);
            let sent = send_here(&consumer, &cancel, &request).await;
            let answer = call.answer(sent, request.op());
            let (agent, opening) = (agent.clone(), opening.clone());
            if !out.change(move |data| unconfirmed::answered(data, &agent, &opening, answer)) {
                return;
            }
        }
    });
}

/// Sends `request` over this computer's own connection, unless `cancel`
/// stopped it first.
async fn send_here(
    consumer: &SubcConsumer,
    cancel: &CancelWrite,
    request: &Request,
) -> Result<Vec<u8>, CallError> {
    if cancel.cancelled() {
        return Err(alfonso_core::wire::withheld(
            "the Fonso left this computer before its turn came",
        ));
    }
    request.call(consumer).await
}

#[cfg(test)]
fn configuration_answer_for_test(
    data: &mut Data,
    op: alfonso_core::wire::Op,
    apply: impl FnOnce(&mut Data) + 'static,
) {
    if let Some((held, answers)) = &mut data.agent_dialogs.held_configuration_replies
        && *held == op
    {
        answers.push(Box::new(apply));
    } else {
        apply(data);
    }
}

/// Save for `agent`, which lives on another computer, still bound to what
/// the person reviewed ([`bound`]). The `agent.configure` batch goes once to
/// that computer, and so does each plugin switch and each ability call, all
/// over its own link and the offers it last gave there.
fn save_there(
    s: &mut App,
    agent: &str,
    configure: Option<(u64, Request)>,
    calls: Vec<Call>,
    opening: &str,
) {
    if let Some((serial, request)) = configure {
        paired::configure(s, agent, serial, request, opening);
    }
    paired::send(s, agent, calls, opening);
}

/// Whether every part of a press is still bound to what the person
/// reviewed: a batch, when `configuring`, to a computer that takes it, and
/// the plugin switches and ability changes to the lists they were made over,
/// read where the plugins and abilities of `agent` are now. This computer's
/// abilities go by where they are alone.
fn bound(
    data: &Data,
    agent: &str,
    configuring: bool,
    plugins: &PluginSwitches,
    abilities: &AbilityChanges,
) -> bool {
    (!configuring || changes_configuration(data, agent))
        && (plugins.switches.is_empty() || plugins_at(data, agent).as_ref() == Some(&plugins.at))
        && (abilities.calls.is_empty()
            || match abilities.at {
                AccessAt::Here => abilities_at(data, agent) == Some(AccessAt::Here),
                AccessAt::Paired(_) => abilities_bound(data, agent, abilities),
            })
}

/// Whether `changes` are still bound to what `agent`'s abilities are now:
/// read where they are, with the very list, what it said of grants of
/// several abilities, and the choices they were made over.
fn abilities_bound(data: &Data, agent: &str, changes: &AbilityChanges) -> bool {
    abilities_at(data, agent).as_ref() == Some(&changes.at)
        && Shown::peek(&data.configurations)
            .reads
            .get(agent)
            .is_some_and(|followed| {
                followed.abilities_at.as_ref() == Some(&changes.at)
                    && followed.abilities == changes.list
                    && followed.grant_items == changes.grant_items
                    && followed.choices == changes.choices
            })
}

#[cfg(test)]
tests_in! { source: mod currency_tests; }
#[cfg(test)]
tests_in! { source: mod tests; }
