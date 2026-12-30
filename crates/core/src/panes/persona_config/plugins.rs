//! The plugins on the page of abilities: every plugin installed on
//! this computer, and whether the Alfonso may use it, as Service
//! Connections lists them. A switch the person changes only changes the
//! page's draft. Save sends, beside Prefrontal's batch of the page's other
//! changes, one `plugin_access.grant` for each plugin switched on
//! and one `plugin_access.revoke` for each switched off. Service Connections
//! handles the computer check. When the daemon recognizes this desktop
//! as the person's app, turning a plugin off needs no separate prompt.
//! A plugin whose call was refused keeps the state it had, and its row says
//! why; the rest of the save stands. A switch Service Connections confirmed
//! is over: the plugin stands as confirmed, not as a change, whatever an
//! older list says, until a list read after the answer shows what it is
//! now.
//!
//! Where Service Connections has a permission to sign for a plugin switched
//! on, one that counts on all of the person's computers, the person confirms
//! it in a dialog of this app first, and the grant carries what they signed
//! ([`Switch::signed`]). One that Service Connections couldn't take yet, or
//! whose answer was lost, is kept for as long as the page is open: Try again
//! on the plugin's row sends the same one, without another check.
//!
//! A plugin's title is the one the Catalog's row gives, then the service's name
//! in the catalog's open directory, where an entry names the package as its
//! plugin, then the name that Service Connections' list gives it, and
//! otherwise the package's short name. Its description and counts are the
//! catalog list's. A plugin that names its tools only once it connects has no
//! counts, and its row says nothing of its tools: only its description,
//! and that it is connected once it is.
//!
//! For a Fonso held on a paired computer, the section lists the plugins
//! installed on that computer, as its own Service Connections lists them
//! over the pairing, and Save switches them there. This computer's catalog
//! knows nothing of that computer's installs, so a row there has the name that
//! computer's list gives it, or the package's short name, as its title, no
//! description or counts, and no way into this computer's Catalog. The person
//! still confirms a switch on this computer, the device they are using.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::Check;
use crate::gate::Operation;
use crate::panes::details_dialog::elsewhere::ANOTHER_COMPUTER;
use crate::panes::lasting::NOT_PREPARED;
use crate::phrases::capitalized;
use crate::wire::agent_details::Request;
use crate::wire::cloud_catalog::browse::{Package, Plugin, short_name};
use crate::wire::cloud_catalog::directory::Directory;
use crate::wire::connections::{Connection, Overview};
use crate::wire::plugin_access::{self as wire, Access, Refusal, State};

/// What the section says before Service Connections' list has answered,
/// and for an Alfonso on another computer whose list can't be read now.
pub const NOT_READ_YET: &str = super::workers::NOT_READ_YET;
/// The counts of a plugin the catalog's list doesn't give them for.
const NO_COUNTS: &str = "Reads \u{2013} \u{b7} Changes \u{2013}";
/// What the row of a connected plugin says after its summary, where the
/// catalog's list gives no counts because its server names its tools.
const CONNECTED: &str = "Connected";

/// The kind of the operation one press on Save authorizes when it sends
/// plugin switches: its choice names every call the press sends, in order.
pub const SAVE_KIND: &str = "persona_config.save";

/// The paired computer a Fonso is on, by `name`, or "another computer"
/// when it has no name to show.
pub(super) fn computer(name: Option<&str>) -> &str {
    name.filter(|name| !name.trim().is_empty())
        .unwrap_or(ANOTHER_COMPUTER)
}

/// The same at the start of a sentence: "Another computer" when it has no
/// name. A name is the person's own and keeps its case.
fn computer_first(name: Option<&str>) -> String {
    match name.filter(|name| !name.trim().is_empty()) {
        Some(name) => name.to_owned(),
        None => capitalized(ANOTHER_COMPUTER),
    }
}

/// The line under a plugin switched on in the draft.
pub fn confirm_note(title: &str) -> String {
    format!("Saving asks you to verify it\u{2019}s you before {title} can be used.")
}

