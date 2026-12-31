//! What Alfonsos may do with one of Service Connections' connections, served
//! by the Plexus module to the app:
//!
//! - `policies.list {connection_id}`: one row per action the connection
//!   has, in the order served, with the action's own setting (ask first,
//!   allow or block; none when the person never set one), the setting in
//!   force and the catalog's default, and a `*` row, the setting of every
//!   action without its own. Then the connection's rules: who may or may not
//!   take one action, or every action, to one address, one site, a whole
//!   domain or with no target at all.
//! - `audit.list {connection_id, cursor}`: what Alfonsos did through the
//!   connection, newest first, a page at a time; `next_cursor` names the next
//!   page, and none says there is no older one.
//! - `policies.set {connection_id, action, effect}`: one action's setting.
//!   Moving it to Allow makes Service Connections ask this computer's own
//!   check first (Touch ID, Windows Hello or the password), which the person
//!   may decline.
//! - `rules.add {connection_id, action, holder, target?, effect}`: a rule. An
//!   allowing rule asks for the same check; one that only forbids doesn't.
//! - `rules.prepare`, with the parameters of an allowing `rules.add`: what the
//!   person would sign so that the rule counts on all of their computers.
//!   `rules.add` then takes the signed permission as `container_b64url` and
//!   asks for no check. Pinned by `fixtures/rules-prepare-v1.1`; what is
//!   signed is checked in [`crate::permission_sign::rules`].
//! - `permissions.revoke {id}`: removes a rule. It only narrows, so it needs
//!   no check.
//!
//! The requests and every answer read here are checked against Service
//! Connections' recorded requests and replies, refusals included, pinned in
//! `fixtures/person-action-rules-v1.10`, and those of its next version in
//! `fixtures/person-action-rules-v1.13`. A declined check is an
//! answer (`{"outcome": "declined"}`); a check that couldn't be shown, and
//! every other refusal, comes as an error frame, or as `{"error": …}` in the
//! body as Service Connections' other operations send it. A body is read
//! wrapped in `{"result": …}`, as the management surface sends it, or bare,
//! as the samples hold it.
//!
//! An action's `title` is its short name, such as "Send mail". A `*` rule
//! covers all actions, but the `*` setting covers only actions without their
//! own setting. Where the title is absent, the action's name stands in.

use serde::Deserialize;
use serde_json::{Map, Value, json};
use subc_client_rs::{CallError, CallOptions};

use super::{
    Op, Request, log_write_refusal, log_write_refusal_parts, maybe_sent, out_of_reach,
    read_refusal, request, result_or_bare,
};

pub const MODULE_ID: &str = "plexus";

/// The connection's settings and rules, for the dialog.
pub fn policies(connection: &str) -> Request {
    request(
        Op::ConnectionPoliciesList,
        &json!({ "connection_id": connection }),
    )
}

/// The newest page of the connection's history, or the one `cursor` names,
/// as the page before it gave it back.
pub fn audit(connection: &str, cursor: Option<&Value>) -> Request {
    let mut params = Map::new();
    params.insert("connection_id".into(), json!(connection));
    if let Some(cursor) = cursor {
        params.insert("cursor".into(), cursor.clone());
    }
    request(Op::ConnectionAuditList, &Value::Object(params))
}

/// Sets `action`'s setting (`*` for every action without its own).
pub fn set_policy(connection: &str, action: &str, effect: Effect) -> Request {
    request(
        Op::ConnectionPolicySet,
        &json!({ "connection_id": connection, "action": action, "effect": effect.wire() }),
    )
}

/// Adds the rule `rule` to `connection`.
pub fn add_rule(connection: &str, rule: &NewRule) -> Request {
    request(Op::ConnectionRuleAdd, &rule.params(connection))
}

/// Asks what the person would sign so that the rule `rule` of `connection`
/// counts on all of their computers. Service Connections keeps nothing of it.
pub fn prepare_rule(connection: &str, rule: &NewRule) -> Request {
    request(Op::ConnectionRulePrepare, &rule.params(connection))
}

