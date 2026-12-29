//! What basal says of an attempt to install a version of a flow, beside the
//! version that runs or before there is one.
//!
//! A first install's facts stand on the flow's own row, which waits in
//! `pending_approval`. An update's stand inside the row's `update_pending`,
//! while the row itself goes on describing the version that runs; an update
//! that ended loses that object and leaves only `install_decline_reason` on
//! the row. Each is read only from its own place, so the version that runs is
//! never taken for the one that failed.
//!
//! None of these facts can cost a row: one this app can't read is kept as
//! [`Sent::Unsupported`], which makes the attempt unclear and never gives it
//! a wait, a version or a key to add.
//!
//! The contract is basal's `test-vectors/flows-phone-v1-key-wait-pretag/` and
//! `flows-phone-v1-connect-needed-pretag/`, pinned at the tag
//! `flows-phone-v1.12`.

use serde_json::Value;

use super::{Flow, text};

/// A fact basal may leave out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Sent<T> {
    /// Left out, or null.
    #[default]
    Absent,
    Read(T),
    /// A word this app doesn't know, or a value of the wrong kind.
    Unsupported,
}

impl<T> Sent<T> {
    fn of(value: &Value, key: &str, read: impl FnOnce(&Value) -> Option<T>) -> Self {
        match value.get(key) {
            None | Some(Value::Null) => Self::Absent,
            Some(value) => read(value).map_or(Self::Unsupported, Self::Read),
        }
    }

    fn absent(&self) -> bool {
        matches!(self, Self::Absent)
    }
}

impl Sent<String> {
    fn words(value: &Value, key: &str) -> Self {
        Self::of(value, key, nonblank)
    }

    /// Whether this was sent and isn't `other`.
    fn differs(&self, other: &str) -> bool {
        match self {
            Self::Absent => false,
            Self::Read(words) => words != other,
            Self::Unsupported => true,
        }
    }
}

fn nonblank(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|words| !words.trim().is_empty())
        .map(str::to_owned)
}

/// Whether a row stands for an attempt alone, with no flow stored for it.
/// Only basal's own `projected` says so, never the row's state, wait,
/// decline or keeper.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Projected {
    #[default]
    No,
    Yes,
    /// Sent as something other than yes or no.
    Unsupported,
}

impl Projected {
    pub(super) fn of(value: &Value) -> Self {
        match value.get("projected") {
            None | Some(Value::Null | Value::Bool(false)) => Self::No,
            Some(Value::Bool(true)) => Self::Yes,
            Some(_) => Self::Unsupported,
        }
    }
}

/// What an attempt waits for, as `waiting_on` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WaitingOn {
    Keys,
}

/// Why an update waits with no card to answer, as its `code` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UpdateCode {
    /// It needs a key picked from the vault.
    VaultChoice,
}

/// Why an approved version was not installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decline {
    /// Access to a key it needs ended, or was refused.
    KeysEnded,
    /// The time to get access to its keys ran out.
    KeysDeadlineElapsed,
}

impl Decline {
    /// The reason basal names `word`, when it is about an attempt's keys.
    pub fn named(word: &str) -> Option<Self> {
        match word {
            "keys_ended" => Some(Self::KeysEnded),
            "keys_deadline_elapsed" => Some(Self::KeysDeadlineElapsed),
            _ => None,
        }
    }
}

/// The attempt a connection was asked for in, as the connection's own item
/// names it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Asker {
    install_id: String,
    version: u64,
    code_hash: String,
}

/// One connection an attempt still needs a key for.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Connection {
    vault: String,
    connect_ref: String,
    provider: String,
    name: Option<String>,
    expires_at_ms: i64,
    asker: Asker,
}

impl Connection {
    fn of(value: &Value) -> Option<Self> {
        let words = |value: &Value, key: &str| value.get(key).and_then(nonblank);
        let install = value.get("install")?;
        Some(Self {
            vault: words(value, "vault")?,
            connect_ref: words(value, "connect_ref")?,
            provider: words(value, "provider")?,
            // A connection may go without a name, or have a blank one.
            name: match value.get("name") {
                None | Some(Value::Null) => None,
                Some(name) => Some(name.as_str()?.to_owned()),
            },
            expires_at_ms: value.get("expires_at_ms")?.as_i64()?,
            asker: Asker {
                install_id: words(install, "flow_install_id")?,
                version: install.get("flow_version")?.as_u64()?,
                code_hash: words(install, "flow_code_hash")?,
            },
        })
    }
}