/// What a screen reader says of the arrow that opens a plugin in the
/// Catalog.
pub fn open_label(title: &str) -> String {
    format!("Open {title} in the Catalog")
}

/// "1 of 2 on": how many plugins are on in the draft, of those installed.
fn count(on: usize, of: usize) -> String {
    format!("{on} of {of} on")
}

/// Whether a plugin is on as Service Connections listed it; `None` for a
/// state this app doesn't know.
fn listed_on(access: &Access) -> Option<bool> {
    match access.state {
        State::Granted => Some(true),
        State::None => Some(false),
        State::Other => None,
    }
}

/// One plugin's switch as Save sends it: on is a grant, off a revoke.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Switch {
    pub package: String,
    pub on: bool,
    /// What the grant names of the local server behind the plugin, as the
    /// connections overview the person saw gave it. Always
    /// [`ServerDigest::None`] for a switch off: a revoke names no server.
    pub server: ServerDigest,
    /// The permission the person signed for it, in base64url, which the grant
    /// then carries in place of asking the person.
    pub signed: Option<String>,
}

impl Switch {
    /// The call that makes the switch for `agent`.
    pub fn request(&self, agent: &str) -> Request {
        if let Some(container) = self.signed.as_ref().filter(|_| self.on) {
            wire::grant_signed(agent, &self.package, container)
        } else if self.on {
            let digest = match &self.server {
                ServerDigest::Seen(digest) => Some(digest.as_str()),
                ServerDigest::None | ServerDigest::Unknown => None,
            };
            wire::grant(agent, &self.package, digest)
        } else {
            wire::revoke(agent, &self.package)
        }
    }

    /// Whether Save may send the switch. A grant for a local server's
    /// plugin whose digest the person never saw is held back: Service
    /// Connections would refuse it, and the row says the program can't be
    /// checked instead.
    pub fn sendable(&self) -> bool {
        self.server != ServerDigest::Unknown
    }

    /// The same switch with what the person signed for it, `container`.
    pub fn signed_with(self, container: String) -> Self {
        Self {
            signed: Some(container),
            ..self
        }
    }
}

/// Whether a signed permission that wasn't taken for `refusal` can go once
/// more as it is: nothing says that it doesn't count.
fn goes_again(refusal: &Refusal) -> bool {
    matches!(
        refusal,
        Refusal::NotYet | Refusal::Busy | Refusal::Unreached(_) | Refusal::Unknown(_)
    )
}

/// The scope of the packages Service Connections makes for servers the
/// person added themselves: a local server's plugin is always one, and so
/// is a plugin served from an address the person added.
const ADDED_SCOPE: &str = "@local/";

/// What a plugin's grant names of the local server behind it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ServerDigest {
    /// Nothing: the plugin is served from an address, or the switch turns
    /// it off.
    None,
    /// The digest of the local server's settings entry, as the connections
    /// overview the person saw named it.
    Seen(String),
    /// The plugin is, or may be, a local server's, and the overview the
    /// person saw gives no digest for it: no overview was read, its row
    /// names none, or the plugin is on another computer, whose overview
    /// this app doesn't read. Its grant is not sent.
    Unknown,
}

/// The servers behind the plugins, as a connections overview names them.
#[derive(Clone, Copy, Debug)]
pub struct Servers<'a> {
    /// The overview's connections; `None` before one has answered, or for
    /// plugins on another computer.
    connections: Option<&'a [Connection]>,
}

impl<'a> Servers<'a> {
    /// No overview: for plugins on another computer, or before this
    /// computer's overview has answered.
    pub const NONE: Servers<'static> = Servers { connections: None };

    /// The servers `overview` names; none without one.
    pub fn of(overview: Option<&'a Overview>) -> Self {
        Self {
            connections: overview.map(|overview| overview.connections.as_slice()),
        }
    }

