//! The configuration page's Abilities section: every ability installed on
//! this computer, such as reading its calendars, and whether the Alfonso
//! may use it, as Browser and Computer Use lists them. Ticking a row reads
//! what the ability may reach (`ability_access.choices`) and opens its lists
//! under the row. Only a new grant can start with the choices' defaults.
//! A row that is on says what it reaches, and that line opens its lists.
//!
//! An ability may take one typed text instead of picks from a list, such as
//! the address whose mail it reads ([`Entry`]). It is held, saved and sent as
//! that section's pick. A refusal of the text itself stands under its field.
//! Under a row that is on, a line says when the app it reads brings nothing
//! now, as when Mail is closed on its computer.
//!
//! Ticking and picking only change the page's draft. Save sends, beside the
//! page's other changes, one `ability_access.grant` for each ability ticked
//! on or whose picks changed, with the picks and the choices' digest
//! unchanged, which Browser and Computer Use lets through only after this
//! computer's own check; and one `ability_access.revoke` for each unticked,
//! which needs none. While a grant is in the draft, Save names the check.
//! An ability whose call was refused keeps the person's choice, and its row
//! says why in the words below; the rest of the save stands. One just ticked
//! on whose choices can't be read goes back to off, and its row says why.
//!
//! A helper that reads data for abilities on their computer and couldn't be
//! verified, or is at another version than Browser and Computer Use there,
//! is named on the row whether the ability was ticked on or is saved on. The
//! row says the ability stays on or off only when that helper is the
//! ability's own and the list confirms it.
//!
//! An ability turned off while something of it was already under way, such
//! as an email Apple Mail is sending, is off at once but not confirmed yet:
//! its row says so until a later list no longer does ([`Unconfirmed`]).
//!
//! Where an ability's computer can keep it, a tick under its row says that
//! the Alfonso may also make changes there, such as creating an event
//! ([`ChangesTick`]). It is off until the person ticks it, and Save sends it
//! with the ability's picks. Taking away needs no check: a save that only
//! turns changes off or picks less gives nothing, and Save says so by not
//! naming the check ([`gives`]). Browser and Computer Use may save the access
//! and not the changes; the ability is then on for reading alone, and its
//! row says so.
//!
//! A Browser and Computer Use whose list gives `grant_items` takes every
//! grant of a Save in one `ability_access.grant` naming them all
//! (`params.items`), in the list's order, so the person passes the check
//! once; revokes still go one by one, after it. A Save with more grants
//! than that list's `grant_items.max` sends nothing, and the foot says how
//! many one Save may hold; nor does a Save with a grant whose list gave a
//! `grant_items` this app can't read. A refused batch keeps every draft
//! choice; the abilities named in the refusal show a message on their rows.
//!
//! A change Browser and Computer Use confirmed is over: the ability stands
//! as confirmed, on or off and reaching what was picked, not as a change,
//! whatever an older list or older choices say. That lasts until a list and
//! choices read after the answer show what it is now. The picks last until
//! the choices are read, because the list doesn't name them.
//!
//! An installed ability the list marks as unavailable can't run on this
//! computer, though a grant saved for it may remain. Its row says why, and
//! what the person can do, and keeps its check as listed. Nothing may be
//! granted for it: the only change is turning a saved grant off, which may
//! be undone before Save. Its choices are never read, and a turn-on or
//! picks staged before it became unavailable are forgotten, so they don't
//! come back if it can be used again. An ability the list stops naming, or
//! names at another version than when the person changed it, loses
//! everything staged for it; only a call already on its way still lands.
//! Choices read for one version are never shown for another: a read that
//! answers for a version the list doesn't give, even once the list is read
//! again, says so on its row instead.
//!
//! For a Fonso held on a paired computer, the section lists the abilities
//! installed on that computer, as its own Browser and Computer Use lists
//! them over the pairing, under a heading that names it. Their choices are
//! read there and Save changes them there, while that computer shares
//! each; otherwise the list stays in sight and nothing on it changes. The
//! person still passes the check on this computer, the device they use.
//! The words name that computer wherever they speak of the ability, where
//! it is installed or what lets this app change it, and say nothing of what
//! the person could do here: this computer's Catalog and settings change
//! nothing there. An ability that needs access set up on that computer
//! first says so and offers nothing to pick; reading its choices sets
//! nothing up.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::plugins::{self, Confirmed, PluginSave, Switch};
use super::{Check, Draft, Mode, ON_THIS_COMPUTER, Save};
use crate::gate::Operation;
use crate::panes::card_picks::{self, defaults, hint, is_picked, pick_first, picked_labels, short};
use crate::panes::computer_check;
use crate::wire::ability_access::{
    self as wire, Ability, Choices, GrantItem, GrantItems, Reader, Refusal, State, Unavailable,
};
use crate::wire::agent_details::Request;
use crate::wire::card_picks::{Section as Lists, Selections, meets, selections};

mod batch;
mod changes;
mod entry;
mod one_list;
pub mod search;
mod turned_back;
mod unconfirmed;
pub use batch::{BatchBefore, Checked, batch_refusal_words};
pub use changes::{CHANGES, ChangesTick, gives};
pub use entry::{Entry, Field, PLACEHOLDER};
pub use one_list::{Quiet, quiet};
pub use search::Searchable;
pub use unconfirmed::{NOT_CONFIRMED, READ_AGAIN_AFTER, Unconfirmed};

/// What the section says with no ability installed.
pub const NONE_INSTALLED: &str = "No ability is installed on this computer yet.";
/// What the section says before Browser and Computer Use's list has
/// answered, and for an Alfonso on another computer whose list can't be
/// read now.
pub const NOT_READ_YET: &str = super::workers::NOT_READ_YET;
const MODULE: &str = crate::module_name!(CEREBELLUM);

/// Which computer's abilities the section lists, as for the Plugins tab.
/// For a paired computer, `switchable` says whether a check may change: the
/// list was read over the link and offers that computer shares now, and
/// they include the choices and both changes.
pub use super::plugins::Place;

/// The heading over the abilities of the paired computer named `name`.
pub fn on_computer(name: Option<&str>) -> String {
    format!("Abilities on {}", plugins::computer(name))
}

/// What the section says when the paired computer named `name` has no
/// ability installed.
pub fn none_on(name: Option<&str>) -> String {
    format!(
        "No ability is installed on {} yet.",
        plugins::computer(name)
    )
}

/// This computer's name in a line, or "this computer" before it is known.
fn here(computer: Option<&str>) -> &str {
    computer.unwrap_or("this computer")
}

/// "1 of 3 on": how many abilities are on, as Browser and Computer Use
/// listed or since confirmed them, of those installed.
fn count(on: usize, of: usize) -> String {
    format!("{on} of {of} on")
}

/// What a screen reader says of the line that opens an on row's lists.
pub fn change_label(title: &str) -> String {
    format!("Change what {title} reads")
}

/// The line under a ticked row while its choices are read.
fn reading(title: &str) -> String {
    format!("Reading what {title} may reach\u{2026}")
}

/// The line under a row that is on whose choices answered for another
/// version than the list's, even after the list was read again. No choices
/// are shown then, so it doesn't claim a new list is. `at` is the computer
/// the ability is installed on.
fn outdated(title: &str, at: &str) -> String {
    format!("{title} changed on {at}. Reopen this page to check what it can access.")
}

/// Whether an ability is on as listed; `None` for a state this app doesn't
/// know.
fn listed_on(ability: &Ability) -> Option<bool> {
    match ability.state {
        State::Granted => Some(true),
        State::None => Some(false),
        State::Other => None,
    }
}

/// Why an ability can't run on its computer, and what the person can do
/// about it, as its row says them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unusable {
    pub why: Cow<'static, str>,
    /// None where the person can only wait, or the reason is one this app
    /// doesn't know, and on another computer's row.
    pub remedy: Option<&'static str>,
}

/// Why an ability can't run for `reason` on the computer called `at`, as
/// Browser and Computer Use's owners worded it for this computer.
fn why(reason: Unavailable, at: &str) -> Cow<'static, str> {
    match reason {
        Unavailable::AbilityChanged => {
            format!("This ability is being replaced or removed on {at}. Try again in a moment.")
                .into()
        }
        Unavailable::AbilityHostUnavailable => "Installed abilities aren\u{2019}t available in \
                                                this build of Browser and Computer Use."
            .into(),
        Unavailable::AbilityVersionRevoked => "The publisher withdrew this version.".into(),
        Unavailable::PlatformUnlisted => {
            format!("The publisher doesn\u{2019}t list support for {at}\u{2019}s platform.").into()
        }
        Unavailable::ReachUnenforceable => format!(
            "Browser and Computer Use can\u{2019}t enforce this ability\u{2019}s access limits on \
             {at}."
        )
        .into(),
        Unavailable::Other => "This ability can\u{2019}t be used right now.".into(),
    }
}

