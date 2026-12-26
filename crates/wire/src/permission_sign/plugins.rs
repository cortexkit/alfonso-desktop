//! Turning a plugin on for a Fonso on all of the person's computers: what
//! Service Connections says would be signed (`plugin_access.prepare`), checked
//! for exactly that Fonso and that plugin, and made one press for all plugins
//! of one Save.
//!
//! As for the Permissions page's rows, the sentence and the computers are made
//! from the bytes that get signed, and only names come from the answer. The
//! Fonso's own name doesn't: this app knows it.
//!
//! The answer also says how it may be signed: `signing: "tap"` when this
//! computer's second key is enough, which asks nobody after the press. Whether
//! that key signs is decided with the press ([`super::Review::of`]).

use std::collections::BTreeMap;

use serde_json::Value;
use subc_client_rs::CallError;

pub use super::exactly::Fonso;
use super::exactly::{self, Named, Row};
use super::prepare::{self, New, Prepared, Record};
use super::{AT_ONCE, Action};
use crate::grant_review::SubjectKind;
use crate::wire::plugin_access::{Refusal, body_refusal, unprepared};
use crate::wire::{out_of_reach, result_or_bare};

const ISSUER: &str = "plexus";

/// What Service Connections said of one plugin.
#[derive(Debug, PartialEq)]
pub enum Answer {
    /// The plugin is turned on for this computer alone, without anything to
    /// sign: there is no other computer, or an earlier "no" keeps it here for
    /// now. The Save goes on as it is either way.
    ThisComputerOnly,
    /// The checked permission the person would sign.
    Permission(Box<Permission>),
    /// Nothing can be signed, so the plugin stays off.
    Refused(Refusal),
}

/// One plugin's permission, checked, with the names its answer gave.
#[derive(PartialEq)]
pub struct Permission {
    record: Record,
    names: Named,
    subject_names: Option<Value>,
}

impl std::fmt::Debug for Permission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Permission").finish_non_exhaustive()
    }
}

/// The answer to `plugin_access.prepare` for `fonso` and the plugin `package`.
pub fn read(fonso: &Fonso, package: &str, reply: Result<&[u8], &CallError>) -> Answer {
    let refused = |refusal: Option<Refusal>| match refusal {
        Some(refusal) => Answer::Refused(refusal),
        None => Answer::ThisComputerOnly,
    };
    let body = match reply {
        Ok(body) => body,
        Err(CallError::Module(error)) => {
            return refused(unprepared(
                &error.code,
                &error.message,
                error.detail.as_ref(),
            ));
        }
        // Whether or not it arrived, it was only a read.
        Err(error) => return Answer::Refused(Refusal::Unreached(out_of_reach(ISSUER, error))),
    };
    let Ok(reply) = result_or_bare(body) else {
        return Answer::Refused(Refusal::NotPrepared);
    };
    if let Some((code, message, detail)) = body_refusal(&reply) {
        return refused(unprepared(code, message, detail));
    }
    let records = reply["records"].as_array().map(Vec::as_slice);
    match records {
        Some([]) if reply["reason"] == "this_computer_only" || reply["reason"] == "stays_here" => {
            Answer::ThisComputerOnly
        }
        Some([entry]) => permission(fonso, package, entry, &reply).map_or_else(
            || {
                log_line!("plugin access: what was prepared isn't exactly what was asked for");
                Answer::Refused(Refusal::NotPrepared)
            },
            |permission| Answer::Permission(Box::new(permission)),
        ),
        _ => Answer::Refused(Refusal::NotPrepared),
    }
}

/// The permission in `entry`, when it lets `fonso` use `package` and does
/// nothing else, on exactly the computers `reply` names.
fn permission(fonso: &Fonso, package: &str, entry: &Value, reply: &Value) -> Option<Permission> {
    let row = Row {
        subject: (SubjectKind::Package, package),
        resource: None,
        action: None,
    };
    let (grant, names) = exactly::checked(ISSUER, fonso, &[row], entry, reply)?;
    Some(Permission {
        record: Record::as_prepared(grant, package, entry),
        names,
        subject_names: prepare::publishable_names(reply),
    })
}

/// The answers for all plugins of one Save, sorted by what follows from each.
#[derive(Debug, Default, PartialEq)]
pub struct Sorted {
    /// What one press signs; none when nothing is to be signed.
    pub prepared: Option<Prepared>,
    /// The plugins to turn on for this computer alone.
    pub here: Vec<String>,
    /// The plugins that stay off, and why.
    pub refused: Vec<(String, Refusal)>,
}

impl Sorted {
    /// What was prepared, when every plugin asked about has something to sign.
    pub fn whole(self) -> Result<Prepared, prepare::Refusal> {
        match self.prepared {
            Some(prepared) if self.here.is_empty() && self.refused.is_empty() => Ok(prepared),
            _ => Err(prepare::Refusal::Failed),
        }
    }
}

/// Sorts `answers`, each with its plugin's package, that were read for
/// `fonso` over the connection at `epoch`. Two that call one thing by
/// different names are both refused: their sentences would contradict each
/// other.
pub fn sort(fonso: &Fonso, epoch: u64, answers: Vec<(String, Answer)>) -> Sorted {
    let mut called: BTreeMap<(&'static str, String), Vec<(usize, String)>> = BTreeMap::new();
    for (at, (_, answer)) in answers.iter().enumerate() {
        if let Answer::Permission(permission) = answer {
            for (what, name) in &permission.names {
                let own = called.entry(what.clone()).or_default();
                own.push((at, name.clone()));
            }
        }
    }
    let spoiled: Vec<usize> = called
        .into_values()
        .filter(|names| names.iter().any(|(_, name)| *name != names[0].1))
        .flat_map(|names| names.into_iter().map(|(at, _)| at))
        .collect();
    let mut sorted = Sorted::default();
    let (mut records, mut subject_names) = (Vec::new(), serde_json::Map::new());
    for (at, (package, answer)) in answers.into_iter().enumerate() {
        match answer {
            Answer::ThisComputerOnly => sorted.here.push(package),
            Answer::Refused(refusal) => sorted.refused.push((package, refusal)),
            Answer::Permission(permission) if spoiled.contains(&at) || records.len() == AT_ONCE => {
                log_line!("plugin access: a prepared permission can't be signed with the others");
                drop(permission);
                sorted.refused.push((package, Refusal::NotPrepared));
            }
            Answer::Permission(permission) => {
                if let Some(Value::Object(names)) = permission.subject_names {
                    subject_names.extend(names);
                }
                records.push(permission.record);
            }
        }
    }
    sorted.prepared = (!records.is_empty()).then(|| Prepared {
        action: Action::SwitchOn,
        epoch,
        targets: Vec::new(),
        new: Some(New::Plugins(fonso.id.clone())),
        records,
        lets: None,
        subject_names: (!subject_names.is_empty()).then_some(Value::Object(subject_names)),
    });
    sorted
}
