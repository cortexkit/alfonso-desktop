//! The account's other computers this computer can pair with, from callosum,
//! how each paired computer is connected, and how to unpair it.
//!
//! `callosum.pairing_candidates_read` lists them, never this computer and
//! never a phone, each `available`, `paired` or `unavailable`, once the
//! account's signed device list has synced; until then the list is
//! `waiting` and empty. A computer may also carry `online`, whether the
//! account service reaches it now, and beside `online: false` `last_seen_ms`,
//! when the service last saw it. With the list it names what pairing turns on by itself,
//! in both directions (`automatic_shares`), from the modules' own
//! declarations. `callosum.unpair` removes a paired computer. Callosum
//! answers these only for a local client connected directly to callosum,
//! which this app is, never for a federated caller. The matching
//! `callosum.pairing_candidates_watch` sends full snapshots while the view
//! shows. Reads remain available explicitly and every [`REREAD`] while the
//! watch is down, including after an unpair.
//!
//! `callosum.devices_watch` sends the inventory of paired devices, each with
//! its tunnel's state, and this computer's own pairing id, whole: once at the
//! start, then whenever a device appears or leaves or a device's trust,
//! tunnel, carrier, name or class, or anything about this computer, changes.
//! A change only to when a device was last heard from sends nothing, so a
//! snapshot's `last_seen` is as of that snapshot. Callosum re-reads the
//! inventory once a second for as long as a watch is open, so the app holds
//! the watch only while the Computers view shows: [`want_devices`] keeps it
//! open, and it closes [`UNWANTED_AFTER`] after the view last asked.
//!
//! Each paired device in that inventory carries its sharing switches,
//! `shares`: what this computer lets it use, such as this computer's vault.
//! `callosum.sharing_set` turns one on or off. Turning one on asks the person
//! through the daemon's prompt, and a switch whose module has since added
//! operations comes back `needs_review`, still on, until it is turned on
//! again; turning one off narrows access and asks nothing.

use std::{
    cell::OnceCell,
    ops::{Deref, DerefMut},
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::{CallError, CallOptions, SubcConsumer, SubscribeOptions};
use tokio::sync::mpsc;

use crate::computer_labels::{Known, Names};

use super::computer_ids::Ids;
use super::{Op, SnapshotEvent, SnapshotWatch, call_options, request};

pub mod introductions;
use introductions::{IntroducedBy, MissingLink};

/// How long the devices watch stays open after the Computers view last
/// asked for it.
pub const UNWANTED_AFTER: Duration = Duration::from_secs(30);

/// How often the Computers view reads the list while its watch is down.
pub const REREAD: Duration = Duration::from_secs(10);

/// One of the account's other computers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub fingerprint: String,
    pub name: String,
    /// "macos", "windows" or "linux"; open, so a new word arrives as it is.
    pub platform: String,
    /// "available", "paired" or "unavailable"; open in the same way.
    pub state: String,
    /// Whether the account service reaches this computer now. None when
    /// `online` is missing (or isn't a boolean), which means not known and
    /// must never be read as "not connected": older Callosum builds omit it,
    /// and no row has it while this computer itself is cut off from the
    /// account service.
    pub online: Option<bool>,
    /// When the account service last saw this computer, in milliseconds
    /// since the epoch. None unless `online` is `Some(false)` with a
    /// `last_seen_ms`: beside `online: true` the computer is being seen now,
    /// and with `online` missing the date's meaning is unknown, so keeping
    /// it would risk stating a last-seen time that doesn't apply.
    pub last_seen_ms: Option<i64>,
}

/// Something pairing two computers turns on by itself, in both directions,
/// named as the module that owns it declares it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutomaticShare {
    /// The module that offers it, such as "claustrum".
    pub module: String,
    /// Its name in that module, such as "vault".
    pub share: String,
    /// What it lets the other computer do, in the module's words.
    pub label: String,
    /// More about it, when the module says more.
    pub description: Option<String>,
}

/// The account's other computers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidates {
    /// "synced" once the account's device list has arrived, "waiting" before;
    /// open in the same way.
    pub registry: String,
    pub devices: Vec<Candidate>,
    /// What pairing turns on by itself. None when Callosum sends no list, as
    /// older Callosum builds don't, or a list this app can't read whole: a
    /// list missing a member would understate what pairing does. An empty
    /// list means pairing turns nothing on.
    pub automatic_shares: Option<Vec<AutomaticShare>>,
}

/// A `callosum.pairing_candidates_read` reply, with a line for each computer
/// this app cannot read.
fn candidates(reply: &Value) -> Result<(Candidates, Vec<String>), String> {
    let registry = reply
        .get("registry")
        .and_then(Value::as_str)
        .ok_or("a computer list without its registry state")?;
    let listed = reply
        .get("devices")
        .and_then(Value::as_array)
        .ok_or("a computer list without its computers")?;
    let mut devices = Vec::new();
    let mut unreadable = Vec::new();
    for value in listed {
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        match (
            text("fingerprint"),
            text("name"),
            text("platform"),
            text("state"),
        ) {
            (Some(fingerprint), Some(name), Some(platform), Some(state)) => {
                // A missing or non-boolean `online` defaults to None: not known,
                // never "offline".
                let online = value.get("online").and_then(Value::as_bool);
                // A last-seen time counts only beside `online: false`, so it
                // defaults to None for every other value of `online`.
                let last_seen_ms = if online == Some(false) {
                    value.get("last_seen_ms").and_then(Value::as_i64)
                } else {
                    None
                };
                devices.push(Candidate {
                    fingerprint,
                    name,
                    platform,
                    state,
                    online,
                    last_seen_ms,
                });
            }
            _ => unreadable.push(format!("a computer this app cannot read: {value}")),
        }
    }
    let automatic_shares = reply
        .get("automatic_shares")
        .and_then(|listed| automatic_shares(listed, &mut unreadable));
    Ok((
        Candidates {
            registry: registry.to_string(),
            devices,
            automatic_shares,
        },
        unreadable,
    ))
}

/// The list of what pairing turns on by itself, member by member, with a
/// line in `unreadable` for each member this app can't read. One such member
/// makes the whole list unread (None), so the app never names part of it as
/// all of it.
fn automatic_shares(listed: &Value, unreadable: &mut Vec<String>) -> Option<Vec<AutomaticShare>> {
    let Some(listed) = listed.as_array() else {
        unreadable.push(format!(
            "a list of what pairing turns on this app cannot read: {listed}"
        ));
        return None;
    };
    let mut read = Vec::new();
    let mut whole = true;
    for value in listed {
        let text = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .filter(|words| !words.trim().is_empty())
                .map(str::to_string)
        };
        // A description is optional: absent or null is none, but one that
        // isn't text is a member this app can't read.
        let description = match value.get("description") {
            None | Some(Value::Null) => Some(None),
            Some(Value::String(words)) => {
                Some(Some(words.trim().to_string()).filter(|w| !w.is_empty()))
            }
            Some(_) => None,
        };
        match (text("module"), text("share"), text("label"), description) {
            (Some(module), Some(share), Some(label), Some(description)) => {
                read.push(AutomaticShare {
                    module,
                    share,
                    label,
                    description,
                });
            }
            _ => {
                unreadable.push(format!(
                    "something pairing turns on that this app cannot read: {value}"
                ));
                whole = false;
            }
        }
    }
    whole.then_some(read)
}

/// A device on this computer's roster, from callosum's inventory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    pub fingerprint: String,
    /// The name its owner gave it, or its fingerprint when it has none.
    pub name: Option<String>,
    /// "macos", "ios" and so on; open.
    pub platform: Option<String>,
    /// "phone", "app", "sim", "computer" or "unknown"; open.
    pub class: String,
    /// "verified" while the device is paired, and another word, such as
    /// "tombstoned" or "suspended", once it was unpaired or set aside; open.
    /// None when Callosum doesn't say.
    pub trust: Option<String>,
    /// "established", "dormant", "dialing", "awaiting_dial" or
    /// "closed:<reason>"; open.
    pub tunnel: String,
    /// "direct" or "relay", while a session is up.
    pub carrier: Option<String>,
    /// When callosum last heard from the device since callosum started, as
    /// of the snapshot it came in: it moves on while a tunnel is up without
    /// a new snapshot saying so.
    pub last_seen: Option<i64>,
    /// What this computer lets the device use. None when callosum sends no
    /// list, which is not a list with nothing in it.
    pub shares: Option<Vec<Share>>,
    pub remote_pairing: Option<RemotePairing>,
    pub vault_held: Option<bool>,
    /// Whether this computer holds an accepted proof that the phone runs the
    /// released app, an iPhone's or an Android phone's. Callosum only ever
    /// says that it does. A phone it counts as paired and says nothing of is
    /// read as `Some(false)`, and any other device as none.
    ///
    /// An older Connected Devices version never says it, so there
    /// `Some(false)` doesn't mean "no proof". Where the module catalog
    /// lists `callosum.pairing_qr_cancel`, the method is known too, and
    /// `Some(false)` can be shown to the person.
    pub pairing_release_build: Option<bool>,
    /// Whether this computer could confirm that the phone runs the released
    /// app. Callosum sends it for Android phones only, and builds before
    /// phones could be added here never send it.
    pub proof: Option<Proof>,
    /// Callosum omits this when the device reports no conflicting hub. Older
    /// Callosum builds never send it.
    pub hub_conflict: Option<HubConflict>,
    /// The one computer that introduced this pairing, if the service says so.
    pub introduced_by: Option<IntroducedBy>,
    /// The version the device said it runs (`app_version`), kept by
    /// Callosum from what it last named. Only what the app says about
    /// itself: never decide anything by it. None when Callosum doesn't send
    /// it or sends a malformed member, which never costs the device its row.
    pub app_version: Option<AppVersion>,
    /// The Alfonso on that computer signs with a key that counts here: a
    /// permission given in it for both computers is taken here, without that
    /// Alfonso being paired with this computer. Only ever said of a computer,
    /// and only while it holds.
    pub own_app_counts: bool,
    /// The other way round: what that computer said of the key it was offered
    /// for the Alfonso on this one. None while it isn't known, as with an
    /// older Connected Devices or before the two have connected.
    pub our_app: Option<OurApp>,
    /// Which devices that computer lets this one add there, by their class.
    /// None while it isn't known: a try finds out.
    pub lets_us_add: Option<Vec<String>>,
    /// Why pairing a phone or an app with all computers at once leaves this
    /// one out: "older_version" or "too_many"; open. Callosum omits it for a
    /// computer that takes part and for one that isn't connected, and older
    /// builds never send it.
    pub batch_left_out: Option<String>,
}

/// What another computer said of the approval key it was offered for an
/// Alfonso on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OurApp {
    /// It takes what this key signs, by the key's fingerprint. Two Alfonsos
    /// on one computer have a key each, so compare before you rely on it.
    Kept(String),
    /// It doesn't let this computer add apps.
    Refused,
    /// No key has been offered to it yet.
    NoKey,
}

impl Device {
    /// Whether that computer said that it takes no devices of this kind from
    /// this one, so that a try would be refused.
    pub fn refuses_to_add(&self, class: super::remote_pairing::Class) -> bool {
        self.lets_us_add
            .as_ref()
            .is_some_and(|may| !may.iter().any(|one| one == class.word()))
    }
}

impl OurApp {
    fn read(device: &Value) -> Option<Self> {
        let said = device.get("our_app")?;
        match said.get("state")?.as_str()? {
            "kept" => said
                .get("approval_key_fingerprint")?
                .as_str()
                .map(|key| Self::Kept(key.into())),
            "refused" => Some(Self::Refused),
            "none" => Some(Self::NoKey),
            _ => None,
        }
    }
}

/// The version a paired phone, app or computer says it runs, from the optional
/// `app_version` member of a device row in `callosum.devices_read` and
/// `callosum.devices_watch`. Only what the app says about itself: the app
/// shows it and never compares versions or uses them in a rule or a gate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppVersion {
    pub version: String,
    pub build: String,
    /// When Callosum received this version report, in Unix milliseconds.
    pub seen_ms: i64,
}

/// How this computer took an Android phone's proof of itself.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Proof {
    /// "accepted", "waiting", "refused" or "withdrawn"; open.
    pub state: String,
    /// Why it isn't accepted, a word such as "unlocked"; open.
    #[serde(default, deserialize_with = "text_or_none")]
    pub reason: Option<String>,
}

/// The hub a paired device announced, not a change to this computer's hub.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct HubConflict {
    pub their_hub_fingerprint: String,
    /// The other hub's name, when Callosum knows one: that computer's name
    /// among the paired devices, or its name in the account. Callosum omits
    /// it when neither knows the hub, and builds before
    /// `hub-conflicts-vectors-v1.1` never send it, so absent means "no name".
    /// A name that is not text, or is empty or only spaces, is read as no
    /// name: the conflict is the fact that matters and must not be lost to a
    /// bad label.
    #[serde(default, deserialize_with = "text_or_none")]
    pub their_hub_name: Option<String>,
}