/// The words for an ability that can't run on this computer for `reason`,
/// as Browser and Computer Use's owners worded them.
pub fn unusable(reason: Unavailable) -> Unusable {
    let remedy = match reason {
        Unavailable::AbilityChanged | Unavailable::Other => None,
        Unavailable::AbilityHostUnavailable => {
            Some("Use a built-in ability, or update Browser and Computer Use.")
        }
        Unavailable::AbilityVersionRevoked => {
            Some("Remove it, or install a fixed version from the Catalog page.")
        }
        Unavailable::PlatformUnlisted => Some("Use this ability on a computer that it supports."),
        Unavailable::ReachUnenforceable => Some(
            "Use this ability on a computer where Browser and Computer Use can enforce its access \
             limits.",
        ),
    };
    Unusable {
        why: why(reason, "this computer"),
        remedy,
    }
}

/// The same for an ability on the paired computer named `name`: why, naming
/// that computer, and no remedy, since each points at this computer's own
/// Catalog, settings or apps, which change nothing there.
pub fn unusable_on(reason: Unavailable, name: Option<&str>) -> Unusable {
    Unusable {
        why: why(reason, plugins::computer(name)),
        remedy: None,
    }
}

/// What the page holds of one ability's choices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChoicesRead {
    /// There is no answer to show without asking for access.
    SetupNotAsked,
    /// A read is on its way.
    Reading,
    Read(Choices),
    /// The read was refused, or failed.
    Refused(Refusal),
    /// The read answered for a version of the ability other than the one
    /// the list gives, and reading the list again didn't settle it. Its
    /// choices aren't shown; the person must ask for them again.
    Outdated,
}

impl ChoicesRead {
    fn read(&self) -> Option<&Choices> {
        match self {
            Self::Read(choices) => Some(choices),
            _ => None,
        }
    }
}

/// One ability's call as Save sends it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub ability: String,
    pub kind: ChangeKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    /// Turn it on, or change what it reaches: the picks, and the digest of
    /// the choices they were made on, unchanged.
    Grant {
        picks: Selections,
        reach_digest: String,
        /// Whether the Alfonso may also make changes; `None` for an ability
        /// whose list says nothing of them.
        changes: Option<bool>,
    },
    Revoke,
}

impl Change {
    /// The call that makes the change for `agent`.
    pub fn request(&self, agent: &str) -> Request {
        match &self.kind {
            ChangeKind::Grant { .. } => {
                let item = self.item().expect("a grant is an item");
                wire::grant(agent, item)
            }
            ChangeKind::Revoke => wire::revoke(agent, &self.ability),
        }
    }

    /// What a grant names of the ability; none for a revoke.
    fn item(&self) -> Option<GrantItem<'_>> {
        match &self.kind {
            ChangeKind::Grant {
                picks,
                reach_digest,
                changes,
            } => Some(GrantItem {
                ability: &self.ability,
                picks,
                reach_digest,
                changes: *changes,
            }),
            ChangeKind::Revoke => None,
        }
    }

    /// Whether it turns the ability on or changes what it may do, and not
    /// off.
    pub fn on(&self) -> bool {
        matches!(self.kind, ChangeKind::Grant { .. })
    }
}

/// One call of Save's ability changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AbilityCall {
    /// One ability's grant or revoke, alone.
    One(Change),
    /// The grants of several abilities in one call
    /// ([`wire::grant_items`]), in the list's order, under one check.
    Grants(Vec<Change>),
}

impl AbilityCall {
    /// The call that makes the changes for `agent`.
    pub fn request(&self, agent: &str) -> Request {
        match self {
            Self::One(change) => change.request(agent),
            Self::Grants(changes) => {
                let items: Vec<GrantItem<'_>> = changes.iter().filter_map(Change::item).collect();
                wire::grant_items(agent, &items)
            }
        }
    }

    /// The changes the call makes, in the order it names them.
    pub fn changes(&self) -> &[Change] {
        match self {
            Self::One(change) => std::slice::from_ref(change),
            Self::Grants(changes) => changes,
        }
    }
}

/// Why Save may send none of its ability changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// More grants than Browser and Computer Use takes in one call, which
    /// is this many.
    TooMany(usize),
    /// A grant, under a list whose `grant_items` this app can't read.
    Unreadable,
}

/// The calls Save sends for `changes`, which are in the list's order, as
/// `grant_items` says Browser and Computer Use takes them. Without it, each
/// change goes alone, in that order, as an older Browser and Computer Use
/// takes them. With it, every grant goes in one call, never split, so the
/// person passes the check once, and each revoke alone after it; none goes
/// when there are more grants than it takes in one call. Under a
/// `grant_items` this app can't read, only revokes may go.
pub fn plan(changes: &[Change], grant_items: GrantItems) -> Result<Vec<AbilityCall>, Blocked> {
    let (grants, revokes): (Vec<&Change>, Vec<&Change>) =
        changes.iter().partition(|change| change.on());
    match grant_items {
        GrantItems::Absent => {
            return Ok(changes.iter().cloned().map(AbilityCall::One).collect());
        }
        GrantItems::Unreadable if !grants.is_empty() => return Err(Blocked::Unreadable),
        GrantItems::Max(max) if grants.len() > max => return Err(Blocked::TooMany(max)),
        GrantItems::Unreadable | GrantItems::Max(_) => {}
    }
    let grants =
        (!grants.is_empty()).then(|| AbilityCall::Grants(grants.into_iter().cloned().collect()));
    Ok(grants
        .into_iter()
        .chain(revokes.into_iter().cloned().map(AbilityCall::One))
        .collect())
}

/// Why Save sends nothing, in the foot's words, for abilities at `place`.
fn blocked_words(blocked: Blocked, place: Place<'_>) -> String {
    match blocked {
        Blocked::TooMany(1) => "Turn on or update at most 1 ability in one save.".to_owned(),
        Blocked::TooMany(max) => format!("Turn on or update at most {max} abilities in one save."),
        Blocked::Unreadable => {
            let at = match place {
                Place::Paired { name, .. } => plugins::computer(name),
                Place::Here | Place::Elsewhere => "this computer",
            };
            format!("Can\u{2019}t save. {MODULE} on {at} gave a limit this app can\u{2019}t read.")
        }
    }
}

/// What the page's ability changes add to its foot and its Save.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AbilitySave {
    /// How many abilities Save would change.
    pub changes: usize,
    /// A call for one is on its way.
    pub sending: bool,
    /// Why Save waits for an ability: its choices are being read, or a list
    /// needs a pick. Save takes no press meanwhile.
    pub waiting: Option<String>,
    /// One of the changes gives something ([`gives`]), so Save asks for this
    /// computer's check.
    pub checks: bool,
    /// Why Save may send none of the changes, in the foot's words. Save
    /// takes no press meanwhile.
    pub blocked: Option<String>,
}

/// What one ability's call came to, for the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finished {
    /// It did what it was sent for.
    pub done: bool,
    /// Its choices must be read again: they changed, or a grant changed
    /// what it reaches.
    pub read_choices: bool,
}

/// The person's ability changes over Browser and Computer Use's last list,
/// and what Save's calls for them came to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Abilities {
    /// On or off as the person set it, by ability. One the ability already
    /// has is no change.
    wanted: BTreeMap<String, bool>,
    /// What the person picked, by ability, once they picked; until then the
    /// picks are those it has.
    picks: BTreeMap<String, Selections>,
    /// Whether the person wants an ability to make changes, by ability, where
    /// that isn't what is saved.
    wanted_changes: BTreeMap<String, bool>,
    /// Whether an ability is on as its last accepted call left it.
    confirmed: Confirmed<bool>,
    /// What an ability reaches as its last accepted grant left it. Its
    /// choices are read apart from the list, so this ends by itself.
    confirmed_picks: Confirmed<Selections>,
    /// Whether an ability may make changes as its last accepted grant left
    /// it.
    confirmed_changes: Confirmed<bool>,
    /// The abilities that are on whose lists the person opened.
    opened: BTreeSet<String>,
    /// The abilities whose call is on its way.
    sending: BTreeSet<String>,
    /// Why an ability's last call didn't do what it was sent for, and
    /// whether it was to turn it on, until the person changes it again.
    refused: BTreeMap<String, (bool, batch::RowRefusal)>,
    /// The version of each ability, as the list gave it, when the person
    /// last changed something for it. Once the list gives another, the
    /// ability was replaced: what was staged for it was made on choices
    /// that may no longer hold, so it counts for nothing.
    versions: BTreeMap<String, String>,
}

