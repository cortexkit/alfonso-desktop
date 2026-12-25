//! The standing rule that lets one Fonso send email through Gmail without
//! asking, saved with Plexus's `rules.add` as Service Connections recorded it
//! in `fixtures/email-send-v1.2/calls.json`:
//!
//! `rules.add {effect: "allow", email: {accounts, recipients}, holder: {kind:
//! "agent", agent_id}}` saves one rule per account, every one for the same
//! Fonso and the same recipients. The computer the rule sends through is the
//! computer the request goes to: it is not a member of the request, and the
//! service names it back as each rule's `email_scope.computer`. Service
//! Connections asks for this computer's own check (Touch ID, Windows Hello or
//! the password) before it saves, and checks the accounts again after it.
//!
//! The reply lists the rules saved. Only a list that holds exactly the
//! reviewed rule, one row per account and nothing else, confirms the save
//! ([`EmailRule::outcome`]). A refusal saved nothing. Anything else may or may
//! not have saved: it is never sent again, and only a fresh read of that
//! computer's permissions can say what happened.

use std::collections::HashSet;
use std::fmt;

use serde_json::{Map, Value, json};
use subc_client_rs::CallError;

use super::{MODULE_ID, Refusal, RuleEffect, refused_by};
use crate::gate::Operation;
use crate::wire::email_addresses::{Sender, Senders, ToPick, identifier, recipients};
use crate::wire::permissions::{EmailAccount, EmailRecipients, is_shared_row, read_email_scope};
use crate::wire::projects::computers::is_machine_id;
use crate::wire::{Op, Request, maybe_sent, request};

/// The most accounts one rule names: as many as the form's "All enabled
/// addresses" chooses at once.
const MOST_ACCOUNTS: usize = 16;

/// A standing Gmail rule exactly as the person reviewed it: the computer it
/// sends through, the Fonso it is for, the accounts in the order they were
/// reviewed and the recipients exactly as the sentence showed them.
#[derive(Clone, PartialEq, Eq)]
pub struct EmailRule {
    computer: String,
    agent_id: String,
    accounts: Vec<EmailAccount>,
    recipients: EmailRecipients,
}

// A rule holds addresses, account identifiers and recipients. Printed
// output says only how it is made up.
impl fmt::Debug for EmailRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EmailRule")
            .field("accounts", &self.accounts.len())
            .field("recipients", &self.recipients)
            .finish_non_exhaustive()
    }
}

/// What a rule is made of, as the person reviewed it: the Fonso and the
/// computer by ID, the accounts in the order they were reviewed, and the
/// recipients exactly as the reviewed sentence showed them.
#[derive(Clone, PartialEq, Eq)]
pub struct Reviewed {
    pub agent_id: String,
    pub computer: String,
    pub accounts: Vec<EmailAccount>,
    pub recipients: EmailRecipients,
}

/// What a `rules.add` for an email rule came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmailAdded {
    /// The reply holds exactly the reviewed rule: the IDs of its rows, in
    /// the order the accounts were reviewed.
    Confirmed(Vec<String>),
    /// The service refused the rule, and saved none of it.
    Refused(EmailRefusal),
    /// The request never reached the service: nothing was saved, and the
    /// computer's permissions need no read because of it.
    NotSent,
    /// The rule may or may not have been saved. It is never sent again on
    /// its own, and no later row that looks like it makes it a success.
    Unconfirmed,
}

impl EmailAdded {
    /// Whether the permissions of the computer the request went to must be
    /// read whole again: after every answer and every lost one, but not
    /// after a request that never left.
    pub fn owes_read(&self) -> bool {
        !matches!(self, Self::NotSent)
    }
}

/// Why the service refused an email rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmailRefusal {
    /// A reviewed account's sign-in changed after the review. The accounts
    /// must be read and reviewed again.
    ScopeChanged,
    /// A refusal a rule on a connection can also get, such as a public mail
    /// domain or a declined check.
    Rule(Refusal),
}

impl EmailRule {
    /// The rule `review` describes, if it is one this app may save: Gmail
    /// accounts only, from 1 to 16 of them on distinct connections, each
    /// identifier and address as a sender read admits it, a machine ID for
    /// the computer, and recipients already in the form the service stores.
    /// Nothing is trimmed, lowercased or converted here: a value that isn't
    /// already exact gives no rule.
    pub fn new(review: &Reviewed) -> Option<Self> {
        let gmail = review
            .accounts
            .iter()
            .all(|account| matches!(account, EmailAccount::Gmail { .. }));
        let senders = Senders::read(
            review
                .accounts
                .iter()
                .map(|account| Sender {
                    account: account.clone(),
                    name: None,
                })
                .collect(),
        );
        let accounts = gmail
            && (1..=MOST_ACCOUNTS).contains(&review.accounts.len())
            && senders.list().is_some();
        (accounts
            && is_machine_id(&review.computer)
            && identifier(&review.agent_id)
            && stored_form(&review.recipients))
        .then(|| Self {
            computer: review.computer.clone(),
            agent_id: review.agent_id.clone(),
            accounts: review.accounts.clone(),
            recipients: review.recipients.clone(),
        })
    }

