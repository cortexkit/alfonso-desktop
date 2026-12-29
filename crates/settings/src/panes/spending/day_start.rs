//! The time zone whose midnight starts the day, and the month, of the spending
//! limits: `/spend_limits/time_zone`, one of the settings that all computers
//! can share.
//!
//! While nobody has set it, each computer counts in its own zone. Two
//! computers in different zones then don't add up, so a limit "for all
//! computers" would count each one alone. That is why the first limit saved
//! for all computers brings the zone with it.

use serde_json::Value;
use subc_client_rs::{AppConfirmAction, AppConfirmTargets};
use subc_control::config::FLEET_LAYER;

use super::{draft, settings, shared::InputError};
use crate::panes::settings::{
    editing::known_field,
    shared::{PairReply, ReviewDraft, admit_with_pair},
};
use crate::wire::settings::{Edit, EditAction, FieldKind, Level, Schema, ShowPair};
use crate::wire::spend_limits::{Sent, Status};

/// The heading of the zone's own review and of its results.
pub const TITLE: &str = "Start of the day";

/// The button beside the line over the limits for all computers.
pub const CHANGE: &str = "Change\u{2026}";

/// The button beside a computer whose day starts at another hour.
pub const USE_ONE: &str = "Use one midnight\u{2026}";

/// The button on this computer's page that takes its own zone away.
pub const USE_SHARED: &str = "Use the shared one\u{2026}";

/// In the review of that: what goes, and what follows.
pub const REMOVE_OWN: &str = "Remove the time zone of this computer.";
pub const FOLLOWS: &str =
    "This computer will follow the shared time zone, including future changes.";

/// What this computer's settings hold for the zone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Zones {
    /// The one that all computers share.
    pub shared: Option<String>,
    /// This computer's own, which counts before the shared one here.
    pub local: Option<String>,
}

impl Zones {
    /// None while the settings aren't read, where they say something this app
    /// can't follow, and from a Spending Tracker whose settings don't know a
    /// zone that all computers share: nothing is offered then.
    pub fn read(schema: Option<&Schema>, pair: Option<&ShowPair>) -> Option<Self> {
        let (schema, pair) = (schema?, pair?);
        if !shareable(schema) || pair.above.through.as_deref() != Some(FLEET_LAYER) {
            return None;
        }
        // Removing needs no value, so it checks the reads alone.
        admit_with_pair(schema, &edit(EditAction::Remove), pair)?;
        let zone = |value: Option<&Value>| match value {
            None => Some(None),
            Some(value) => value
                .as_str()
                .filter(|zone| is_name(zone))
                .map(|zone| Some(zone.to_owned())),
        };
        let shared = pair.above.value_at(settings::TIME_ZONE);
        if shared.is_some() && pair.above.source_of(settings::TIME_ZONE) != Some(FLEET_LAYER) {
            return None;
        }
        let local = Level::User
            .document(&pair.shown)
            .and_then(|document| document.pointer(settings::TIME_ZONE));
        Some(Self {
            shared: zone(shared)?,
            local: zone(local)?,
        })
    }

    /// This computer's own zone and the shared one it covers, where there are
    /// both.
    pub fn own(&self) -> Option<(&str, &str)> {
        self.local.as_deref().zip(self.shared.as_deref())
    }
}

/// Whether the Spending Tracker's settings know a zone that all computers can
/// share.
pub(crate) fn shareable(schema: &Schema) -> bool {
    known_field(schema, settings::TIME_ZONE).is_some_and(|field| {
        schema.module_id == settings::MODULE
            && field.pointer == settings::TIME_ZONE
            && field.kind == FieldKind::String
            && field.default.is_none()
            && draft::marked(field)
    })
}

/// Whether taking this computer's own zone out leaves it the shared one, the
/// only change of the zone that is made on one computer.
pub(crate) fn leaves_shared(pair: &ShowPair, schema: &Schema) -> bool {
    Zones::read(Some(schema), Some(pair)).is_some_and(|zones| zones.own().is_some())
}