impl Abilities {
    /// No change made: what a page holds over a list it has changed nothing
    /// on.
    pub const fn new() -> Self {
        Self {
            wanted: BTreeMap::new(),
            picks: BTreeMap::new(),
            wanted_changes: BTreeMap::new(),
            confirmed: Confirmed::new(),
            confirmed_picks: Confirmed::new(),
            confirmed_changes: Confirmed::new(),
            opened: BTreeSet::new(),
            sending: BTreeSet::new(),
            refused: BTreeMap::new(),
            versions: BTreeMap::new(),
        }
    }

    /// Whether `ability` is on before anything the person changed since: as
    /// Browser and Computer Use confirmed its last change, until a list read
    /// after that lands, and otherwise as listed. A replacement is always as
    /// listed. `None` where the list gives a state this app doesn't know.
    fn saved_on(&self, ability: &Ability) -> Option<bool> {
        let listed = listed_on(ability)?;
        Some(
            self.confirmed
                .get(&ability.ability)
                .copied()
                .filter(|_| !self.replaced(ability))
                .unwrap_or(listed),
        )
    }

    /// What `ability`, which is on, reaches before anything the person
    /// picked since: the picks of its last accepted grant, until choices
    /// read after that land, and otherwise what `choices` say.
    fn saved_picks<'a>(
        &'a self,
        ability: &Ability,
        choices: &'a Choices,
    ) -> Option<&'a Selections> {
        self.confirmed_picks
            .get(&ability.ability)
            .filter(|_| !self.replaced(ability))
            .or(choices.picks.as_ref())
    }

    /// Whether `ability` is on in the draft; `None` for a state this app
    /// doesn't know. A replacement always shows its own saved state. If
    /// the same version stops working, only a pending turn-off counts.
    pub fn on(&self, ability: &Ability) -> Option<bool> {
        let saved = self.saved_on(ability)?;
        if self.replaced(ability) {
            return Some(saved);
        }
        let wanted = self.wanted.get(&ability.ability).copied();
        Some(match wanted {
            Some(false) if saved => false,
            _ if ability.unavailable.is_some() => saved,
            wanted => wanted.unwrap_or(saved),
        })
    }

    /// Ticks or unticks `id` of the list `read`. False when it can't change:
    /// it isn't listed, its state is one this app doesn't know, a call for
    /// it is on its way, it can't run on this computer and has no saved
    /// grant to turn off, or it was replaced since the person last changed
    /// it and what was staged then isn't forgotten yet. Unticking forgets
    /// its picks.
    pub fn toggle(&mut self, read: &[Ability], id: &str) -> bool {
        let Some(ability) = read.iter().find(|ability| ability.ability == id) else {
            return false;
        };
        let (Some(saved), Some(on)) = (self.saved_on(ability), self.on(ability)) else {
            return false;
        };
        if self.sending.contains(id)
            || (ability.unavailable.is_some() && !saved)
            || self.replaced(ability)
        {
            return false;
        }
        self.staging(ability);
        if !on == saved {
            self.wanted.remove(id);
        } else {
            self.wanted.insert(id.to_owned(), !on);
        }
        self.picks.remove(id);
        self.wanted_changes.remove(id);
        self.opened.remove(id);
        self.refused.remove(id);
        true
    }

    /// What is picked for `ability` over its `choices`: the person's picks
    /// once they picked; until then what it reaches; and with neither, on a
    /// grant made fresh, what the choices pick at first.
    /// An empty section can mean a previous grant no longer reaches anything.
    /// Defaults fill only omitted sections, and never an already-on ability.
    pub fn picked<'a>(&'a self, ability: &Ability, choices: &'a Choices) -> Cow<'a, Selections> {
        if let Some(picked) = self.picks.get(&ability.ability) {
            return Cow::Borrowed(picked);
        }
        if self.saved_on(ability) == Some(false) {
            let mut initial = defaults(&choices.sections);
            if let Some(picks) = &choices.picks {
                initial.extend(picks.clone());
            }
            return Cow::Owned(initial);
        }
        self.saved_picks(ability, choices)
            .map_or_else(|| Cow::Owned(Selections::new()), Cow::Borrowed)
    }

    /// Picks or unpicks option `option` of the list `key` of `id`, within
    /// the list's counts. Says whether anything changed: nothing does while
    /// a call for it is on its way, or while the list `read` doesn't have
    /// it as the person last changed it ([`Self::editable`]).
    pub fn pick(
        &mut self,
        read: &[Ability],
        id: &str,
        choices: &Choices,
        key: &str,
        option: &str,
    ) -> bool {
        let Some(list) = choices.sections.iter().find(|list| list.key == key) else {
            return false;
        };
        let Some(ability) = self.editable(read, id) else {
            return false;
        };
        let mut picked = self.picked(ability, choices).into_owned();
        let ids = picked.entry(key.to_owned()).or_default();
        if !card_picks::toggle(list, ids, option) {
            return false;
        }
        self.staging(ability);
        picked.retain(|_, ids| !ids.is_empty());
        self.picks.insert(id.to_owned(), picked);
        self.refused.remove(id);
        true
    }

    /// Show lists when the person ticks the ability on or opens its saved
    /// grant, but not after it stops working or another version replaces it.
    fn shows_lists(&self, ability: &Ability) -> bool {
        if ability.unavailable.is_some() || self.replaced(ability) {
            return false;
        }
        match (self.saved_on(ability), self.on(ability)) {
            (Some(false), Some(true)) => true,
            (Some(true), Some(true)) => self.opened.contains(&ability.ability),
            _ => false,
        }
    }

    /// The change `ability` makes on Save, or why it waits; `None` with
    /// neither.
    fn change(
        &self,
        ability: &Ability,
        choices: Option<&ChoicesRead>,
    ) -> Option<Result<Change, String>> {
        let id = &ability.ability;
        // Nothing staged before it was replaced is sent: not a turn-off,
        // nor picks made on the old version's choices.
        if self.replaced(ability) {
            return None;
        }
        let saved = self.saved_on(ability)?;
        match (saved, self.on(ability)?) {
            (true, false) => {
                return Some(Ok(Change {
                    ability: id.clone(),
                    kind: ChangeKind::Revoke,
                }));
            }
            // While it can't run on this computer, turning a saved grant
            // off is all that is sent: never a grant, from a turn-on or
            // picks staged before, or from choices read before.
            _ if ability.unavailable.is_some() => return None,
            (false, true) => {}
            (true, true)
                if self.changes_edited(ability)
                    || self.opened.contains(id) && self.picks.contains_key(id) => {}
            _ => return None,
        }
        let choices = match choices {
            Some(ChoicesRead::Read(choices)) => choices,
            // A refused read, or one for another version, says why on the
            // row; there is nothing to send.
            Some(ChoicesRead::Refused(_) | ChoicesRead::Outdated | ChoicesRead::SetupNotAsked) => {
                return None;
            }
            Some(ChoicesRead::Reading) | None => return Some(Err(reading(&ability.title))),
        };
        let picks = selections(&choices.sections, &self.picked(ability, choices));
        let now = self
            .saved_picks(ability, choices)
            .map(|now| selections(&choices.sections, now));
        if saved && now.as_ref() == Some(&picks) && !self.changes_edited(ability) {
            return None;
        }
        if let Some(list) = short(&choices.sections, &picks) {
            return Some(Err(pick_first(list)));
        }
        // Browser and Computer Use grants nothing with no pick at all, even
        // where every list may be left empty.
        if picks.values().all(Vec::is_empty) {
            return choices.sections.first().map(|list| Err(pick_first(list)));
        }
        // A refresh may have made an existing pair of picks exclusive.
        if !meets(&choices.sections, &picks) {
            return Some(Err(format!(
                "{}’s choices changed. Choose again.",
                ability.title
            )));
        }
        Some(Ok(Change {
            ability: id.clone(),
            kind: ChangeKind::Grant {
                picks,
                reach_digest: choices.reach_digest.clone(),
                changes: self.may_change(ability),
            },
        }))
    }

    /// The changes Save sends, in the list's order. One Browser and Computer
    /// Use has confirmed is not among them, even while the list and the
    /// choices are still those before it.
    pub fn changes(&self, read: &Read<'_>) -> Vec<Change> {
        self.each(read)
            .filter_map(|(_, change)| change.ok())
            .collect()
    }

    fn each<'a>(
        &'a self,
        read: &'a Read<'_>,
    ) -> impl Iterator<Item = (&'a Ability, Result<Change, String>)> + 'a {
        read.list.into_iter().flatten().filter_map(|ability| {
            let change = self.change(ability, read.choices.get(&ability.ability))?;
            Some((ability, change))
        })
    }

    /// What the changes add to the page's foot and Save, over `read`.
    pub fn pending(&self, read: &Read<'_>) -> AbilitySave {
        let mut save = AbilitySave {
            sending: !self.sending.is_empty(),
            ..AbilitySave::default()
        };
        let mut changes = Vec::new();
        for (ability, change) in self.each(read) {
            match change {
                Ok(change) => {
                    save.changes += 1;
                    let choices = read.choices.get(&ability.ability);
                    save.checks |=
                        self.gives(ability, choices.and_then(ChoicesRead::read), &change);
                    changes.push(change);
                }
                Err(why) => {
                    save.waiting.get_or_insert(why);
                }
            }
        }
        save.blocked = plan(&changes, read.grant_items)
            .err()
            .map(|blocked| blocked_words(blocked, read.place));
        save
    }

    /// The calls Save sends for the changes over `read`, or why it may send
    /// none ([`plan`]).
    pub fn calls(&self, read: &Read<'_>) -> Result<Vec<AbilityCall>, Blocked> {
        plan(&self.changes(read), read.grant_items)
    }

    /// Save sent `changes`: each is on its way, and an earlier refusal of
    /// it no longer stands.
    pub fn start(&mut self, changes: &[Change]) {
        for change in changes {
            self.sending.insert(change.ability.clone());
            self.refused.remove(&change.ability);
        }
    }

    /// Takes what `change`'s call came to; `None` when `change` isn't on its
    /// way. `started` is the number of the last read started by now, of the
    /// list or of any ability's choices, which are numbered together: the
    /// ability stands as confirmed until [`Self::listed`] is told of a later
    /// list, and reaches what was granted until [`Self::chosen`] is told of
    /// its later choices. An ability whose call didn't do what it was sent
    /// for keeps the person's choice, and why stays for its row.
    pub fn finish_after(
        &mut self,
        change: &Change,
        result: Result<State, Refusal>,
        started: u64,
    ) -> Option<Finished> {
        self.settle(change, result.map(|state| (state, None)), Some(started))
    }

    /// The same for a grant whose answer said in `changes` whether the
    /// Alfonso may make changes through it now. Where it was asked to and may
    /// not, or the answer doesn't say, only the access was saved: the ability
    /// is on for reading, its tick is off again, and its row says so.
    pub fn granted_after(
        &mut self,
        change: &Change,
        changes: Option<bool>,
        started: u64,
    ) -> Option<Finished> {
        self.settle(change, Ok((State::Granted, changes)), Some(started))
    }

    /// Read number `read` of the list landed. Each read's number is higher
    /// than that of any started before it. Every ability whose change was
    /// confirmed before that read started is on or off as the list says
    /// from now on, even where the list says something else changed it
    /// since. A read that failed shows nothing and is not told here. Says
    /// whether that let go of anything.
    pub fn listed(&mut self, read: u64) -> bool {
        self.confirmed_changes.all_shown(read) | self.confirmed.all_shown(read)
    }

    /// The same for read number `read` of what `id` may reach: if it started
    /// after the last grant of `id` was confirmed, `id` reaches what its
    /// choices say from now on.
    pub fn chosen(&mut self, id: &str, read: u64) -> bool {
        self.confirmed_picks.shown(id, read)
    }

    fn settle(
        &mut self,
        change: &Change,
        result: Result<(State, Option<bool>), Refusal>,
        started: Option<u64>,
    ) -> Option<Finished> {
        if !self.sending.remove(&change.ability) {
            return None;
        }
        let asked = if change.on() {
            State::Granted
        } else {
            State::None
        };
        let refusal = match result {
            Ok((state, said)) if state == asked => {
                let id = &change.ability;
                self.wanted.remove(id);
                self.picks.remove(id);
                self.wanted_changes.remove(id);
                self.opened.remove(id);
                self.confirmed.hold(id, change.on(), started);
                let mut done = true;
                match &change.kind {
                    ChangeKind::Grant { picks, changes, .. } => {
                        self.confirmed_picks.hold(id, picks.clone(), started);
                        if changes.is_some() {
                            let may = said.unwrap_or(false);
                            self.confirmed_changes.hold(id, may, started);
                            done = may || *changes == Some(false);
                        }
                    }
                    ChangeKind::Revoke => {
                        self.confirmed_picks.forget(id);
                        self.confirmed_changes.forget(id);
                    }
                }
                if !done {
                    self.refused
                        .insert(id.clone(), (true, batch::RowRefusal::OnlyReading));
                }
                return Some(Finished {
                    done,
                    read_choices: change.on(),
                });
            }
            Ok(_) => Refusal::Other,
            Err(refusal) => refusal,
        };
        let read_choices = refusal == Refusal::Changed;
        self.refused.insert(
            change.ability.clone(),
            (change.on(), batch::RowRefusal::Reason(refusal)),
        );
        Some(Finished {
            done: false,
            read_choices,
        })
    }

    /// Takes a revoke's answer that the ability is off, but that something
    /// already under way may still finish; `None` when `change` isn't on its
    /// way. The change is made, so it leaves the draft at once: the list the
    /// page shows already says off, and the page may stay open long enough
    /// for a list that has the ability on again, which is somebody's new
    /// grant and no change of this person's to undo. So this confirms
    /// nothing, and ends what an earlier answer confirmed: the ability
    /// stands as listed.
    pub fn finish_unconfirmed(&mut self, change: &Change) -> Option<Finished> {
        let finished = self.settle(change, Ok((State::None, None)), None)?;
        if finished.done {
            self.confirmed.forget(&change.ability);
            self.versions.remove(&change.ability);
        }
        Some(finished)
    }

    /// Whether a call for any ability is on its way.
    pub fn sending(&self) -> bool {
        !self.sending.is_empty()
    }

    /// Whether any change waits for Save or for its call's answer.
    pub fn holds(&self) -> bool {
        !self.wanted.is_empty()
            || !self.picks.is_empty()
            || !self.wanted_changes.is_empty()
            || self.sending()
    }

    /// Forgets every change not saved yet, and why the last ones were
    /// refused. What a call confirmed stays, and so does one on its way.
    pub fn discard(&mut self) -> bool {
        let sending = &self.sending;
        let before =
            self.wanted.len() + self.picks.len() + self.wanted_changes.len() + self.refused.len();
        self.wanted.retain(|id, _| sending.contains(id));
        self.picks.retain(|id, _| sending.contains(id));
        self.wanted_changes.retain(|id, _| sending.contains(id));
        self.refused.clear();
        before != self.wanted.len() + self.picks.len() + self.wanted_changes.len()
    }

    /// Whether [`Self::forget_stale`] would forget anything over the list
    /// `read`: something that could become a grant, staged for an ability
    /// it says can't run on this computer, or anything held for an ability
    /// it no longer has, or has at another version than when the person
    /// last changed it. The page asks on every poll, so it looks without
    /// building anything.
    pub fn holds_stale(&self, read: &[Ability]) -> bool {
        read.iter()
            .any(|ability| ability.unavailable.is_some() && self.staged(&ability.ability))
            || self.held().any(|id| self.outdated(read, id))
    }

    /// Forgets what was staged for each ability the list `read` says can't
    /// run on this computer: a turn-on, picks, opened lists, and the words
    /// of a refused grant. A pending turn-off of a saved grant stays, with
    /// its refusal. Otherwise a turn-on or picks made earlier would come
    /// back once the ability can run again. An ability the list no longer
    /// has, or has at another version than when the person last changed
    /// it, loses everything staged for it, a pending turn-off too, and what
    /// its last call confirmed: it is a new row that starts from what the
    /// list says of it. Everything for the other abilities stays, and a
    /// call already on its way still lands. Says whether anything was
    /// forgotten.
    pub fn forget_stale(&mut self, read: &[Ability]) -> bool {
        // An ability held under more than one kind is named once for each;
        // forgetting it again does nothing.
        let outdated: Vec<String> = self
            .held()
            .filter(|id| self.outdated(read, id))
            .cloned()
            .collect();
        for id in &outdated {
            self.wanted.remove(id);
            self.picks.remove(id);
            self.wanted_changes.remove(id);
            self.opened.remove(id);
            self.refused.remove(id);
            self.confirmed.forget(id);
            self.confirmed_picks.forget(id);
            self.confirmed_changes.forget(id);
            self.versions.remove(id);
        }
        let mut forgot = !outdated.is_empty();
        for ability in read.iter().filter(|ability| ability.unavailable.is_some()) {
            let id = &ability.ability;
            if !self.staged(id) {
                continue;
            }
            if self.wanted.get(id) == Some(&true) {
                self.wanted.remove(id);
            }
            self.picks.remove(id);
            self.wanted_changes.remove(id);
            self.opened.remove(id);
            if matches!(self.refused.get(id), Some((true, _))) {
                self.refused.remove(id);
            }
            forgot = true;
        }
        forgot
    }

    /// Whether anything that could become a grant is staged for `id`: a
    /// turn-on, picks, a tick for changes, opened lists, or a refused grant waiting to be sent
    /// again.
    fn staged(&self, id: &str) -> bool {
        self.wanted.get(id) == Some(&true)
            || self.picks.contains_key(id)
            || self.wanted_changes.contains_key(id)
            || self.opened.contains(id)
            || matches!(self.refused.get(id), Some((true, _)))
    }

    /// Every ability the draft holds something for (a turn-on or turn-off,
    /// picks, opened lists, a refusal, or the version it was changed at),
    /// once for each kind. Which calls are on their way isn't looked at:
    /// their answers still land.
    fn held(&self) -> impl Iterator<Item = &String> {
        self.wanted
            .keys()
            .chain(self.picks.keys())
            .chain(self.wanted_changes.keys())
            .chain(&self.opened)
            .chain(self.refused.keys())
            .chain(self.versions.keys())
    }

    /// Whether what the draft holds for `id` was made on a row the list
    /// `read` no longer has as it was: it isn't listed, or was replaced.
    fn outdated(&self, read: &[Ability], id: &str) -> bool {
        read.iter()
            .find(|ability| ability.ability == id)
            .is_none_or(|ability| self.replaced(ability))
    }

    /// Whether the list gives `ability` at another version than when the
    /// person last changed something for it.
    fn replaced(&self, ability: &Ability) -> bool {
        self.versions
            .get(&ability.ability)
            .is_some_and(|version| *version != ability.version)
    }

    /// `id` as the list `read` has it, if the person may change what it
    /// reaches: it is listed and can run on this computer, no call for it
    /// is on its way, and it wasn't replaced since they last changed it.
    fn editable<'a>(&self, read: &'a [Ability], id: &str) -> Option<&'a Ability> {
        read.iter()
            .find(|ability| ability.ability == id)
            .filter(|ability| {
                ability.unavailable.is_none()
                    && !self.sending.contains(id)
                    && !self.replaced(ability)
            })
    }

    /// Notes the version `ability` is at as the person changes something
    /// for it.
    fn staging(&mut self, ability: &Ability) {
        if self.versions.get(&ability.ability) != Some(&ability.version) {
            self.versions
                .insert(ability.ability.clone(), ability.version.clone());
        }
    }
}