/// Adds the rule `rule` to `connection` by the permission the person signed,
/// `container` in base64url. Service Connections asks nothing more, and the
/// same container answers like the first time however often it comes.
pub fn add_signed_rule(connection: &str, rule: &NewRule, container: &str) -> Request {
    request(
        Op::ConnectionRuleAdd,
        &rule.signed_params(connection, container),
    )
}

/// Removes the rule `id`.
pub fn revoke(id: &str) -> Request {
    request(Op::ConnectionRuleRevoke, &json!({ "id": id }))
}

/// Removing a denial can also ask for a device check. The service decides
/// whether to ask, so every rule removal must leave time for an answer.
pub fn options(op: Op) -> CallOptions {
    super::operation_options(op, super::call_options(), None)
}

// ---- The settings and rules

/// An action's setting: what happens when an Alfonso takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// The person gets a card each time.
    AskFirst,
    /// It runs without asking.
    Allow,
    /// It is always refused.
    Block,
    /// A setting newer than this app.
    #[serde(other)]
    Other,
}

impl Effect {
    /// The three the person can pick, in the menu's order.
    pub const CHOICES: [Effect; 3] = [Effect::AskFirst, Effect::Allow, Effect::Block];

    pub fn wire(self) -> &'static str {
        match self {
            Self::AskFirst => "ask_first",
            Self::Allow => "allow",
            Self::Block => "block",
            Self::Other => "other",
        }
    }
}

/// The served phrases an action is told with, where the connection's
/// catalog has reviewed them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Words {
    /// The verb phrase before a target: "send mail to". A phrase the
    /// catalog has none for is left out, and the action's title stands in.
    #[serde(default)]
    pub to: Option<String>,
    /// The third-person phrase: "sends mail". Left out the same way.
    #[serde(default)]
    pub does: Option<String>,
}

fn available() -> bool {
    true
}

/// One action's row.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Policy {
    /// The action's name, which every write names; `*` for the setting of
    /// every action without its own.
    pub action: String,
    /// Only switched-off actions carry an availability flag in the listing.
    #[serde(default = "available")]
    pub available: bool,
    /// Only a reviewed mail-send action carries this marker. An address
    /// target by itself does not identify a send (drafts can have one too).
    #[serde(default)]
    pub email_send: bool,
    /// The action's title ("Send mail"). An earlier build than the samples'
    /// serves none; the action's name stands in.
    #[serde(default)]
    pub title: Option<String>,
    /// The person's own setting; `None` when they never set one. Each of
    /// the three settings must be there, `null` or not: a missing one would
    /// read as unset.
    #[serde(deserialize_with = "present")]
    pub setting: Option<Effect>,
    /// The catalog's default. `None` on the `*` row.
    #[serde(deserialize_with = "present")]
    pub default: Option<Effect>,
    /// The setting in force: the action's own, else the `*` row's, else the
    /// default. `None` on the `*` row.
    #[serde(deserialize_with = "present")]
    pub in_force: Option<Effect>,
    /// The kinds of target the action names (`email`, `web.host`), sorted.
    /// No list would say nothing of what a rule may name, so there is no
    /// default.
    pub targets: Vec<String>,
    /// Absent where the catalog reviewed no phrases for the action.
    #[serde(default)]
    pub words: Option<Words>,
}

/// Reads a member that may be `null` but must be there.
fn present<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Effect>, D::Error> {
    Option::<Effect>::deserialize(deserializer)
}

/// Whether a rule lets the action through or forbids it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleEffect {
    Allow,
    Deny,
}

impl RuleEffect {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Deny => "deny",
        }
    }
}

/// Who a rule is for, or who made a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HolderKind {
    /// One Alfonso, by its id.
    Agent,
    /// Every Alfonso on this computer.
    AnyLocal,
    /// A module of this computer.
    Module,
    /// Another computer the person paired, by the label it is shown with.
    Paired,
    /// A holder newer than this app.
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Holder {
    pub kind: HolderKind,
    /// The Alfonso's id, on an Alfonso's rule or call only.
    #[serde(default)]
    pub agent_id: Option<String>,
    /// The words a paired computer is shown with; other holders have none.
    #[serde(default)]
    pub label: Option<String>,
}