/// Whether `name` has the form of a zone's name, such as `Europe/Madrid`. The
/// Spending Tracker decides which names exist.
pub(super) fn is_name(name: &str) -> bool {
    name.len() <= 64
        && name.split('/').all(|part| !part.is_empty())
        && name.starts_with(|first: char| first.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'))
}

/// The zone the Spending Tracker on this computer counts in now, by its own
/// word; never the zone of whoever looks at the page.
pub fn counted_in(status: &Status) -> Option<&str> {
    status.time_zone.as_deref().filter(|zone| is_name(zone))
}

/// The change of the zone for all computers.
pub(super) fn edit(action: EditAction) -> Edit {
    Edit {
        module_id: settings::MODULE.into(),
        layer: FLEET_LAYER.into(),
        path: settings::TIME_ZONE.into(),
        project_id: None,
        workspace_id: None,
        action,
    }
}

/// `zone` for all computers, where they share none yet by the reads that a
/// limit's change was made on.
pub(super) fn first(zone: &str, schema: &Schema, pair: &ShowPair) -> Option<Edit> {
    let held = Zones::read(Some(schema), Some(pair))?;
    if held.shared.is_some() || !is_name(zone) {
        return None;
    }
    let edit = edit(EditAction::Set(zone.into()));
    admit_with_pair(schema, &edit, pair)?;
    Some(edit)
}

/// A lost reply leaves the zone uncertain even when the limit is confirmed.
pub const LIMIT_ALONE: &str =
    "The limit is saved. Check the shared time zone in Budgets. It wasn’t confirmed.";

/// The line of a limit's review that names the zone set with it. `apart` are
/// the computers known to have a zone of their own, where the shared one
/// doesn't count.
pub fn set_with_limit(zone: &str, apart: &[String]) -> String {
    let except = match apart {
        [] => String::new(),
        [one] => format!(" except {one}, which has its own time zone"),
        several => format!(" except {} that have their own time zone", several.len()),
    };
    format!("The day starts at midnight in {zone}, on all your computers{except}.")
}

/// When the day starts under the limits for all computers, as the quiet line
/// over them says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// At midnight in this zone, on every computer known here.
    In(String),
    /// At a midnight of each computer's own.
    Each,
}

impl Line {
    /// None while the zone isn't known.
    pub fn of(zones: &Zones, status: Option<&Status>) -> Option<Self> {
        if let Some(shared) = &zones.shared {
            return Some(Self::In(shared.clone()));
        }
        let status = status?;
        let here = counted_in(status)?;
        // Without a shared zone, one zone counts everywhere only where every
        // computer happens to say the same one.
        let same = match &status.fleet.computers {
            Sent::Read(computers) => computers.iter().all(|computer| {
                computer.this == Some(true) || computer.time_zone.as_deref() == Some(here)
            }),
            Sent::Absent => true,
            Sent::Unreadable => false,
        };
        Some(if same {
            Self::In(here.to_owned())
        } else {
            Self::Each
        })
    }

    pub fn words(&self) -> String {
        match self {
            Self::In(zone) => format!("The day starts at midnight in {zone}."),
            Self::Each => {
                "Each computer\u{2019}s day starts at midnight in its own time zone.".into()
            }
        }
    }
}

/// Picking a zone can't speed up delivery of one that's already shared.
pub fn helps(zones: &Zones) -> bool {
    zones.shared.is_none()
}

pub const WAITING: &str = "Waiting for this computer to apply the shared time zone.";

/// The line on this computer's own page, with whether its zone is its own
/// while a shared one exists. `titled` says that the page's title names the
/// hour already, which is then said again only for a zone of its own.
pub fn here(zones: &Zones, status: Option<&Status>, titled: bool) -> Option<(String, bool)> {
    if let Some((own, _)) = zones.own() {
        let words = format!("The day starts at midnight in {own} on this computer.");
        return Some((words, true));
    }
    let zone = counted_in(status?).filter(|_| !titled)?;
    Some((Line::In(zone.to_owned()).words(), false))
}

/// The standard names a person can pick from: one or more for each country,
/// from the time zone database's `zone.tab`, and UTC.
static NAMES: &str = include_str!("zone_names.txt");