/// Save's words: naming this computer's check while one of the changes gives
/// something.
pub fn save_label(save: &AbilitySave) -> Cow<'static, str> {
    if save.checks {
        computer_check::verify_to(super::SAVE).into()
    } else {
        super::SAVE.into()
    }
}

/// The page's foot with its ability changes beside its other changes and
/// plugin switches.
pub struct Foot {
    /// The note, and whether it is a warning.
    pub note: Option<(Cow<'static, str>, bool)>,
    /// Whether Save takes a press.
    pub can_save: bool,
    /// Save's words.
    pub label: Cow<'static, str>,
}

/// The foot for `abilities` beside the page's other changes and `plugins`:
/// each ability change counts as a change; while one waits for its choices
/// or a pick, Save takes no press and the note says why, unless a warning
/// stands. While the ability changes may not be sent at all, Save takes no
/// press and the note warns why, over any other.
pub fn foot(
    mode: Mode,
    draft: &Draft,
    save: &Save,
    plugins: PluginSave,
    abilities: &AbilitySave,
) -> Foot {
    let both = PluginSave {
        changes: plugins.changes + abilities.changes,
        sending: plugins.sending || abilities.sending,
    };
    let mut note = super::foot_note(mode, draft, save, both);
    let quiet = !both.sending && !save.sending();
    let waiting = abilities.waiting.as_ref().filter(|_| quiet);
    let blocked = abilities.blocked.as_ref().filter(|_| quiet);
    if let Some(why) = blocked {
        note = Some((why.clone().into(), true));
    } else if let Some(why) = waiting
        && !note.as_ref().is_some_and(|(_, warning)| *warning)
    {
        note = Some((why.clone().into(), false));
    }
    Foot {
        note,
        can_save: super::can_save(mode, draft, save, both)
            && waiting.is_none()
            && blocked.is_none(),
        label: save_label(abilities),
    }
}

/// What the person asked of an ability whose call was refused, which its
/// row's words say stays as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// To turn it on: it stays off.
    TurnOn,
    /// To change what an ability that is on reaches: it keeps what it had.
    Edit,
    /// To turn it off: it stays on.
    TurnOff,
}