    /// What a grant of `package` names. A plugin whose one connection is a
    /// local server names that row's digest. A plugin whose connections
    /// are all served from addresses names none. A plugin the person added
    /// (`@local/`) that no row describes, or whose local row is not its
    /// only one or has no digest, can't be checked. Any other plugin with
    /// no row, as a catalog plugin not yet connected, names none, as
    /// before local servers existed.
    pub fn digest(&self, package: &str) -> ServerDigest {
        let rows: Vec<&Connection> = self
            .connections
            .into_iter()
            .flatten()
            .filter(|row| row.plugin.as_deref() == Some(package))
            .collect();
        match rows.as_slice() {
            [] if package.starts_with(ADDED_SCOPE) => ServerDigest::Unknown,
            [row] if row.local() => row
                .server_digest
                .as_ref()
                .filter(|digest| !digest.is_empty())
                .map_or(ServerDigest::Unknown, |digest| {
                    ServerDigest::Seen(digest.clone())
                }),
            rows if rows.iter().any(|row| row.local()) => ServerDigest::Unknown,
            _ => ServerDigest::None,
        }
    }
}

/// What the page's plugin switches add to its foot and its Save.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PluginSave {
    /// How many plugins the person switched.
    pub changes: usize,
    /// A call for one is on its way.
    pub sending: bool,
}

/// What the answers to Save's calls confirmed, by plugin or ability, until
/// a read started after the answer shows it. A read already on its way when
/// the answer came may show what was before, however late it lands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Confirmed<T>(BTreeMap<String, (T, Option<u64>)>);

impl<T> Confirmed<T> {
    pub(super) const fn new() -> Self {
        Self(BTreeMap::new())
    }

    pub(super) fn get(&self, id: &str) -> Option<&T> {
        self.0.get(id).map(|(what, _)| what)
    }

    /// Holds `what` for `id`, confirmed when the last read started was
    /// number `started`. With `None`, no read can be told to be later, and
    /// it holds as long as the page does.
    pub(super) fn hold(&mut self, id: &str, what: T, started: Option<u64>) {
        self.0.insert(id.to_owned(), (what, started));
    }

    pub(super) fn forget(&mut self, id: &str) -> bool {
        self.0.remove(id).is_some()
    }

    /// Read number `read` landed, and shows `id` as it is now if it
    /// started after the answer. Says whether that let go of anything.
    pub(super) fn shown(&mut self, id: &str, read: u64) -> bool {
        let later = matches!(self.0.get(id), Some((_, Some(started))) if read > *started);
        later && self.forget(id)
    }

    /// The same for a read that shows them all.
    pub(super) fn all_shown(&mut self, read: u64) -> bool {
        let held = self.0.len();
        self.0
            .retain(|_, (_, started)| started.is_none_or(|started| read <= started));
        self.0.len() != held
    }
}

/// The person's plugin switches over Service Connections' last list, and
/// what Save's calls for them came to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Switches {
    /// The state the person picked, by package. One the plugin already has
    /// is no change.
    wanted: BTreeMap<String, bool>,
    /// Whether a plugin is on as its last accepted call left it.
    confirmed: Confirmed<bool>,
    /// The plugins whose call is on its way.
    sending: BTreeSet<String>,
    /// Why a plugin's last call didn't switch it, and whether it was to
    /// turn it on, until the person switches it again.
    refused: BTreeMap<String, (bool, Refusal)>,
    /// The signed switches that can go again as they are, each with the
    /// number of the last read of the list started by the time it came to
    /// nothing. The person's one check covers every try.
    kept: BTreeMap<String, (Switch, u64)>,
}

impl Switches {
    /// No switch made: what a page holds over a list it has made none on.
    pub const fn new() -> Self {
        Self {
            wanted: BTreeMap::new(),
            confirmed: Confirmed::new(),
            sending: BTreeSet::new(),
            refused: BTreeMap::new(),
            kept: BTreeMap::new(),
        }
    }