/// An attempt's wait for its keys, read from where the attempt stands: the
/// row, or its `update_pending`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Wait {
    waiting_on: Sent<WaitingOn>,
    /// The connections with no key yet; none for an item this app can't
    /// read.
    connect_needed: Sent<Vec<Option<Connection>>>,
    /// The attempt's own install id and code hash, which basal doesn't send
    /// today: the connections must agree with them when it does.
    install_id: Sent<String>,
    code_hash: Sent<String>,
}

impl Wait {
    fn of(value: &Value) -> Self {
        Self {
            waiting_on: Sent::of(value, "waiting_on", |value| {
                (value.as_str()? == "keys").then_some(WaitingOn::Keys)
            }),
            connect_needed: Sent::of(value, "connect_needed", |value| {
                Some(value.as_array()?.iter().map(Connection::of).collect())
            }),
            install_id: Self::own(value, "flow_install_id"),
            code_hash: Self::own(value, "flow_code_hash"),
        }
    }

    /// One of the attempt's own ids: beside its wait, or in an `install` of
    /// its own as each connection has.
    fn own(value: &Value, key: &str) -> Sent<String> {
        match (Sent::words(value, key), value.get("install")) {
            (Sent::Absent, Some(install)) => Sent::words(install, key),
            (sent, _) => sent,
        }
    }

    /// Whether the attempt asks for connections, readable or not. An empty
    /// list asks for none.
    fn asks_connections(&self) -> bool {
        match &self.connect_needed {
            Sent::Absent => false,
            Sent::Read(items) => !items.is_empty(),
            Sent::Unsupported => true,
        }
    }

    /// Whether any connection this app can read names another attempt than
    /// the others do, or than the attempt it stands in, whose version is
    /// `version` when that can be read.
    fn contradicts(&self, version: Option<u64>) -> bool {
        let Sent::Read(items) = &self.connect_needed else {
            return false;
        };
        let mut askers = items.iter().flatten().map(|item| &item.asker);
        let Some(first) = askers.next() else {
            return false;
        };
        askers.any(|asker| asker != first)
            || version.is_some_and(|version| version != first.version)
            || self.install_id.differs(&first.install_id)
            || self.code_hash.differs(&first.code_hash)
    }

    /// The connections a key can be added for. One item this app can't read
    /// leaves none, since the items can't be shown to agree, and a reference
    /// listed twice names no one connection.
    fn connections(&self) -> Vec<&Connection> {
        let Sent::Read(items) = &self.connect_needed else {
            return Vec::new();
        };
        let Some(items) = items.iter().map(Option::as_ref).collect::<Option<Vec<_>>>() else {
            return Vec::new();
        };
        let named = |reference: &str| {
            items
                .iter()
                .filter(|item| item.connect_ref == reference)
                .count()
        };
        items
            .iter()
            .copied()
            .filter(|item| named(&item.connect_ref) == 1)
            .collect()
    }
}

/// A new version that waits while the one before it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingUpdate {
    version: Option<u64>,
    card: Sent<String>,
    code: Sent<UpdateCode>,
    wait: Wait,
}

impl PendingUpdate {
    fn of(value: &Value) -> Option<Self> {
        value.as_object()?;
        Some(Self {
            version: value.get("version").and_then(Value::as_u64),
            card: Sent::words(value, "card_id"),
            code: Sent::of(value, "code", |value| {
                (value.as_str()? == "secret_vault_choice_required")
                    .then_some(UpdateCode::VaultChoice)
            }),
            wait: Wait::of(value),
        })
    }

    fn stands(&self) -> Update {
        let Some(version) = self.version else {
            return Update::Unclear;
        };
        match (&self.wait.waiting_on, &self.code, &self.card) {
            (Sent::Read(WaitingOn::Keys), Sent::Absent, _)
                if !self.wait.contradicts(Some(version)) =>
            {
                Update::WaitingForKeys(version)
            }
            (Sent::Absent, _, _) if self.wait.asks_connections() => Update::Unclear,
            (Sent::Absent, Sent::Absent, Sent::Read(_)) => Update::WaitingForApproval(version),
            (Sent::Absent, Sent::Read(UpdateCode::VaultChoice), Sent::Absent) => {
                Update::NeedsVaultKey(version)
            }
            _ => Update::Unclear,
        }
    }
}