/// A refusal of `title`'s call or of its choices, in words for its row.
/// `asked` says what the person asked of it. `noun` is what its lists
/// list, when they say. `computer` is this computer's name, once known. A
/// reader that refused is named by the kind of data it reads, or by
/// `title` when the refusal names no reader this app knows; its words say
/// nothing of whether the ability is on: the row says that before them,
/// where the list confirms it.
pub fn refusal_words(
    refusal: &Refusal,
    title: &str,
    computer: Option<&str>,
    asked: Asked,
    noun: Option<&str>,
) -> String {
    let here = here(computer);
    let at = Computers {
        check: here,
        ability: here,
        admits: "this computer",
        local: true,
    };
    worded(refusal, title, at, asked, noun)
}

/// The same for an ability on the paired computer named `name`. The check
/// still runs on this computer, called `computer` once known, the device
/// the person pressed on; everything said of the ability, where it is
/// installed and what lets this app change it names the paired computer.
/// An ability that needs access there first says only that: setting it up
/// is for someone at that computer. A reader that refused there is to be
/// updated there.
pub fn refusal_words_on(
    refusal: &Refusal,
    title: &str,
    (computer, name): (Option<&str>, Option<&str>),
    asked: Asked,
    noun: Option<&str>,
) -> String {
    let there = plugins::computer(name);
    if *refusal == Refusal::SetupNeeded {
        return format!("{title} needs access on {there} first.");
    }
    let at = Computers {
        check: here(computer),
        ability: there,
        admits: there,
        local: false,
    };
    worded(refusal, title, at, asked, noun)
}

/// The computers a row's words name.
#[derive(Clone, Copy)]
struct Computers<'a> {
    /// Where the person's check runs.
    check: &'a str,
    /// Where the ability is installed, read and changed.
    ability: &'a str,
    /// What may refuse to let this app change abilities.
    admits: &'a str,
    /// Whether the ability is installed on this computer, the one the
    /// person uses. Which computer it is never follows from the names,
    /// since a paired computer may be called the same as this one.
    local: bool,
}

fn worded(
    refusal: &Refusal,
    title: &str,
    at: Computers<'_>,
    asked: Asked,
    noun: Option<&str>,
) -> String {
    let stays = match asked {
        Asked::TurnOn => "off",
        Asked::Edit | Asked::TurnOff => "on",
    };
    // What stays as it was, which a reason may follow. A refused change of
    // what an ability that is on reaches leaves it on, reaching what it
    // did, so it never says the ability stays off.
    let kept = match asked {
        Asked::Edit => format!("{title} keeps its previous settings"),
        Asked::TurnOn | Asked::TurnOff => format!("{title} stays {stays}"),
    };
    refusal_detail(refusal, title, at, asked, noun, &kept, stays)
}