    /// Whether `access`'s plugin is on before anything the person switched
    /// since: as Service Connections confirmed its last switch, until a list
    /// read after that lands, and otherwise as listed. `None` where the list
    /// gives a state this app doesn't know.
    fn saved_on(&self, access: &Access) -> Option<bool> {
        let listed = listed_on(access)?;
        Some(
            self.confirmed
                .get(&access.package)
                .copied()
                .unwrap_or(listed),
        )
    }

    /// Whether `access`'s plugin is on in the draft; `None` for a state
    /// this app doesn't know.
    pub fn on(&self, access: &Access) -> Option<bool> {
        let saved = self.saved_on(access)?;
        Some(self.wanted.get(&access.package).copied().unwrap_or(saved))
    }

    /// Switches the plugin `package` of the list `read`. False when it
    /// can't change: it isn't listed, its state is one this app doesn't
    /// know, or a call for it is on its way.
    pub fn toggle(&mut self, read: &[Access], package: &str) -> bool {
        let Some(access) = read.iter().find(|access| access.package == package) else {
            return false;
        };
        let (Some(saved), Some(on)) = (self.saved_on(access), self.on(access)) else {
            return false;
        };
        if self.sending.contains(package) {
            return false;
        }
        if !on == saved {
            self.wanted.remove(package);
        } else {
            self.wanted.insert(package.to_owned(), !on);
        }
        // Why a signed one wasn't taken stays, with its Try again, behind
        // whatever the person switches meanwhile.
        if !self.kept.contains_key(package) {
            self.refused.remove(package);
        }
        true
    }

    /// The switches Save sends: each plugin of the list `read` the person
    /// switched, in the list's order. One Service Connections has confirmed
    /// is not among them, even while the list is still the one before it. A
    /// plugin switched on names what `servers` say of the server behind it.
    pub fn changes(&self, read: Option<&[Access]>, servers: Servers<'_>) -> Vec<Switch> {
        read.into_iter()
            .flatten()
            .filter_map(|access| {
                let wanted = *self.wanted.get(&access.package)?;
                (self.saved_on(access)? != wanted).then(|| Switch {
                    package: access.package.clone(),
                    on: wanted,
                    server: if wanted {
                        servers.digest(&access.package)
                    } else {
                        ServerDigest::None
                    },
                    signed: None,
                })
            })
            .collect()
    }

    /// What the switches add to the page's foot and Save, over `read`.
    pub fn pending(&self, read: Option<&[Access]>) -> PluginSave {
        PluginSave {
            changes: self.changes(read, Servers::NONE).len(),
            sending: !self.sending.is_empty(),
        }
    }

    /// Whether the last call for any plugin didn't switch it.
    pub fn refused(&self) -> bool {
        !self.refused.is_empty()
    }

    /// Whether any switch waits for Save or for its call's answer.
    pub fn holds(&self) -> bool {
        !self.wanted.is_empty() || self.sending()
    }

    /// Forgets every switch not saved yet, and why the last ones were
    /// refused. What a call confirmed stays, and so does one on its way.
    pub fn discard(&mut self) -> bool {
        let sending = &self.sending;
        let before = self.wanted.len() + self.refused.len();
        self.wanted.retain(|package, _| sending.contains(package));
        self.refused
            .retain(|package, _| self.kept.contains_key(package));
        before != self.wanted.len()
    }

    /// Save sent `switches`: each is on its way, and an earlier refusal of
    /// it no longer stands.
    pub fn start(&mut self, switches: &[Switch]) {
        for switch in switches {
            self.sending.insert(switch.package.clone());
            // A plugin whose signed permission can still go again keeps why
            // it hasn't, for when this Save doesn't go after all.
            if switch.signed.is_some() || !self.kept.contains_key(&switch.package) {
                self.refused.remove(&switch.package);
            }
        }
    }

    /// The switches `switches` don't go after all, and nothing was sent of
    /// them: each waits for Save again, as the person left it.
    pub fn take_back(&mut self, switches: &[Switch]) {
        for switch in switches {
            self.sending.remove(&switch.package);
        }
    }