    /// The machine ID of the computer the rule sends through, which is the
    /// computer the request must go to.
    pub fn computer(&self) -> &str {
        &self.computer
    }

    /// The request's parameters. Members are in the order the service's
    /// recordings list them, so the bytes sent can be compared with the
    /// recorded ones.
    pub fn params(&self) -> Value {
        let accounts: Vec<Value> = self
            .accounts
            .iter()
            .filter_map(|account| match account {
                EmailAccount::Gmail {
                    connection_id,
                    address,
                    credential_id,
                    account_id,
                } => Some(json!({
                    "account_id": account_id,
                    "address": address,
                    "connection_id": connection_id,
                    "credential_id": credential_id,
                })),
                // `new` admits Gmail accounts only.
                EmailAccount::AppleMail { .. } => None,
            })
            .collect();
        let recipients = match &self.recipients {
            EmailRecipients::Anyone => json!({ "kind": "anyone" }),
            EmailRecipients::Replies => json!({ "kind": "replies" }),
            EmailRecipients::Domain(domain) => json!({ "kind": "domain", "value": domain }),
            EmailRecipients::Exact(address) => json!({ "kind": "exact", "value": address }),
        };
        json!({
            "effect": RuleEffect::Allow.wire(),
            "email": { "accounts": accounts, "recipients": recipients },
            "holder": { "agent_id": self.agent_id, "kind": "agent" },
        })
    }

    /// The one `rules.add` that saves the whole rule. Where it goes on the
    /// computer is Plexus's management surface; which computer is the
    /// caller's to route, to [`Self::computer`] and nowhere else.
    pub fn request(&self) -> Request {
        request(Op::ConnectionRuleAdd, &self.params())
    }

    /// What the press on Allow sending authorises: this one `rules.add`, on
    /// the computer the rule sends through, with every account, the Fonso
    /// and the recipients exactly as reviewed. One press authorises the
    /// whole rule, never a row of it, and a rule that differs in any of
    /// them, or goes to another computer, is another operation.
    pub fn operation(&self) -> Operation {
        Operation {
            kind: Op::ConnectionRuleAdd.name(),
            target: self.computer.clone(),
            choice: self.params().to_string(),
        }
    }

    /// What the request's reply, or its failure, came to. A reply reads as
    /// a refusal or a confirmation only when it says one thing: an error
    /// without its code, or a refusal, an outcome and rules together, inside
    /// the management surface's `result` or beside it, leave the rule
    /// unconfirmed.
    pub fn outcome(&self, reply: Result<Vec<u8>, CallError>) -> EmailAdded {
        let body = match reply {
            Ok(body) => body,
            Err(CallError::Module(refusal)) => {
                return match refusal_code(&refusal.code) {
                    Some(code) => EmailAdded::Refused(refused(code)),
                    None => unconfirmed("an error frame without its code"),
                };
            }
            Err(error) => {
                // The client's words for a failure can carry what the module
                // or the link said, so only its kind is logged.
                let sent = maybe_sent(&error);
                crate::log_line!(
                    "{ADD}: no answer ({}; may have been sent: {sent})",
                    failure(&error)
                );
                return if sent {
                    EmailAdded::Unconfirmed
                } else {
                    EmailAdded::NotSent
                };
            }
        };
        let Ok(raw) = serde_json::from_slice::<Value>(&body) else {
            return unconfirmed("an answer this app cannot read");
        };
        // The management surface wraps its answer in `result`. Anything
        // beside it would be a second answer.
        let reply = match raw.as_object() {
            Some(top) if top.contains_key("result") && top.len() > 1 => {
                return unconfirmed("an answer beside its result");
            }
            Some(top) => top.get("result").unwrap_or(&raw),
            None => &raw,
        };
        let Some(reply) = reply.as_object() else {
            return unconfirmed("an answer that isn't an object");
        };
        let said = ["error", "outcome", "rules"]
            .iter()
            .filter(|member| reply.contains_key(**member))
            .count();
        if said > 1 {
            return unconfirmed("a refusal, an outcome or rules beside one another");
        }
        if reply.contains_key("error") {
            let code = reply
                .get("error")
                .and_then(|error| error.get("code"))
                .and_then(Value::as_str)
                .and_then(refusal_code);
            return match code {
                Some(code) => EmailAdded::Refused(refused(code)),
                None => unconfirmed("an error that isn't a refusal with its code"),
            };
        }
        // A declined check answers as it does for any rule. Any other
        // outcome says something this app doesn't know.
        if let Some(outcome) = reply.get("outcome") {
            return if outcome.as_str() == Some("declined") {
                crate::log_line!("{ADD}: the check was declined");
                EmailAdded::Refused(EmailRefusal::Rule(Refusal::Declined))
            } else {
                unconfirmed("an outcome this app doesn't know")
            };
        }
        match self.confirmed(reply) {
            Some(ids) => EmailAdded::Confirmed(ids),
            None => unconfirmed("rules that are not exactly the reviewed rule"),
        }
    }