fn refusal_detail(
    refusal: &Refusal,
    title: &str,
    at: Computers<'_>,
    asked: Asked,
    noun: Option<&str>,
    kept: &str,
    stays: &str,
) -> String {
    let Computers {
        check,
        ability: here,
        admits,
        local,
    } = at;
    // A reader is named by the kind of data it reads when the refusal says
    // which, and otherwise by the ability's own title.
    let reader = |which: &Option<Reader>| which.map_or(title, |reader| reader.name());
    let update = if local {
        format!("Update {MODULE} on this computer.")
    } else {
        format!("Update {MODULE} there.")
    };
    match refusal {
        Refusal::Declined => format!("{kept}. {}.", computer_check::DID_NOT_COMPLETE),
        Refusal::CheckUnavailable => {
            format!("{kept}: {check} couldn\u{2019}t finish the check. Try again.")
        }
        Refusal::Changed => format!(
            "{title}\u{2019}s choices changed on {here}. The page shows the new list; choose again."
        ),
        Refusal::SetupNeeded => {
            format!("{title} needs access on {here} first. Allow it there, then try again.")
        }
        Refusal::SourceMissing { reader, remedy } => {
            let mut words = match reader {
                Some(reader) => {
                    let on = if local { "this computer" } else { here };
                    format!("{kept}: {} on {on} yet.", nothing_to_read(*reader))
                }
                None => format!("{kept}: what it reads isn\u{2019}t on {here}."),
            };
            if let Some(remedy) = remedy {
                words.push(' ');
                words.push_str(remedy);
            }
            words
        }
        Refusal::ReaderUnverified(which) => format!(
            "Alfonso couldn\u{2019}t verify the {} reader on {here}. {update}",
            reader(which)
        ),
        Refusal::ReaderMismatch(which) => format!(
            "The {} reader and {MODULE} are different versions on {here}. {update}",
            reader(which)
        ),
        Refusal::SetupDeclined => format!("{title} access was declined on {here}."),
        Refusal::NothingToPick => match noun {
            Some(noun) => format!("{kept}: {here} has no {noun} to choose from."),
            None => format!("{kept}: {here} has nothing to choose from."),
        },
        Refusal::NotInstalled if asked == Asked::Edit => {
            format!("{kept}: it isn\u{2019}t installed on {here} any more.")
        }
        Refusal::NotInstalled => {
            format!("{title} isn\u{2019}t installed on {here} any more, so it stays {stays}.")
        }
        Refusal::NotSaved => {
            format!("{kept}: {MODULE} couldn\u{2019}t save the change. Try again.")
        }
        // Choosing again can't help, so it doesn't say to.
        Refusal::ChangesRequired => format!(
            "{kept}. This version of Alfonso can\u{2019}t change an ability that is allowed to \
             make changes. Update Alfonso."
        ),
        Refusal::NotAdmitted => {
            format!("{kept}: {admits} didn\u{2019}t let this app change abilities.")
        }
        Refusal::NotOffered => {
            format!("{kept}: what you chose isn\u{2019}t on offer any more. Choose again.")
        }
        Refusal::AddressInvalid => {
            "Enter one email address, such as billing@example.com.".to_owned()
        }
        // Who has it, where this app can name them, is said by the row.
        Refusal::AddressTaken(_) => entry::taken_by(&format!("Another Fonso on {here}")),
        Refusal::Invalid => format!("{kept}: {MODULE} didn\u{2019}t take the request."),
        // The same words as before a save that names more than the list allows.
        Refusal::TooMany(1) => format!("{kept}. Turn on or update one ability in one save."),
        Refusal::TooMany(max) => {
            format!("{kept}. Turn on or update at most {max} abilities in one save.")
        }
        Refusal::Cancelled => format!("{kept}: the request was cancelled. Try again."),
        Refusal::Unsupported => {
            format!("{kept}: {MODULE} on {here} can\u{2019}t change abilities yet.")
        }
        Refusal::Busy => crate::wire::BUSY_WRITE.to_owned(),
        Refusal::Other => format!("{kept}: {MODULE} refused."),
        Refusal::Unreached(words) => format!("{words} {kept}."),
        // No answer says what was saved, so nothing is said of it: the list
        // read again shows it.
        Refusal::Unknown(words) if asked == Asked::Edit => {
            format!("{words} Couldn\u{2019}t confirm the changes to {title}.")
        }
        Refusal::Unknown(words) => format!("{words} Its check shows what {here} has now."),
    }
}

/// What isn't there for `reader`, before the computer it isn't on.
fn nothing_to_read(reader: Reader) -> &'static str {
    match reader {
        Reader::Calendar => "there\u{2019}s no calendar",
        Reader::Contacts => "there are no contacts",
        Reader::Reminders => "there are no reminders",
        Reader::Mail => "no mail account is set up",
        Reader::Messages => "there are no messages",
    }
}

/// "Calendar stays off.": what goes before a reader's refusal on
/// `ability`'s row, when the refusal names the reader that is that
/// ability's own and `confirmed`, the ability's state as the list confirms
/// it, is known. Nothing otherwise: which way the person changed it, their
/// tick, a list that may be out of date, or a reader of another kind of
/// data says nothing of whether the ability stays on.
fn reader_stays(refusal: &Refusal, ability: &Ability, confirmed: Option<bool>) -> Option<String> {
    let (Refusal::ReaderUnverified(Some(reader)) | Refusal::ReaderMismatch(Some(reader))) = refusal
    else {
        return None;
    };
    let on = confirmed.filter(|_| reader.ability() == ability.ability)?;
    let stays = if on { "on" } else { "off" };
    Some(format!("{} stays {stays}.", reader.name()))
}

/// The operation one press on Save authorizes, for `agent`: as for the
/// page's plugin switches alone when no ability changes, and otherwise one
/// operation naming every call's body, the batch of configuration changes
/// (`agent.configure`) first, then the plugin switches Save sends, then the
/// abilities' `calls` ([`plan`]). Under a list that says anything of grants
/// of several abilities (`grant_items`), the operation names what it said
/// too: a press made under another limit does nothing, even where the
/// calls would be the same.
/// `None` when there is nothing to send.
pub fn save_operation(
    agent: &str,
    configure: Option<&Request>,
    switches: &[Switch],
    calls: &[AbilityCall],
    grant_items: GrantItems,
) -> Option<Operation> {
    if calls.is_empty() {
        return plugins::save_operation(agent, configure, switches);
    }
    let bodies: Vec<Value> = configure
        .cloned()
        .into_iter()
        .chain(
            switches
                .iter()
                .filter(|switch| switch.sendable())
                .map(|switch| switch.request(agent)),
        )
        .chain(calls.iter().map(|call| call.request(agent)))
        .map(|request| serde_json::from_slice(&request.body()).expect("a request is JSON"))
        .collect();
    let target = match grant_items {
        GrantItems::Absent => agent.to_owned(),
        said => format!("{:?}", (agent, said)),
    };
    Some(Operation {
        kind: plugins::SAVE_KIND,
        target,
        choice: Value::Array(bodies).to_string(),
    })
}

/// Who the Fonsos are, for a refusal that names one by its id alone.
pub trait Fonsos {
    /// The name this app knows for the Fonso `agent`, if any.
    fn name_of(&self, agent: &str) -> Option<&str>;
}

/// No Fonso is known by name.
impl Fonsos for () {
    fn name_of(&self, _: &str) -> Option<&str> {
        None
    }
}

/// What the page reads its abilities from.
pub struct Read<'a> {
    /// Browser and Computer Use's last list for the Alfonso; `None` before
    /// one has answered.
    pub list: Option<&'a [Ability]>,
    /// What that list said of grants of several abilities.
    pub grant_items: GrantItems,
    /// Whether this Mac can limit the local Mail and Messages reader to selected folders.
    pub separate_folders: bool,
    /// Why the last read failed, while it did.
    pub failed: Option<&'a str>,
    /// Which computer's abilities these are, and whether a check may
    /// change.
    pub place: Place<'a>,
    /// Each ability's choices, by ability, as last read.
    pub choices: &'a BTreeMap<String, ChoicesRead>,
    /// What revokes answered of abilities that are off but not confirmed
    /// yet, on the computer the list is from.
    pub unconfirmed: &'a Unconfirmed,
    /// This computer's name, once known.
    pub computer: Option<&'a str>,
    /// The Alfonso's name.
    pub name: &'a str,
    pub fonsos: &'a dyn Fonsos,
}