    /// The signed switch of the plugin `package` that Try again sends; none
    /// while a call for it is on its way.
    pub fn kept(&self, package: &str) -> Option<&Switch> {
        let (switch, _) = self.kept.get(package)?;
        (!self.sending.contains(package)).then_some(switch)
    }

    /// Lets go of a signed switch whose answer was lost, or that couldn't be
    /// taken yet, once `list`, from a read started after that, says that the
    /// permission counts here: it can also have come by way of another
    /// computer. Says whether that let go of any.
    pub fn counted(&mut self, read: u64, list: &[Access]) -> bool {
        let counts: Vec<String> = list
            .iter()
            .filter(|access| access.shared && access.state == State::Granted)
            .map(|access| access.package.clone())
            .filter(|package| self.kept(package).is_some())
            .filter(|package| self.kept[package].1 < read)
            .collect();
        for package in &counts {
            self.kept.remove(package);
            self.refused.remove(package);
        }
        !counts.is_empty()
    }

    /// Save held `switch` back unsent, for `refusal`: the plugin keeps the
    /// state it had, and its row says why.
    pub fn hold_back(&mut self, switch: &Switch, refusal: Refusal) {
        self.start(std::slice::from_ref(switch));
        self.settle(switch, Err(refusal), None);
    }

    /// Takes what `switch`'s call came to, and says whether it switched the
    /// plugin; `None` when `switch` isn't on its way. `started` is the
    /// number of the last read of the list started by now: the plugin
    /// stands as confirmed until [`Self::listed`] is told of a later one. A
    /// plugin whose call didn't switch it keeps the state it had, and why
    /// stays for its row.
    pub fn finish_after(
        &mut self,
        switch: &Switch,
        result: Result<State, Refusal>,
        started: u64,
    ) -> Option<bool> {
        self.settle(switch, result, Some(started))
    }

    /// Read number `read` of the list landed. Each read's number is higher
    /// than that of any started before it. Every plugin whose switch was
    /// confirmed before that read started is as the list says from now on,
    /// even where the list says something else changed it since. A read that
    /// failed shows nothing and is not told here. Says whether that let go
    /// of anything.
    pub fn listed(&mut self, read: u64) -> bool {
        self.confirmed.all_shown(read)
    }

    fn settle(
        &mut self,
        switch: &Switch,
        result: Result<State, Refusal>,
        started: Option<u64>,
    ) -> Option<bool> {
        if !self.sending.remove(&switch.package) {
            return None;
        }
        let asked = if switch.on {
            State::Granted
        } else {
            State::None
        };
        let refusal = match result {
            Ok(state) if state == asked => {
                self.kept.remove(&switch.package);
                self.wanted.remove(&switch.package);
                self.confirmed.hold(&switch.package, switch.on, started);
                return Some(true);
            }
            Ok(_) => Refusal::Other,
            Err(refusal) => refusal,
        };
        self.wanted.remove(&switch.package);
        if switch.signed.is_some() {
            self.kept.remove(&switch.package);
            if goes_again(&refusal) {
                let kept = (switch.clone(), started.unwrap_or_default());
                self.kept.insert(switch.package.clone(), kept);
            }
        }
        self.refused
            .insert(switch.package.clone(), (switch.on, refusal));
        Some(false)
    }

    /// Whether `switches` are the only ones that are still to answer.
    pub fn wait_only_for(&self, switches: &[Switch]) -> bool {
        let waiting = switches.iter().map(|switch| &switch.package);
        waiting.collect::<BTreeSet<_>>() == self.sending.iter().collect()
    }

    /// Whether a call for any plugin is on its way.
    pub fn sending(&self) -> bool {
        !self.sending.is_empty()
    }
}