fn text_or_none<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<String>, D::Error> {
    let value = Value::deserialize(from)?;
    Ok(value
        .as_str()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string))
}

/// The hub this computer learned about but is not paired with.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct UnpairedHub {
    pub fingerprint: String,
    /// Its name in the account, or its fingerprint if the name is not known.
    pub name: String,
    /// Why this computer isn't paired with it: "never_paired", "unpaired" or
    /// "removed" from the account; open. Older Callosum builds never send it.
    #[serde(default, deserialize_with = "text_or_none")]
    pub reason: Option<String>,
}

/// Which classes the paired computer may confirm, and which devices it confirmed.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct RemotePairing {
    pub confirm_classes: Vec<String>,
    pub confirmed_devices: Vec<String>,
    #[serde(default)]
    pub one_app: bool,
}

impl RemotePairing {
    /// Old pairings did not grant permission to add computers.
    pub fn allows_computers(&self) -> bool {
        self.confirm_classes.iter().any(|class| class == "computer")
    }
}

/// One sharing switch: something this computer lets a paired device use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    /// The module that offers it, such as "claustrum".
    pub module: String,
    /// Its name in that module, such as "vault".
    pub share: String,
    /// What it does, in words for the person.
    pub label: String,
    pub enabled: bool,
    /// It is on, but its module has added operations since the person turned
    /// it on, so it waits to be turned on again.
    pub needs_review: bool,
}

/// This computer, as callosum knows it, and its paired devices.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    /// This computer's key fingerprint: its pairing id.
    pub fingerprint: Option<String>,
    /// This computer's name in the account's device list; none when it is
    /// not enrolled or the list has not synced.
    pub name: Option<String>,
    /// Whether this computer's Alfonso can join on the original approval.
    pub companion: super::companion::Readiness,
    pub devices: Vec<Device>,
    /// Callosum omits this unless it knows of a hub it is not paired with.
    /// Older Callosum builds never send it.
    pub unpaired_hub: Option<UnpairedHub>,
    /// The fingerprint of the hub this computer uses, which can be its own.
    /// None while it has none that it can use.
    pub hub: Option<String>,
    /// Another computer signs in to the account with this computer's own key,
    /// so the two push each other off the connection. Callosum says so of
    /// itself, and leaves the member out otherwise, as older builds always do.
    pub identity_in_use_elsewhere: bool,
    /// macOS refuses this computer's Callosum the local network, so it
    /// reaches other computers on the same network over the internet.
    /// Callosum says so with `"local_network": "refused"` about itself and
    /// leaves the member out otherwise, as older builds always do. Any other
    /// value is read as not refused.
    pub local_network_refused: bool,
    /// How System Settings names the service, when macOS refused it access.
    pub local_network_name: Option<String>,
    /// None when Callosum omitted the list; an explicit empty list stays empty.
    pub missing_links: Option<Vec<MissingLink>>,
    /// A partial list can name a missing pair, but cannot prove none is missing.
    pub introduction_rows_incomplete: bool,
}

/// A bare `callosum.devices_read` reply or `callosum.devices_watch` notice,
/// with a line for each device this app cannot read.
pub fn inventory(bytes: &[u8]) -> Result<(Inventory, Vec<String>), String> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("a device inventory this app cannot read: {error}"))?;
    let value = value.get("result").unwrap_or(&value);
    let me = value.get("self");
    let text = |value: Option<&Value>, key: &str| {
        value
            .and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let listed = value
        .get("devices")
        .and_then(Value::as_array)
        .ok_or("a device inventory without its devices")?;
    let mut devices = Vec::new();
    let mut unreadable = Vec::new();
    let mut introduction_rows_incomplete = false;
    let local_network_refused = me
        .and_then(|me| me.get("local_network"))
        .and_then(Value::as_str)
        == Some("refused");
    for device in listed {
        match (
            text(Some(device), "fingerprint"),
            text(Some(device), "device_class"),
            text(Some(device), "tunnel"),
        ) {
            (Some(fingerprint), Some(class), Some(tunnel)) => devices.push(Device {
                shares: device
                    .get("shares")
                    .and_then(Value::as_array)
                    .map(|listed| shares(listed, &mut unreadable)),
                fingerprint,
                name: text(Some(device), "name"),
                platform: text(Some(device), "platform"),
                class,
                trust: text(Some(device), "trust"),
                tunnel,
                carrier: text(Some(device), "carrier"),
                last_seen: device.get("last_seen_unix_ms").and_then(Value::as_i64),
                remote_pairing: device
                    .get("remote_pairing")
                    .and_then(|value| RemotePairing::deserialize(value).ok()),
                vault_held: device.get("vault_held").and_then(Value::as_bool),
                pairing_release_build: release_build(device),
                proof: device
                    .get("proof")
                    .and_then(|value| Proof::deserialize(value).ok()),
                hub_conflict: device
                    .get("hub_conflict")
                    .and_then(|value| HubConflict::deserialize(value).ok()),
                introduced_by: device
                    .get("introduced_by")
                    .and_then(|value| IntroducedBy::deserialize(value).ok()),
                app_version: app_version(device),
                own_app_counts: device
                    .pointer("/own_app/approval_key_fingerprint")
                    .is_some_and(Value::is_string),
                our_app: OurApp::read(device),
                lets_us_add: device
                    .get("lets_us_add")
                    .and_then(|value| Vec::deserialize(value).ok()),
                batch_left_out: text(Some(device), "batch_left_out"),
            }),
            _ => {
                introduction_rows_incomplete = true;
                unreadable.push(format!("a device this app cannot read: {device}"));
            }
        }
    }
    let notes = unreadable.len();
    let missing_links = introductions::missing_links(value.get("missing_links"), &mut unreadable);
    introduction_rows_incomplete |= unreadable.len() != notes;
    Ok((
        Inventory {
            fingerprint: text(me, "fingerprint"),
            name: text(me, "account_name"),
            companion: super::companion::Readiness::read(me),
            devices,
            unpaired_hub: value
                .get("unpaired_hub")
                .and_then(|value| UnpairedHub::deserialize(value).ok()),
            hub: text(value.get("hub"), "fingerprint"),
            identity_in_use_elsewhere: me.and_then(|me| me.get("identity_in_use_elsewhere"))
                == Some(&Value::Bool(true)),
            local_network_refused,
            local_network_name: local_network_refused
                .then(|| text(me, "local_network_name"))
                .flatten()
                .and_then(local_network_name),
            missing_links,
            introduction_rows_incomplete,
        },
        unreadable,
    ))
}

fn local_network_name(name: String) -> Option<String> {
    let trimmed = name.trim();
    (!trimmed.is_empty() && !name.chars().any(char::is_control))
        .then(|| trimmed.chars().take(100).collect())
}

/// A device's optional `app_version`. Only a member whose `version` and
/// `build` are each 1 to 32 characters of `A-Z`, `a-z`, `0-9`, `.`, `_`, `+`
/// or `-`, beside an integer `seen_ms`, is read; any other value (including
/// `null` or a non-object) counts as absent.
fn app_version(device: &Value) -> Option<AppVersion> {
    fn token(value: Option<&Value>) -> Option<String> {
        let text = value?.as_str()?;
        ((1..=32).contains(&text.len())
            && text.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'+' | b'-')
            }))
        .then(|| text.to_owned())
    }
    let value = device.get("app_version")?;
    Some(AppVersion {
        version: token(value.get("version"))?,
        build: token(value.get("build"))?,
        seen_ms: value.get("seen_ms")?.as_i64()?,
    })
}

/// What a device's row says of [`Device::pairing_release_build`].
fn release_build(device: &Value) -> Option<bool> {
    let text = |key: &str| device.get(key).and_then(Value::as_str);
    match device.get("pairing_release_build") {
        Some(said) => said.as_bool(),
        // A phone that was unpaired or suspended has no such word either.
        None => (text("device_class") == Some("phone") && text("trust") == Some("verified"))
            .then_some(false),
    }
}

/// A device's sharing switches, with a line in `unreadable` for each one this
/// app cannot read.
fn shares(listed: &[Value], unreadable: &mut Vec<String>) -> Vec<Share> {
    let mut read = Vec::new();
    for value in listed {
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        let flag = |key: &str| value.get(key).and_then(Value::as_bool);
        match (
            text("module"),
            text("share"),
            text("label"),
            flag("enabled"),
            flag("needs_review"),
        ) {
            (Some(module), Some(share), Some(label), Some(enabled), Some(needs_review)) => {
                read.push(Share {
                    module,
                    share,
                    label,
                    enabled,
                    needs_review,
                });
            }
            _ => unreadable.push(format!("a sharing switch this app cannot read: {value}")),
        }
    }
    read
}

/// The list from the bytes of a `callosum.pairing_candidates_read` reply.
/// Callosum sends its replies bare, not inside the `{"result": ...}` body
/// Prefrontal and Astrocyte use.
pub fn list_reply(bytes: &[u8]) -> Result<(Candidates, Vec<String>), String> {
    serde_json::from_slice::<Value>(bytes)
        .map_err(|error| format!("a computer list this app cannot read: {error}"))
        .and_then(|reply| candidates(&reply))
}

/// One answer of [`unpair_together`]: which device it was about, and why its
/// unpairing did not finish, when it didn't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unpaired {
    /// The computer, which goes first.
    Computer(String, Result<(), String>),
    /// A phone or app that goes after it.
    Added(String, Result<(), String>),
}

/// Phones and apps being unpaired, one after the other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnpairingAdded {
    /// The computer that goes before them, when they go after one.
    pub computer: Option<String>,
    /// Those not answered yet, in the order they go.
    pub left: Vec<String>,
}

/// The two lists that say which computers there are, and the names made from
/// them. [`Computers`] hands them out for writing only through `deref_mut`,
/// which forgets the names, so they are worked out again once a list changed
/// and not at every draw.
#[derive(Default)]
pub struct Lists {
    /// The account's other computers.
    pub read: Option<Result<Candidates, String>>,
    /// The latest inventory from the devices watch, while the view shows.
    pub inventory: Option<Inventory>,
    /// Which machine each of them is, and its name there: read apart from the
    /// inventory, and also while nothing watches that.
    pub ids: Option<Ids>,
    names: OnceCell<Names>,
}

impl Lists {
    /// What each computer is called, everywhere in the app. The inventory's
    /// name goes before the others', since a rename shows there first.
    pub fn names(&self) -> &Names {
        self.names.get_or_init(|| {
            let inventory = self.inventory.as_ref();
            let ids = self.ids.as_ref();
            let here = inventory
                .and_then(|inventory| inventory.fingerprint.as_deref())
                .or_else(|| Some(ids?.here.as_ref()?.fingerprint.as_str()));
            // Its id may be missing where its name is known, and then no id
            // tells it apart.
            let me = inventory.map(|inventory| Known {
                id: here.unwrap_or_default(),
                name: inventory.name.as_deref(),
                live: true,
            });
            let paired = inventory
                .into_iter()
                .flat_map(|inventory| &inventory.devices)
                .filter(|device| !matches!(device.class.as_str(), "phone" | "app" | "sim"))
                .map(|device| Known {
                    id: &device.fingerprint,
                    name: device.name.as_deref(),
                    live: device
                        .trust
                        .as_deref()
                        .is_none_or(|trust| trust == "verified"),
                });
            let listed = self
                .read
                .iter()
                .filter_map(|read| read.as_ref().ok())
                .flat_map(|list| &list.devices)
                .map(|row| Known {
                    id: &row.fingerprint,
                    name: Some(&row.name),
                    live: row.state != "unavailable",
                });
            let with_both = || ids.into_iter().flat_map(Ids::rows);
            // The inventory says whether one it lists is still paired.
            let in_inventory = |id: &str| {
                let mut devices = inventory.into_iter().flat_map(|held| &held.devices);
                devices.any(|device| device.fingerprint == id)
            };
            let known = with_both().map(|row| Known {
                id: &row.fingerprint,
                name: row.name.as_deref(),
                live: !in_inventory(&row.fingerprint),
            });
            Names::new(
                me.map(|me| me.id).or(here),
                me.into_iter().chain(paired).chain(known).chain(listed),
            )
            .with_machines(with_both().map(|row| (&*row.machine, &*row.fingerprint)))
        })
    }
}