/// What an overview row says of an attempt, kept as it was sent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attempt {
    pub(super) projected: Projected,
    declined: Sent<Decline>,
    wait: Wait,
    update: Sent<PendingUpdate>,
    /// Another row of the same reply names this flow too, whether or not
    /// this app can read it. Which one is right can't be told.
    pub(super) repeated: bool,
}

impl Attempt {
    pub(super) fn of(value: &Value) -> Self {
        Self {
            projected: Projected::of(value),
            declined: Sent::of(value, "install_decline_reason", |value| {
                Decline::named(value.as_str()?)
            }),
            wait: Wait::of(value),
            update: Sent::of(value, "update_pending", PendingUpdate::of),
            repeated: false,
        }
    }
}

/// How the first install of a flow stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstAttempt {
    /// The person has yet to answer its card.
    WaitingForApproval,
    /// Approved, and waiting for access to its keys.
    WaitingForKeys,
    Declined(Decline),
    /// A copy something keeps in place has no version, and nothing says why.
    /// It asks for no approval that can be answered.
    NoVersion,
    /// What basal says of it is contradictory, or not known to this app.
    Unclear,
}

/// How an update stands beside the version that runs. The number is always
/// the waiting version, as its own object gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Update {
    WaitingForApproval(u64),
    WaitingForKeys(u64),
    /// It can't start until a key is picked from the vault; no card asks.
    NeedsVaultKey(u64),
    /// It was not installed. Basal doesn't say which version that was.
    Declined(Decline),
    /// What basal says of it is contradictory, or not known to this app.
    Unclear,
}

/// The one key an attempt asks for: everything that names it. Two that
/// differ in any part are different requests, whatever they read as.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyTarget {
    /// The vault the request was filed with, such as "fed-computer:…".
    pub vault: String,
    pub connect_ref: String,
    pub provider: String,
    /// The connection's name as basal sent it, which may be blank.
    pub name: Option<String>,
    /// The first moment, in milliseconds since the Unix epoch, a key can no
    /// longer be added.
    pub expires_at_ms: i64,
    pub flow_id: String,
    pub install_id: String,
    pub version: u64,
    pub code_hash: String,
}

/// Which attempt of a flow asks for a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AskedBy {
    FirstInstall,
    Update,
}

/// A key the person can add, and where basal lists it. The same key listed
/// by the other kind of attempt is asked for anew.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyNeeded {
    pub by: AskedBy,
    pub key: KeyTarget,
}

impl Flow {
    /// Whether a move stopped the flow and it no longer waits for an answer.
    pub fn move_stopped(&self) -> bool {
        let Some((Some(by), reason)) = &self.disabled else {
            return false;
        };
        by == "move"
            && match self.disabled_code.as_deref() {
                Some(code) => !matches!(code, "waits_for_card" | "waits_for_key"),
                None => reason.as_deref() != Some("moved_pending_approval"),
            }
    }

    /// Whether basal stores this flow, so it may be read in full and turned
    /// off or uninstalled as its kind allows. A row that stands for an
    /// attempt alone has only what the overview says of it, and one whose
    /// `projected` this app can't read is given nothing more either.
    pub fn stored(&self) -> bool {
        self.attempt.projected == Projected::No
    }

    /// Whether basal lists this row for a first install it stores no flow
    /// for.
    pub fn projected(&self) -> bool {
        self.attempt.projected == Projected::Yes
    }