    /// The IDs of the reply's rules, in the order the accounts were
    /// reviewed, when it holds one rule for each account and nothing else.
    fn confirmed(&self, reply: &Map<String, Value>) -> Option<Vec<String>> {
        let rows = reply.get("rules")?.as_array()?;
        if rows.len() != self.accounts.len() {
            return None;
        }
        let mut ids: Vec<Option<String>> = vec![None; self.accounts.len()];
        for row in rows {
            let (at, id) = self.matched(row)?;
            if ids[at].replace(id).is_some() {
                return None;
            }
        }
        let ids: Vec<String> = ids.into_iter().collect::<Option<_>>()?;
        let distinct: HashSet<&str> = ids.iter().map(String::as_str).collect();
        (distinct.len() == ids.len()).then_some(ids)
    }

    /// Which reviewed account `row` is the rule for, and its ID, if the row
    /// is that account's rule exactly as reviewed. The row's email scope is
    /// read with the inventory's own scope reader; every other member that
    /// could make the rule narrower, wider or someone else's is checked
    /// here, so a row this app would only half understand confirms nothing.
    fn matched(&self, row: &Value) -> Option<(usize, String)> {
        let row_members = row.as_object()?;
        let id = row_members
            .get("id")?
            .as_str()
            .filter(|id| !id.is_empty())?;
        let plain = row_members.get("module")?.as_str()? == MODULE_ID
            && row_members.get("scope")?.as_str()? == "email_send"
            // An allowing rule carries no effect at all.
            && !row_members.contains_key("effect")
            // A rule that ends, even with an expiry of null, isn't standing.
            && !row_members.contains_key("expires_at_ms")
            && !is_shared_row(row)
            && row_members
                .get("agent_id")
                .is_none_or(|agent| agent.as_str() == Some(self.agent_id.as_str()));
        if !plain || !self.holder(row_members.get("holder")?) {
            return None;
        }
        let scope = read_email_scope(row_members.get("email_scope")?, MODULE_ID)?;
        if scope.method() != "gmail"
            || scope.computer != self.computer
            || scope.recipients != self.recipients
        {
            return None;
        }
        let at = self
            .accounts
            .iter()
            .position(|account| *account == scope.account)?;
        let EmailAccount::Gmail { address, .. } = &self.accounts[at] else {
            return None;
        };
        (scope.from == [address.as_str()]).then(|| (at, id.to_owned()))
    }

    /// Whether `holder` is the reviewed Fonso itself, not its workers.
    fn holder(&self, holder: &Value) -> bool {
        holder.get("kind").and_then(Value::as_str) == Some("agent")
            && holder.get("agent_id").and_then(Value::as_str) == Some(self.agent_id.as_str())
            && holder
                .get("workers")
                .is_none_or(|workers| *workers == Value::Bool(false))
    }
}

/// How the log names this request.
const ADD: &str = "rules.add (email rule)";

/// The refusal Service Connections answered `code` with. Only the kind of
/// refusal reaches the log, never the code, message or detail: those come
/// from the reply, and a refusal's detail can name the accounts and
/// recipients.
pub fn refused(code: &str) -> EmailRefusal {
    let refusal = match code {
        "email_scope_changed" => EmailRefusal::ScopeChanged,
        code => EmailRefusal::Rule(refused_by(code)),
    };
    crate::log_line!("{ADD}: refused: {refusal:?}");
    refusal
}

fn unconfirmed(why: &str) -> EmailAdded {
    crate::log_line!("{ADD}: not confirmed: {why}");
    EmailAdded::Unconfirmed
}

/// A refusal's code, when it is one: a word with no space or control
/// character. A refusal without one says nothing certain.
fn refusal_code(code: &str) -> Option<&str> {
    identifier(code).then_some(code)
}

/// What kind of failure `error` is, in fixed words for the log.
fn failure(error: &CallError) -> &'static str {
    match error {
        CallError::DaemonTooOld { .. } => "the daemon is too old",
        CallError::NotSent(_) => "not sent",
        CallError::OutcomeUnknown(_) => "the outcome is unknown",
        CallError::Module(_) => "refused",
        CallError::RouteDead(_) => "the route ended",
        CallError::SubscriptionBackpressure(_) => "a subscription fell behind",
        CallError::StaleRouteHandle(_) => "a stale route handle",
        CallError::CapabilityUnprovided { .. }
        | CallError::CapabilityAmbiguous { .. }
        | CallError::InvalidCapabilityIdentifier { .. } => "no module answers for it",
    }
}

/// Whether `recipients` is already in the form the service stores, so that
/// what is sent is what the sentence showed, unchanged.
fn stored_form(to: &EmailRecipients) -> bool {
    let again = match to {
        EmailRecipients::Anyone => return true,
        EmailRecipients::Replies => return false,
        EmailRecipients::Domain(domain) => recipients(ToPick::Domain, domain),
        EmailRecipients::Exact(address) => recipients(ToPick::Exact, address),
    };
    again.as_ref() == Some(to)
}

#[cfg(test)]
mod tests;
