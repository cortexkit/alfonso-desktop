//! The standing permissions the person gave on this computer, such as an
//! agent using an app or a site, from cingulate, and revoking one.
//!
//! `permissions.list_all {since_version?}` gathers every grant from the
//! modules that hold them, one entry per module: `ok` with its grants, or
//! `unreachable` or `unsupported` with none, which is never an empty list.
//! An `unreachable` entry may give the rows it last held apart, as
//! [`LastRead`].
//! Sending the last `version` back answers `{unchanged: true}` when nothing
//! moved, so the app reads it often for little. Cingulate has no push for
//! it: the app reads it when the list shows and again every [`REREAD`] while
//! it shows.
//!
//! `permissions.revoke {module, id}` asks the module to end one grant.
//! Cingulate handles this computer's check before forwarding the request. Its
//! outcome is `revoked`, `stopping` (work running under the grant is being
//! ended), `already_gone`, `module_unreachable`, which leaves it unknown
//! whether the grant ended, `pending` (cingulate saved the revoke and
//! applies it as soon as the module holding the grant can take it), or
//! `refused` with a code. A `pending` answer can say in a `message` of its
//! own what the removal still waits for, such as an email already handed to
//! Apple Mail; the page then shows that line in place of its usual one. So
//! can `revoked` and `stopping`, when the removal did more than end that one
//! grant ([`Revoke::RevokedSaying`]).
//! While a saved revoke waits, the list marks its grant's row with
//! `revoke_pending`. Whatever the outcome, the app reads the list again and
//! keeps a row until a read stops listing it; it never sends a revoke again
//! on its own.
//!
//! A grant may be held by an agent, a worker of one, an installed flow
//! version, everyone in one project folder, the person, or a holder this
//! app does not recognize, which is kept and shown by its kind, never as
//! the person's. Cingulate serves both operations to this
//! app's local connection. The contract is Approvals'
//! [permissions-v1.md](https://github.com/cortexkit/cingulate), pinned by its
//! `permissions-project-holder-v1` vectors.
//!
//! A grant approved for several computers at once is a shared row
//! ([`Shared`]), removed with the scoped form of `permissions.revoke`
//! ([`send_scoped_revoke`]) and never with the single-target form above.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, call_options, request};

/// A shortcut or a press drawn before the row changed must not send a
/// second removal. Only a refusal or a lost answer leaves a retry to make.
/// The single-target removal never names a shared row, nor a row that
/// shares its module and id with another when one of them is shared. A row
/// of a module that can't be reached counts as listed: the service keeps its
/// removal until the module can take it.
pub fn revocable(held: &Permissions, grant: &Grant) -> bool {
    grant.ordinary()
        && !grant.revoke_pending
        && matches!(
            held.revoke_of(grant),
            None | Some(Revoke::Refused(_) | Revoke::CheckNotCompleted | Revoke::Unknown)
        )
        && held.inventory.as_ref().is_some_and(|inventory| {
            !inventory.module_omitted(&grant.module) && inventory.shown().any(|row| row == grant)
        })
}

#[cfg(test)]
mod catalog_state_tests;
#[cfg(test)]
mod change_tests;
mod email;
mod last_read;
mod links;
#[cfg(test)]
mod message_tests;
#[cfg(any(test, feature = "test-support"))]
pub mod recorded;
mod removal;
mod scoped;
#[cfg(test)]
mod secret_fleet;
mod shared;
mod starting;
#[cfg(test)]
mod went_back_tests;

pub use email::{EmailAccount, EmailRecipients, EmailScope};
pub use last_read::LastRead;
pub use links::Dependent;
pub use removal::{OtherRecord, Progress, RemovalWord};
pub use scoped::{
    Scoped, ScopedRefusal, scoped_revoke_outcome, scoped_revoke_params, send_scoped_revoke,
};
pub use shared::{
    Computer, Flaw, Identity, Record, Removal, RemovalScope, Removing, Shared, State,
};

/// The shortest time between two reads the pane asks for; a revoke reads
/// the list again at once.
pub const REREAD: Duration = Duration::from_secs(10);

/// The same for the list of a paired computer, which is read over that
/// computer's link and can take it seconds to gather.
pub const REREAD_THERE: Duration = Duration::from_secs(30);

/// What a revoke reports when the app has no connection to send it through.
pub const NO_LINK: &str = super::reconnect::THERE_IS_NO_LINK;

/// Who holds a grant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holder {
    /// An agent, by its id. `workers` is the row's `holder.workers`: the
    /// grant covers the agent's workers as well as the agent itself, and so
    /// is a different permission from one the agent holds alone. A row
    /// without it covers the agent alone.
    Agent {
        id: String,
        workers: bool,
    },
    /// A worker, by the agent it works for.
    Worker(String),
    Flow {
        id: String,
        version: u64,
    },
    /// The person.
    Operator,
    /// All local Alfonsos, not any one individual Alfonso.
    Any {
        label: Option<String>,
    },
    /// Everyone working in one project folder: the folder, and the name
    /// the permissions module gives it, when it gives one. Such a row
    /// carries no agent, and is listed only outside one Alfonso's group.
    Project {
        root: String,
        label: Option<String>,
    },
    /// A module, by its id, with the name the permissions module gives it
    /// from the module's own declared name, when it declared one.
    Module {
        id: String,
        label: Option<String>,
    },
    /// A module the person installed, with an optional self-reported name.
    InstalledModule {
        id: String,
        label: Option<String>,
    },
    /// Something enrolled, such as a device, by its name, with the name the
    /// person approved at enrolment, when there is one.
    Enrolled {
        name: String,
        label: Option<String>,
    },
    /// A paired computer's program calling this one: by its pairing, how
    /// the grant picks among that computer's programs, and the program it
    /// names when it names one, with the permissions module's name for it,
    /// such as "Juniper · Sage". The claim is kept as sent, so two claims
    /// stay apart, except for the program's display name (`agent_name`,
    /// `flow_name`): a program can be renamed and stay the same caller, and
    /// older grants carry no name.
    Federated {
        pairing: String,
        selector: String,
        claim: Option<String>,
        label: Option<String>,
    },
    /// A holder this app cannot place: a kind it does not recognize, or a
    /// known kind missing what names it. Keeps the kind as sent, empty when
    /// none was, and the name the permissions module gave it, if any.
    Other {
        kind: String,
        label: Option<String>,
    },
}

/// What a row does for its holder. A paired computer's program can hold a
/// standing denial beside its grants: the person's lasting "don't allow".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Access granted: a row without `effect`, as every row was before
    /// denials.
    Allow,
    /// Refused (`effect: "deny"`). Revoking it means the person is asked
    /// again; it never becomes a grant.
    Deny,
    /// An `effect` this app doesn't know, kept as sent. It is never shown as
    /// access granted.
    Unknown(String),
}

/// A rule's wire scope, separate from the human-readable scope label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScopeKind {
    TargetRule,
    ActionRule,
    /// One kind of change in one calendar, contact group or list, always
    /// allowed: `subject_label` names the kind and `scope_label` the place.
    AbilityChange,
    /// An email rule still names a revocable grant when its details cannot be read.
    Email(Option<Box<EmailScope>>),
    /// Keeps unrecognized scopes as sent, without treating them as known rules.
    Unknown(Value),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub id: String,
    /// The service the permission is for, not the module that enforces it.
    pub service: Option<String>,
    /// Only the catalog id, never a service name, identifies a plugin logo.
    pub plugin: Option<String>,
    /// A link within one provider's answer. It never authorizes another write.
    pub ends_with_row: Option<String>,
    /// Also part of equality: a changed set requires another review.
    pub dependents: Vec<Dependent>,
    /// The module that enforces it and answers its revoke.
    pub module: String,
    /// What it covers, as a name: "TextEdit", "Whole computer".
    pub subject: String,
    /// What it covers, in a phrase: "the app TextEdit".
    pub scope: String,
    /// What will change after removal, in the provider's plain words.
    pub removal_note: Option<String>,
    /// Why what was allowed doesn't work now though its module runs, in the
    /// provider's plain words. Shown as they are.
    pub problem: Option<String>,
    /// `None` when the provider did not send a scope token.
    pub scope_kind: Option<ScopeKind>,
    /// The originating approval card, when the provider names one.
    pub card_ref: Option<String>,
    pub holder: Holder,
    pub effect: Effect,
    pub granted_at: i64,
    /// None for a grant that lasts until revoked, or for a flow's, which
    /// lasts while that flow version is installed.
    pub expires_at: Option<i64>,
    /// It also ends as soon as its holder ends, such as a worker's grant
    /// that ends with that worker, whether or not it has an expiry.
    pub ends_with_holder: bool,
    /// A revoke of it is saved and waits until the module that holds it
    /// can take it, so no second revoke is offered meanwhile.
    pub revoke_pending: bool,
    /// What the list says of a row shared across computers; none for an
    /// ordinary row.
    pub shared: Option<Shared>,
    /// It doesn't count on this computer until the person confirms it here.
    /// Only a shared row waits.
    pub waiting: bool,
    /// The id of the same module's row whose "no" stops this permission
    /// completely, as the list says.
    pub stopped_by: Option<String>,
    /// The row's sentence, for a line on another row that leads here; none
    /// while the list gives none.
    pub line: Option<String>,
    /// The provider and id also name another row. Covers collisions involving
    /// a shared row, or an ordinary Plexus email grant and a skipped row.
    pub aliased: bool,
    pub danger: bool,
    /// The HTTP methods it is limited to, when it is limited by method.
    pub methods: Vec<String>,
}