/// One option of a list under a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickOption {
    pub id: String,
    pub label: String,
    /// The line under the label, when the source gives one.
    pub detail: Option<String>,
    pub picked: bool,
    /// It must be the list's only pick ("All chats"). A list that can be
    /// searched shows it above the search, whatever is typed there.
    pub alone: bool,
}

/// One list under a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickList {
    pub key: String,
    pub label: String,
    /// "Choose up to 2".
    pub hint: String,
    /// A list that takes exactly one is picked from as a radio group.
    pub one: bool,
    /// Every option, in the source's order.
    pub options: Vec<PickOption>,
    /// Present for a list long enough to search ([`search::found`]).
    pub search: Option<Searchable>,
    /// Present for a section that is typed: it has no options.
    pub entry: Option<Entry>,
}

/// One row of the section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbilityRow {
    pub ability: String,
    pub title: String,
    /// The publisher and version, apart from the access already visible in
    /// the heading when the Catalog has no description.
    pub publisher_version: String,
    /// The access saved for this ability, such as “Reads your calendars.”
    pub may: String,
    pub check: Check,
    /// Whether a press on the check changes it.
    pub checkable: bool,
    /// Changed in the draft.
    pub changed: bool,
    /// "Reads: Work · 1": what a row that is on reaches as it is saved, once its
    /// choices are read. The page says what is chosen in the draft instead; only
    /// with this does [`Self::source`] say why nothing arrives.
    pub reads: Option<String>,
    /// Why nothing it reads arrives now, under a row that is on, when the
    /// service says. While the row's field shows, it stands under that
    /// instead ([`Field::source`]).
    pub source: Option<String>,
    /// What the person still has to choose before the ability, which is on in
    /// the draft, can be saved or reaches anything: "Choose which
    /// calendars\u{2026}".
    pub asks: Option<String>,
    /// What is chosen for it, once nothing is missing: "3 calendars".
    pub chosen: Option<String>,
    /// The lists under the row, while they show.
    pub lists: Option<Vec<PickList>>,
    /// The tick over the lists that lets the Alfonso make changes, under a
    /// row that is on in the draft whose computer can keep that.
    pub changes: Option<ChangesTick>,
    /// A quiet line while its choices are read.
    pub note: Option<String>,
    /// Why its call, or its choices, were refused, or why no choices are
    /// shown for it.
    pub refused: Option<String>,
    /// That it is off, but something already under way may still finish.
    /// The page offers to read the list again beside it.
    pub unconfirmed: Option<String>,
    /// Why it can't run on its computer, and what the person can do, under
    /// a row the list marks as unavailable.
    pub unusable: Option<Unusable>,
}

impl AbilityRow {
    pub fn line(&self) -> String {
        format!("{} · {}", self.publisher_version, self.may)
    }
}

/// What the section's card holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    /// A line in place of the rows: not read yet, or why the read failed.
    Unread(String),
    /// No ability is installed.
    NoneInstalled,
    /// No ability is installed on the paired computer the Fonso is on, in
    /// words that name it.
    NoneOn(String),
    Rows(Vec<AbilityRow>),
}

/// The section as drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// What the heading over the rows says: on this computer, or on the
    /// paired computer the Fonso is on.
    pub heading: String,
    /// "1 of 3 on", once the list has answered with an ability in it.
    pub count: Option<String>,
    pub body: Body,
}

/// The section for the Alfonso's abilities as `read`, with the person's
/// `draft` on top.
pub fn section(read: &Read<'_>, draft: &Abilities) -> Section {
    section_with_off(read, draft, None)
}

/// A separate mail limit can turn a tool off without changing its saved grant.
pub fn section_with_off(read: &Read<'_>, draft: &Abilities, off: Option<&str>) -> Section {
    let heading = match read.place {
        Place::Paired { name, .. } => on_computer(name),
        Place::Here | Place::Elsewhere => ON_THIS_COMPUTER.to_owned(),
    };
    let unread = |words: &str| Section {
        heading: heading.clone(),
        count: None,
        body: Body::Unread(words.to_owned()),
    };
    if read.place == Place::Elsewhere {
        return unread(NOT_READ_YET);
    }
    let Some(list) = read.list else {
        return unread(read.failed.unwrap_or(NOT_READ_YET));
    };
    if list.is_empty() {
        let body = match read.place {
            Place::Paired { name, .. } => Body::NoneOn(none_on(name)),
            Place::Here | Place::Elsewhere => Body::NoneInstalled,
        };
        return Section {
            heading,
            count: None,
            body,
        };
    }
    let on = list
        .iter()
        .filter(|ability| {
            off != Some(ability.ability.as_str()) && draft.saved_on(ability) == Some(true)
        })
        .count();
    Section {
        count: Some(count(on, list.len())),
        body: Body::Rows(
            list.iter()
                .map(|ability| row(ability, read, draft))
                .collect(),
        ),
        heading,
    }
}

/// The scope of a package's name, "@cortexkit" of "@cortexkit/ability-x".
fn publisher(id: &str) -> Option<&str> {
    id.split_once('/')
        .map(|(scope, _)| scope)
        .filter(|scope| scope.starts_with('@') && scope.len() > 1)
}

fn publisher_version(ability: &Ability) -> String {
    publisher(&ability.ability)
        .map(str::to_owned)
        .into_iter()
        .chain([format!("version {}", ability.version)])
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

/// What the ability is for, in words that are as true of one that is switched
/// off as of one that is on: they don't say that the Alfonso can do it now.
fn may(ability: &Ability, may_change: Option<bool>) -> String {
    let changes = may_change.unwrap_or(ability.acts);
    match (yours(&ability.ability), changes) {
        (Some(yours), false) => format!("Reads your {yours}."),
        (Some(yours), true) => format!("Reads and changes your {yours}."),
        (None, false) => "Reads only.".to_owned(),
        (None, true) => "Reads and makes changes.".to_owned(),
    }
}

/// What of the person's one of CortexKit's own abilities is about, by its
/// package. None for any other: only its publisher knows what it reads.
fn yours(package: &str) -> Option<&'static str> {
    Some(match package.strip_prefix("@cortexkit/ability-")? {
        "calendar" => "calendars",
        "contacts" => "contacts",
        "reminders" => "reminders",
        "messages" => "messages",
        "mail" => "mail",
        "notes" => "notes",
        "photos" => "photos",
        _ => return None,
    })
}

/// What an ability's lists list, when every list names it the same.
fn noun(choices: Option<&Choices>) -> Option<&str> {
    let mut nouns = choices?
        .sections
        .iter()
        .map(|list| list.item_noun.as_deref());
    let first = nouns.next()??;
    nouns.all(|noun| noun == Some(first)).then_some(first)
}

/// The one text `picked` holds for the typed section `key`, or nothing.
fn picked_text<'a>(picked: &'a Selections, key: &str) -> &'a str {
    picked
        .get(key)
        .and_then(|held| held.first())
        .map_or("", String::as_str)
}

/// The lists under a row. `editable` says whether a typed section takes
/// typing now.
fn lists(sections: &[Lists], picked: &Selections, editable: bool) -> Vec<PickList> {
    sections
        .iter()
        .map(|list| PickList {
            key: list.key.clone(),
            label: list.label.clone(),
            hint: hint(list),
            one: list.one(),
            // A typed section's options only show an older app what is
            // saved.
            options: list
                .options
                .iter()
                .filter(|_| list.input.is_none())
                .map(|option| PickOption {
                    id: option.id.clone(),
                    label: option.label.clone(),
                    detail: option.detail.clone(),
                    picked: is_picked(picked, &list.key, &option.id),
                    alone: list.exclusive.contains(&option.id),
                })
                .collect(),
            search: list.searchable.then(|| Searchable {
                empty: list.empty.clone(),
            }),
            entry: entry::entry(list, picked, editable),
        })
        .collect()
}