/// How much a rule's target covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// The one address or site.
    Exact,
    /// Everything at the domain.
    Domain,
}

impl Scope {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Domain => "domain",
        }
    }
}

/// The address, site or domain a rule names.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Target {
    /// `email` or `web.host`, as the action's `targets` name them.
    pub kind: String,
    pub scope: Scope,
    pub value: String,
}

/// One rule of the connection.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Rule {
    /// The id that removes it.
    pub id: String,
    /// The action it is about; `*` for every action.
    pub action: String,
    /// A rule may outlive its action. Only switched-off actions send false.
    #[serde(default = "available")]
    pub available: bool,
    /// The action's title, as on a [`Policy`]; an earlier build serves
    /// none.
    #[serde(default)]
    pub title: Option<String>,
    pub effect: RuleEffect,
    pub holder: Holder,
    /// A rule on one whole action, or every action, names none.
    #[serde(default)]
    pub target: Option<Target>,
    /// The card whose answer made the rule; a rule the person added here
    /// has none.
    #[serde(default)]
    pub card_ref: Option<String>,
    /// The id of the "Don't allow" that covers all this permission covers, so
    /// that it never counts while that one stands. Absent when none does, on a
    /// "Don't allow" itself, and from an earlier build.
    #[serde(default)]
    pub stopped_by: Option<String>,
    /// A "Don't allow" that counts on several of the person's computers. Only
    /// Approvals takes one back, so `permissions.revoke` refuses it. Absent on
    /// every rule of this computer alone, and from an earlier build.
    #[serde(default)]
    pub shared: bool,
    /// Absent where the catalog reviewed no phrases for the action.
    #[serde(default)]
    pub words: Option<Words>,
}

/// The answer to `policies.list`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub policies: Vec<Policy>,
    pub rules: Vec<Rule>,
    /// How many rules didn't fit in the answer; none when all did.
    pub rules_omitted: Option<u64>,
}

/// The refusal in a reply's body, if it holds one: its code, message and
/// detail.
pub(crate) fn body_refusal(value: &Value) -> Option<(&str, &str, Option<&Value>)> {
    let error = value.get("error")?;
    let words = |key| error.get(key).and_then(Value::as_str).unwrap_or_default();
    Some((words("code"), words("message"), error.get("detail")))
}

/// Each row of the list `name` that reads as `T`; the rest are logged by
/// their place in the list and left out.
fn rows<T: serde::de::DeserializeOwned>(
    value: &mut Value,
    name: &str,
    op: Op,
) -> Result<Vec<T>, String> {
    let Some(Value::Array(rows)) = value.get_mut(name).map(Value::take) else {
        return Err(format!("the answer has no `{name}` list"));
    };
    Ok(rows
        .into_iter()
        .enumerate()
        .filter_map(|(index, row)| match serde_json::from_value(row) {
            Ok(row) => Some(row),
            Err(error) => {
                crate::log_line!("{}: unreadable {name} row {index}: {error}", op.name());
                None
            }
        })
        .collect())
}

/// A read's reply, or why it can't be shown, for the log.
fn read_reply<T>(
    reply: Result<Vec<u8>, CallError>,
    what: &str,
    decode: impl FnOnce(&[u8]) -> Result<T, String>,
) -> Result<T, String> {
    match reply {
        Ok(body) => decode(&body),
        Err(CallError::Module(refusal)) => Err(read_refusal(
            MODULE_ID,
            what,
            &refusal.code,
            &refusal.message,
            false,
            None,
        )),
        Err(error) => Err(out_of_reach(MODULE_ID, &error)),
    }
}