/// A module that could not be read, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    pub module: String,
    /// "unreachable", "unsupported", or a status this app does not
    /// recognize, empty when none was sent.
    pub status: String,
}

/// A restore can bring back permissions that were revoked after the backup.
/// A second restore can keep the same backup date but replaces the notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Restored {
    pub to_ms: u64,
    pub noticed_at_ms: u64,
}

impl Restored {
    /// Two restores can name the same backup date. Only the time of the
    /// notice distinguishes which one the person saw.
    pub fn seen_params(self) -> Value {
        serde_json::json!({"noticed_at_ms": self.noticed_at_ms})
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub grants: Vec<Grant>,
    pub missing: Vec<Missing>,
    /// The rows of a missing module as it was last read, where the list
    /// gives them, in the list's order. They show nothing of what became of
    /// a removal, so they are never among `grants`.
    pub last_read: Vec<LastRead>,
    /// A module left out permissions it couldn't read. None of those is in
    /// force until they can be read, and nothing says how many there are.
    pub incomplete: bool,
    /// The computer's module directory itself wasn't complete.
    pub catalog_incomplete: bool,
    /// Modules actually named in this reply, including ones with no rows.
    pub named_modules: HashSet<String>,
    /// Omitted by older services or once the notice has been acknowledged.
    pub restored: Option<Restored>,
    pub version: String,
}

impl Inventory {
    /// The incomplete reply said nothing about this module, even if its old
    /// rows are still shown.
    pub fn module_omitted(&self, module: &str) -> bool {
        self.catalog_incomplete && !self.named_modules.contains(module)
    }

    /// Checks the revoke address against the computer's whole inventory, not
    /// just the rows shown or eligible to revoke. A module that couldn't be
    /// read now proves nothing of its ids, whatever it listed before.
    pub fn has_unique_grant_id(&self, module: &str, id: &str) -> bool {
        let mut matches = self
            .grants
            .iter()
            .filter(|grant| grant.module == module && grant.id == id);
        matches.next().is_some_and(|grant| !grant.aliased) && matches.next().is_none()
    }
}

pub fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn holder(value: &Value) -> Holder {
    let kind = text(value, "kind").unwrap_or_default();
    let unplaced = |kind: String| Holder::Other {
        kind,
        label: text(value, "label"),
    };
    match kind.as_str() {
        "agent" => text(value, "agent_id").map_or_else(
            || unplaced(kind),
            |id| Holder::Agent {
                id,
                workers: value.get("workers").and_then(Value::as_bool) == Some(true),
            },
        ),
        "worker" => text(value, "agent_id").map_or_else(|| unplaced(kind), Holder::Worker),
        "flow" => match (
            text(value, "flow_id"),
            value.get("flow_version").and_then(Value::as_u64),
        ) {
            (Some(id), Some(version)) => Holder::Flow { id, version },
            _ => unplaced(kind),
        },
        "operator" => Holder::Operator,
        "any" => Holder::Any {
            label: value
                .get("label")
                .and_then(Value::as_str)
                .map(str::to_owned),
        },
        "project" => text(value, "project_root").map_or_else(
            || unplaced(kind),
            |root| Holder::Project {
                root,
                label: text(value, "label"),
            },
        ),
        "module" => text(value, "module_id").map_or_else(
            || unplaced(kind),
            |id| Holder::Module {
                id,
                label: text(value, "label"),
            },
        ),
        "installed_module" => match text(value, "module_id") {
            Some(id) if !id.contains(crate::code_text::is_invisible) => Holder::InstalledModule {
                id,
                label: plain_line(value, "label", 80),
            },
            // A label alone is not enough to identify an installed module.
            _ => Holder::Other { kind, label: None },
        },
        "enrolled" => text(value, "name").map_or_else(
            || unplaced(kind),
            |name| Holder::Enrolled {
                name,
                label: text(value, "label"),
            },
        ),
        "federated" => match text(value, "pairing_id") {
            Some(pairing) => Holder::Federated {
                pairing,
                selector: text(value, "selector").unwrap_or_default(),
                claim: value.get("claim").map(|claim| {
                    let mut claim = claim.clone();
                    if let Some(members) = claim.as_object_mut() {
                        members.remove("agent_name");
                        members.remove("flow_name");
                    }
                    claim.to_string()
                }),
                label: text(value, "label"),
            },
            None => unplaced(kind),
        },
        _ => unplaced(kind),
    }
}

impl Holder {
    /// Whether `other` is the same holder, for grouping its grants. A paired
    /// computer's program is the same caller whatever its name, so its
    /// `label`, which quotes that name, is left out.
    pub fn is(&self, other: &Holder) -> bool {
        match (self, other) {
            (Holder::InstalledModule { id, .. }, Holder::InstalledModule { id: other, .. }) => {
                id == other
            }
            (
                Holder::Federated {
                    pairing,
                    selector,
                    claim,
                    ..
                },
                Holder::Federated {
                    pairing: p,
                    selector: s,
                    claim: c,
                    ..
                },
            ) => pairing == p && selector == s && claim == c,
            _ => self == other,
        }
    }

    /// Whether it stands for every Fonso and its workers, now and later, as
    /// only a "no" can be for.
    pub fn is_every_fonso(&self) -> bool {
        matches!(self, Holder::Other { kind, .. } if kind == "every_agent")
    }

    /// The name the permissions module gave the holder, when it gave one.
    pub fn label(&self) -> Option<&str> {
        match self {
            Holder::Any { label }
            | Holder::Project { label, .. }
            | Holder::Module { label, .. }
            | Holder::InstalledModule { label, .. }
            | Holder::Enrolled { label, .. }
            | Holder::Federated { label, .. }
            | Holder::Other { label, .. } => label.as_deref(),
            _ => None,
        }
    }
}

/// One grant, or why it cannot be read.
pub fn grant(value: &Value) -> Result<Grant, String> {
    let id = text(value, "id").ok_or("a grant without its id")?;
    let module = text(value, "module").ok_or(format!("grant {id}: no module"))?;
    Ok(row(value, id, module))
}

/// A row's fields that every row has, each read as far as it can be.
fn row(value: &Value, id: String, module: String) -> Grant {
    let scope_kind = value.get("scope").map(|scope| match scope.as_str() {
        Some("target_rule") => ScopeKind::TargetRule,
        Some("action_rule") => ScopeKind::ActionRule,
        Some("ability_change") => ScopeKind::AbilityChange,
        Some(kind @ ("email_send" | "email_reply")) => ScopeKind::Email(
            value
                .get("email_scope")
                .and_then(|scope| email::read(scope, &module))
                .filter(|scope| match scope.recipients {
                    EmailRecipients::Replies => {
                        kind == "email_reply" && value.get("effect").is_none()
                    }
                    _ => kind == "email_send",
                })
                .map(Box::new),
        ),
        _ => ScopeKind::Unknown(scope.clone()),
    });
    Grant {
        module,
        service: text(value, "service"),
        plugin: value.get("plugin").and_then(|plugin| text(plugin, "id")),
        // A row on its own cannot establish a relationship.
        ends_with_row: None,
        dependents: Vec::new(),
        subject: text(value, "subject_label").unwrap_or_default(),
        scope: text(value, "scope_label").unwrap_or_default(),
        removal_note: removal_note(value),
        problem: value
            .get("problem")
            .and_then(|problem| plain_line(problem, "text", 600)),
        scope_kind,
        card_ref: value
            .get("card_ref")
            .and_then(Value::as_str)
            .map(str::to_owned),
        holder: value.get("holder").map_or(
            Holder::Other {
                kind: String::new(),
                label: None,
            },
            holder,
        ),
        effect: match value.get("effect") {
            None => Effect::Allow,
            Some(Value::String(effect)) if effect == "deny" => Effect::Deny,
            Some(Value::String(effect)) => Effect::Unknown(effect.clone()),
            Some(other) => Effect::Unknown(other.to_string()),
        },
        granted_at: value
            .get("granted_at_ms")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        expires_at: value.get("expires_at_ms").and_then(Value::as_i64),
        // Absent on a grant that lasts until revoked or until its expiry,
        // and on every grant from before Cingulate sent it.
        ends_with_holder: value
            .get("ends_with_holder")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        // Absent on a row with no revoke waiting, and on every row from
        // before Cingulate kept a revoke for a module that is down. The
        // member is an object (`{requested_at_ms}`) when present.
        revoke_pending: value.get("revoke_pending").is_some_and(Value::is_object),
        shared: None,
        waiting: false,
        stopped_by: text(value, "stopped_by"),
        line: plain_line(value, "line", 400),
        aliased: false,
        danger: value.get("group").and_then(Value::as_str) == Some("danger"),
        methods: value
            .get("methods")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        id,
    }
}

fn removal_note(value: &Value) -> Option<String> {
    plain_line(value, "removal_note", 200)
}

fn plain_line(value: &Value, key: &str, limit: usize) -> Option<String> {
    let note: String = value
        .get(key)?
        .as_str()?
        .trim()
        .chars()
        .filter(|&ch| !crate::code_text::is_invisible(ch))
        .take(limit)
        .collect();
    let note = note.trim();
    (!note.is_empty()).then(|| note.to_owned())
}

/// The rows of one or more modules' lists as they are read, one at a time,
/// and what is only known once all of them were.
#[derive(Default)]
struct Rows {
    grants: Vec<Grant>,
    /// Direct relationships within individual provider lists, before the
    /// combined inventory has marked identities that can't be acted on.
    links: Vec<(usize, usize)>,
    /// The ids of Plexus rows left out for naming another module.
    skipped_plexus_ids: HashSet<String>,
}

impl Rows {
    fn extend(&mut self, name: &str, values: &[Value], unreadable: &mut Vec<String>) {
        if !values.iter().any(|row| row.get("ends_with_row").is_some()) {
            for value in values {
                self.read(name, value, unreadable);
            }
            return;
        }
        let links = links::within(values, |value| {
            let at = self.grants.len();
            self.read(name, value, unreadable);
            (at < self.grants.len()).then_some(at)
        });
        self.links.extend(links);
    }