/// The zones to pick from, this computer's (`here`) first, and which of them
/// stands picked: the shared one, or this computer's while there is none.
pub fn choices(here: Option<&str>, shared: Option<&str>) -> (Vec<String>, Option<usize>) {
    let mut zones: Vec<String> = here.map(str::to_owned).into_iter().collect();
    // A name of a later database is still a zone.
    let extra = shared.filter(|zone| NAMES.lines().all(|name| name != *zone));
    for name in extra.into_iter().chain(NAMES.lines()) {
        if here != Some(name) {
            zones.push(name.to_owned());
        }
    }
    let picked = shared
        .or(here)
        .and_then(|zone| zones.iter().position(|name| name == zone));
    (zones, picked)
}

/// Other words that find `zone` in a search, the place first: `Buenos Aires
/// Argentina America` for `America/Argentina/Buenos_Aires`.
pub fn found_by(zone: &str) -> String {
    let parts: Vec<_> = zone.rsplit('/').collect();
    parts.join(" ").replace('_', " ")
}

/// The zone alone, changed for all computers, with the settings it was
/// picked over.
#[derive(Clone)]
pub struct ZoneEdit {
    zone: String,
    held: Zones,
    revision: u64,
    edit: Edit,
    schema: Schema,
    reference: ShowPair,
}

impl ZoneEdit {
    /// None inside when all computers share `zone` already.
    pub fn stage(
        zone: &str,
        revision: u64,
        schema: &Schema,
        pair: &ShowPair,
    ) -> Result<Option<Self>, InputError> {
        let held = Zones::read(Some(schema), Some(pair))
            .filter(|_| is_name(zone))
            .ok_or(InputError::Refused)?;
        if held.shared.as_deref() == Some(zone) {
            return Ok(None);
        }
        let edit = edit(EditAction::Set(zone.into()));
        admit_with_pair(schema, &edit, pair).ok_or(InputError::Refused)?;
        Ok(Some(Self {
            zone: zone.to_owned(),
            held,
            revision,
            edit,
            schema: schema.clone(),
            reference: pair.clone(),
        }))
    }

    pub fn zone(&self) -> &str {
        &self.zone
    }

    /// What the settings held when the zone was picked.
    pub fn held(&self) -> &Zones {
        &self.held
    }

    pub fn review_draft(&self) -> ReviewDraft<'_> {
        ReviewDraft {
            revision: self.revision,
            edit: &self.edit,
            also: None,
            schema: &self.schema,
            reference: &self.reference,
        }
    }

    /// `reply` where it still describes the zone.
    pub fn checked_reply<'a>(&self, reply: Option<PairReply<'a>>) -> Option<PairReply<'a>> {
        reply.filter(|reply| admit_with_pair(reply.schema, &self.edit, reply.pair).is_some())
    }

    /// The same zone over the settings as they are now.
    pub fn recompare(&self, schema: &Schema, pair: &ShowPair) -> Result<Option<Self>, InputError> {
        Self::stage(&self.zone, self.revision, schema, pair)
    }

    /// What the system asks the person to confirm. It says what is set and
    /// not where it counts, because a computer can have a zone of its own.
    pub fn approval(&self) -> AppConfirmAction {
        AppConfirmAction::ApproveGrant {
            targets: AppConfirmTargets::EveryComputer,
            summary: format!(
                "Start the day of the shared spending limits at midnight in {}",
                self.zone
            ),
        }
    }
}

/// The instruction to confirm a new shared zone.
pub const VERIFY: &str = "Verify it\u{2019}s you to save the shared time zone.";

/// Where nobody answered whether a new shared zone was saved.
pub fn maybe_set(zone: &str) -> String {
    format!(
        "The shared time zone may already be {zone}. Try again sends the same change. It \
         won\u{2019}t replace a newer one."
    )
}

/// In the review of a new shared zone: that this computer goes on in its own.
pub fn keeps_own(zone: &str) -> String {
    format!("This computer keeps its own time zone, {zone}.")
}