/// The body of `policies.list`'s answer.
pub fn decode_policies(body: &[u8]) -> Result<Listed, String> {
    let mut value = result_or_bare(body).map_err(|error| format!("unreadable: {error}"))?;
    if let Some((code, message, _)) = body_refusal(&value) {
        return Err(read_refusal(
            MODULE_ID,
            "a connection’s settings",
            code,
            message,
            false,
            None,
        ));
    }
    Ok(Listed {
        policies: rows(&mut value, "policies", Op::ConnectionPoliciesList)?,
        rules: rows(&mut value, "rules", Op::ConnectionPoliciesList)?,
        rules_omitted: value.get("rules_omitted").and_then(Value::as_u64),
    })
}

/// What `policies.list`'s call came to: the settings and rules, or why
/// there are none, for the log.
pub fn policies_reply(reply: Result<Vec<u8>, CallError>) -> Result<Listed, String> {
    read_reply(reply, "a connection’s settings", decode_policies)
}

// ---- The history

/// What became of a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Allowed,
    /// Held for the person's answer to a card.
    Held,
    Refused,
    /// A verdict newer than this app.
    #[serde(other)]
    Other,
}

/// One target of a call.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CallTarget {
    pub kind: String,
    pub value: String,
    /// The rule that let this target through, if one did.
    #[serde(default)]
    pub rule_id: Option<String>,
}

/// One call an Alfonso made through the connection. Its message is never
/// kept; its targets are.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Entry {
    /// The entry's place in the connection's journal, which tells two
    /// entries apart across pages.
    pub journal_id: i64,
    /// The catalog's label for the action, its name where it has none: the
    /// only name an entry gives its action.
    pub action_label: String,
    /// The action's title, as on a [`Policy`]; an earlier build serves
    /// none, and the label stands in.
    #[serde(default)]
    pub title: Option<String>,
    pub holder: Holder,
    /// When, in milliseconds since the epoch.
    pub ts: i64,
    pub verdict_code: Verdict,
    /// Why it came to that, which the row words (see
    /// `alfonso_core::panes::connection_rules`); none when not recorded.
    #[serde(default)]
    pub reason_code: Option<String>,
    /// The same as the service writes it. For a card that ended without an
    /// answer (`consent_expired`) or was withdrawn (`consent_withdrawn`) it is
    /// a finished sentence, which the row shows; other reasons aren't written
    /// for the person.
    #[serde(default)]
    pub reason: Option<String>,
    /// The rule that decided it, whether it let the call through or refused
    /// it.
    #[serde(default)]
    pub rule_id: Option<String>,
    /// A call that names no target has none.
    #[serde(default)]
    pub targets: Vec<CallTarget>,
}

/// One page of the history.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub entries: Vec<Entry>,
    /// What names the next, older page, handed back as it came; none when
    /// there is no older one.
    pub next_cursor: Option<Value>,
}

/// The body of `audit.list`'s answer.
pub fn decode_audit(body: &[u8]) -> Result<Page, String> {
    let mut value = result_or_bare(body).map_err(|error| format!("unreadable: {error}"))?;
    if let Some((code, message, _)) = body_refusal(&value) {
        return Err(read_refusal(
            MODULE_ID,
            "a connection’s history",
            code,
            message,
            false,
            None,
        ));
    }
    let next_cursor = value
        .get("next_cursor")
        .filter(|cursor| !cursor.is_null())
        .cloned();
    Ok(Page {
        entries: rows(&mut value, "entries", Op::ConnectionAuditList)?,
        next_cursor,
    })
}

/// What `audit.list`'s call came to.
pub fn audit_reply(reply: Result<Vec<u8>, CallError>) -> Result<Page, String> {
    read_reply(reply, "a connection’s history", decode_audit)
}

// ---- The writes

/// Why a write didn't change anything, or may not have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// General connection rules cannot grant permission to send mail.
    EmailRuleRequired,
    /// The action was switched off after the list was read.
    ActionUnavailable,
    /// The person declined this computer's check.
    Declined,
    /// The check could not be completed. A removal doesn't distinguish a
    /// cancelled check from one the device couldn't show.
    CheckUnavailable,
    /// A domain rule may not cover a public mail domain such as gmail.com.
    PublicMailDomain,
    /// The value isn't an address or a site of the target's kind.
    NotATarget,
    /// A "Don't allow" covers everything this rule would allow, so it could
    /// never take effect.
    StoppedByDeny,
    /// Anything else, with its code in the log; or no answer, or one this
    /// app can't read.
    Other,
}