/// What the app has read of the account's computers, and an unpair under way.
#[derive(Default)]
pub struct Computers {
    lists: Lists,
    /// Candidate notices and reads enter the window through one arrival queue.
    pub candidates_watch: SnapshotWatch<Candidates>,
    reading: bool,
    /// When the list was last asked for.
    asked: Option<Instant>,
    /// The computer being unpaired, by fingerprint.
    pub unpairing: Option<String>,
    /// The last unpair that did not finish: the computer and why.
    pub failed: Option<(String, String)>,
    /// The phones and apps that go after the computer that added them here,
    /// until the last one was answered.
    pub unpairing_added: Option<UnpairingAdded>,
    /// The phones and apps whose own unpairing did not finish, and why.
    pub added_failed: Vec<(String, String)>,
    /// The sharing switch being changed: the computer, module and share.
    pub sharing: Option<(String, String, String)>,
    /// The last change to a switch that did not go through: the computer and
    /// why.
    pub sharing_failed: Option<(String, String)>,
    /// Renaming this computer.
    pub rename: super::computer_name::Rename,
    /// Connection whose catalog lists the introduction operation and supports
    /// the permission for computer introductions. Older catalogs lack the operation.
    pub introduction_epoch: Option<u64>,
    pub introduction: introductions::Attempt,
    /// What each open pairing strip carries after its code is gone.
    pub introduced_after_pairing: std::collections::BTreeMap<String, introductions::Follow>,
    /// When the view last asked for the devices watch, in milliseconds since
    /// the epoch; the watch reads it to know when to close.
    wanted: Arc<AtomicI64>,
    /// The devices watch is open or opening.
    watching: bool,
}

impl Deref for Computers {
    type Target = Lists;

    fn deref(&self) -> &Lists {
        &self.lists
    }
}

impl DerefMut for Computers {
    fn deref_mut(&mut self) -> &mut Lists {
        self.lists.names.take();
        &mut self.lists
    }
}

impl Computers {
    /// Notes that the view wants the devices watch now, and says whether the
    /// watch needs opening: it is neither open nor opening. Takes `&self`, so
    /// the view can call it on every draw without changing the state it
    /// draws from.
    pub fn note_wanted(&self) -> bool {
        self.wanted.store(now_ms(), Ordering::Relaxed);
        !self.watching
    }

    /// Records the devices watch as opening, and returns the mark the watch
    /// reads to know when to close.
    pub fn start_watching(&mut self) -> Arc<AtomicI64> {
        self.watching = true;
        self.wanted.clone()
    }

    /// Applies what the devices watch ([`watch_devices`]) sent. Returns
    /// whether the inventory the pane shows changed.
    pub fn apply_devices(&mut self, event: DeviceEvent) -> bool {
        match event {
            DeviceEvent::Snapshot(inventory) => {
                if self.inventory.as_ref() == Some(&inventory) {
                    return false;
                }
                // A device that has gone, and may be added anew one day,
                // takes its failed unpairing with it.
                self.added_failed
                    .retain(|(id, _)| inventory.devices.iter().any(|d| d.fingerprint == *id));
                self.inventory = Some(inventory);
                true
            }
            DeviceEvent::Ended(reason) => {
                if let Some(reason) = reason {
                    log_line!("computers: the devices watch ended: {reason}");
                }
                self.watching = false;
                false
            }
        }
    }

    /// Reads only when none is in flight: an explicit request goes at once,
    /// otherwise the timed fallback runs only while the watch is down.
    pub fn due(&self) -> bool {
        !self.reading
            && (self.asked.is_none()
                || (!self.candidates_watch.live()
                    && self.asked.is_some_and(|at| at.elapsed() >= REREAD)))
    }

    /// Records a read of the list as under way.
    pub fn begin_read(&mut self) {
        self.reading = true;
        self.asked = Some(Instant::now());
    }

    /// Lets the next read go out however recently the last one did.
    pub fn ask_now(&mut self) {
        self.asked = None;
    }

    /// Applies a read of the list. What was read before stays; a list never
    /// read says why. Returns whether the list or its failure changed.
    pub fn apply_read(&mut self, result: Result<(Candidates, Vec<String>), String>) -> bool {
        self.reading = false;
        self.apply_snapshot(result)
    }

    /// Applies full snapshots from either source without ending an in-flight
    /// explicit read when a watch notice arrives.
    fn apply_snapshot(&mut self, result: Result<(Candidates, Vec<String>), String>) -> bool {
        match result {
            Ok((list, unreadable)) => {
                for line in unreadable {
                    log_line!("computers: skipped {line}");
                }
                if self.read.as_ref().and_then(|held| held.as_ref().ok()) == Some(&list) {
                    false
                } else {
                    self.read = Some(Ok(list));
                    true
                }
            }
            Err(reason) => {
                log_line!("computers: {reason}");
                if matches!(self.read, Some(Ok(_)))
                    || self.read.as_ref().and_then(|held| held.as_ref().err()) == Some(&reason)
                {
                    false
                } else {
                    self.read = Some(Err(reason));
                    true
                }
            }
        }
    }

    /// Applies the shared read/watch queue in arrival order, reporting only
    /// changes to the held list and read failure.
    pub fn apply_candidates(&mut self, event: SnapshotEvent<Candidates>) -> bool {
        self.candidates_watch.status(&event);
        match event {
            SnapshotEvent::Read(result) | SnapshotEvent::HintRead(_, _, result) => {
                self.apply_read(result)
            }
            SnapshotEvent::Notice(list, unreadable)
            | SnapshotEvent::Versioned(_, list, unreadable, _) => {
                self.apply_snapshot(Ok((list, unreadable)))
            }
            SnapshotEvent::Down(Some(reason)) | SnapshotEvent::WatchDown(_, Some(reason)) => {
                log_line!("computers: the candidates watch ended: {reason}");
                false
            }
            SnapshotEvent::Down(None)
            | SnapshotEvent::WatchDown(_, None)
            | SnapshotEvent::Stopped
            | SnapshotEvent::WatchStopped(_)
            | SnapshotEvent::WatchNotOffered(_)
            | SnapshotEvent::Hint(..) => false,
        }
    }

    /// Records a change to a sharing switch as under way.
    pub fn begin_share(&mut self, fingerprint: &str, module: &str, share: &str) {
        self.sharing = Some((
            fingerprint.to_string(),
            module.to_string(),
            share.to_string(),
        ));
        self.sharing_failed = None;
    }

    /// Applies how a change to a switch on `fingerprint` went.
    pub fn apply_share(&mut self, fingerprint: String, result: Result<(), String>) {
        self.sharing = None;
        if let Err(reason) = result {
            log_line!("computers: a sharing switch on {fingerprint} did not change: {reason}");
            self.sharing_failed = Some((fingerprint, reason));
        }
    }

    /// Records the unpair of `fingerprint` as under way. Why another
    /// computer's didn't finish stays.
    pub fn begin_unpair(&mut self, fingerprint: &str) {
        self.unpairing = Some(fingerprint.to_string());
        self.failed.take_if(|(failed, _)| failed == fingerprint);
    }

    /// Records as under way the unpair of the computer `computer` and, after
    /// it, of `added`, phones and apps it had added here.
    pub fn begin_unpair_with(&mut self, computer: &str, added: Vec<String>) {
        self.begin_unpair(computer);
        self.begin_unpair_added(Some(computer), added);
    }

    /// Records as under way the unpair of `added`, phones and apps that the
    /// computer `computer` had added here, or none of them after a computer.
    pub fn begin_unpair_added(&mut self, computer: Option<&str>, added: Vec<String>) {
        self.added_failed
            .retain(|(device, _)| !added.contains(device));
        self.unpairing_added = (!added.is_empty()).then(|| UnpairingAdded {
            computer: computer.map(str::to_string),
            left: added,
        });
    }

    /// Applies one answer of [`unpair_together`]. Unless the computer's own
    /// unpair went through, the phones and apps after it stay; among those,
    /// one that didn't go through doesn't keep the others.
    pub fn apply_unpaired(&mut self, answer: Unpaired) {
        match answer {
            Unpaired::Computer(computer, result) => {
                if result.is_err() {
                    self.unpairing_added = None;
                }
                self.apply_unpair(computer, result);
            }
            Unpaired::Added(device, result) => {
                if let Some(run) = &mut self.unpairing_added {
                    run.left.retain(|left| *left != device);
                    if run.left.is_empty() {
                        self.unpairing_added = None;
                    }
                }
                if let Err(reason) = result {
                    log_line!("computers: unpairing the device {device} did not finish: {reason}");
                    self.added_failed.push((device, reason));
                }
            }
        }
    }

    /// Whether an unpair is on its way, of a computer or of a phone or app.
    pub fn unpair_under_way(&self) -> bool {
        self.unpairing.is_some() || self.unpairing_added.is_some()
    }