    /// Reads `value`, a row the module `name` listed. One this app can't
    /// read is left out, with a line in `unreadable`.
    fn read(&mut self, name: &str, value: &Value, unreadable: &mut Vec<String>) {
        if shared::is_shared(value) {
            let row = shared::shared_row(value, name);
            if let Some(flaw) = row.shared.as_ref().and_then(|shared| shared.flaw) {
                unreadable.push(format!(
                    "{name}: kept the shared row {} without its actions: {flaw:?}",
                    shared::clip(&row.id)
                ));
            }
            self.grants.push(row);
            return;
        }
        // Revoke names the provider and its row id. Only the
        // enclosing list says which service supplied this row.
        // Never let a conflicting row select a different service.
        if name.trim().is_empty() || value["module"].as_str() != Some(name) {
            if name == "plexus"
                && let Some(id) = value.get("id").and_then(Value::as_str)
            {
                self.skipped_plexus_ids.insert(id.to_owned());
            }
            unreadable.push(format!("{name}: skipped a grant without a matching module"));
            return;
        }
        match grant(value) {
            Ok(grant) => self.grants.push(grant),
            Err(line) => unreadable.push(format!("{name}: skipped {line}")),
        }
    }

    /// The rows read, each marked with what the others say of it.
    fn finish(mut self, unreadable: &mut Vec<String>) -> Vec<Grant> {
        shared::mark(&mut self.grants, unreadable);
        // A skipped row can still have the same provider and id as a visible
        // email grant. Keep only the ambiguity, not the unreadable row or its data.
        for grant in &mut self.grants {
            if grant.module == "plexus"
                && grant.shared.is_none()
                && matches!(&grant.scope_kind, Some(ScopeKind::Email(_)))
                && self.skipped_plexus_ids.contains(grant.id.as_str())
            {
                grant.aliased = true;
            }
        }
        links::resolve(&mut self.grants, self.links);
        self.grants
    }
}

/// The rows the module `name` listed, as [`Rows`] reads them.
fn read_rows(name: &str, values: &[Value], unreadable: &mut Vec<String>) -> Vec<Grant> {
    let mut rows = Rows::default();
    rows.extend(name, values, unreadable);
    rows.finish(unreadable)
}

/// What one `permissions.list_all` read answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InventoryRead {
    /// The whole inventory.
    Full(Inventory),
    /// Nothing changed since the version named. It stands only for the
    /// version the read sent, over an inventory held of that version.
    Unchanged {
        version: String,
        catalog_incomplete: bool,
    },
}

/// A `permissions.list_all` reply: the inventory, or that nothing changed
/// since the version it names, and a line for each grant this app could
/// not read or can't act on.
pub fn inventory(value: &Value) -> Result<(InventoryRead, Vec<String>), String> {
    let version = text(value, "version").ok_or("a list without its version")?;
    let mut unreadable = Vec::new();
    let catalog_incomplete = value.get("catalog_incomplete").is_some_and(|flag| {
        if flag.as_bool() != Some(true) {
            unreadable.push("catalog_incomplete must be true or absent".into());
        }
        true
    });
    if value.get("unchanged").and_then(Value::as_bool) == Some(true) {
        return Ok((
            InventoryRead::Unchanged {
                version,
                catalog_incomplete,
            },
            unreadable,
        ));
    }
    let restored = match value.get("went_back") {
        None => None,
        Some(notice) => {
            let time = |key| {
                notice
                    .get(key)
                    .and_then(Value::as_u64)
                    .ok_or_else(|| format!("a restore notice without a valid {key}"))
            };
            Some(Restored {
                to_ms: time("to_ms")?,
                noticed_at_ms: time("noticed_at_ms")?,
            })
        }
    };
    let mut held = Inventory {
        version,
        restored,
        catalog_incomplete,
        ..Inventory::default()
    };
    let mut rows = Rows::default();
    let mut named: HashMap<String, usize> = HashMap::new();
    for module in value
        .get("modules")
        .and_then(Value::as_array)
        .ok_or("a list without its modules")?
    {
        let name = text(module, "module").unwrap_or_default();
        let status = text(module, "status");
        let grants = module.get("grants").and_then(Value::as_array);
        *named.entry(name.clone()).or_default() += 1;
        held.incomplete |= [
            module.get("incomplete"),
            module.pointer("/last_read/incomplete"),
        ]
        .into_iter()
        .flatten()
        .any(|said| *said != Value::Bool(false));
        match status.as_deref() {
            Some("ok") => {
                if let Some(grants) = grants {
                    rows.extend(&name, grants, &mut unreadable);
                }
            }
            status => {
                if status == Some("unreachable") {
                    held.last_read.extend(last_read::read(
                        module,
                        &name,
                        rows.grants.len(),
                        &mut unreadable,
                    ));
                }
                held.missing.push(Missing {
                    module: name,
                    status: status.unwrap_or_default().to_string(),
                });
            }
        }
    }
    held.grants = rows.finish(&mut unreadable);
    // A module the list names twice may have been read after all, and then
    // only what it gave now counts.
    held.last_read
        .retain(|kept| named.get(&kept.module) == Some(&1));
    held.named_modules = named.into_keys().collect();
    Ok((InventoryRead::Full(held), unreadable))
}

/* ----------------------------------------------------------------- read */

/// Why a read failed when its reply said nothing changed where that can't
/// stand: the read sent no version, sent another one, or nothing of that
/// version is held.
const UNMATCHED: &str =
    "a reply that said nothing changed since a version this app didn\u{2019}t ask about";

/// Whose service answered the list. It is named by the route that reads
/// the list, never by what the list says: not by a computer marked as this
/// one, by a name, or by which computers a row lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ListSource {
    /// The service on the computer this app runs on. The app reads the list
    /// only over its own direct connection to that service, so this is
    /// where every list the app holds comes from.
    #[default]
    ThisComputer,
    /// A paired computer's service, by the name the route that read it
    /// gives that computer.
    Paired(String),
}

#[derive(Default)]
pub struct Permissions {
    /// The inventory as last read; none until the first read answers.
    pub inventory: Option<Inventory>,
    /// Whose service answered the list, as the route that reads it names
    /// it.
    pub source: ListSource,
    /// Only mail rules need a computer name from outside the permission
    /// list. Check once when the inventory changes, not on every window poll.
    mail_computers: bool,
    gmail: bool,
    /// Why the last read failed; the inventory held stays.
    pub failed: Option<String>,
    /// The request names both the module and its grant id. Two modules can
    /// assign the same id without sharing a removal or its outcome.
    revoking: HashMap<String, HashMap<String, Revoke>>,
    /// What revokes came to on rows of a module out of reach, by module
    /// and id, once a list without that module ended them in `revoking`.
    /// The page still shows such a row as it was last read, with this beside
    /// it. The first list that reads the module again drops it, so it never
    /// counts for what that list says.
    revoked_before: HashMap<(String, String), Revoke>,
    /// The revokes cingulate saved to apply later, in the order they were
    /// answered, each until a fresh read shows it no longer waits.
    pub saved: Vec<Saved>,
    asked: Option<Instant>,
    reading: bool,
    /// Counts the reads begun, so a step that waits for a read begun after
    /// some reply can tell it from one begun before.
    sequence: u64,
    /// The version the read begun last sent as `since_version`; none when
    /// it asked for the whole inventory.
    sent: Option<String>,
    /// Reads ask for the whole inventory, without `since_version`, until a
    /// whole one lands from a read numbered at least this ([`Self::read_sequence`]).
    whole_from: Option<u64>,
    /// The one early read made to recover from such a reply is spent: a
    /// further one waits for the usual [`REREAD`], so a service that keeps
    /// answering that way never sets off a loop of reads.
    rushed: bool,
    /// The rows that a read last moved up, into the place of one that went, by
    /// their module and id, and when.
    moved_up: Option<(Instant, HashSet<(String, String)>)>,
    starting: Option<starting::Starting>,
    /// When the modules actually named in the current inventory last answered.
    read_at_ms: Option<i64>,
}

/// How long the rows of a list stand in a new place before a press on one of
/// them counts, once they moved up into the place of a row that went.
const MOVED_UP: Duration = Duration::from_secs(1);