/// A switch's refusal, in words for the plugin's row. `on` says whether
/// the person asked to turn it on.
pub fn refusal_words(refusal: &Refusal, title: &str, on: bool) -> String {
    let stays = if on { "off" } else { "on" };
    match refusal {
        // A missing check, a failed check and an interrupted answer can
        // all carry the same refusal. None proves the prompt never appeared.
        Refusal::Declined | Refusal::CheckIncomplete => {
            format!("Verifying it\u{2019}s you didn\u{2019}t complete, so {title} stays {stays}.")
        }
        Refusal::NotInstalled => format!(
            "{title} isn\u{2019}t installed on this computer any more, so it stays {stays}."
        ),
        Refusal::InstallChanged => format!(
            "{title} changed in the meantime, so it stays {stays}. Save again to use it as it is now."
        ),
        Refusal::UnknownAgent => format!(
            "Service Connections doesn\u{2019}t know this Fonso yet, so {title} stays {stays}."
        ),
        Refusal::FleetUnavailable => format!(
            "Service Connections couldn\u{2019}t read your Fonsos just now, so {title} stays {stays}. Save again to try once more."
        ),
        Refusal::NotWritten => format!(
            "Service Connections couldn\u{2019}t save the change, so {title} stays {stays}."
        ),
        Refusal::NotAdmitted => format!(
            "This computer didn\u{2019}t let this app switch plugins, so {title} stays {stays}."
        ),
        Refusal::ServerChanged => format!(
            "The program behind {title} changed since you saw it, so it stays {stays}. Check it in the Catalog, then save again."
        ),
        Refusal::ServerUnchecked => format!(
            "This computer couldn\u{2019}t check the program behind {title}, so it stays {stays}. Save again in a moment."
        ),
        Refusal::Busy => crate::wire::BUSY_WRITE.to_owned(),
        Refusal::NotPrepared => format!("{NOT_PREPARED} {title} stays {stays}."),
        // The words of a plugin that was updated while its check was open.
        Refusal::GrantChanged => refusal_words(&Refusal::InstallChanged, title, on),
        Refusal::NotYet => {
            format!(
                "Service Connections can\u{2019}t take this yet, so {title} stays {stays} for now."
            )
        }
        Refusal::Other => format!("Service Connections refused, so {title} stays {stays}."),
        Refusal::Unreached(words) => format!("{words} {title} stays {stays}."),
        Refusal::Unknown(words) => format!("{words} Its switch shows what this computer has now."),
    }
}

/// A refusal of a switch sent to the paired computer named `name`, in words
/// for the plugin's row. Only the refusals that say where the plugin is
/// installed, or whose Service Connections turned the app away, name that
/// computer; the check itself still runs on this computer, the device the
/// person uses.
pub fn refusal_words_on(refusal: &Refusal, title: &str, on: bool, name: Option<&str>) -> String {
    let stays = if on { "off" } else { "on" };
    match refusal {
        Refusal::NotInstalled => format!(
            "{title} isn\u{2019}t installed on {} any more, so it stays {stays}.",
            computer(name)
        ),
        Refusal::NotAdmitted => format!(
            "{} didn\u{2019}t let this app switch plugins, so {title} stays {stays}.",
            computer_first(name)
        ),
        // This app reads no other computer's connections, so it never has
        // the digest of a program there to send.
        Refusal::ServerUnchecked => format!(
            "The program behind {title} on {} can\u{2019}t be checked from here, so it stays {stays}.",
            computer(name)
        ),
        other => refusal_words(other, title, on),
    }
}

/// The operation one press on Save authorizes, for `agent`: Prefrontal's
/// batch alone is its own operation, as it always was; with plugin
/// switches, one operation names every call's body, the batch first. A
/// switch Save holds back (see [`Switch::sendable`]) is no call. `None`
/// when there is nothing to send.
pub fn save_operation(
    agent: &str,
    configure: Option<&Request>,
    switches: &[Switch],
) -> Option<Operation> {
    let switches: Vec<&Switch> = switches.iter().filter(|switch| switch.sendable()).collect();
    if switches.is_empty() {
        return configure.map(Request::operation);
    }
    let calls: Vec<Value> = configure
        .cloned()
        .into_iter()
        .chain(switches.iter().map(|switch| switch.request(agent)))
        .map(|request| serde_json::from_slice(&request.body()).expect("a request is JSON"))
        .collect();
    Some(Operation {
        kind: SAVE_KIND,
        target: agent.to_owned(),
        choice: Value::Array(calls).to_string(),
    })
}