    /// Applies how the unpair of `fingerprint` went, and lets the list be
    /// read again at once.
    pub fn apply_unpair(&mut self, fingerprint: String, result: Result<(), String>) {
        self.unpairing
            .take_if(|under_way| *under_way == fingerprint);
        self.asked = None;
        if let Err(reason) = result {
            log_line!("computers: unpairing {fingerprint} did not finish: {reason}");
            self.failed = Some((fingerprint, reason));
        }
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// What the devices watch sends.
pub enum DeviceEvent {
    Snapshot(Inventory),
    /// The watch closed, and why when it failed.
    Ended(Option<String>),
}

fn device_notice(bytes: &[u8]) -> Result<DeviceEvent, String> {
    let (inventory, unreadable) = inventory(bytes)?;
    for line in unreadable {
        log_line!("computers: skipped {line}");
    }
    Ok(DeviceEvent::Snapshot(inventory))
}

/// One devices watch: each notice goes to the window, until the watch ends
/// or the view has not asked for it for [`UNWANTED_AFTER`]. Dropping the
/// subscription closes it on callosum's side.
pub async fn watch_devices(
    consumer: Arc<SubcConsumer>,
    wanted: Arc<AtomicI64>,
    tx: mpsc::UnboundedSender<(DeviceEvent, bool)>,
) {
    let mut pause = super::REOPEN_AFTER;
    while devices_wanted(&wanted) && !tx.is_closed() {
        match watch_devices_once(&consumer, &wanted, &tx, &mut pause).await {
            Ok(()) => break,
            Err(super::WatchFailure::RouteDead) => {
                tokio::select! {
                    () = tx.closed() => return,
                    () = tokio::time::sleep(pause) => {}
                }
                pause = (pause * 2).min(Duration::from_secs(60));
            }
            Err(super::WatchFailure::Failed(reason)) => {
                let _ = tx.send((DeviceEvent::Ended(Some(reason)), false));
                return;
            }
        }
    }
    let _ = tx.send((DeviceEvent::Ended(None), false));
}

fn devices_wanted(wanted: &AtomicI64) -> bool {
    now_ms() - wanted.load(Ordering::Relaxed) <= UNWANTED_AFTER.as_millis() as i64
}

async fn watch_devices_once(
    consumer: &SubcConsumer,
    wanted: &AtomicI64,
    tx: &mpsc::UnboundedSender<(DeviceEvent, bool)>,
    pause: &mut Duration,
) -> Result<(), super::WatchFailure> {
    use super::{WatchFailure, snapshot_end};

    let options = SubscribeOptions {
        event_buffer: 8,
        ..Default::default()
    };
    let (target, identity, body) = request(Op::CallosumDevicesWatch, &serde_json::json!({}));
    let mut watch = consumer
        .subscribe(target, identity, body, options)
        .await
        .map_err(|error| WatchFailure::of("callosum", &error, describe_devices))?;
    // The opening snapshot is replayed after reconnect and does not by itself
    // say that the computer's enrollment changed.
    let mut opening = true;
    while devices_wanted(wanted) && !tx.is_closed() {
        match tokio::time::timeout(Duration::from_secs(5), watch.events().recv()).await {
            Err(_) => continue,
            // How it ended: cleanly, or with an error such as callosum's
            // refusal or a dropped connection.
            Ok(None) => {
                return snapshot_end(super::ended(&mut watch), "callosum", describe_devices).await;
            }
            Ok(Some(bytes)) => match device_notice(&bytes) {
                Ok(event) => {
                    *pause = super::REOPEN_AFTER;
                    if tx.send((event, !opening)).is_err() {
                        return Ok(());
                    }
                    opening = false;
                }
                Err(reason) => return Err(WatchFailure::Failed(reason)),
            },
        }
    }
    Ok(())
}

/// Why a call to callosum got no answer, in words for the person.
fn describe_devices(error: &CallError) -> String {
    describe(error, "the paired computers", true)
}

fn describe(error: &CallError, what: &str, retries: bool) -> String {
    match error {
        CallError::Module(refusal) => super::read_refusal(
            "callosum",
            what,
            &refusal.code,
            &refusal.message,
            retries,
            None,
        ),
        other => super::out_of_reach("callosum", other),
    }
}

/// Follows the candidate list while any pane wants it, closing the
/// subscription after the shared list-watch idle grace.
pub async fn watch_candidates(
    consumer: Arc<SubcConsumer>,
    wanted: Arc<AtomicI64>,
    tx: mpsc::UnboundedSender<SnapshotEvent<Candidates>>,
) {
    super::watch_snapshots(
        consumer,
        Op::CallosumCandidatesWatch,
        wanted,
        tx,
        list_reply,
        |error| describe(error, "the computers", true),
    )
    .await;
}

/// Why an unpair did not go through, in words for the person.
pub fn unpair_failure(error: &CallError) -> String {
    match error {
        CallError::Module(refusal) => {
            super::log_write_refusal("callosum", Op::CallosumUnpair.name(), refusal);
            unpair_refusal(&refusal.code, refusal.detail.as_ref())
        }
        other => super::out_of_reach("callosum", other),
    }
}

fn unpair_refusal(code: &str, detail: Option<&Value>) -> String {
    match code {
        "fed_not_paired" => "This computer is not paired any more.".into(),
        // Callosum rolls back both the device removal and the trust retirement.
        "fed_target_unavailable" => "Unpairing did not finish. Nothing changed.".into(),
        "fed_not_authorized" => concat!(
            crate::module_name!(CALLOSUM),
            " takes this only from an app on this computer."
        )
        .into(),
        _ => super::refusal_words(detail, "This computer refused it.").into(),
    }
}

/// Reads the account's computers from callosum.
pub async fn fetch(consumer: &SubcConsumer) -> Result<(Candidates, Vec<String>), String> {
    let (target, identity, body) = request(Op::CallosumCandidates, &serde_json::json!({}));
    match super::call(consumer, target, identity, body, call_options()).await {
        Ok(bytes) => list_reply(&bytes),
        Err(error) => Err(describe(&error, "the computers", false)),
    }
}

/// The params of `callosum.sharing_set` turning `share` of `module` on or
/// off for the computer `fingerprint`.
fn sharing_params(fingerprint: &str, module: &str, share: &str, enabled: bool) -> Value {
    serde_json::json!({ "enabled": enabled, "fingerprint": fingerprint, "module": module, "share": share })
}

/// Why a change to a switch did not go through, in words for the person.
fn sharing_refusal(code: &str, detail: Option<&Value>, retry_after_ms: Option<i64>) -> String {
    match code {
        "fed_operator_confirmation_refused" => {
            "Not turned on: the prompt was declined or could not be shown. Nothing changed.".into()
        }
        "fed_operator_confirmation_backoff" => match retry_after_ms {
            Some(ms) => format!(
                "Too many prompts in a row. Try again in {} s.",
                (ms + 999) / 1000
            ),
            None => "Too many prompts in a row. Try again shortly.".into(),
        },
        "fed_not_paired" => "This computer is not paired any more.".into(),
        "fed_bad_request" => "This computer no longer offers that.".into(),
        _ => super::refusal_words(detail, "This computer refused it.").into(),
    }
}

/// Asks callosum to turn `share` of `module` on or off for the computer
/// `fingerprint`.
pub async fn send_share(
    consumer: &SubcConsumer,
    fingerprint: &str,
    module: &str,
    share: &str,
    enabled: bool,
) -> Result<(), String> {
    send_share_using(
        fingerprint,
        module,
        share,
        enabled,
        |op, params| async move {
            let (target, identity, body) = request(op, &params);
            super::call(consumer, target, identity, body, sharing_options(enabled)).await
        },
    )
    .await
}

/// How long a change to a share waits: turning one on asks the person at
/// this computer first, turning one off doesn't.
fn sharing_options(enabled: bool) -> CallOptions {
    super::operation_options(Op::CallosumSharingSet, call_options(), Some(enabled))
}

/// Runs the same sharing request and decoder with a supplied sender.
pub async fn send_share_using(
    fingerprint: &str,
    module: &str,
    share: &str,
    enabled: bool,
    call: impl AsyncFnOnce(Op, Value) -> Result<Vec<u8>, CallError>,
) -> Result<(), String> {
    call(
        Op::CallosumSharingSet,
        sharing_params(fingerprint, module, share, enabled),
    )
    .await
    .map(|_| ())
    .map_err(|error| sharing_failure(&error))
}

pub fn sharing_failure(error: &CallError) -> String {
    match error {
        CallError::Module(refusal) => {
            super::log_write_refusal("callosum", Op::CallosumSharingSet.name(), refusal);
            let retry = refusal
                .detail
                .as_ref()
                .and_then(|d| d.get("retry_after_ms"))
                .and_then(Value::as_i64);
            super::operator_confirmation::sentence(refusal)
                .unwrap_or_else(|| sharing_refusal(&refusal.code, refusal.detail.as_ref(), retry))
        }
        other => super::out_of_reach("callosum", other),
    }
}

/// The params of `callosum.unpair` for one computer.
fn unpair_params(fingerprint: &str) -> Value {
    serde_json::json!({ "fingerprint": fingerprint })
}

/// Asks callosum to unpair the computer with `fingerprint`.
pub async fn send_unpair(consumer: &SubcConsumer, fingerprint: &str) -> Result<(), String> {
    send_unpair_using(fingerprint, |op, params| async move {
        let (target, identity, body) = request(op, &params);
        super::call(consumer, target, identity, body, call_options()).await
    })
    .await
}

/// Runs the same unpair request and decoder with a supplied sender.
pub async fn send_unpair_using(
    fingerprint: &str,
    call: impl AsyncFnOnce(Op, Value) -> Result<Vec<u8>, CallError>,
) -> Result<(), String> {
    call(Op::CallosumUnpair, unpair_params(fingerprint))
        .await
        .map(|_| ())
        .map_err(|error| unpair_failure(&error))
}

/// Whether callosum refused an unpair because the device isn't paired any
/// more, so what the person asked for is already so.
fn already_gone(error: &CallError) -> bool {
    matches!(error, CallError::Module(refusal) if refusal.code == "fed_not_paired")
}

/// [`send_unpair`] for one of several devices that go together: one that
/// isn't paired any more counts as unpaired.
pub async fn send_unpair_or_gone(consumer: &SubcConsumer, fingerprint: &str) -> Result<(), String> {
    send_unpair_or_gone_using(fingerprint, |op, params| async move {
        let (target, identity, body) = request(op, &params);
        super::call(consumer, target, identity, body, call_options()).await
    })
    .await
}

/// Runs the same request and decoder with a supplied sender.
pub async fn send_unpair_or_gone_using(
    fingerprint: &str,
    call: impl AsyncFnOnce(Op, Value) -> Result<Vec<u8>, CallError>,
) -> Result<(), String> {
    match call(Op::CallosumUnpair, unpair_params(fingerprint)).await {
        Ok(_) => Ok(()),
        Err(error) if already_gone(&error) => Ok(()),
        Err(error) => Err(unpair_failure(&error)),
    }
}

/// Unpairs the computer `computer`, if one is named, and only once that went
/// through each of `added`, one after the other. `send` unpairs one device,
/// and each answer goes to `told` before the next one is sent. Nothing is
/// sent twice.
pub async fn unpair_together<Answer: Future<Output = Result<(), String>>>(
    computer: Option<String>,
    added: Vec<String>,
    mut send: impl FnMut(String) -> Answer,
    mut told: impl FnMut(Unpaired),
) {
    if let Some(computer) = computer {
        let result = send(computer.clone()).await;
        let failed = result.is_err();
        told(Unpaired::Computer(computer, result));
        if failed {
            return;
        }
    }
    for device in added {
        let result = send(device.clone()).await;
        told(Unpaired::Added(device, result));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::pairing::fixtures::{answer, case, error};

    /// Turning a share on is a question to the person first (the recorded
    /// `sharing_refused` is their No); turning one off asks nothing.
    #[test]
    fn turning_a_share_on_waits_for_the_person() {
        assert_eq!(sharing_options(true).timeout.as_secs(), 300);
        assert_eq!(sharing_options(false).timeout.as_secs(), 20);
    }

    /// The devices sent, in order, and the state after a run in which the
    /// device `fails` can't be unpaired.
    async fn together(fails: &str) -> (Vec<String>, Computers) {
        let added = || vec!["phone".to_string(), "app".to_string()];
        let mut state = Computers::default();
        state.begin_unpair_with("laptop", added());
        assert!(state.unpair_under_way());
        let mut sent = Vec::new();
        unpair_together(
            Some("laptop".into()),
            added(),
            |device| {
                let failed = device == fails;
                sent.push(device);
                std::future::ready(if failed { Err("why".into()) } else { Ok(()) })
            },
            |answer| state.apply_unpaired(answer),
        )
        .await;
        (sent, state)
    }

    #[tokio::test]
    async fn the_added_devices_go_one_by_one_after_their_computer() {
        let (sent, state) = together("none").await;
        assert_eq!(sent, ["laptop", "phone", "app"]);
        assert!(!state.unpair_under_way() && state.failed.is_none());
        assert!(state.added_failed.is_empty());
    }

    #[tokio::test]
    async fn a_computer_that_stays_paired_keeps_the_devices_it_added() {
        let (sent, state) = together("laptop").await;
        assert_eq!(sent, ["laptop"], "something went after a failed computer");
        assert!(!state.unpair_under_way());
        assert_eq!(state.failed, Some(("laptop".into(), "why".into())));
        assert!(state.added_failed.is_empty());
    }

    /// An answer is for the computer it names: it neither ends another one's
    /// unpair nor takes away why that one's didn't finish.
    #[test]
    fn an_unpair_ends_with_its_own_answer_alone() {
        let mut state = Computers::default();
        state.begin_unpair("laptop");
        state.apply_unpair("laptop".into(), Err("why".into()));
        state.begin_unpair("server");
        assert_eq!(state.failed, Some(("laptop".into(), "why".into())));
        state.apply_unpair("laptop".into(), Ok(()));
        assert_eq!(state.unpairing.as_deref(), Some("server"));
        state.apply_unpair("server".into(), Ok(()));
        assert!(!state.unpair_under_way());
        state.begin_unpair("laptop");
        assert_eq!(state.failed, None, "it is being tried again");
    }

    /// A device that stays paired doesn't keep the ones after it, and its
    /// failure goes when it is tried again or is gone from the inventory.
    #[tokio::test]
    async fn a_device_that_stays_paired_says_so_until_it_is_tried_again_or_gone() {
        let (sent, mut state) = together("phone").await;
        assert_eq!(sent, ["laptop", "phone", "app"]);
        assert!(!state.unpair_under_way() && state.failed.is_none());
        assert_eq!(state.added_failed, [("phone".into(), "why".into())]);
        state.begin_unpair_added(None, vec!["phone".into()]);
        assert!(state.added_failed.is_empty() && state.unpair_under_way());
        state.apply_unpaired(Unpaired::Added("phone".into(), Err("again".into())));
        assert_eq!(state.added_failed, [("phone".into(), "again".into())]);
        let without = br#"{"devices":[]}"#;
        state.apply_devices(DeviceEvent::Snapshot(inventory(without).unwrap().0));
        assert!(state.added_failed.is_empty());
    }

    /// A device that isn't paired any more is one the person needn't unpair;
    /// one whose unpairing callosum couldn't finish still is.
    #[tokio::test]
    async fn among_several_a_device_already_gone_counts_as_unpaired() {
        for (id, expected) in [
            ("unpair_success", Ok(())),
            ("unpair_unknown_fingerprint", Ok(())),
            (
                "unpair_store_rollback",
                Err("Unpairing did not finish. Nothing changed.".to_string()),
            ),
        ] {
            let result =
                send_unpair_or_gone_using("9f72ea0cf49536e3c66c787f705186df", async |op, _| {
                    assert_eq!(op, Op::CallosumUnpair);
                    answer(case(id))
                })
                .await;
            assert_eq!(result, expected, "{id}");
        }
    }

    #[test]
    fn local_management_candidate_notices_replace_the_full_snapshot() {
        let all: Value =
            serde_json::from_str(fixture!("local-management-watches-v3/cases.json")).unwrap();
        let case = &all["cases"][0];
        assert_eq!(case["id"], "pairing_candidates_watch_registry_change");
        assert_eq!(case["caller"], "direct");
        assert_eq!(
            case["request"]["method"],
            Op::CallosumCandidatesWatch.name()
        );
        assert_eq!(case["request"]["params"], serde_json::json!({}));
        assert_eq!(Op::CallosumCandidatesWatch.module(), "callosum");
        let mut state = Computers::default();
        let notices = case["notices"].as_array().unwrap();
        assert_eq!(notices.len(), 2);
        for (i, notice) in notices.iter().enumerate() {
            let (list, unreadable) = list_reply(&serde_json::to_vec(notice).unwrap()).unwrap();
            assert!(unreadable.is_empty());
            state.apply_candidates(SnapshotEvent::Notice(list, unreadable));
            let list = state.read.as_ref().unwrap().as_ref().unwrap();
            assert_eq!(list.registry, "synced");
            assert_eq!(list.devices.len(), i);
            // The watch names what pairing turns on, as the read does; this
            // sequence has no live declarations, so the list is empty, which
            // is not the same as no list.
            assert_eq!(list.automatic_shares, Some(vec![]));
            if i == 1 {
                assert_eq!(
                    list.devices[0],
                    Candidate {
                        fingerprint: "02d449a31fbb267c8f352e9968a79e3e".into(),
                        name: "Build box".into(),
                        platform: "linux".into(),
                        state: "available".into(),
                        online: None,
                        last_seen_ms: None,
                    }
                );
            }
        }
        state.apply_candidates(SnapshotEvent::Down(Some("refused".into())));
        state.apply_candidates(SnapshotEvent::Read(Err("unreachable".into())));
        assert_eq!(
            state.read.as_ref().unwrap().as_ref().unwrap().devices.len(),
            1
        );
    }

    #[test]
    fn local_management_candidate_reads_and_notices_land_in_arrival_order() {
        let mut state = Computers::default();
        let mut rx = state.candidates_watch.receiver().unwrap();
        assert!(state.candidates_watch.receiver().is_none());
        let tx = state.candidates_watch.sender();
        let (list, unreadable) =
            list_reply(&serde_json::to_vec(&case("candidates_synced")["reply"]).unwrap()).unwrap();
        state.begin_read();
        tx.send(SnapshotEvent::Notice(list.clone(), unreadable))
            .unwrap_or_else(|_| panic!("queue closed"));
        tx.send(SnapshotEvent::Read(list_reply(
            br#"{"registry":"waiting","devices":[]}"#,
        )))
        .unwrap_or_else(|_| panic!("queue closed"));
        state.apply_candidates(rx.try_recv().unwrap());
        assert!(state.reading, "a notice cannot finish an explicit read");
        assert_eq!(
            state.read.as_ref().unwrap().as_ref().unwrap().devices.len(),
            5
        );
        state.apply_candidates(rx.try_recv().unwrap());
        assert!(!state.reading);
        assert_eq!(
            state.read.as_ref().unwrap().as_ref().unwrap().registry,
            "waiting"
        );
        state.apply_candidates(SnapshotEvent::Notice(list, Vec::new()));
        state.asked = Some(Instant::now() - REREAD);
        assert!(!state.due(), "healthy watches suppress timed reads");
        state.ask_now();
        assert!(state.due(), "explicit checks still read immediately");
        state.begin_read();
        state.apply_read(Err("read failed".into()));
        state.asked = Some(Instant::now() - REREAD);
        state.apply_candidates(SnapshotEvent::Down(None));
        assert!(
            state.due(),
            "a down watch keeps the old timed-read fallback"
        );
    }

    #[test]
    fn the_list_names_each_computer_and_its_state() {
        // The reply's bytes as callosum sends them: compact, with nothing
        // around them.
        let bytes = serde_json::to_vec(&case("candidates_synced")["reply"]).unwrap();
        let (list, unreadable) = list_reply(&bytes).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(list.registry, "synced");
        let states: Vec<(&str, &str)> = list
            .devices
            .iter()
            .map(|d| (d.name.as_str(), d.state.as_str()))
            .collect();
        assert_eq!(
            states,
            [
                ("Build box", "available"),
                ("Office Mac", "paired"),
                ("Old laptop", "unavailable"),
                ("Retired server", "unavailable"),
                ("Studio PC", "available"),
            ]
        );
        let (waiting, _) = candidates(&case("candidates_waiting")["reply"]).unwrap();
        assert_eq!(
            (waiting.registry.as_str(), waiting.devices.len()),
            ("waiting", 0)
        );
    }

    /// Callosum's `computer-pairing-ops-v12` cases 61 and 62, read from the
    /// bare reply bytes as sent: `online` is known only where the member is
    /// present, and `last_seen_ms` stands only beside `online: false`.
    #[test]
    fn candidates_read_online_and_last_seen_only_where_they_apply() {
        let read = |id: &str| {
            let bytes = answer(case(id)).unwrap();
            let (list, unreadable) = list_reply(&bytes).unwrap();
            assert!(unreadable.is_empty(), "{id}: {unreadable:?}");
            list.devices
        };
        let devices = read("candidates_account_connected");
        let found = |name: &str| {
            let d = devices.iter().find(|d| d.name == name).expect(name);
            (d.online, d.last_seen_ms)
        };
        assert_eq!(found("Build box"), (Some(true), None));
        assert_eq!(found("Office Mac"), (Some(false), Some(1_789_000_000_000)));
        assert_eq!(found("Studio PC"), (Some(false), None));
        assert_eq!(found("Old laptop"), (None, None));
        assert_eq!(found("Retired server"), (None, None));

        let cut_off = read("candidates_account_not_connected");
        assert_eq!(cut_off.len(), devices.len());
        assert!(
            cut_off
                .iter()
                .all(|d| d.online.is_none() && d.last_seen_ms.is_none())
        );
    }

    /// A `last_seen_ms` counts only beside `online: false`; a non-boolean or
    /// missing `online` leaves `online` unknown without losing the row.
    #[test]
    fn last_seen_counts_only_beside_online_false() {
        for (online, expected) in [
            (Some(serde_json::json!(true)), (Some(true), None)),
            (Some(serde_json::json!("false")), (None, None)),
            (Some(Value::Null), (None, None)),
            (None, (None, None)),
        ] {
            let mut reply = case("candidates_account_connected")["reply"].clone();
            match online {
                Some(ref value) => reply["devices"][0]["online"] = value.clone(),
                None => {
                    reply["devices"][0]
                        .as_object_mut()
                        .unwrap()
                        .remove("online");
                }
            }
            reply["devices"][0]["last_seen_ms"] = serde_json::json!(1_789_000_000_000i64);
            let bytes = serde_json::to_vec(&reply).unwrap();
            let (list, unreadable) = list_reply(&bytes).unwrap();
            assert!(unreadable.is_empty(), "{unreadable:?}");
            assert_eq!(
                (list.devices[0].online, list.devices[0].last_seen_ms),
                expected,
                "online: {online:?}"
            );
        }
        let mut reply = case("candidates_account_connected")["reply"].clone();
        reply["devices"][0]["last_seen_ms"] = serde_json::json!("yesterday");
        let (list, unreadable) = list_reply(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(
            (list.devices[0].online, list.devices[0].last_seen_ms),
            (Some(true), None)
        );
        reply["devices"][0]["online"] = serde_json::json!(false);
        let (list, _) = list_reply(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert_eq!(
            (list.devices[0].online, list.devices[0].last_seen_ms),
            (Some(false), None)
        );
    }

    #[test]
    fn computers_reads_the_recorded_candidate_and_inventory_refusals() {
        assert_eq!(
            describe(
                &error(case("candidates_not_direct")),
                "the computers",
                false
            ),
            "Connected Devices couldn’t give the computers."
        );
        for id in ["devices_watch_not_direct", "devices_watch_bad_params"] {
            assert_eq!(
                describe_devices(&error(case(id))),
                "Connected Devices couldn’t give the paired computers.",
                "{id}"
            );
        }
    }

    #[test]
    fn a_computer_this_app_cannot_read_leaves_the_rest() {
        let mut reply = case("candidates_synced")["reply"].clone();
        reply["devices"][1].as_object_mut().unwrap().remove("state");
        let (list, unreadable) = candidates(&reply).unwrap();
        assert_eq!((list.devices.len(), unreadable.len()), (4, 1));
    }

    /// The candidates read names what pairing turns on by itself in each
    /// module's words, with a description only where the module gives one.
    #[test]
    fn the_list_names_what_pairing_turns_on_in_each_modules_words() {
        let share =
            |module: &str, share: &str, label: &str, description: Option<&str>| AutomaticShare {
                module: module.into(),
                share: share.into(),
                label: label.into(),
                description: description.map(Into::into),
            };
        let hub = share(
            "ckbus",
            "hub",
            "Join this message hub",
            Some("Read its status"),
        );
        let vault = share(
            "claustrum",
            "vault",
            "Use sign-ins and secrets saved here",
            None,
        );
        let read = |id: &str| {
            let bytes = serde_json::to_vec(&case(id)["reply"]).unwrap();
            let (list, unreadable) = list_reply(&bytes).unwrap();
            assert!(unreadable.is_empty(), "{id}: {unreadable:?}");
            list.automatic_shares
        };
        assert_eq!(
            read("candidates_synced"),
            Some(vec![
                share(
                    "astrocyte",
                    "spending-figures",
                    "Read spending figures",
                    None
                ),
                hub.clone(),
                vault.clone(),
                share("engram", "backup-join", "Join this computer's backup", None),
                share(
                    "entorhinal",
                    "hub-move",
                    "Check this computer during a hub move",
                    None
                ),
            ])
        );
        assert_eq!(
            read("candidates_dormant_share_omitted"),
            Some(vec![hub, vault])
        );
        assert_eq!(read("candidates_no_automatic_shares"), Some(vec![]));
    }

    /// A list from a Callosum that doesn't send one is no list, not an empty
    /// one; and a member this app can't read is logged and leaves the whole
    /// list unread, while the computers still read.
    #[test]
    fn a_missing_or_unreadable_list_of_what_pairing_turns_on_is_no_list() {
        let mut reply = case("candidates_synced")["reply"].clone();
        reply.as_object_mut().unwrap().remove("automatic_shares");
        let (list, unreadable) = candidates(&reply).unwrap();
        assert_eq!(
            (list.automatic_shares, list.devices.len(), unreadable.len()),
            (None, 5, 0)
        );
        for (broken, change) in [
            (
                "a member without its label",
                serde_json::json!({"module": "ckbus", "share": "hub"}),
            ),
            (
                "a blank label",
                serde_json::json!({"module": "ckbus", "share": "hub", "label": " "}),
            ),
            (
                "a description that isn't text",
                serde_json::json!({"module": "ckbus", "share": "hub", "label": "Join this message hub", "description": 3}),
            ),
        ] {
            let mut reply = case("candidates_synced")["reply"].clone();
            reply["automatic_shares"][0] = change;
            let (list, unreadable) = candidates(&reply).unwrap();
            assert_eq!(list.automatic_shares, None, "{broken}");
            assert_eq!(list.devices.len(), 5, "{broken}");
            assert_eq!(unreadable.len(), 1, "{broken}: {unreadable:?}");
        }
        let mut reply = case("candidates_synced")["reply"].clone();
        reply["automatic_shares"] = serde_json::json!({"hub": true});
        let (list, unreadable) = candidates(&reply).unwrap();
        assert_eq!((list.automatic_shares, unreadable.len()), (None, 1));
        // A null description is none, as an absent one is.
        let mut reply = case("candidates_synced")["reply"].clone();
        reply["automatic_shares"][0]["description"] = Value::Null;
        let (list, unreadable) = candidates(&reply).unwrap();
        assert!(unreadable.is_empty());
        assert_eq!(list.automatic_shares.unwrap()[0].description, None);
    }

    #[test]
    fn each_device_carries_its_sharing_switches_on_off_or_needing_review() {
        let decode_shares = |notice: &Value| {
            let (mut inventory, unreadable) =
                inventory(&serde_json::to_vec(notice).unwrap()).unwrap();
            assert!(unreadable.is_empty(), "{unreadable:?}");
            inventory.devices[0].shares.take().unwrap()
        };
        let vault = |switches: Vec<Share>| {
            switches
                .into_iter()
                .find(|s| s.module == "claustrum" && s.share == "vault")
                .unwrap()
        };
        let observed = decode_shares(&case("devices_shares_on")["notices"][0]);
        assert!(
            observed
                .iter()
                .any(|s| s.module == "ckbus" && s.share == "hub" && !s.enabled)
        );
        let on = vault(observed);
        assert_eq!(
            (
                on.module.as_str(),
                on.share.as_str(),
                on.label.as_str(),
                on.enabled,
                on.needs_review
            ),
            (
                "claustrum",
                "vault",
                "Use this computer's vault",
                true,
                false
            )
        );
        let mut notice = case("devices_shares_added_vault_operation")["notices"][0].clone();
        let added = vault(decode_shares(&notice));
        assert!(added.enabled && !added.needs_review);
        // A switch can still use the review flag, even though no recorded snapshot sets it.
        let share = notice["devices"][0]["shares"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|s| s["module"] == "claustrum" && s["share"] == "vault")
            .unwrap();
        share["needs_review"] = true.into();
        let review = vault(decode_shares(&notice));
        assert!(review.enabled && review.needs_review);
        // An older inventory without switches says nothing about them.
        let notice = serde_json::to_vec(&case("devices_watch_first_notice")["notices"][0]).unwrap();
        let (old, _) = inventory(&notice).unwrap();
        assert!(old.devices.iter().all(|d| d.shares.is_none()));
    }

    #[tokio::test]
    async fn a_switch_is_set_as_callosum_records_it_and_a_refusal_changes_nothing() {
        for (id, refused) in [
            ("sharing_on", None),
            ("sharing_off", None),
            ("sharing_reapprove", None),
            ("sharing_not_direct", Some("This computer refused it.")),
            (
                "sharing_not_paired",
                Some("This computer is not paired any more."),
            ),
            (
                "sharing_unknown_share",
                Some("This computer no longer offers that."),
            ),
            (
                "sharing_refused",
                Some("You declined. Sharing is unchanged."),
            ),
        ] {
            let fixture = case(id);
            let sent = &fixture["request"]["params"];
            let outcome = send_share_using(
                sent["fingerprint"].as_str().unwrap(),
                sent["module"].as_str().unwrap(),
                sent["share"].as_str().unwrap(),
                sent["enabled"].as_bool().unwrap(),
                async |op, params| {
                    assert_eq!(op.name(), fixture["request"]["method"], "{id}");
                    assert_eq!(params, *sent, "{id}");
                    answer(fixture)
                },
            )
            .await;
            assert_eq!(
                outcome.as_ref().map_err(String::as_str),
                refused.map_or(Ok(&()), Err),
                "{id}"
            );
        }
        assert_eq!(
            sharing_refusal("fed_operator_confirmation_backoff", None, Some(4200)),
            "Too many prompts in a row. Try again in 5 s."
        );
    }

    /// Why the person's confirmation is missing shows in Callosum's own
    /// sentence; an older Callosum's refusal keeps the words it had.
    #[test]
    fn a_switch_without_a_confirmation_shows_callosums_sentence() {
        use crate::wire::operator_confirmation::samples::{older, refusals};
        let words = |refusal| sharing_failure(&CallError::Module(refusal));
        let refusals = refusals("Sharing is unchanged.");
        for refusal in &refusals {
            assert_eq!(words(refusal.clone()), refusal.message);
        }
        let today = [
            "Not turned on: the prompt was declined or could not be shown. Nothing changed.",
            "Too many prompts in a row. Try again in 5 s.",
            "Too many prompts in a row. Try again shortly.",
        ];
        assert_eq!(words(older(&refusals[0])), today[0]);
        assert_eq!(words(older(&refusals[4])), today[1]);
        assert_eq!(words(older(&refusals[5])), today[2]);
    }

    /// The vault and the message hub read another list of paired devices
    /// from Callosum, `callosum.paired_devices_read`. It names a device's kind
    /// `class`, where the list this app watches says `device_class`, and it
    /// has no connection state, so none of its rows reads as one of this
    /// app's devices.
    #[test]
    fn the_vaults_list_of_devices_is_not_this_apps() {
        let vectors: Value =
            serde_json::from_str(fixture!("paired-devices-v7/cases.json")).unwrap();
        let mut rows = 0;
        for case in vectors["cases"].as_array().unwrap() {
            let replies = [&case["reply"]]
                .into_iter()
                .chain(case["reply"]["notices"].as_array().into_iter().flatten())
                .chain(case["notices"].as_array().into_iter().flatten())
                .filter(|reply| reply.get("devices").is_some());
            for reply in replies {
                let (read, unreadable) = inventory(&serde_json::to_vec(reply).unwrap()).unwrap();
                assert!(read.devices.is_empty(), "{}", case["name"]);
                assert_eq!((read.fingerprint, read.name), (None, None));
                assert_eq!(
                    unreadable.len(),
                    reply["devices"].as_array().unwrap().len(),
                    "{}",
                    case["name"]
                );
                rows += unreadable.len();
            }
        }
        assert!(rows > 0, "the samples list devices");
    }

    /// Recorded for Connected Devices 0.1.16. What isn't said stays unknown,
    /// which must not read as a no.
    #[test]
    fn a_computer_says_what_it_takes_from_this_one() {
        use super::super::remote_pairing::Class;
        use serde_json::json;

        let sample: Value =
            serde_json::from_str(fixture!("devices-lets-us-add-v1/cases.json")).unwrap();
        let said: Vec<_> = sample["cases"]
            .as_array()
            .unwrap()
            .iter()
            .map(|case| {
                let (inventory, unreadable) =
                    inventory(&serde_json::to_vec(&case["reply"]).unwrap()).unwrap();
                assert!(unreadable.is_empty(), "{unreadable:?}");
                let device = &inventory.devices[0];
                (
                    case["name"].as_str().unwrap(),
                    device.refuses_to_add(Class::App),
                    device.refuses_to_add(Class::Phone),
                    device.lets_us_add.is_some(),
                    device.our_app.clone(),
                )
            })
            .collect();
        assert_eq!(
            said,
            [
                ("known", false, false, true, None),
                ("empty", true, true, true, None),
                ("unknown", false, false, false, None),
                (
                    "our_app_kept",
                    false,
                    false,
                    true,
                    Some(OurApp::Kept("a1".repeat(32)))
                ),
                ("our_app_refused", false, false, true, Some(OurApp::Refused)),
                ("our_app_none", false, false, true, Some(OurApp::NoKey)),
                ("our_app_unknown", false, false, true, None),
            ]
        );
        for odd in [
            json!({"state": "kept"}),
            json!({"state": "later"}),
            json!("kept"),
        ] {
            assert_eq!(OurApp::read(&json!({"our_app": odd})), None, "{odd}");
        }
        let only_phones = Device {
            lets_us_add: Some(vec!["phone".into(), "tablet".into()]),
            ..Device::default()
        };
        assert!(only_phones.refuses_to_add(Class::App));
        assert!(!only_phones.refuses_to_add(Class::Phone));
    }

    #[test]
    fn own_app_key_devices_read_keeps_the_device() {
        let sample: Value =
            serde_json::from_str(fixture!("own-app-key-v1/devices-read.json")).unwrap();
        let reply = &sample["reply"];
        assert!(reply["devices"][0]["own_app"].is_object());
        for body in [reply.clone(), serde_json::json!({"result": reply})] {
            let (inventory, unreadable) = inventory(&serde_json::to_vec(&body).unwrap()).unwrap();
            assert!(unreadable.is_empty(), "{unreadable:?}");
            assert_eq!(inventory.devices.len(), 1);
            assert_eq!(
                inventory.devices[0].fingerprint,
                "648aa5c579fb30f38af744d97d6ec840"
            );
            assert!(inventory.devices[0].own_app_counts);
        }
    }

    fn recorded_device_reply(name: &str) -> Value {
        let vectors: Value =
            serde_json::from_str(fixture!("app-version-v1/devices-read.json")).unwrap();
        vectors["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["name"] == name)
            .unwrap_or_else(|| panic!("recorded case {name}"))["reply"]
            .clone()
    }

    fn watched_inventory(body: &Value) -> Inventory {
        match device_notice(&serde_json::to_vec(body).unwrap()).unwrap() {
            DeviceEvent::Snapshot(inventory) => inventory,
            DeviceEvent::Ended(reason) => panic!("a device notice ended the watch: {reason:?}"),
        }
    }

    /// Both recorded `callosum.devices_read` replies: the known version is
    /// read whole, and the phone without one keeps every other fact of its
    /// row. `callosum.devices_watch` carries the same device objects, and
    /// either reply shape (bare or `{"result": …}`) reads the same.
    #[test]
    fn app_version_reads_both_recorded_replies() {
        let known_body = recorded_device_reply("known");
        let unknown_body = recorded_device_reply("unknown");

        let (known, unreadable) = inventory(&serde_json::to_vec(&known_body).unwrap()).unwrap();
        assert!(unreadable.is_empty());
        assert_eq!(known.devices.len(), 1);
        assert_eq!(
            known.devices[0].app_version,
            Some(AppVersion {
                version: "1.1".into(),
                build: "553".into(),
                seen_ms: 1_795_876_800_000,
            })
        );

        let (unknown, unreadable) = inventory(&serde_json::to_vec(&unknown_body).unwrap()).unwrap();
        assert!(unreadable.is_empty());
        assert_eq!(unknown.devices.len(), 1);
        assert_eq!(unknown.devices[0].app_version, None);
        assert_eq!(
            Device {
                app_version: None,
                ..known.devices[0].clone()
            },
            unknown.devices[0],
            "the only difference between the two recorded rows is app_version"
        );

        for body in [&known_body, &unknown_body] {
            let expected = inventory(&serde_json::to_vec(body).unwrap()).unwrap().0;
            let wrapped = serde_json::json!({ "result": body });
            let (from_wrapped, unreadable) =
                inventory(&serde_json::to_vec(&wrapped).unwrap()).unwrap();
            assert!(unreadable.is_empty());
            assert_eq!(from_wrapped, expected, "wrapped result envelope");
            let from_watch = watched_inventory(body);
            assert_eq!(from_watch, expected, "devices_watch snapshot");
        }
    }

    /// Three kinds of malformed `app_version` each count as absent: the
    /// device row and the whole inventory decode to what they are without
    /// the member, with no unreadable line and no incomplete list.
    #[test]
    fn app_version_malformed_members_count_as_absent_without_costing_the_row() {
        let known_body = recorded_device_reply("known");
        let (unknown_inventory, unknown_unreadable) =
            inventory(&serde_json::to_vec(&recorded_device_reply("unknown")).unwrap()).unwrap();
        assert!(unknown_unreadable.is_empty());

        let malformed = [
            (
                "a disallowed character in version",
                serde_json::json!({ "version": "1.1 beta", "build": "553", "seen_ms": 1_795_876_800_000i64 }),
            ),
            (
                "a build longer than 32 characters",
                serde_json::json!({ "version": "1.1", "build": "b".repeat(33), "seen_ms": 1_795_876_800_000i64 }),
            ),
            (
                "missing seen_ms",
                serde_json::json!({ "version": "1.1", "build": "553" }),
            ),
        ];
        for (why, member) in malformed {
            let mut body = known_body.clone();
            body["devices"][0]["app_version"] = member;
            let wrapped = serde_json::json!({ "result": body });
            for (label, bytes) in [
                ("bare", serde_json::to_vec(&body).unwrap()),
                ("wrapped", serde_json::to_vec(&wrapped).unwrap()),
            ] {
                let (read, unreadable) = inventory(&bytes).unwrap();
                assert!(unreadable.is_empty(), "{why} ({label}): {unreadable:?}");
                assert_eq!(
                    read, unknown_inventory,
                    "{why} ({label}): row must read as if app_version weren't there"
                );
            }
            let from_watch = watched_inventory(&body);
            assert_eq!(from_watch, unknown_inventory, "{why} on the watch");
        }
    }

    #[test]
    fn app_version_checks_string_bounds_and_alphabet() {
        let known_body = recorded_device_reply("known");
        let longest = "Aa0._+-ZZ99".repeat(3); // 33 characters; trim to 32 below.
        assert_eq!(longest.len(), 33);
        let longest32: String = longest.chars().take(32).collect();
        let valid = [("A", "-"), (longest32.as_str(), "1.0.0-rc_1+build")];
        for (version, build) in valid {
            let mut body = known_body.clone();
            body["devices"][0]["app_version"] =
                serde_json::json!({ "version": version, "build": build, "seen_ms": 0 });
            let (read, _) = inventory(&serde_json::to_vec(&body).unwrap()).unwrap();
            assert_eq!(
                read.devices[0].app_version,
                Some(AppVersion {
                    version: version.into(),
                    build: build.into(),
                    seen_ms: 0,
                }),
                "{version} / {build}"
            );
        }

        for bad in [
            serde_json::Value::Null,
            serde_json::json!("1.1"),
            serde_json::json!({ "version": "", "build": "1", "seen_ms": 1 }),
            serde_json::json!({ "version": "1.1", "build": "", "seen_ms": 1 }),
            serde_json::json!({ "version": " 1.1", "build": "1", "seen_ms": 1 }),
            serde_json::json!({ "version": "1.1é", "build": "1", "seen_ms": 1 }),
            serde_json::json!({ "version": "1.1", "build": "1", "seen_ms": 1.5 }),
        ] {
            let mut body = known_body.clone();
            body["devices"][0]["app_version"] = bad.clone();
            let (read, unreadable) = inventory(&serde_json::to_vec(&body).unwrap()).unwrap();
            assert_eq!(read.devices.len(), 1, "{bad}: row kept");
            assert_eq!(read.devices[0].app_version, None, "{bad}");
            assert!(unreadable.is_empty(), "{bad}: no unreadable note");
        }
    }

    #[test]
    fn computer_watches_report_changed_snapshots_not_driver_state() {
        let mut held = Computers::default();
        let failed = || SnapshotEvent::Read(Err("offline".into()));
        let candidates = || Candidates {
            registry: "synced".into(),
            devices: vec![],
            automatic_shares: None,
        };
        assert!(held.apply_candidates(failed()));
        assert!(!held.apply_candidates(failed()));
        assert!(held.apply_candidates(SnapshotEvent::Read(Ok((candidates(), vec![])))));
        assert!(!held.apply_candidates(SnapshotEvent::Notice(candidates(), vec![])));
        assert!(
            !held.apply_candidates(failed()),
            "a failure keeps the last good list"
        );
        let mut pending = candidates();
        pending.registry = "pending".into();
        assert!(held.apply_candidates(SnapshotEvent::Notice(pending, vec![])));

        let mut local = unmarked_inventory();
        assert!(held.apply_devices(DeviceEvent::Snapshot(local.clone())));
        assert!(!held.apply_devices(DeviceEvent::Snapshot(local.clone())));
        local.name = Some("Changed".into());
        assert!(held.apply_devices(DeviceEvent::Snapshot(local.clone())));
        assert!(!held.apply_devices(DeviceEvent::Snapshot(local)));
        held.start_watching();
        assert!(!held.note_wanted());
        assert!(!held.apply_devices(DeviceEvent::Ended(Some("offline".into()))));
        assert!(held.note_wanted(), "a quiet end lets the watcher reopen");
    }

    /// What each id is called while `inventory` and the account's `list` are
    /// held.
    fn labels(held: &Computers, ids: &[&str]) -> Vec<String> {
        let names = held.names();
        ids.iter()
            .map(|id| names.label(id).unwrap_or("-").to_owned())
            .collect()
    }

    const ME: &str = "11111111000000000000000000000001";
    const PAIRED: &str = "22222222000000000000000000000002";
    const LISTED: &str = "33333333000000000000000000000003";

    fn device(id: &str, class: &str, name: &str) -> Device {
        Device {
            fingerprint: id.into(),
            name: Some(name.into()),
            class: class.into(),
            trust: Some("verified".into()),
            ..Device::default()
        }
    }

    fn row(id: &str, name: &str, state: &str) -> Candidate {
        Candidate {
            fingerprint: id.into(),
            name: name.into(),
            platform: "macos".into(),
            state: state.into(),
            online: None,
            last_seen_ms: None,
        }
    }

    fn listing(devices: Vec<Candidate>) -> Candidates {
        Candidates {
            registry: "synced".into(),
            devices,
            automatic_shares: None,
        }
    }

    #[test]
    fn this_computer_a_paired_one_and_a_listed_one_of_one_name_all_carry_ids() {
        let mut held = Computers::default();
        held.apply_devices(DeviceEvent::Snapshot(Inventory {
            fingerprint: Some(ME.into()),
            name: Some("MacBook Pro".into()),
            devices: vec![
                device(PAIRED, "computer", "MacBook Pro"),
                // A phone's name takes nothing from a computer's.
                device("phone", "phone", "Studio"),
            ],
            ..Inventory::default()
        }));
        held.apply_read(Ok((
            listing(vec![
                row(PAIRED, "Its old name", "paired"),
                row(LISTED, "macbook pro", "available"),
                row("studio", "Studio", "available"),
            ]),
            Vec::new(),
        )));
        assert_eq!(
            labels(&held, &[ME, PAIRED, LISTED, "studio", "phone"]),
            [
                "MacBook Pro \u{b7} 11111111",
                "MacBook Pro \u{b7} 22222222",
                "macbook pro \u{b7} 33333333",
                "Studio",
                "-",
            ]
        );
    }

    #[test]
    fn a_computer_set_up_again_keeps_its_name_and_the_removed_one_takes_the_id() {
        let mut held = Computers::default();
        held.apply_read(Ok((
            listing(vec![
                row(PAIRED, "Studio", "unavailable"),
                row(LISTED, "Studio", "paired"),
            ]),
            Vec::new(),
        )));
        let expected = ["Studio \u{b7} 22222222", "Studio"];
        assert_eq!(labels(&held, &[PAIRED, LISTED]), expected);
        // The same while the inventory still has the old pairing.
        let mut gone = device(PAIRED, "computer", "Studio");
        gone.trust = Some("tombstoned".into());
        held.apply_devices(DeviceEvent::Snapshot(Inventory {
            devices: vec![gone, device(LISTED, "computer", "Studio")],
            ..Inventory::default()
        }));
        assert_eq!(labels(&held, &[PAIRED, LISTED]), expected);
    }

    #[test]
    fn a_rename_changes_the_labels_and_nothing_else_works_them_out_again() {
        let inventory = |name: &str| Inventory {
            fingerprint: Some(ME.into()),
            name: Some(name.into()),
            devices: vec![device(PAIRED, "computer", "Studio")],
            ..Inventory::default()
        };
        let mut held = Computers::default();
        held.apply_devices(DeviceEvent::Snapshot(inventory("Desk")));
        assert_eq!(labels(&held, &[ME, PAIRED]), ["Desk", "Studio"]);
        let first: *const Names = held.names();
        held.begin_read();
        held.begin_unpair(PAIRED);
        assert!(std::ptr::eq(first, held.names()));
        assert!(held.lists.names.get().is_some(), "still the ones made");
        held.apply_devices(DeviceEvent::Snapshot(inventory("Studio")));
        assert!(
            held.lists.names.get().is_none(),
            "made again at the next look"
        );
        assert_eq!(
            labels(&held, &[ME, PAIRED]),
            ["Studio \u{b7} 11111111", "Studio \u{b7} 22222222"]
        );
    }

    /// Birch is paired with this computer and the app isn't connected to it:
    /// only the read of both ids says which machine it is.
    #[test]
    fn a_machine_is_named_from_the_read_of_both_ids_and_follows_a_rename() {
        use crate::computer_labels::Machines;
        use crate::wire::computer_ids::Row;

        const MACHINE: &str = "22222222222222222222222222222222";
        const KEY: &str = "75877bb41d393b5fb8455ce60ecd8dda";
        const ME: [&str; 2] = [
            "11111111111111111111111111111111",
            "8faeadd8c23bc1ef227b41daafb525ba",
        ];
        let label = |lists: &Computers, machine: &str, sent: Option<&str>| {
            Machines::new(lists.names(), []).label(machine, sent)
        };
        let row = |machine: &str, fingerprint: &str, name: Option<&str>| Row {
            machine: machine.into(),
            fingerprint: fingerprint.into(),
            name: name.map(str::to_owned),
        };
        let ids = |name: Option<&str>| {
            Some(Ids {
                here: Some(row(ME[0], ME[1], Some("Willow"))),
                paired: vec![row(MACHINE, KEY, name)],
            })
        };
        let inventory = |name: Option<&str>| {
            Some(Inventory {
                name: Some("Willow".into()),
                devices: vec![Device {
                    fingerprint: KEY.into(),
                    name: name.map(str::to_owned),
                    class: "computer".into(),
                    trust: Some("verified".into()),
                    ..Device::default()
                }],
                ..Inventory::default()
            })
        };
        let mut held = Computers::default();
        assert_eq!(label(&held, MACHINE, None), None, "nothing is read yet");
        held.inventory = inventory(Some("Birch"));
        assert_eq!(label(&held, MACHINE, None), None, "which machine is it?");
        // The ids alone are enough, and name this computer once.
        held.inventory = None;
        held.ids = ids(Some("Birch"));
        assert_eq!(label(&held, MACHINE, None).as_deref(), Some("Birch"));
        assert_eq!(label(&held, ME[0], None).as_deref(), Some("Willow"));
        held.inventory = inventory(None);
        assert_eq!(label(&held, MACHINE, None).as_deref(), Some("Birch"));
        assert_eq!(label(&held, ME[0], None).as_deref(), Some("Willow"));
        // A rename shows in the inventory first.
        held.inventory = inventory(Some("Alder"));
        assert_eq!(label(&held, MACHINE, None).as_deref(), Some("Alder"));
        // Without a name there, the other module's stands.
        held.inventory = inventory(None);
        held.ids = ids(None);
        assert_eq!(label(&held, MACHINE, None), None);
        assert_eq!(
            label(&held, MACHINE, Some("Birch")).as_deref(),
            Some("Birch")
        );
        // Two of one name each carry the start of their pairing id.
        held.inventory = inventory(Some("willow"));
        assert_eq!(
            label(&held, MACHINE, None).as_deref(),
            Some("willow \u{b7} 75877bb4")
        );
    }

    #[test]
    fn the_inventory_names_this_computer_and_each_tunnel() {
        let notice = serde_json::to_vec(&case("devices_watch_first_notice")["notices"][0]).unwrap();
        let (inventory, unreadable) = inventory(&notice).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(
            inventory.fingerprint.as_deref(),
            Some("a0289810032eb417274eebc4a38e6899")
        );
        assert_eq!(inventory.name.as_deref(), Some("This Mac"));
        let device = &inventory.devices[0];
        assert_eq!(
            (
                device.class.as_str(),
                device.tunnel.as_str(),
                device.last_seen
            ),
            ("phone", "closed:not_running", None)
        );
    }

    #[test]
    fn computers_reads_inventory_with_or_without_a_recorded_pairing_status() {
        for (id, count) in [
            ("devices_pairing_granted_here", 1),
            ("devices_pairing_confirmed_both", 1),
            ("devices_pairing_legacy_unknown", 2),
        ] {
            let bytes = serde_json::to_vec(&case(id)["notices"][0]).unwrap();
            let (decoded, unreadable) = inventory(&bytes).unwrap();
            assert!(unreadable.is_empty(), "{id}: {unreadable:?}");
            assert_eq!(decoded.devices.len(), count, "{id}");
            assert_eq!(
                decoded.devices[0].platform.as_deref(),
                Some("linux"),
                "{id}"
            );
            assert!(
                decoded.devices[0]
                    .shares
                    .as_ref()
                    .unwrap()
                    .iter()
                    .any(|s| s.module == "entorhinal" && s.share == "hub-move" && s.enabled),
                "{id}"
            );
        }
    }

    fn hub_case(id: &str) -> Value {
        let cases: Value =
            serde_json::from_str(fixture!("hub-conflicts-vectors-v1.2/cases.json")).unwrap();
        cases.get(id).unwrap().clone()
    }

    /// The same three replies as Callosum sends them since it names the
    /// other hub.
    fn named_hub_case(id: &str) -> Value {
        let cases: Value =
            serde_json::from_str(fixture!("hub-conflicts-vectors-v1.2/cases-v1.1.json")).unwrap();
        cases.get(id).unwrap().clone()
    }

    const STUDIO: &str = "425ed4e4a36b30ea21b90e21c712c649";

    fn unmarked_inventory() -> Inventory {
        Inventory {
            fingerprint: Some("f05fcd1fe8d7be51f79bf91c6b7cf285".into()),
            name: None,
            devices: vec![Device {
                fingerprint: STUDIO.into(),
                name: Some("Studio".into()),
                platform: None,
                class: "computer".into(),
                trust: Some("verified".into()),
                tunnel: "away".into(),
                carrier: None,
                last_seen: None,
                shares: Some(Vec::new()),
                remote_pairing: None,
                vault_held: None,
                pairing_release_build: None,
                proof: None,
                hub_conflict: None,
                ..Device::default()
            }],
            unpaired_hub: None,
            hub: Some("f05fcd1fe8d7be51f79bf91c6b7cf285".into()),
            local_network_refused: false,
            ..Inventory::default()
        }
    }

    #[test]
    fn no_hub_conflict_leaves_the_inventory_unmarked() {
        let bytes = serde_json::to_vec(&hub_case("no_conflict")).unwrap();
        let (held, unreadable) = inventory(&bytes).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(held, unmarked_inventory());
    }

    #[test]
    fn hub_conflict_keeps_the_other_hub_on_studios_row() {
        let bytes = serde_json::to_vec(&hub_case("conflict")).unwrap();
        let (held, unreadable) = inventory(&bytes).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let [studio] = held.devices.as_slice() else {
            panic!("expected Studio to be the only paired computer");
        };
        assert_eq!(studio.fingerprint, STUDIO);
        assert_eq!(
            studio.hub_conflict,
            Some(HubConflict {
                their_hub_fingerprint: STUDIO.into(),
                their_hub_name: None,
            }),
            "Studio must keep the hub it announced"
        );
        assert_eq!(held.unpaired_hub, None);
    }

    /// Since tag `hub-conflicts-vectors-v1.2`, a computer's row can say when it
    /// joined the account. Which of two computers follows the other is
    /// decided by `ck hub join`, so the app reads the reply as before.
    #[test]
    fn a_hub_conflict_with_join_times_reads_as_one_without() {
        let cases: Value =
            serde_json::from_str(fixture!("hub-conflicts-vectors-v1.2/cases-v1.2.json")).unwrap();
        let bytes = serde_json::to_vec(&cases["conflict"]).unwrap();
        let (held, unreadable) = inventory(&bytes).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let in_conflict: Vec<_> = held
            .devices
            .iter()
            .filter(|device| device.hub_conflict.is_some())
            .map(|device| device.fingerprint.as_str())
            .collect();
        assert_eq!(held.devices.len(), 2);
        assert_eq!(in_conflict, [STUDIO]);
    }

    #[test]
    fn a_hub_conflict_names_the_other_hub_when_callosum_does() {
        let bytes = serde_json::to_vec(&named_hub_case("conflict")).unwrap();
        let (held, unreadable) = inventory(&bytes).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(
            held.devices[0].hub_conflict,
            Some(HubConflict {
                their_hub_fingerprint: STUDIO.into(),
                their_hub_name: Some("Studio".into()),
            })
        );

        // The other two replies are the v1.0 ones: nothing else changed.
        for id in ["no_conflict", "unpaired_hub"] {
            assert_eq!(named_hub_case(id), hub_case(id), "{id}");
        }
    }

    #[test]
    fn a_hub_name_that_is_blank_or_not_text_keeps_the_conflict() {
        for name in [serde_json::json!(42), Value::Null, serde_json::json!("  ")] {
            let mut reply = named_hub_case("conflict");
            reply["devices"][0]["hub_conflict"]["their_hub_name"] = name.clone();
            let (held, _) = inventory(&serde_json::to_vec(&reply).unwrap()).unwrap();
            assert_eq!(
                held.devices[0].hub_conflict,
                Some(HubConflict {
                    their_hub_fingerprint: STUDIO.into(),
                    their_hub_name: None,
                }),
                "{name}"
            );
        }
    }

    #[test]
    fn devices_watch_applies_and_clears_a_hub_conflict() {
        let mut state = Computers::default();
        let notice = serde_json::to_vec(&hub_case("conflict")).unwrap();
        state.apply_devices(device_notice(&notice).unwrap());
        let held = state.inventory.as_ref().unwrap();
        let mark = held.devices[0].hub_conflict.as_ref().unwrap();
        assert_eq!(mark.their_hub_fingerprint, STUDIO);

        let notice = serde_json::to_vec(&hub_case("no_conflict")).unwrap();
        state.apply_devices(device_notice(&notice).unwrap());
        assert_eq!(state.inventory, Some(unmarked_inventory()));
    }

    /// Callosum's sample reply with `member` as its `self.local_network`.
    fn network_reply(member: Option<Value>) -> Vec<u8> {
        let mut reply = hub_case("no_conflict");
        if let Some(member) = member {
            reply["self"]["local_network"] = member;
        }
        serde_json::to_vec(&reply).unwrap()
    }

    #[test]
    fn a_read_says_when_macos_refuses_the_local_network() {
        let refused = |member| {
            let (held, unreadable) = inventory(&network_reply(member)).unwrap();
            assert!(unreadable.is_empty(), "{unreadable:?}");
            let refused = held.local_network_refused;
            let rest = Inventory {
                local_network_refused: false,
                ..held
            };
            assert_eq!(rest, unmarked_inventory(), "the rest reads as before");
            refused
        };
        assert!(refused(Some("refused".into())));
        assert!(!refused(None));
        for other in [
            Value::Null,
            "allowed".into(),
            "Refused".into(),
            true.into(),
            serde_json::json!(1),
            serde_json::json!({"state": "refused"}),
            serde_json::json!(["refused"]),
        ] {
            assert!(!refused(Some(other.clone())), "{other}");
        }
    }

    #[test]
    fn a_local_network_name_only_goes_with_this_computers_refusal() {
        let samples: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/devices-local-network-v1.1/cases.json"
        ))
        .unwrap();
        let case = &samples["cases"][0];
        assert_eq!(case["name"], "refused_as_app");
        let mut reply = case["reply"].clone();
        let read = |reply: &Value| inventory(&serde_json::to_vec(reply).unwrap()).unwrap().0;
        assert_eq!(
            read(&reply).local_network_name.as_deref(),
            Some("Connected Devices")
        );
        reply["self"]["local_network"] = "allowed".into();
        assert_eq!(read(&reply).local_network_name, None);
        reply["self"]["local_network"] = "refused".into();
        for invalid in [
            Value::Null,
            Value::Bool(true),
            "  ".into(),
            "Network\nSettings".into(),
        ] {
            reply["self"]["local_network_name"] = invalid;
            assert_eq!(read(&reply).local_network_name, None);
        }
        reply["self"]["local_network_name"] = "é".repeat(101).into();
        assert_eq!(read(&reply).local_network_name, Some("é".repeat(100)));
    }

    /// Only what Callosum says of itself counts, not what stands elsewhere in
    /// its reply, such as on a paired computer.
    #[test]
    fn a_refusal_on_a_paired_computer_is_not_this_computers() {
        let mut reply = hub_case("no_conflict");
        reply["devices"][0]["local_network"] = "refused".into();
        reply["local_network"] = "refused".into();
        let (held, _) = inventory(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert!(!held.local_network_refused);
    }

    #[test]
    fn a_devices_watch_applies_and_clears_the_local_network_refusal() {
        let mut state = Computers::default();
        let mut takes =
            |member| state.apply_devices(device_notice(&network_reply(member)).unwrap());
        assert!(takes(Some("refused".into())), "it came");
        assert!(!takes(Some("refused".into())), "the same again");
        assert!(takes(None), "it went");
        assert_eq!(state.inventory, Some(unmarked_inventory()));
    }

    #[test]
    fn an_unpaired_hub_with_a_null_hub_keeps_the_paired_devices() {
        let reply = hub_case("unpaired_hub");
        assert_eq!(reply.get("hub"), Some(&Value::Null));
        let bytes = serde_json::to_vec(&reply).unwrap();
        let (held, unreadable) = inventory(&bytes).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(
            held,
            Inventory {
                unpaired_hub: Some(UnpairedHub {
                    fingerprint: "4113d54b0b611294b7f595b691c9db54".into(),
                    name: "Workshop".into(),
                    reason: None,
                }),
                hub: None,
                ..unmarked_inventory()
            }
        );
    }

    /// A recorded `callosum.devices_read` reply as the app reads it.
    fn read(reply: &Value) -> Inventory {
        let (held, unreadable) = inventory(&serde_json::to_vec(reply).unwrap()).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        held
    }

    #[test]
    fn an_unpaired_hub_says_why_it_is_not_paired() {
        let cases: Value =
            serde_json::from_str(fixture!("hub-conflicts-v1.3/cases-v1.3.json")).unwrap();
        for reason in ["never_paired", "unpaired", "removed"] {
            let held = read(&cases[reason]);
            assert_eq!(held.hub, None);
            let hub = held.unpaired_hub.unwrap();
            assert_eq!(
                (hub.name.as_str(), hub.reason.as_deref()),
                ("Workshop", Some(reason))
            );
        }
        // A reason that isn't text costs only the reason.
        let mut odd = cases["removed"].clone();
        odd["unpaired_hub"]["reason"] = serde_json::json!({"why": 1});
        assert_eq!(read(&odd).unpaired_hub.unwrap().reason, None);
    }

    #[test]
    fn this_computer_says_when_another_one_uses_its_identity() {
        let cases: Value =
            serde_json::from_str(fixture!("devices-identity-in-use-v1/cases.json")).unwrap();
        let mut reply = cases["cases"][0]["reply"].clone();
        assert!(read(&reply).identity_in_use_elsewhere);
        for other in [Value::Null, false.into(), "true".into(), 1.into()] {
            reply["self"]["identity_in_use_elsewhere"] = other;
            assert!(!read(&reply).identity_in_use_elsewhere);
        }
        assert!(!read(&hub_case("no_conflict")).identity_in_use_elsewhere);
    }

    #[test]
    fn a_computer_says_why_pairing_with_all_leaves_it_out() {
        let cases: Value =
            serde_json::from_str(fixture!("devices-batch-left-out-v1/cases.json")).unwrap();
        let held = read(&cases["cases"][0]["reply"]);
        assert_eq!(
            held.devices[0].batch_left_out.as_deref(),
            Some("older_version")
        );
        assert_eq!(
            read(&hub_case("no_conflict")).devices[0].batch_left_out,
            None
        );
    }

    #[test]
    fn unreadable_hub_marks_do_not_discard_the_device_or_inventory() {
        let mut reply = hub_case("conflict");
        reply["unpaired_hub"] = serde_json::json!({"fingerprint": "workshop", "name": 42});
        let mut other = hub_case("no_conflict")["devices"][0].clone();
        other["fingerprint"] = serde_json::json!("other");
        other["hub_conflict"] = serde_json::json!({"their_hub_fingerprint": false});
        let listed = reply["devices"].as_array_mut().unwrap();
        listed.push(other);
        listed.push(serde_json::json!({"fingerprint": "unreadable"}));

        let (held, unreadable) = inventory(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert_eq!(unreadable.len(), 1, "{unreadable:?}");
        let [studio, other] = held.devices.as_slice() else {
            panic!("expected both readable devices");
        };
        assert!(studio.hub_conflict.is_some());
        assert_eq!(other.fingerprint, "other");
        assert_eq!(other.hub_conflict, None);
        assert_eq!(held.unpaired_hub, None);
    }

    /// Callosum's tagged device rows (`remote-pairing-ops-vectors-v2.0`): a
    /// computer that may confirm phones and apps for this one, and a phone
    /// added from another computer whose vault use is held.
    #[test]
    fn the_tagged_device_rows_carry_remote_pairing_and_the_vault_hold() {
        let vectors: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/remote-pairing-ops-v2/ops.json"
        ))
        .unwrap();
        let case = vectors["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["id"] == "devices-read-computer-and-held-phone")
            .unwrap();
        let bytes = serde_json::to_vec(&case["outcome"]["reply"]).unwrap();
        let (inventory, unreadable) = inventory(&bytes).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let [computer, phone] = inventory.devices.as_slice() else {
            panic!("expected a computer and a phone");
        };
        assert_eq!(
            computer.remote_pairing,
            Some(RemotePairing {
                confirm_classes: vec!["phone".into(), "app".into()],
                confirmed_devices: vec!["80b46baa117fd1cda07a7a0f1e07e5a5".into()],
                one_app: false,
            })
        );
        assert_eq!(phone.vault_held, Some(true));
        assert_eq!(phone.pairing_release_build, Some(true));
        assert_eq!(phone.name.as_deref(), Some("phone"));
        assert_eq!(phone.platform.as_deref(), Some("ios"));
    }

    /// Only a phone that is paired now is said to have no proof.
    #[test]
    fn a_missing_word_on_a_phones_proof_counts_only_while_it_is_paired() {
        let read = |class: &str, trust: Option<&str>, said: Option<Value>| {
            let mut row = serde_json::json!({
                "fingerprint": "eedd883da0a9451593dc0a38e583fb77",
                "device_class": class, "tunnel": "dormant",
            });
            if let Some(trust) = trust {
                row["trust"] = trust.into();
            }
            if let Some(said) = said {
                row["pairing_release_build"] = said;
            }
            let bytes = serde_json::to_vec(&serde_json::json!({ "devices": [row] })).unwrap();
            inventory(&bytes).unwrap().0.devices[0].pairing_release_build
        };
        assert_eq!(read("phone", Some("verified"), None), Some(false));
        assert_eq!(
            read("phone", Some("verified"), Some(true.into())),
            Some(true)
        );
        assert_eq!(read("phone", Some("verified"), Some("yes".into())), None);
        for trust in [Some("tombstoned"), Some("suspended"), None] {
            assert_eq!(read("phone", trust, None), None, "{trust:?}");
        }
        for class in ["sim", "app", "computer", "unknown"] {
            assert_eq!(read(class, Some("verified"), None), None, "{class}");
        }
    }

    #[test]
    fn remote_pairing_inventory_preserves_presence() {
        let (inventory, unreadable) = inventory(br#"{"devices":[
            {"fingerprint":"cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd","device_class":"computer","tunnel":"established",
             "remote_pairing":{"confirm_classes":["phone","app"],"confirmed_devices":["eedd883da0a9451593dc0a38e583fb77"]}},
            {"fingerprint":"eedd883da0a9451593dc0a38e583fb77","device_class":"phone","tunnel":"dormant",
             "vault_held":true,"pairing_release_build":true},
            {"fingerprint":"0123456789abcdef0123456789abcdef","device_class":"phone","tunnel":"dormant"}
        ]}"#).unwrap();
        assert!(unreadable.is_empty());
        let [computer, held, older] = inventory.devices.as_slice() else {
            panic!("expected three devices");
        };
        assert_eq!(
            computer.remote_pairing,
            Some(RemotePairing {
                confirm_classes: vec!["phone".into(), "app".into()],
                confirmed_devices: vec!["eedd883da0a9451593dc0a38e583fb77".into()],
                one_app: false,
            })
        );
        assert_eq!(held.vault_held, Some(true));
        assert_eq!(held.pairing_release_build, Some(true));
        assert_eq!(older.remote_pairing, None);
        assert_eq!(older.vault_held, None);
        assert_eq!(older.pairing_release_build, None);
    }
}