/// A revoke cingulate saved to apply once the module holding the grant can
/// take it. The page names it in a notice of its own: that module may be
/// down, and the page may have none of the rows of a module it can't read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// The grant revoked.
    pub id: String,
    /// The module that holds the grant and applies the revoke.
    pub module: String,
    /// Who held the grant, so a page about one Alfonso names only its own.
    pub holder: Holder,
    /// The computer the grant is on, by its name, when this app knows other
    /// computers to tell it from; none when this computer is the only one.
    pub computer: Option<String>,
    /// What the service said the removal waits for, or did, which the notice
    /// says as it is.
    pub message: Option<String>,
    /// The removal is over, and the notice only says what it did.
    pub over: bool,
    /// Which row, for a permission shared across computers, whose module
    /// and id alone don't name it.
    identity: Option<Identity>,
}

impl Saved {
    /// Whether `grant` is the row this revoke was for.
    pub fn names(&self, grant: &Grant) -> bool {
        grant.id == self.id
            && grant.module == self.module
            && (self.identity.is_none() || grant.identity() == self.identity)
    }
}

impl Permissions {
    /// Whether the list may be read now: no read is on its way, and none was
    /// asked for within [`REREAD`].
    pub fn due(&self) -> bool {
        self.due_after(REREAD)
    }

    /// [`Self::due`] for a list that is read less often: none was asked for
    /// within `wait`.
    pub fn due_after(&self, wait: Duration) -> bool {
        !self.reading && !self.asked.is_some_and(|at| at.elapsed() < wait)
    }

    /// The next visible-page read, including the shorter pauses while modules start.
    pub fn next_read(&self, now: Instant, usual: Duration) -> Option<Instant> {
        if self.reading {
            return None;
        }
        if self.rushed && self.asked.is_none() {
            return Some(now);
        }
        Some(self.starting.as_ref().map_or_else(
            || self.asked.map_or(now, |at| at + usual),
            starting::Starting::next,
        ))
    }

    /// When the current incomplete stretch began, for use with the model's clock.
    pub fn catalog_since(&self) -> Option<i64> {
        self.starting.as_ref().map(|starting| starting.since)
    }

    /// Records a read as under way, and returns the inventory version held,
    /// for a read that sends only what changed since: none when nothing is
    /// held, or when the whole inventory must be read again.
    pub fn begin_read(&mut self) -> Option<String> {
        self.begin_read_at(Instant::now())
    }

    pub fn begin_read_at(&mut self, now: Instant) -> Option<String> {
        self.reading = true;
        self.asked = Some(now);
        if let Some(starting) = &mut self.starting {
            starting.begin(now);
        }
        self.sequence += 1;
        self.sent = if self.whole_from.is_some() {
            None
        } else {
            self.inventory.as_ref().map(|i| i.version.clone())
        };
        self.sent.clone()
    }

    /// The number of the read begun last, counting from one; zero before
    /// any read.
    pub fn read_sequence(&self) -> u64 {
        self.sequence
    }

    /// Makes the next read, and each one after it, ask for the whole
    /// inventory, until a whole one lands from a read begun after this
    /// call: a read already on its way doesn't count, even when its reply
    /// is whole. When the next read is due stays as it was.
    pub fn read_whole_next(&mut self) {
        self.whole_from = Some(self.sequence + 1);
    }

    /// Applies a read ([`read_list`]). A missing row can lose its final
    /// outcome but not a request still in flight: the row can return before
    /// that request answers. A saved revoke stays until no longer pending. A
    /// failure keeps the inventory held. Reports changes to grants,
    /// coverage, saved revokes or failure, not the read version itself.
    ///
    /// A reply that nothing changed is believed only when it names the
    /// version that read sent and the inventory held is of that version.
    /// Otherwise it is a failure, and the next read asks for the whole
    /// inventory, at once the first time.
    pub fn apply_read(&mut self, result: Result<(InventoryRead, Vec<String>), String>) -> bool {
        self.apply_read_on(result, Instant::now())
    }

    pub fn apply_read_on(
        &mut self,
        result: Result<(InventoryRead, Vec<String>), String>,
        now: Instant,
    ) -> bool {
        self.apply_read_at(result, now, super::asks::now_ms())
    }

    pub fn apply_read_at(
        &mut self,
        result: Result<(InventoryRead, Vec<String>), String>,
        now: Instant,
        wall_ms: i64,
    ) -> bool {
        self.reading = false;
        if let Some(starting) = &mut self.starting {
            starting.answered(now);
        }
        match result {
            Ok((read, unreadable)) => {
                for line in unreadable {
                    log_line!("permissions: {line}");
                }
                let mut inventory = match read {
                    InventoryRead::Full(inventory) => inventory,
                    InventoryRead::Unchanged {
                        version,
                        catalog_incomplete,
                    } => {
                        let held = self.inventory.as_mut().filter(|held| {
                            held.version == version && self.sent.as_ref() == Some(&version)
                        });
                        if let Some(held) = held {
                            if catalog_incomplete || !held.catalog_incomplete {
                                let changed = held.catalog_incomplete != catalog_incomplete;
                                held.catalog_incomplete = catalog_incomplete;
                                self.read_at_ms = Some(wall_ms);
                                if catalog_incomplete && self.starting.is_none() {
                                    self.starting = Some(starting::Starting::new(now, wall_ms));
                                }
                                return self.failed.take().is_some() || changed;
                            }
                            // Same modules and rows, but absence now counts. Drop only
                            // the rows kept here for modules the service didn't name.
                            let mut complete = held.clone();
                            complete.catalog_incomplete = false;
                            complete
                                .last_read
                                .retain(|row| complete.named_modules.contains(&row.module));
                            complete
                                .missing
                                .retain(|row| complete.named_modules.contains(&row.module));
                            complete
                        } else {
                            // Any whole read clears it, unless a read whole
                            // from a later read was already asked for.
                            self.whole_from.get_or_insert(0);
                            if !self.rushed {
                                self.rushed = true;
                                self.asked = None;
                            }
                            return self.fail(UNMATCHED.into());
                        }
                    }
                };
                if inventory.catalog_incomplete {
                    self.starting
                        .get_or_insert_with(|| starting::Starting::new(now, wall_ms));
                    if let Some(held) = &self.inventory {
                        inventory.keep_omitted_from(held, self.read_at_ms.unwrap_or(wall_ms));
                    }
                } else {
                    self.starting = None;
                }
                self.read_at_ms = Some(wall_ms);
                // At most one read is on its way, so this reply is the
                // last read begun's.
                if !inventory.catalog_incomplete
                    && self.whole_from.is_some_and(|from| self.sequence >= from)
                {
                    self.whole_from = None;
                }
                self.rushed = false;
                let mut changed = self.failed.take().is_some();
                // A list already on its way when a revoke was saved cannot
                // settle it. Once the requested full list lands, the row's
                // own marker is authoritative: a removal may have ended
                // without being applied, leaving the same grant in place.
                let earlier = self.whole_from.is_some_and(|from| self.sequence < from);
                let mut ended = Vec::new();
                self.revoking.retain(|module, outcomes| {
                    let before = outcomes.len();
                    outcomes.retain(|id, outcome| {
                        let listed = inventory
                            .grants
                            .iter()
                            .any(|g| g.module == *module && g.id == *id);
                        let stays = if inventory.catalog_incomplete && !listed {
                            true
                        } else if matches!(outcome, Revoke::Pending(_)) {
                            earlier
                        } else {
                            *outcome == Revoke::Sending || listed
                        };
                        if !stays {
                            ended.push(((module.clone(), id.clone()), outcome.clone()));
                        }
                        stays
                    });
                    changed |= outcomes.len() != before;
                    !outcomes.is_empty()
                });
                self.revoked_before.extend(ended);
                self.revoked_before.retain(|(module, id), _| {
                    inventory
                        .last_read_of(module)
                        .is_some_and(|kept| kept.grants.iter().any(|g| g.id == *id))
                });
                // A saved revoke still waits while its module can't be
                // read, or while the module lists the grant as waiting
                // for it. Otherwise it was applied, or is no longer
                // waiting, and its notice would mislead.
                let before = self.saved.len();
                self.saved.retain(|saved| {
                    earlier
                        || saved.over
                        || (inventory.catalog_incomplete
                            && !inventory.grants.iter().any(|grant| saved.names(grant)))
                        || inventory
                            .missing
                            .iter()
                            .any(|missing| missing.module == saved.module)
                        || inventory
                            .grants
                            .iter()
                            .any(|grant| saved.names(grant) && grant.removal_waits())
                });
                changed |= self.saved.len() != before;
                if let Some(held) = self.inventory.as_mut()
                    && held.grants == inventory.grants
                    && held.missing == inventory.missing
                    && held.last_read == inventory.last_read
                    && held.incomplete == inventory.incomplete
                    && held.catalog_incomplete == inventory.catalog_incomplete
                    && held.restored == inventory.restored
                {
                    held.version = inventory.version;
                    held.named_modules = inventory.named_modules;
                } else {
                    let at = |list: &Inventory| -> HashMap<(String, String), usize> {
                        let rows = list.shown().map(|row| (row.module.clone(), row.id.clone()));
                        rows.enumerate().map(|(at, row)| (row, at)).collect()
                    };
                    if let Some(held) = &self.inventory {
                        let before = at(held);
                        let mut now = at(&inventory);
                        now.retain(|row, at| before.get(row).is_some_and(|was| *at < *was));
                        if !now.is_empty() {
                            self.moved_up = Some((Instant::now(), now.into_keys().collect()));
                        }
                    }
                    self.mail_computers = inventory
                        .shown()
                        .any(|grant| matches!(&grant.scope_kind, Some(ScopeKind::Email(Some(_)))));
                    self.gmail = inventory.shown().any(|grant| matches!(
                        &grant.scope_kind, Some(ScopeKind::Email(Some(scope))) if matches!(scope.account, EmailAccount::Gmail { .. })
                    ));
                    self.inventory = Some(inventory);
                    changed = true;
                }
                changed
            }
            Err(reason) => self.fail(reason),
        }
    }