/// The name Service Connections' list gives a plugin, or its package's short
/// name where that names none.
fn own_title(access: &Access) -> String {
    let title = access.title.as_deref();
    title
        .unwrap_or_else(|| short_name(&access.package))
        .to_owned()
}

/// What the catalog says of the installed plugins.
pub struct Catalog<'a> {
    /// The catalog's package list; `None` before it has answered.
    pub packages: Option<&'a [Package]>,
    /// The open directory as last read; empty before it has.
    pub directory: &'a Directory,
    /// The packages whose connection works on this computer now.
    pub connected: &'a [&'a str],
}

impl Catalog<'_> {
    /// A plugin's title: the one its catalog row gives, then the directory's
    /// name for the service whose plugin it is, otherwise what Service
    /// Connections calls it.
    fn title(&self, access: &Access) -> String {
        let package = &access.package;
        if let Some(title) = self.known(package).and_then(|known| known.title.clone()) {
            return title;
        }
        self.directory
            .listed()
            .into_iter()
            .find(|entry| entry.plugin.as_ref() == Some(package))
            .map_or_else(|| own_title(access), |entry| entry.name.clone())
    }

    /// The catalog's row for `package`, once it has answered with one.
    fn known(&self, package: &str) -> Option<&Package> {
        self.packages
            .into_iter()
            .flatten()
            .find(|known| known.name == package)
    }

    /// An absent connector is different from one that names its tools only
    /// when it connects. Only the former gets dashes. The latter says
    /// whether it is connected, never that its tools are listed after that:
    /// this page lists no tools. `None` where that leaves nothing to say.
    fn line(&self, package: &str) -> Option<String> {
        match (self.summary(package), self.tools(package)) {
            (Some(summary), Some(tools)) => Some(format!("{summary} {tools}")),
            (summary, tools) => tools.or(summary),
        }
    }

    /// What the catalog says the plugin does.
    fn summary(&self, package: &str) -> Option<String> {
        self.known(package)
            .map(|known| known.summary.trim())
            .filter(|summary| !summary.is_empty())
            .map(str::to_owned)
    }

    fn tools(&self, package: &str) -> Option<String> {
        match self.known(package).and_then(|known| known.plugin) {
            Some(Plugin::Discovery { .. }) => self
                .connected
                .contains(&package)
                .then(|| CONNECTED.to_owned()),
            Some(plugin) => Some(crate::panes::catalog::plugin_line(plugin)),
            None => Some(NO_COUNTS.to_owned()),
        }
    }
}

/// One row of the section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginRow {
    pub package: String,
    pub title: String,
    /// The catalog's summary, if it has one, followed by the counts of its
    /// tools, dashes for counts the catalog doesn't give, or that it is
    /// connected; none where none of them says anything, and for a plugin
    /// on a paired computer, which this computer's catalog doesn't
    /// describe.
    pub line: Option<String>,
    /// The catalog's summary alone, where it gives one.
    pub summary: Option<String>,
    pub check: Check,
    /// Whether a press on the switch changes it.
    pub checkable: bool,
    /// Switched in the draft.
    pub changed: bool,
    /// Under the line while it is switched on in the draft: Save asks this
    /// computer to confirm.
    pub confirm: Option<String>,
    /// Why Save's call for it didn't switch it.
    pub refused: Option<String>,
    /// Whether the row has Try again, which sends what the person signed for
    /// it once more.
    pub again: bool,
    /// Whether the row has the arrow that opens the plugin in this
    /// computer's Catalog: only for a plugin installed here.
    pub opens: bool,
}