/// The refusal Service Connections answers `code` with.
pub(crate) fn refused_by(code: &str) -> Refusal {
    match code {
        "email_rule_required" => Refusal::EmailRuleRequired,
        "action_unavailable" => Refusal::ActionUnavailable,
        "operator_confirmation_unavailable" => Refusal::CheckUnavailable,
        "public_mail_domain" => Refusal::PublicMailDomain,
        "invalid_target_value" => Refusal::NotATarget,
        "stopped_by_deny" => Refusal::StoppedByDeny,
        _ => Refusal::Other,
    }
}

/// The `outcome` of a write's answer body, or the refusal it holds.
fn outcome(op: Op, body: &[u8]) -> Result<(String, Value), Refusal> {
    let unreadable = || {
        crate::log_line!("{}: an answer this app cannot read", op.name());
        Refusal::Other
    };
    let value = result_or_bare(body).map_err(|_| unreadable())?;
    if let Some((code, message, detail)) = body_refusal(&value) {
        log_write_refusal_parts(MODULE_ID, op.name(), code, message, detail);
        return Err(refused_by(code));
    }
    let outcome = value
        .get("outcome")
        .and_then(Value::as_str)
        .ok_or_else(unreadable)?
        .to_owned();
    Ok((outcome, value))
}

/// What a write's call came to, as `answered` reads its body.
fn write_reply<T>(
    op: Op,
    reply: Result<Vec<u8>, CallError>,
    answered: impl FnOnce(&[u8]) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    match reply {
        Ok(body) => answered(&body),
        Err(CallError::Module(refusal)) => {
            log_write_refusal(MODULE_ID, op.name(), &refusal);
            Err(refused_by(&refusal.code))
        }
        Err(error) => {
            // The person's words don't name the failure; the log does,
            // with whether the write may have gone.
            let reason = out_of_reach(MODULE_ID, &error);
            crate::log_line!(
                "{}: no answer (may have been sent: {}): {reason}",
                op.name(),
                maybe_sent(&error)
            );
            Err(Refusal::Other)
        }
    }
}

/// What `policies.set`'s call came to: saved, or why not.
pub fn set_reply(reply: Result<Vec<u8>, CallError>) -> Result<(), Refusal> {
    let op = Op::ConnectionPolicySet;
    write_reply(op, reply, |body| match outcome(op, body)?.0.as_str() {
        "set" => Ok(()),
        "declined" => Err(Refusal::Declined),
        other => {
            crate::log_line!("{}: an outcome this app doesn't know: {other:?}", op.name());
            Err(Refusal::Other)
        }
    })
}

/// A rule `rules.add` saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Added {
    /// Saved now, under this id.
    Added(String),
    /// The same rule was there already.
    Unchanged,
}