    /// Whether `grant`'s row just moved up into the place of one that went. The
    /// person who presses there again means the row that stood there.
    pub fn just_moved_up(&self, grant: &Grant, now: Instant) -> bool {
        self.moved_up.as_ref().is_some_and(|(at, rows)| {
            now.saturating_duration_since(*at) < MOVED_UP
                && rows
                    .iter()
                    .any(|(module, id)| *module == grant.module && *id == grant.id)
        })
    }

    pub fn needs_computer_names(&self) -> bool {
        self.mail_computers
    }

    pub fn has_gmail(&self) -> bool {
        self.gmail
    }

    /// Drops every revoke whose answer was lost, once a whole list read after
    /// the loss has answered: a permission it still lists wasn't revoked, and
    /// its row offers the revoke again. Says whether there was one.
    pub fn settle_lost(&mut self) -> bool {
        let mut settled = false;
        let inventory = self.inventory.as_ref();
        self.revoking.retain(|module, outcomes| {
            outcomes.retain(|id, outcome| {
                let lost = *outcome == Revoke::Unknown
                    && inventory.is_some_and(|inventory| {
                        !inventory.catalog_incomplete
                            || inventory
                                .grants
                                .iter()
                                .any(|grant| grant.module == *module && grant.id == *id)
                    });
                settled |= lost;
                !lost
            });
            !outcomes.is_empty()
        });
        settled
    }

    /// Keeps why the last read failed; reports whether that changed.
    fn fail(&mut self, reason: String) -> bool {
        log_line!("permissions: {reason}");
        if self.failed.as_ref() == Some(&reason) {
            false
        } else {
            self.failed = Some(reason);
            true
        }
    }

    /// What the last revoke of `grant` came to, while the page lists it.
    pub fn revoke_of(&self, grant: &Grant) -> Option<&Revoke> {
        self.revoking
            .get(&grant.module)
            .and_then(|outcomes| outcomes.get(&grant.id))
            .or_else(|| {
                self.revoked_before
                    .get(&(grant.module.clone(), grant.id.clone()))
            })
    }

    /// Records what the revoke of `grant` came to, which its row shows until
    /// a read no longer lists it. A revoke cingulate saved to apply later is
    /// also kept for the page's notice, with `computer`, the name of the
    /// computer the grant is on, or none when this computer is the only one
    /// this app knows. What a finished one said of itself is kept too, until
    /// the next revoke is sent or the page is left ([`Self::left`]).
    pub fn revoked(&mut self, grant: &Grant, outcome: Revoke, computer: Option<String>) {
        match &outcome {
            Revoke::Sending => {
                self.forget_over();
            }
            Revoke::Pending(message) => self.save(grant, message.clone(), computer, false),
            Revoke::RevokedSaying(message) => {
                self.save(grant, Some(message.clone()), computer, true);
            }
            _ => {}
        }
        self.revoking
            .entry(grant.module.clone())
            .or_default()
            .insert(grant.id.clone(), outcome);
    }

    /// Keeps, for the page's notice, that the removal of the shared `grant`
    /// waits for what the service said in `message`. Its row and its
    /// computers show the rest of the removal, so without such words there
    /// is no notice.
    pub fn shared_removal_said(&mut self, grant: &Grant, message: String) {
        self.save(grant, Some(message), None, false);
    }

    /// The person left the page: what a finished removal said of itself was
    /// there to be read, and doesn't greet them again. Says whether anything
    /// went.
    pub fn left(&mut self) -> bool {
        self.forget_over()
    }

    fn forget_over(&mut self) -> bool {
        let before = self.saved.len();
        self.saved.retain(|saved| !saved.over);
        self.saved.len() != before
    }

    /// One notice for each row, with the words of its latest answer that
    /// had any.
    fn save(
        &mut self,
        grant: &Grant,
        message: Option<String>,
        computer: Option<String>,
        over: bool,
    ) {
        let held = self.saved.iter_mut().find(|saved| saved.names(grant));
        if let Some(saved) = held {
            saved.message = message.or(saved.message.take());
            saved.over = over;
            return;
        }
        self.saved.push(Saved {
            id: grant.id.clone(),
            module: grant.module.clone(),
            holder: grant.holder.clone(),
            computer,
            message,
            over,
            identity: grant.identity(),
        });
    }
}

fn describe(error: &CallError) -> String {
    describe_for(error, false)
}

fn describe_for(error: &CallError, revoking: bool) -> String {
    match error {
        CallError::Module(refusal) => {
            if revoking {
                super::log_write_refusal("cingulate", Op::PermissionsRevoke.name(), refusal);
            }
            match refusal.code.as_str() {
                "permissions_operator_required" => concat!(
                    crate::module_name!(CINGULATE),
                    " doesn\u{2019}t share permissions with this app."
                )
                .into(),
                "permissions_unavailable" => concat!(
                    crate::module_name!(CINGULATE),
                    " couldn\u{2019}t find every module that holds permissions. Try again."
                )
                .into(),
                _ if revoking => super::refusal_words(
                    refusal.detail.as_ref(),
                    "This computer refused to revoke it.",
                )
                .into(),
                _ => super::read_refusal(
                    "cingulate",
                    "the permissions",
                    &refusal.code,
                    &refusal.message,
                    false,
                    None,
                ),
            }
        }
        other => super::out_of_reach("cingulate", other),
    }
}

/// Reads the inventory from cingulate; `since` asks only for what changed
/// after that version.
pub async fn read_list(
    consumer: &SubcConsumer,
    since: Option<String>,
) -> Result<(InventoryRead, Vec<String>), String> {
    let (target, identity, body) = request(Op::PermissionsList, &list_params(since));
    list_outcome(super::call(consumer, target, identity, body, call_options()).await)
}

/// Asks for the inventory, or only what changed since the version held.
pub fn list_params(since: Option<String>) -> Value {
    match since {
        Some(version) => serde_json::json!({ "since_version": version }),
        None => serde_json::json!({}),
    }
}

/// What a list read declares to be told that a module left out permissions it
/// couldn't read ([`Inventory::incomplete`]). Without it the list says
/// nothing of them.
const INCOMPLETE: &str = "incomplete-permissions";
const CATALOG_STATE: &str = "permissions-catalog-state";

/// Asks for the inventory with email scope details, and with the rows of a
/// module that can't be reached as it was last read. Use a version from a read
/// with the same feature declaration, or ask for the whole inventory.
pub fn list_params_with_features(since: Option<String>) -> Value {
    let mut params = list_params(since);
    params["clientFeatures"] = serde_json::json!([
        "email-scope",
        "email-scope-replies",
        last_read::FEATURE,
        INCOMPLETE,
        CATALOG_STATE,
        "permissions-went-back"
    ]);
    params
}

/// [`list_params_with_features`], asking as well for what the person can
/// confirm or lift on this computer ([`crate::permission_sign`]). An older
/// Approvals leaves all of that out.
pub fn list_params_to_sign(since: Option<String>) -> Value {
    let mut params = list_params_with_features(since);
    if let Some(features) = params["clientFeatures"].as_array_mut() {
        features.push(crate::permission_sign::FEATURE.into());
    }
    params
}

/// Reads the inventory reply, including a reply that says nothing changed.
pub fn list_outcome(
    reply: Result<Vec<u8>, CallError>,
) -> Result<(InventoryRead, Vec<String>), String> {
    let bytes = reply.map_err(|e| describe(&e))?;
    let value: Value = super::decode(&bytes)
        .map_err(|error| format!("permissions this app cannot read: {error}"))?;
    inventory(&value)
}

/* --------------------------------------------------------------- revoke */

/// What a revoke came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Revoke {
    Sending,
    Revoked,
    /// Revoked, and what the service said the removal did, such as turning
    /// off more than this one grant. The page says that in place of its own
    /// words.
    RevokedSaying(String),
    /// Revoked, and the work running under it is being ended.
    Stopping,
    AlreadyGone,
    /// Unknown whether it ended: the module could not be reached, or its
    /// answer was lost. A later read shows whether the grant is still
    /// listed, unless the module stays unreachable.
    Unknown,
    /// Saved, not applied yet: the module that holds the grant can't take
    /// it now, and cingulate applies it as soon as that module can. With
    /// what cingulate said it waits for, when it said so in words that can
    /// be shown.
    Pending(Option<String>),
    /// The service could not complete its check, so the rule is unchanged.
    CheckNotCompleted,
    Refused(String),
}