/// What the section's card holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    /// A line in place of the rows: not read yet, or why the read failed.
    Unread(String),
    /// No plugin is installed: the Catalog is where they come from.
    NoneInstalled,
    /// No plugin is installed on the paired computer the Fonso is on. This
    /// computer's Catalog installs nothing there.
    NoneThere,
    Rows(Vec<PluginRow>),
}

/// The section as drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// "1 of 2 on", once the list has answered with a plugin in it.
    pub count: Option<String>,
    pub body: Body,
}

/// Which computer's plugins the section lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'a> {
    /// This computer's, which the catalog describes.
    Here,
    /// The paired computer's that holds the Fonso, read over its own link.
    Paired {
        /// That computer's name, when it has one to show.
        name: Option<&'a str>,
        /// Whether a switch may change: the list was read over the link and
        /// offers that computer shares now, and those offers include both
        /// switches. A list from an earlier link or offers stays in sight
        /// with every switch held until a fresh one answers.
        switchable: bool,
    },
    /// Another computer whose list can't be read now: its link hasn't
    /// answered, the Fonso's place names no single paired computer, or
    /// that computer doesn't share the list.
    Elsewhere,
}

/// What the page reads its plugins from.
pub struct Read<'a> {
    /// Service Connections' last list for the Alfonso; `None` before one
    /// has answered.
    pub list: Option<&'a [Access]>,
    /// Why the last read failed, while it did.
    pub failed: Option<&'a str>,
    pub place: Place<'a>,
}

/// The section for the Alfonso's plugins as `read`, with the person's
/// `switches` on top.
pub fn section(read: &Read<'_>, catalog: &Catalog<'_>, switches: &Switches) -> Section {
    section_with_off(read, catalog, switches, None)
}

/// A separate mail limit can turn a tool off without changing its saved grant.
pub fn section_with_off(
    read: &Read<'_>,
    catalog: &Catalog<'_>,
    switches: &Switches,
    off: Option<&str>,
) -> Section {
    let unread = |words: &str| Section {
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
            Place::Paired { .. } => Body::NoneThere,
            Place::Here | Place::Elsewhere => Body::NoneInstalled,
        };
        return Section { count: None, body };
    }
    let rows: Vec<PluginRow> = list
        .iter()
        .map(|access| plugin_row(access, read.place, catalog, switches))
        .collect();
    let on = list
        .iter()
        .filter(|access| off != Some(access.package.as_str()) && switches.on(access) == Some(true))
        .count();
    Section {
        count: Some(count(on, list.len())),
        body: Body::Rows(rows),
    }
}

fn plugin_row(
    access: &Access,
    place: Place<'_>,
    catalog: &Catalog<'_>,
    switches: &Switches,
) -> PluginRow {
    let package = &access.package;
    let (title, line, summary, switchable) = match place {
        // This computer's catalog says nothing of another computer's
        // installs: that computer names the plugin, and nothing describes it.
        Place::Paired { switchable, .. } => (own_title(access), None, None, switchable),
        Place::Here | Place::Elsewhere => (
            catalog.title(access),
            catalog.line(package),
            catalog.summary(package),
            true,
        ),
    };
    let on = switches.on(access);
    let changed = on.is_some() && on != switches.saved_on(access);
    let kept = switches.kept.contains_key(package);
    let refused = switches
        .refused
        .get(package)
        .filter(|_| !(kept && changed))
        .map(|(asked, refusal)| match place {
            Place::Paired { name, .. } => refusal_words_on(refusal, &title, *asked, name),
            Place::Here | Place::Elsewhere => refusal_words(refusal, &title, *asked),
        });
    PluginRow {
        package: package.clone(),
        line,
        summary,
        check: match on {
            Some(true) => Check::On,
            Some(false) => Check::Off,
            None => Check::Greyed,
        },
        checkable: switchable && on.is_some() && !switches.sending.contains(package),
        changed,
        confirm: (changed && on == Some(true)).then(|| confirm_note(&title)),
        again: refused.is_some() && switches.kept(package).is_some(),
        refused,
        opens: place == Place::Here,
        title,
    }
}

#[cfg(test)]
mod tests;