    /// How this flow's first install stands; none for a flow with a version
    /// installed.
    pub fn first_attempt(&self) -> Option<FirstAttempt> {
        let at = &self.attempt;
        let pending = self.state == "pending_approval";
        if pending && self.move_stopped() {
            return None;
        }
        if pending && self.disabled.as_ref().and_then(|(by, _)| by.as_deref()) == Some("move") {
            match self.disabled_code.as_deref() {
                Some("waits_for_key") => return Some(FirstAttempt::WaitingForKeys),
                Some("waits_for_card") => return Some(FirstAttempt::WaitingForApproval),
                _ => {}
            }
        }
        match at.projected {
            Projected::No if !pending => return None,
            Projected::Yes if pending => {}
            Projected::No => {}
            _ => return Some(FirstAttempt::Unclear),
        }
        // Nothing runs yet for an update to follow.
        if !at.update.absent() {
            return Some(FirstAttempt::Unclear);
        }
        let asks = at.wait.asks_connections();
        Some(match (&at.declined, &at.wait.waiting_on) {
            (Sent::Read(reason), Sent::Absent) if !asks => FirstAttempt::Declined(*reason),
            (Sent::Absent, Sent::Read(WaitingOn::Keys)) if !at.wait.contradicts(self.version) => {
                FirstAttempt::WaitingForKeys
            }
            (Sent::Absent, Sent::Absent) if !asks => {
                let kept = self.stored() && self.display.managed_by.is_some();
                if kept && self.version.is_none() {
                    FirstAttempt::NoVersion
                } else {
                    FirstAttempt::WaitingForApproval
                }
            }
            _ => FirstAttempt::Unclear,
        })
    }

    /// How an update stands beside the version that runs, if basal says
    /// anything of one.
    pub fn update(&self) -> Option<Update> {
        // Resume after a restore marks its row as an attempt does, and it asks
        // for the version that is there, not for a new one.
        if !self.stored()
            || self.resume.is_some()
            || matches!(self.state.as_str(), "pending_approval" | "removed")
        {
            return None;
        }
        let at = &self.attempt;
        // A wait on the row itself is a first install's, which this isn't.
        let misplaced = !at.wait.waiting_on.absent() || at.wait.asks_connections();
        match (&at.declined, &at.update) {
            (Sent::Absent, Sent::Absent) => misplaced.then_some(Update::Unclear),
            _ if misplaced => Some(Update::Unclear),
            (Sent::Read(reason), Sent::Absent) => Some(Update::Declined(*reason)),
            (Sent::Absent, Sent::Read(pending)) => Some(pending.stands()),
            _ => Some(Update::Unclear),
        }
    }

    /// The keys this flow's attempt waits for that the person could add, in
    /// basal's order, whatever the time. A stored flow's first install lists
    /// none: only a row that stands for the attempt alone does.
    pub(super) fn keys_asked(&self) -> Vec<KeyNeeded> {
        let at = &self.attempt;
        if at.repeated {
            return Vec::new();
        }
        let (by, wait, version) = if self.projected() {
            match (self.first_attempt(), self.version) {
                (Some(FirstAttempt::WaitingForKeys), Some(version)) => {
                    (AskedBy::FirstInstall, &at.wait, version)
                }
                _ => return Vec::new(),
            }
        } else {
            match (self.update(), &at.update) {
                (Some(Update::WaitingForKeys(version)), Sent::Read(pending)) => {
                    (AskedBy::Update, &pending.wait, version)
                }
                _ => return Vec::new(),
            }
        };
        wait.connections()
            .into_iter()
            .map(|item| KeyNeeded {
                by,
                key: KeyTarget {
                    vault: item.vault.clone(),
                    connect_ref: item.connect_ref.clone(),
                    provider: item.provider.clone(),
                    name: item.name.clone(),
                    expires_at_ms: item.expires_at_ms,
                    flow_id: self.id.clone(),
                    install_id: item.asker.install_id.clone(),
                    version,
                    code_hash: item.asker.code_hash.clone(),
                },
            })
            .collect()
    }
}

/// Marks each flow whose id `rows`, the reply's rows as sent, holds more
/// than once: a row this app can't read counts as much as one it can.
pub(super) fn mark_repeated(flows: &mut [Flow], rows: &[Value]) {
    let mut named = std::collections::HashMap::<String, usize>::new();
    for id in rows.iter().filter_map(|row| text(row, "flow_id")) {
        *named.entry(id).or_default() += 1;
    }
    for flow in flows {
        flow.attempt.repeated = named.get(&flow.id).is_some_and(|times| *times > 1);
    }
}

#[cfg(test)]
mod tests;