impl Revoke {
    /// What the row says while it is still listed.
    pub fn words(&self) -> String {
        match self {
            Revoke::Sending => "Revoking\u{2026}".into(),
            Revoke::Revoked | Revoke::AlreadyGone => "Revoked.".into(),
            Revoke::RevokedSaying(message) => message.clone(),
            Revoke::Stopping => "Revoked. Stopping the work that used it\u{2026}".into(),
            Revoke::Unknown => {
                "The module didn\u{2019}t answer, so this may not be revoked.".into()
            }
            Revoke::Pending(_) => PENDING.into(),
            Revoke::CheckNotCompleted => CHECK_NOT_COMPLETED.into(),
            Revoke::Refused(reason) => reason.clone(),
        }
    }
}

/// What a row with a saved revoke waiting says where its Revoke button was.
pub const PENDING: &str = "Revoke pending";

/// What a removal says when this computer's check refused it: the person
/// declined it, it was unavailable or it timed out, so nothing was sent.
/// It never puts the refusal on the person.
pub const CHECK_NOT_COMPLETED: &str = concat!(
    "Nothing was changed. ",
    crate::computer_check::verify_its_you!(did_not_complete),
    "."
);

/// What a removal says that the module holding the grant couldn't save.
const NOT_SAVED: &str = "Nothing was changed. Permissions aren\u{2019}t available right now.";

/// Names both the permission and the module that holds it in the request.
pub fn revoke_params(grant: &Grant) -> Value {
    serde_json::json!({ "id": grant.id, "module": grant.module })
}

/// The words an outcome gives for what the removal waits for or did, when
/// they can be shown ([`super::ability_access::shown_line`]). They count beside
/// `pending`, `revoked` and `stopping` alone.
fn said_message(value: &Value) -> Option<String> {
    let message = value.get("message").and_then(Value::as_str)?;
    super::ability_access::shown_line(message)
}

/// Reads `permissions.revoke`'s reply.
fn outcome(value: &Value) -> Revoke {
    let outcome = value.get("outcome").and_then(Value::as_str);
    if matches!(outcome, Some("revoked" | "stopping"))
        && let Some(message) = said_message(value)
    {
        return Revoke::RevokedSaying(message);
    }
    match outcome {
        Some("revoked") => Revoke::Revoked,
        Some("stopping") => Revoke::Stopping,
        Some("already_gone") => Revoke::AlreadyGone,
        Some("module_unreachable") => Revoke::Unknown,
        Some("pending") => Revoke::Pending(said_message(value)),
        Some("refused") => match value.get("code").and_then(Value::as_str) {
            Some("not_a_provider") => {
                Revoke::Refused("That module no longer holds permissions.".into())
            }
            Some("operator_confirmation_declined") => Revoke::CheckNotCompleted,
            Some("permissions_unavailable") => Revoke::Refused(NOT_SAVED.into()),
            code => {
                let detail = value.get("detail");
                super::log_write_refusal_parts(
                    "cingulate",
                    Op::PermissionsRevoke.name(),
                    code.unwrap_or_default(),
                    value
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                    detail,
                );
                Revoke::Refused(super::refusal_words(detail, "The module refused.").into())
            }
        },
        // An outcome this app does not recognize: a later read shows whether
        // the grant is still listed.
        _ => Revoke::Unknown,
    }
}

/// Asks the module holding `grant` to revoke it, and says what that came to.
/// An outcome that may not have happened is logged.
pub async fn send_revoke(consumer: &SubcConsumer, grant: &Grant) -> Revoke {
    let params = revoke_params(grant);
    let (target, identity, body) = request(Op::PermissionsRevoke, &params);
    revoke_outcome(
        super::call(
            consumer,
            target,
            identity,
            body,
            super::operation_options(Op::PermissionsRevoke, super::call_options(), None),
        )
        .await,
    )
}

/// What the revoke's reply or failure to answer means for the permission.
pub fn revoke_outcome(reply: Result<Vec<u8>, CallError>) -> Revoke {
    let state = match reply {
        Ok(bytes) => super::decode::<Value>(&bytes)
            .map(|value| outcome(&value))
            .unwrap_or(Revoke::Unknown),
        Err(error @ CallError::Module(_)) => Revoke::Refused(describe_for(&error, true)),
        // The request may or may not have reached cingulate.
        Err(_) => Revoke::Unknown,
    };
    match &state {
        Revoke::CheckNotCompleted => {
            log_line!("permissions: revoke refused: {CHECK_NOT_COMPLETED}")
        }
        Revoke::Refused(reason) => log_line!("permissions: revoke refused: {reason}"),
        Revoke::Unknown => log_line!("permissions: revoke outcome unknown"),
        _ => {}
    }
    state
}

#[cfg(any(test, feature = "test-support"))]
pub mod tests {
    use super::*;

    #[test]
    fn permissions_inventory_reports_visible_changes_but_keeps_the_new_read_version() {
        let mut held = Permissions::default();
        let remote = |version: &str| {
            Ok((
                InventoryRead::Full(Inventory {
                    version: version.into(),
                    ..Inventory::default()
                }),
                vec![],
            ))
        };
        let unchanged = |version: &str| {
            Ok((
                InventoryRead::Unchanged {
                    version: version.into(),
                    catalog_incomplete: false,
                },
                vec![],
            ))
        };
        let failed = || Err("offline".into());
        assert!(
            held.apply_read(unchanged("v0")),
            "an unchanged reply with no inventory held is a failure"
        );
        assert!(held.apply_read(remote("v1")), "first empty inventory");
        assert!(
            !held.apply_read(remote("v2")),
            "same inventory, fresher version"
        );
        assert_eq!(held.begin_read().as_deref(), Some("v2"));
        assert!(!held.apply_read(unchanged("v2")));
        assert!(held.apply_read(failed()));
        assert!(!held.apply_read(failed()));
        assert_eq!(held.begin_read().as_deref(), Some("v2"));
        assert!(
            held.apply_read(unchanged("v2")),
            "a successful unchanged reply clears the failure"
        );
        let uncovered = Inventory {
            missing: vec![Missing {
                module: "cingulate".into(),
                status: "unreachable".into(),
            }],
            ..Inventory::default()
        };
        assert!(held.apply_read(Ok((InventoryRead::Full(uncovered), vec![]))));
        assert!(held.apply_read(remote("v3")), "coverage restored");
    }

    /// A reply that nothing changed stands only for the version its read
    /// sent, over an inventory held of that version. Otherwise it fails,
    /// and the next read asks for the whole inventory: at once the first
    /// time, then only when next due, so it never loops.
    #[test]
    fn an_unchanged_reply_stands_only_for_the_version_its_read_sent() {
        let unchanged = |version: &str| {
            Ok((
                InventoryRead::Unchanged {
                    version: version.into(),
                    catalog_incomplete: false,
                },
                vec![],
            ))
        };
        let whole = |version: &str| {
            Ok((
                InventoryRead::Full(Inventory {
                    version: version.into(),
                    ..Inventory::default()
                }),
                vec![],
            ))
        };
        let mut held = Permissions::default();
        assert_eq!(held.read_sequence(), 0);

        // A first read, with nothing held and no version sent.
        assert_eq!(held.begin_read(), None);
        assert_eq!(held.read_sequence(), 1);
        assert!(held.apply_read(unchanged("v1")));
        assert!(held.inventory.is_none() && held.failed.is_some());
        assert!(held.due(), "one whole read is due at once");
        assert_eq!(held.begin_read(), None);
        assert!(!held.apply_read(unchanged("v1")), "the same failure");
        assert!(!held.due(), "a second such reply starts no further read");

        assert!(held.apply_read(whole("v1")));
        assert_eq!(held.begin_read().as_deref(), Some("v1"));
        assert!(!held.apply_read(unchanged("v1")), "the version sent");
        assert!(held.failed.is_none());

        // Another version than the one sent.
        assert_eq!(held.begin_read().as_deref(), Some("v1"));
        assert!(held.apply_read(unchanged("v0")));
        assert!(held.due(), "one whole read is due at once");
        assert_eq!(held.begin_read(), None, "without a version");
        assert_eq!(held.read_sequence(), 5);
        assert!(!held.apply_read(unchanged("v1")), "none was sent");
        assert!(held.failed.is_some() && !held.due());
        assert_eq!(held.begin_read(), None, "until a whole read lands");
        assert!(held.apply_read(whole("v1")), "clears the failure");
        assert_eq!(held.begin_read().as_deref(), Some("v1"));

        // A failed read, then the version sent back unchanged, clears the
        // failure without replacing the inventory held.
        assert!(held.apply_read(Err("offline".into())));
        let before = held.inventory.clone();
        assert_eq!(held.begin_read().as_deref(), Some("v1"));
        assert!(held.apply_read(unchanged("v1")));
        assert!(held.failed.is_none() && held.inventory == before);
    }