/// What `rules.add`'s call came to.
pub fn add_reply(reply: Result<Vec<u8>, CallError>) -> Result<Added, Refusal> {
    let op = Op::ConnectionRuleAdd;
    write_reply(op, reply, |body| {
        let (outcome, value) = outcome(op, body)?;
        match outcome.as_str() {
            "added" => Ok(Added::Added(
                value
                    .get("rule_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            )),
            "unchanged" => Ok(Added::Unchanged),
            "declined" => Err(Refusal::Declined),
            other => {
                crate::log_line!("{}: an outcome this app doesn't know: {other:?}", op.name());
                Err(Refusal::Other)
            }
        }
    })
}

/// Why a rule with a signed permission wasn't added, or may not have been.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotTaken {
    /// What the person signed doesn't count here any more: the service, or
    /// what may be given, changed since it was prepared.
    Changed,
    /// Service Connections can't take it yet, for a reason that goes away by
    /// itself. The same permission can go again.
    NotYet,
    /// No answer came, or one this app can't read, so the rule may be there.
    /// The same permission can go again: it never counts twice.
    Unanswered,
    /// It was refused for good, as a rule without a signature is.
    Refused(Refusal),
}

/// What `rules.add`'s call with a signed permission came to.
pub fn signed_add_reply(reply: Result<Vec<u8>, CallError>) -> Result<Added, NotTaken> {
    let by_code = |code: &str, later: bool| match code {
        "grant_changed" => NotTaken::Changed,
        _ if later => NotTaken::NotYet,
        _ => NotTaken::Refused(refused_by(code)),
    };
    let later = |detail: Option<&Value>| detail.is_some_and(|it| it["retryable"] == true);
    let not_taken = match &reply {
        Ok(body) => match result_or_bare(body) {
            Ok(value) => match body_refusal(&value) {
                Some((code, _, detail)) => {
                    // A refusal in the body can hold the mark beside its code.
                    let later = later(detail) || value["error"]["retryable"] == true;
                    Some(by_code(code, later))
                }
                // A plain local add can say "added" too. Publish the record
                // only when the service says it took a shared rule.
                None if value["shared"] == true
                    && matches!(value["outcome"].as_str(), Some("added" | "unchanged")) =>
                {
                    None
                }
                None => Some(NotTaken::Unanswered),
            },
            Err(_) => Some(NotTaken::Unanswered),
        },
        Err(CallError::Module(error)) => Some(by_code(&error.code, later(error.detail.as_ref()))),
        Err(_) => Some(NotTaken::Unanswered),
    };
    // The log says what the answer was, as for a rule without a signature.
    let added = add_reply(reply);
    match (not_taken, added) {
        (Some(why), _) => Err(why),
        (None, Ok(added)) => Ok(added),
        (None, Err(refusal)) => Err(NotTaken::Refused(refusal)),
    }
}

/// What `permissions.revoke`'s call came to. Any answer that isn't a
/// refusal counts as done: the settings are read again after it, and show
/// whether the rule is still there.
pub fn revoke_reply(reply: Result<Vec<u8>, CallError>) -> Result<(), Refusal> {
    let op = Op::ConnectionRuleRevoke;
    write_reply(op, reply, |body| {
        let value = result_or_bare(body).map_err(|_| {
            crate::log_line!("{}: an answer this app cannot read", op.name());
            Refusal::Other
        })?;
        match body_refusal(&value) {
            Some((code, message, detail)) => {
                log_write_refusal_parts(MODULE_ID, op.name(), code, message, detail);
                if code == "operator_confirmation_declined" {
                    Err(Refusal::CheckUnavailable)
                } else {
                    Err(refused_by(code))
                }
            }
            None => Ok(()),
        }
    })
}

/// A rule the person is adding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewRule {
    /// The action, or `*` for every action.
    pub action: String,
    /// One Alfonso by id, or every Alfonso (`None`).
    pub agent: Option<String>,
    /// The address, site or domain; none for every call of the action.
    pub target: Option<(String, Scope, String)>,
    pub effect: RuleEffect,
}

impl NewRule {
    /// The request's parameters, which name exactly the rule the press
    /// shows.
    pub fn params(&self, connection: &str) -> Value {
        let holder = match &self.agent {
            Some(agent) => json!({ "kind": "agent", "agent_id": agent }),
            None => json!({ "kind": "any_local" }),
        };
        let mut params = json!({
            "connection_id": connection,
            "action": self.action,
            "holder": holder,
            "effect": self.effect.wire(),
        });
        if let Some((kind, scope, value)) = &self.target {
            params["target"] = json!({ "kind": kind, "scope": scope.wire(), "value": value });
        }
        params
    }

    /// The same with the permission the person signed for it, `container` in
    /// base64url.
    pub fn signed_params(&self, connection: &str, container: &str) -> Value {
        let mut params = self.params(connection);
        params["container_b64url"] = json!(container);
        params
    }
}

#[cfg(test)]
mod tests;
