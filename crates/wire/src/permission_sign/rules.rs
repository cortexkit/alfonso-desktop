//! A rule that lets a Fonso use one tool of a plugin without asking, signed
//! once for all of the person's computers: what Service Connections says would
//! be signed (`rules.prepare`), checked for exactly that Fonso and that tool.
//!
//! As for a plugin that is turned on, the sentence is made from the bytes that
//! get signed, and only names come from the answer.

use serde_json::Value;
use subc_client_rs::CallError;

use super::Action;
use super::exactly::{self, Fonso, Row};
use super::prepare::{self, New, Prepared, Record};
use crate::grant_review::SubjectKind;
use crate::wire::connection_rules::{NewRule, Refusal, RuleEffect, body_refusal, refused_by};
use crate::wire::{not_offered, out_of_reach, result_or_bare};

const ISSUER: &str = "plexus";

/// What a rule is prepared for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    /// The connection of Service Connections that the rule is added to.
    pub connection: String,
    /// The package of the plugin that the connection belongs to, as the
    /// overview of connections names it. Without one nothing can be checked,
    /// so nothing is signed.
    pub plugin: Option<String>,
    /// The Fonso the rule is for; none for a rule about every Fonso, which no
    /// signed permission can be.
    pub fonso: Option<Fonso>,
    pub rule: NewRule,
}

/// What Service Connections said of one rule.
#[derive(Debug, PartialEq)]
pub enum Answer {
    /// The checked permission the person would sign.
    Permission(Box<Prepared>),
    /// The person has other computers, but this rule counts on this one only:
    /// for good, or until the moment given in milliseconds. A device whose
    /// clock is ahead said "no" to it, and only after that moment can anything
    /// take the place of that "no".
    StaysHere(Option<i64>),
    /// `rules.add` would refuse the rule.
    Refused(Refusal),
    /// Nothing to sign and nothing to say: this computer is the only one,
    /// Service Connections doesn't know the question, or its answer didn't
    /// come or isn't exactly what was asked for.
    Nothing,
}

/// The answer to `rules.prepare` for `wanted`, read over the connection at
/// `epoch`.
pub fn read(wanted: &Wanted, epoch: u64, reply: Result<&[u8], &CallError>) -> Answer {
    let refused = |code: &str| {
        if not_offered(code) {
            return Answer::Nothing;
        }
        log_line!("a rule for all computers: preparing it was refused: {code}");
        Answer::Refused(refused_by(code))
    };
    let body = match reply {
        Ok(body) => body,
        Err(CallError::Module(error)) => return refused(&error.code),
        Err(error) => {
            let why = out_of_reach(ISSUER, error);
            log_line!("a rule for all computers: nothing was prepared: {why}");
            return Answer::Nothing;
        }
    };
    let Ok(reply) = result_or_bare(body) else {
        log_line!("a rule for all computers: an answer this app cannot read");
        return Answer::Nothing;
    };
    if let Some((code, _, _)) = body_refusal(&reply) {
        return refused(code);
    }
    match reply["records"].as_array().map(Vec::as_slice) {
        Some([]) if reply["reason"] == "stays_here" => Answer::StaysHere(reply["from_ms"].as_i64()),
        Some([entry]) => prepared(wanted, epoch, entry, &reply).map_or_else(
            || {
                log_line!("a rule for all computers: what was prepared isn't what was asked for");
                Answer::Nothing
            },
            |prepared| Answer::Permission(Box::new(prepared)),
        ),
        _ => Answer::Nothing,
    }
}

/// What is signed in `entry`, when it is exactly the rule `wanted`.
fn prepared(wanted: &Wanted, epoch: u64, entry: &Value, reply: &Value) -> Option<Prepared> {
    let rule = &wanted.rule;
    let (fonso, plugin) = (wanted.fonso.as_ref()?, wanted.plugin.as_deref()?);
    // A shared permission is for one tool with any target. One for all tools,
    // or for a tool with one target, has no signed form.
    if rule.effect != RuleEffect::Allow
        || rule.action == "*"
        || rule.target.is_some()
        || rule.agent.as_ref() != Some(&fonso.id)
        || entry["signing"] != "check"
    {
        return None;
    }
    let tool = format!("tool.unasked:{}", rule.action);
    let row = Row {
        subject: (SubjectKind::Package, plugin),
        resource: None,
        action: Some(&tool),
    };
    let (grant, _) = exactly::checked(ISSUER, fonso, &[row], entry, reply)?;
    Some(Prepared {
        action: Action::AddRule,
        epoch,
        targets: Vec::new(),
        new: Some(New::Rule(rule.params(&wanted.connection).to_string())),
        records: vec![Record::granting(grant, &rule.action)],
        lets: None,
        subject_names: prepare::publishable_names(reply),
    })
}