    /// After [`Permissions::read_whole_next`] reads omit `since_version`
    /// until a whole inventory lands from a read begun after the call: not
    /// an unchanged reply, not a failure, not a whole reply to a read begun
    /// before. Then the next read sends that inventory's version again.
    #[test]
    fn a_forced_whole_read_lasts_until_a_later_read_lands_whole() {
        let whole = |version: &str| {
            Ok((
                InventoryRead::Full(Inventory {
                    version: version.into(),
                    ..Inventory::default()
                }),
                vec![],
            ))
        };
        let mut held = Permissions::default();
        held.begin_read();
        held.apply_read(whole("v1"));
        let early = held.begin_read();
        assert_eq!(
            list_params(early),
            serde_json::json!({"since_version": "v1"})
        );
        let due = held.due();
        held.read_whole_next();
        assert_eq!(held.due(), due, "when the next read is due stays");
        held.apply_read(whole("v2"));
        assert_eq!(
            list_params(held.begin_read()),
            serde_json::json!({}),
            "a whole reply to a read begun before doesn't count"
        );
        held.apply_read(Ok((
            InventoryRead::Unchanged {
                version: "v2".into(),
                catalog_incomplete: false,
            },
            vec![],
        )));
        assert_eq!(held.begin_read(), None, "nor an unchanged reply");
        held.apply_read(Err("offline".into()));
        assert_eq!(held.begin_read(), None, "nor a failure");
        held.apply_read(whole("v3"));
        assert_eq!(
            list_params(held.begin_read()),
            serde_json::json!({"since_version": "v3"})
        );
    }