fn row(ability: &Ability, read: &Read<'_>, draft: &Abilities) -> AbilityRow {
    let id = &ability.ability;
    let held = read.choices.get(id);
    let choices = held.and_then(ChoicesRead::read);
    let saved = draft.saved_on(ability);
    let on = draft.on(ability);
    let usable = ability.unavailable.is_none();
    // On a paired computer that doesn't share the changes, or over a list
    // from an earlier link or offers, nothing changes.
    let (paired, changeable) = match read.place {
        Place::Paired { name, switchable } => (Some(name), switchable),
        Place::Here | Place::Elsewhere => (None, true),
    };
    let source_at = entry::source_computer(read.computer, paired);
    let sending = draft.sending.contains(id);
    // Whether the ability is on, as a list or an accepted call since
    // confirms it: over a list read where the abilities are now, over a
    // link and offers that are still the paired computer's, whose last read
    // didn't fail, with no call for the ability on its way that could
    // change it, and at the version the person last changed it at.
    let confirmed = saved
        .filter(|_| read.failed.is_none() && changeable && !sending && !draft.replaced(ability));
    // `granting` says whether the refused call was a grant: one for an
    // ability that was on changed only what it reaches.
    let asked = |granting: bool| match (granting, saved) {
        (false, _) => Asked::TurnOff,
        (true, Some(true)) => Asked::Edit,
        (true, _) => Asked::TurnOn,
    };
    let words = |refusal: &Refusal, granting: bool| {
        if matches!(read.place, Place::Here)
            && granting
            && let Some(reader) = turned_back::disk_reader(ability)
        {
            match refusal {
                Refusal::SetupNeeded if read.separate_folders => {
                    return format!("In Files & Folders, add “Mail and Messages for Fonsos” and let it access the {} folder.", reader.name());
                }
                Refusal::SetupNeeded => return "Give “Mail and Messages for Fonsos” Full Disk Access.".into(),
                Refusal::SourceMissing { .. } if reader == Reader::Mail => return "Open Apple Mail, add an account if needed and wait for your mail to load.".into(),
                Refusal::SourceMissing { .. } => return "Open Messages and sign in on this Mac.".into(),
                _ => {}
            }
        }
        if let Refusal::AddressTaken(agent) = refusal {
            let name = agent
                .as_deref()
                .and_then(|agent| read.fonsos.name_of(agent));
            return match name {
                Some(name) => entry::taken_by(name),
                None => entry::taken_by(&format!("Another Fonso on {source_at}")),
            };
        }
        let words = match paired {
            Some(name) => refusal_words_on(
                refusal,
                &ability.title,
                (read.computer, name),
                asked(granting),
                noun(choices),
            ),
            None => refusal_words(
                refusal,
                &ability.title,
                read.computer,
                asked(granting),
                noun(choices),
            ),
        };
        match reader_stays(refusal, ability, confirmed) {
            Some(stays) => format!("{stays} {words}"),
            None => words,
        }
    };
    let changed = draft.changed(ability, held);
    let (asks, chosen) = draft.standing(ability, choices);
    // Choices read before it became unavailable may no longer hold, and
    // none is read while it is, so the row says nothing of what it reads.
    let reads = (usable && saved == Some(true) && on == Some(true) && !draft.replaced(ability))
        .then(|| {
            let choices = choices?;
            let picks = draft.saved_picks(ability, choices)?;
            let labels = picked_labels(&choices.sections, picks);
            Some(if labels.is_empty() {
                "Reads nothing now.".to_owned()
            } else {
                format!("Reads: {}", labels.join(", "))
            })
        })
        .flatten();
    // Of the granted access as it is now, so an address typed over it since
    // changes nothing here.
    let mut source = reads
        .is_some()
        .then(|| choices?.source_state)
        .flatten()
        .map(|state| entry::source_words(state, source_at));
    let mut lists = (changeable && draft.shows_lists(ability))
        .then(|| {
            choices.map(|choices| {
                let picked = draft.picked(ability, choices);
                lists(&choices.sections, &picked, !sending)
            })
        })
        .flatten();
    let note = (saved == Some(false)
        && on == Some(true)
        && matches!(held, None | Some(ChoicesRead::Reading)))
    .then(|| reading(&ability.title));
    // Once a turn-on is confirmed, a list from before it that has the
    // ability off no longer says anything of it.
    let unconfirmed = read
        .unconfirmed
        .line(ability)
        .filter(|_| saved != Some(true))
        .map(str::to_owned);
    let changed_since = || {
        let at = paired.map_or("this computer", plugins::computer);
        outdated(&ability.title, at)
    };
    let mut refused = draft
        .refused
        .get(id)
        // What was refused before it was replaced isn't this version's.
        .filter(|_| !draft.replaced(ability))
        .map(|(asked, refusal)| (*asked, refusal))
        // A refused grant is not sent again while it can't run; until the
        // page forgets it, its words don't show either.
        .filter(|(asked, _)| usable || !asked)
        // The list has the ability off since a turn-off was refused or its
        // answer was lost, so neither says anything any more: the line says
        // what is known.
        .filter(|(asked, _)| *asked || unconfirmed.is_none())
        // A list since says the changes are on after all.
        .filter(|(_, refusal)| {
            !matches!(refusal, batch::RowRefusal::OnlyReading)
                || draft.saved_changes(ability) != Some(true)
        })
        // Returning from Settings checks the reader again without turning
        // it on. The new result replaces the reason the switch went off.
        .and_then(|(asked, refusal)| {
            if matches!(read.place, Place::Here) && draft.reader_turned_back(ability) {
                match held {
                    Some(ChoicesRead::Read(_)) => return None,
                    Some(ChoicesRead::Refused(now)) => return Some(words(now, true)),
                    Some(ChoicesRead::Outdated) => return Some(changed_since()),
                    _ => {}
                }
            }
            Some(match refusal {
                batch::RowRefusal::Reason(refusal) => words(refusal, asked),
                batch::RowRefusal::AlsoRefused => "Nothing was saved. Check this one too.".into(),
                batch::RowRefusal::OnlyReading => changes::only_reading(&ability.title),
                batch::RowRefusal::Outdated => changed_since(),
            })
        })
        .or_else(|| match held {
            Some(ChoicesRead::Refused(refusal))
                if matches!(read.place, Place::Here) && draft.reader_setup(ability, held) =>
            {
                Some(words(refusal, true))
            }
            // Nor can a tick for changes be saved without the choices, so
            // the row says why where it would otherwise keep quiet.
            Some(ChoicesRead::Refused(refusal))
                if on == Some(true) && (saved == Some(false) || draft.changes_edited(ability)) =>
            {
                Some(words(refusal, true))
            }
            // A paired computer's ability that needs access set up there
            // can't be used from here: its row says so under a saved grant
            // too, which shows nothing it reads.
            Some(ChoicesRead::Refused(refusal @ Refusal::SetupNeeded))
                if paired.is_some() && on == Some(true) =>
            {
                Some(words(refusal, true))
            }
            // A reader that refused says so under a saved grant too, here
            // and on a paired computer alike, since nothing it reads can be
            // shown.
            Some(ChoicesRead::Refused(
                refusal @ (Refusal::ReaderUnverified(_) | Refusal::ReaderMismatch(_)),
            )) if on == Some(true) => Some(words(refusal, true)),
            // Under a saved grant too, which shows nothing it reads.
            Some(ChoicesRead::Outdated) if on == Some(true) => Some(changed_since()),
            _ => None,
        });
    // What was wrong with the typed address stands under its field, while
    // that shows, and not on the row as well.
    let about_the_address = matches!(
        draft.refused.get(id),
        Some((true, batch::RowRefusal::Reason(refusal))) if entry::about_the_address(refusal)
    );
    let field = lists
        .iter_mut()
        .flatten()
        .find_map(|list| match &mut list.entry {
            Some(Entry::Field(field)) => Some(field),
            _ => None,
        });
    if let Some(field) = field {
        field.source = source.take();
        if about_the_address {
            field.refused = refused.take();
        }
    }
    let checkable = changeable
        && on.is_some()
        && !sending
        && (usable || saved == Some(true))
        && !draft.replaced(ability);
    AbilityRow {
        ability: id.clone(),
        changes: draft.changes_tick(ability, read.name, noun(choices), checkable),
        publisher_version: publisher_version(ability),
        may: may(ability, draft.saved_changes(ability)),
        check: match on {
            Some(true) => Check::On,
            Some(false) => Check::Off,
            None => Check::Greyed,
        },
        // While it can't run, a saved grant may be turned off, or that
        // undone; nothing may be turned on. A row replaced since the
        // person changed it takes no press until the page forgets what
        // was staged.
        checkable,
        changed,
        asks,
        chosen,
        reads,
        source,
        lists,
        note,
        refused,
        unconfirmed,
        unusable: ability.unavailable.map(|reason| match paired {
            Some(name) => unusable_on(reason, name),
            None => unusable(reason),
        }),
        title: ability.title.clone(),
    }
}

#[cfg(test)]
mod tests;