    #[cfg(any(test, feature = "test-support"))]
    fn vector(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    /// The whole inventory a read answered.
    fn full_of(read: InventoryRead) -> Inventory {
        match read {
            InventoryRead::Full(inventory) => inventory,
            InventoryRead::Unchanged { version, .. } => panic!("nothing changed since {version}"),
        }
    }

    /// A `permissions.list_all` reply as its inventory, for other modules'
    /// tests.
    pub fn inventory_of_reply(reply: &Value) -> Inventory {
        full_of(inventory(reply).unwrap().0)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn plexus_rule_inventory() -> Inventory {
        let provider = vector(fixture!("person-action-rules-v1.10/permissions-list.json"));
        // Cingulate relays the provider's flat rows inside its inventory of modules.
        let reply = serde_json::json!({"result": {
            "version": "v",
            "modules": [{"module": "plexus", "status": "ok", "grants": provider["result"]["grants"]}],
        }});
        let (held, unreadable) = list_outcome(Ok(serde_json::to_vec(&reply).unwrap())).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        full_of(held)
    }

    #[test]
    fn plexus_rules_keep_grants_and_denials_apart() {
        let inventory = plexus_rule_inventory();
        let rows: Vec<_> = inventory
            .grants
            .iter()
            .map(|row| (row.id.as_str(), &row.effect))
            .collect();
        assert_eq!(
            rows,
            [
                ("plxr_fixture_exact", &Effect::Allow),
                ("plxr_fixture_domain", &Effect::Allow),
                ("plxr_fixture_action", &Effect::Allow),
                ("plxr_fixture_deny", &Effect::Deny),
                ("plxr_fixture_any_alfonso", &Effect::Allow),
            ]
        );
    }

    #[test]
    fn plexus_rules_read_scope_tokens_and_the_card_reference() {
        use ScopeKind::{ActionRule, TargetRule};

        let rows = plexus_rule_inventory().grants;
        let rule_details: Vec<_> = rows
            .iter()
            .map(|row| (row.scope_kind.clone(), row.card_ref.as_deref()))
            .collect();
        assert_eq!(
            rule_details,
            [
                (Some(TargetRule), Some("card-42")),
                (Some(TargetRule), None),
                (Some(ActionRule), None),
                (Some(TargetRule), None),
                (Some(TargetRule), None),
            ],
            "rule scopes and card references survive the list reader"
        );
    }

    #[test]
    fn plexus_rules_recognize_the_any_alfonso_holder() {
        let rows = plexus_rule_inventory().grants;
        for rule in &rows[3..5] {
            assert_eq!(
                rule.holder,
                Holder::Any {
                    // This is the provider's recorded label, not a Desktop label.
                    label: Some("any Fonso".into()),
                },
                "the provider's any holder is known for both allow and deny rules"
            );
        }
    }

    #[test]
    fn absent_rule_members_stay_apart_from_unrecognized_or_empty_members() {
        let mut row = serde_json::json!({"id": "r", "module": "plexus"});
        let absent = grant(&row).unwrap();
        assert_eq!(
            (absent.scope_kind, absent.card_ref, absent.effect),
            (None, None, Effect::Allow)
        );

        row["scope"] = "future_rule".into();
        row["card_ref"] = "".into();
        row["effect"] = "allow".into();
        let supplied = grant(&row).unwrap();
        assert_eq!(
            supplied.scope_kind,
            Some(ScopeKind::Unknown("future_rule".into()))
        );
        assert_eq!(supplied.card_ref.as_deref(), Some(""));
        assert_eq!(supplied.effect, Effect::Unknown("allow".into()));
    }

    #[test]
    fn the_list_reads_each_grant_and_names_a_module_it_could_not_read() {
        let ok = vector(fixture!("permissions-v1/list-all-ok.json"));
        let (inventory, unreadable) = inventory(&ok["reply"]).unwrap();
        let inventory = full_of(inventory);
        assert!(unreadable.is_empty() && inventory.missing.is_empty());
        let whole = &inventory.grants[1];
        assert_eq!(
            (whole.subject.as_str(), whole.danger, whole.expires_at),
            ("Whole computer", true, None)
        );
        assert_eq!(inventory.grants[0].expires_at, Some(2800000));
        assert_eq!(
            inventory.grants[4].holder,
            Holder::Worker("agent-alf".into())
        );
        let unreachable = vector(fixture!("permissions-v1/list-all-unreachable.json"));
        let missing = inventory_of(&unreachable).missing;
        assert_eq!(
            missing,
            [Missing {
                module: "plexus".into(),
                status: "unreachable".into()
            }]
        );
        // The version sent back answers that nothing moved.
        let unchanged = vector(fixture!("permissions-v1/list-all-unchanged.json"));
        assert_eq!(
            unchanged["request"]["since_version"],
            ok["reply"]["version"]
        );
        assert_eq!(
            super::inventory(&unchanged["reply"]).unwrap().0,
            InventoryRead::Unchanged {
                version: unchanged["request"]["since_version"]
                    .as_str()
                    .unwrap()
                    .into(),
                catalog_incomplete: false,
            },
            "the reply carries the version it says is unchanged"
        );
    }

    #[cfg(test)]
    fn inventory_of(case: &Value) -> Inventory {
        full_of(super::inventory(&case["reply"]).unwrap().0)
    }

    #[test]
    fn a_flow_holds_by_version_and_a_holder_kind_this_app_does_not_know_is_kept() {
        let list = vector(fixture!("permissions-v1/provider-list.json"));
        let grants: Vec<Grant> = list["reply"]["grants"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| grant(g).unwrap())
            .collect();
        assert_eq!(grants.len(), 8, "no grant is dropped");
        assert_eq!(
            grants[5].holder,
            Holder::Flow {
                id: "flow_web_index".into(),
                version: 3
            }
        );
        assert_eq!(
            (grants[5].methods.as_slice(), grants[5].expires_at),
            (&["GET".to_string()][..], None)
        );
        assert_eq!(
            grants[6].holder,
            Holder::Flow {
                id: "flow_web_index".into(),
                version: 4
            }
        );
        // Never shown as the person's.
        assert_eq!(
            grants[7].holder,
            Holder::Other {
                kind: "schedule".into(),
                label: None,
            }
        );
    }

    /// A module or an enrolled holder keeps the name the permissions module
    /// sent for it, and a module that declared none keeps only its id.
    #[test]
    fn module_and_enrolled_holders_keep_their_label() {
        let list = vector(fixture!(
            "permissions-holder-labels-v1/list-all-holder-labels.json"
        ));
        let holders: Vec<Holder> = inventory_of(&list)
            .grants
            .into_iter()
            .map(|grant| grant.holder)
            .collect();
        assert_eq!(
            holders,
            [
                Holder::Module {
                    id: "indexer".into(),
                    label: Some("Web Indexer".into()),
                },
                Holder::Enrolled {
                    name: "kitchen-tablet".into(),
                    label: Some("Kitchen tablet".into()),
                },
                Holder::Module {
                    id: "unnamed".into(),
                    label: None,
                },
            ]
        );
    }

    /// A paired computer's programs each hold their own grants, named as the
    /// permissions module names them, and one is revoked like any grant.
    #[test]
    fn a_paired_computers_programs_hold_apart_by_their_claim() {
        let list = vector(fixture!("permissions-federated-v1/federated-holders.json"));
        let grants = inventory_of(&list).grants;
        let labels: Vec<&str> = grants
            .iter()
            .map(|grant| match &grant.holder {
                Holder::Federated { label, .. } => label.as_deref().unwrap(),
                other => panic!("not a paired computer's: {other:?}"),
            })
            .collect();
        assert_eq!(labels.len(), 6);
        assert_eq!(labels[0], "Juniper \u{b7} Sage");
        let mut holders: Vec<&Holder> = grants.iter().map(|grant| &grant.holder).collect();
        holders.dedup();
        assert_eq!(holders.len(), 6, "each program holds apart");
        let revoke = vector(fixture!("permissions-federated-v1/federated-revoke.json"));
        let held = grants
            .iter()
            .find(|grant| grant.id == revoke["request"]["id"])
            .expect("the revoked grant is listed");
        assert_eq!(revoke_params(held), revoke["request"]);
        assert_eq!(outcome(&revoke["reply"]), Revoke::Revoked);
    }

    /// A row without `effect` is a grant, `deny` a standing denial, and any
    /// other effect is kept as sent, never read as a grant.
    #[test]
    fn a_rows_effect_is_read_and_an_unknown_one_is_kept() {
        // A provider's listing, which Cingulate relays unchanged in its list.
        let sample = vector(fixture!(
            "permissions-federated-deny-v1/provider-list-federated-deny.json"
        ));
        let mut rows = sample["reply"]["grants"].as_array().unwrap().clone();
        // No sample has an effect this app doesn't know.
        let mut unknown = rows[1].clone();
        unknown["id"] = "grt_unknown".into();
        unknown["effect"] = "ask_twice".into();
        rows.push(unknown);
        let reply = serde_json::json!({
            "modules": [{ "module": "plexus", "status": "ok", "grants": rows }],
            "version": "v",
        });
        let grants = inventory_of_reply(&reply).grants;
        assert_eq!(grants.len(), 3, "every row is kept");
        assert_eq!(grants[0].effect, Effect::Allow);
        assert_eq!(grants[1].effect, Effect::Deny);
        assert_eq!(grants[2].effect, Effect::Unknown("ask_twice".into()));
    }

    /// A row whose `scope` token this app doesn't know is kept and shown by
    /// its `scope_label`, and a revoke names it by id and module alone, so
    /// a new kind of grant never needs the app to learn its token first.
    #[test]
    fn a_row_with_an_unknown_scope_is_kept_shown_and_revocable() {
        let sample = vector(fixture!(
            "permissions-unknown-scope-v1/provider-list-unknown-scope.json"
        ));
        let reply = serde_json::json!({
            "modules": [{
                "module": "claustrum",
                "status": "ok",
                "grants": sample["reply"]["grants"],
            }],
            "version": "v",
        });
        let grants = inventory_of_reply(&reply).grants;
        assert_eq!(grants.len(), 2, "both rows are kept");
        assert_eq!(grants[0].scope, "run sudo as root on this computer, once");
        assert_eq!(
            grants[0].holder,
            Holder::Agent {
                id: "agent-maple".into(),
                workers: false
            }
        );
        assert_eq!(grants[0].expires_at, Some(2_800_000));
        assert!(
            grants[1]
                .scope
                .starts_with("sign SSH logins to git@git.example.com")
        );
        assert_eq!(grants[1].holder, Holder::Worker("agent-maple".into()));
        assert_eq!(
            revoke_params(&grants[1]),
            serde_json::json!({ "id": "grt_local_02", "module": "claustrum" })
        );
    }

    #[test]
    fn a_revoke_names_the_grant_and_its_module_and_reads_each_outcome() {
        let direct = vector(fixture!("permissions-v1/revoke-direct.json"));
        let list = inventory_of(&vector(fixture!("permissions-v1/list-all-ok.json")));
        assert_eq!(revoke_params(&list.grants[2]), direct["request"]);
        let outcome_of = |text: &str| outcome(&vector(text)["reply"]);
        assert_eq!(
            outcome_of(fixture!("permissions-v1/revoke-direct.json")),
            Revoke::Revoked
        );
        assert_eq!(
            outcome_of(fixture!("permissions-v1/revoke-stopping.json")),
            Revoke::Stopping
        );
        assert_eq!(
            outcome_of(fixture!("permissions-v1/revoke-already-gone.json")),
            Revoke::AlreadyGone
        );
        assert_eq!(
            outcome_of(fixture!("permissions-v1/revoke-module-unreachable.json")),
            Revoke::Unknown
        );
        assert_eq!(
            outcome_of(fixture!("permissions-v1/revoke-refused-not-provider.json")),
            Revoke::Refused("That module no longer holds permissions.".into())
        );
    }

    /// Cingulate keeps a revoke whose holder is down: the revoke answers
    /// `pending`, its own outcome, and the list marks the waiting row. An
    /// outcome this app doesn't know still leaves the revoke unknown.
    #[test]
    fn a_saved_revoke_reads_as_pending_and_marks_its_row() {
        let pending = vector(fixture!("permissions-v1/served-revoke-pending.json"));
        assert_eq!(outcome(&pending["reply"]), Revoke::Pending(None));
        assert_eq!(Revoke::Pending(None).words(), "Revoke pending");
        // On the wire the reply comes wrapped in `{"result": ...}`.
        let wrapped = serde_json::to_vec(&serde_json::json!({ "result": pending["reply"] }));
        assert_eq!(revoke_outcome(Ok(wrapped.unwrap())), Revoke::Pending(None));
        assert_eq!(
            outcome(&serde_json::json!({ "outcome": "postponed" })),
            Revoke::Unknown
        );

        let list = vector(fixture!(
            "permissions-v1/served-list-all-revoke-pending.json"
        ));
        let rows = inventory_of(&list).grants;
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (rows[0].id.as_str(), rows[0].revoke_pending),
            (pending["request"]["id"].as_str().unwrap(), true)
        );
        let ok = inventory_of(&vector(fixture!("permissions-v1/list-all-ok.json")));
        assert!(
            ok.grants.iter().all(|grant| !grant.revoke_pending),
            "a row without the member has no revoke waiting"
        );
    }

    /// A saved revoke is kept while its module can't be read or still lists
    /// the grant as waiting, and forgotten once a read shows it applied.
    #[test]
    fn a_saved_revoke_is_kept_until_a_read_shows_it_applied() {
        let list = vector(fixture!(
            "permissions-v1/served-list-all-revoke-pending.json"
        ));
        let waiting = inventory_of(&list);
        let mut held = Permissions::default();
        held.apply_read(Ok((InventoryRead::Full(waiting.clone()), vec![])));
        let grant = waiting.grants[0].clone();
        held.revoked(&grant, Revoke::Sending, None);
        assert!(held.saved.is_empty(), "nothing saved before the answer");
        held.revoked(&grant, Revoke::Pending(None), Some("Studio".into()));
        held.revoked(&grant, Revoke::Pending(None), Some("Studio".into()));
        assert_eq!(
            held.saved,
            [Saved {
                id: "computer-1".into(),
                module: "cerebellum".into(),
                holder: Holder::Agent {
                    id: "agent-alf".into(),
                    workers: false,
                },
                computer: Some("Studio".into()),
                message: None,
                over: false,
                identity: None,
            }],
            "one notice per grant"
        );
        assert_eq!(held.revoke_of(&grant), Some(&Revoke::Pending(None)));

        let down = Inventory {
            missing: vec![Missing {
                module: "cerebellum".into(),
                status: "unreachable".into(),
            }],
            version: "down".into(),
            ..Inventory::default()
        };
        held.apply_read(Ok((InventoryRead::Full(down), vec![])));
        assert_eq!(held.saved.len(), 1, "kept while its module is down");
        assert!(held.revoking.is_empty(), "no row left to show it on");
        held.apply_read(Ok((InventoryRead::Full(waiting.clone()), vec![])));
        assert_eq!(held.saved.len(), 1, "kept while the row waits");
        let since = held.begin_read().unwrap();
        held.apply_read(Ok((
            InventoryRead::Unchanged {
                version: since,
                catalog_incomplete: false,
            },
            vec![],
        )));
        assert_eq!(held.saved.len(), 1, "an unchanged read changes nothing");

        let applied = Inventory {
            version: "applied".into(),
            ..Inventory::default()
        };
        assert!(held.apply_read(Ok((InventoryRead::Full(applied), vec![]))));
        assert!(
            held.saved.is_empty(),
            "gone once the module lists it no more"
        );
    }

    /// A grant held by a project folder reads its folder and label, and is
    /// kept, never placed, without its folder. It appears only in
    /// unfiltered lists: one filtered to an Alfonso holds no rows.
    #[test]
    fn a_project_folder_holds_its_grant_outside_any_alfonsos_list() {
        let list = vector(fixture!("permissions-v1/provider-list-project-holder.json"));
        let grants: Vec<Grant> = list["reply"]["grants"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| grant(g).unwrap())
            .collect();
        assert_eq!(grants.len(), 1, "no grant is dropped");
        assert_eq!(
            grants[0].holder,
            Holder::Project {
                root: "/Users/example/Work/app".into(),
                label: Some("Example App".into()),
            }
        );
        // The same list filtered to one Alfonso holds no rows: the grant
        // is not held by that Alfonso.
        let filtered = vector(fixture!(
            "permissions-v1/provider-list-project-holder-agent-filtered.json"
        ));
        assert_eq!(filtered["request"]["agent_id"], "agent-alf");
        assert!(
            filtered["reply"]["grants"].as_array().unwrap().is_empty(),
            "a project grant is not its Fonso's"
        );
        // Cingulate relays the project-held grant unchanged in its list.
        let served = vector(fixture!(
            "permissions-v1/served-list-all-project-holder.json"
        ));
        let rows = inventory_of(&served).grants;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].holder, grants[0].holder);
        assert_eq!(rows[0].id, grants[0].id);
        // Without its folder the row is kept by its kind, never placed as
        // a project.
        let mut bare = list["reply"]["grants"][0].clone();
        bare["holder"]
            .as_object_mut()
            .unwrap()
            .remove("project_root");
        assert_eq!(
            grant(&bare).unwrap().holder,
            Holder::Other {
                kind: "project".into(),
                label: Some("Example App".into()),
            }
        );
    }
}
