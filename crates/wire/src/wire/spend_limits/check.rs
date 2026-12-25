//! `spend.limits.media_check`: for one Alfonso, and the project it works
//! in when there is one, what each kind of media would meet on this
//! computer now. For each kind it says whether a request is asked about or
//! goes ahead within a limit, the rule that decides or that the default
//! does, every media allowance that would count it, and apart from them
//! the ordinary spending limits that apply. It is a read: it makes nothing,
//! reserves nothing and changes no limit.
//!
//! What it reports is never taken further than it goes. A kind whose
//! answer names another target, a limit that doesn't cover it, a selected
//! rule it doesn't list, or copies of one shared allowance that disagree,
//! makes no promise of a permission or a price.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::{Map, Value};
use subc_client_rs::SubcConsumer;

use super::media::{
    self, Allowance, Balance, Listed, MediaKind, MediaRule, RuleMode, RuleTarget, Span,
};
use super::{Op, Sent, Unread, call_options, decode, request};

/// Whom a check is for. Only an Alfonso named by a non-blank id can be
/// checked, and a project, when one is named, is never left out or
/// swapped for another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CheckParams {
    agent_id: String,
    /// Left out of the request when there is none, never sent as null.
    #[serde(skip_serializing_if = "Option::is_none")]
    project_id: Option<String>,
}

impl CheckParams {
    /// None when the Alfonso's id, or a project id that was given, is blank.
    pub fn new(agent_id: &str, project_id: Option<&str>) -> Option<Self> {
        let named = |id: &str| !id.trim().is_empty();
        if !named(agent_id) || project_id.is_some_and(|id| !named(id)) {
            return None;
        }
        Some(Self {
            agent_id: agent_id.to_owned(),
            project_id: project_id.map(str::to_owned),
        })
    }

    pub fn agent_id(&self) -> &str {
        &self.agent_id
    }

    pub fn project_id(&self) -> Option<&str> {
        self.project_id.as_deref()
    }
}

/// What a kind of media meets when nothing has used up a limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckMode {
    /// Each request is asked about.
    Ask,
    /// Requests go ahead within the limits listed.
    Limit,
}

/// What decides a kind's mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selected {
    /// The saved rule with this id.
    Rule(String),
    /// No rule applies: the reply said so with `default: true`.
    Default,
    /// The reply named neither, or both: no rule and no default is said.
    Unnamed,
}

/// Why a kind's answer promises no permission and no price.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Doubt {
    /// A limit is for another Alfonso, project or workspace, or one the
    /// reply doesn't let this app confirm.
    ForeignTarget,
    /// A limit doesn't cover this kind.
    OutsideCovers,
    /// Within a limit, the selected rule is not among the kind's limits.
    MissingSelected,
    /// A limit shared with other kinds is reported differently under one
    /// of them.
    Divergent,
    /// The reply named no rule and no default, or both.
    Unselected,
    /// A limit couldn't be read, repeats another, or its figures were
    /// withheld.
    Incomplete,
    /// A one-off amount came without a start this app can read.
    NoStart,
}

/// One kind's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindCheck {
    pub mode: CheckMode,
    pub selected: Selected,
    /// Every media allowance that would count a request of this kind, in
    /// the order sent. Each one is a limit, never an ask.
    pub limits: Vec<MediaRule>,
    pub doubts: BTreeSet<Doubt>,
}

impl KindCheck {
    /// Whether the answer may be shown as a permission and a price: only
    /// when nothing about it is in doubt.
    pub fn promises(&self) -> bool {
        self.doubts.is_empty()
    }
}

/// Whom an ordinary spending limit is for.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OrdinaryScope {
    Overall,
    Alfonso(String),
    Project(String),
    SignIn(String),
}

/// One ordinary spending limit that applies to the checked Alfonso, apart
/// from the media allowances. Its span is a day or a month.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrdinaryLimit {
    pub scope: OrdinaryScope,
    pub allowance: Allowance,
    /// It names another Alfonso or project than the one checked.
    pub foreign: bool,
}

/// The reply to `spend.limits.media_check`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaCheck {
    /// The kinds the reply answered for and this app could read. A kind
    /// the reply left out is not answered, and none is made up for it.
    pub kinds: BTreeMap<MediaKind, KindCheck>,
    /// Kinds the reply named that this app couldn't read, or by a word it
    /// doesn't know: any makes the check incomplete.
    pub dropped_kinds: usize,
    pub ordinary: Sent<Listed<OrdinaryLimit>>,
    /// The workspace of the checked project, when the reply named one.
    pub workspace_id: Option<String>,
}

/// Whether a limit is for someone other than the one checked.
fn foreign(target: &RuleTarget, asked: &CheckParams, workspace: Option<&str>) -> bool {
    match target {
        RuleTarget::Overall => false,
        RuleTarget::Alfonso(id) => *id != asked.agent_id,
        RuleTarget::Project(id) => asked.project_id() != Some(id.as_str()),
        RuleTarget::Workspace(id) => workspace != Some(id.as_str()),
    }
}

/// Reads one kind's answer. The doubts that depend on other kinds are
/// added once every kind is read.
fn kind(
    kind: MediaKind,
    value: &Value,
    asked: &CheckParams,
    workspace: Option<&str>,
    unreadable: &mut Vec<String>,
) -> Result<KindCheck, String> {
    let members = value.as_object().ok_or("not an object")?;
    let mode = match members.get("mode") {
        Some(Value::Object(_)) => return Err(media::settings_form("mode")),
        _ => match media::word(members, "mode")? {
            "ask" => CheckMode::Ask,
            "limit" => CheckMode::Limit,
            _ => return Err("a mode this app doesn't know".into()),
        },
    };
    let rule_id = media::id(members, "rule_id")?;
    let default = match members.get("default") {
        None => false,
        Some(Value::Bool(default)) => *default,
        Some(_) => return Err("default is not true or false".into()),
    };
    let Some(Value::Array(entries)) = members.get("limits") else {
        return Err("no list of limits".into());
    };
    let what = format!("{} limit", kind.word());
    let listed = media::rules(&what, entries, true, unreadable);
    let mut doubts = BTreeSet::new();
    if !listed.complete() {
        doubts.insert(Doubt::Incomplete);
    }
    for rule in &listed.items {
        match &rule.mode {
            RuleMode::Limit(Allowance {
                balance: Balance::NoStart,
                ..
            }) => {
                doubts.insert(Doubt::NoStart);
            }
            RuleMode::Limit(Allowance {
                balance: Balance::Unreconciled,
                ..
            }) => {
                doubts.insert(Doubt::Incomplete);
            }
            RuleMode::Limit(_) | RuleMode::Ask => {}
        }
        if foreign(&rule.target, asked, workspace) {
            doubts.insert(Doubt::ForeignTarget);
        }
        if !rule.covers.includes(kind) {
            doubts.insert(Doubt::OutsideCovers);
        }
    }
    let limits = listed.items;
    let selected = match (rule_id, default) {
        (Some(id), false) => Selected::Rule(id),
        (None, true) => Selected::Default,
        _ => {
            doubts.insert(Doubt::Unselected);
            Selected::Unnamed
        }
    };
    if mode == CheckMode::Limit {
        let listed = match &selected {
            Selected::Rule(id) => limits.iter().any(|limit| limit.rule_id == *id),
            Selected::Default | Selected::Unnamed => false,
        };
        if !listed {
            doubts.insert(Doubt::MissingSelected);
        }
    }
    Ok(KindCheck {
        mode,
        selected,
        limits,
        doubts,
    })
}

/// Marks every kind holding a copy of a shared allowance that differs from
/// another copy of it.
fn divergent(kinds: &mut BTreeMap<MediaKind, KindCheck>) {
    let mut first: BTreeMap<String, MediaRule> = BTreeMap::new();
    let mut differ = BTreeSet::new();
    for check in kinds.values() {
        for limit in &check.limits {
            match first.get(&limit.rule_id) {
                None => {
                    first.insert(limit.rule_id.clone(), limit.clone());
                }
                Some(seen) if seen != limit => {
                    differ.insert(limit.rule_id.clone());
                }
                Some(_) => {}
            }
        }
    }
    for check in kinds.values_mut() {
        if check
            .limits
            .iter()
            .any(|limit| differ.contains(&limit.rule_id))
        {
            check.doubts.insert(Doubt::Divergent);
        }
    }
}

fn ordinary_scope(members: &Map<String, Value>) -> Result<OrdinaryScope, String> {
    let scope = media::word(members, "scope")?;
    let id = media::id(members, "id")?;
    match (scope, id) {
        ("overall", None) => Ok(OrdinaryScope::Overall),
        ("overall", Some(_)) => Err("an overall limit names a target".into()),
        ("alfonso" | "project" | "sign_in", None) => Err(format!("a {scope} limit names no id")),
        ("alfonso", Some(id)) => Ok(OrdinaryScope::Alfonso(id)),
        ("project", Some(id)) => Ok(OrdinaryScope::Project(id)),
        ("sign_in", Some(id)) => Ok(OrdinaryScope::SignIn(id)),
        _ => Err("a scope this app doesn't know".into()),
    }
}

fn ordinary_limit(
    value: &Value,
    asked: &CheckParams,
    notes: &mut Vec<String>,
) -> Result<OrdinaryLimit, String> {
    let members = value.as_object().ok_or("not an object")?;
    if ["rule_id", "covers", "mode"]
        .iter()
        .any(|name| members.contains_key(*name))
    {
        return Err("a media rule, not an ordinary limit".into());
    }
    let scope = ordinary_scope(members)?;
    let allowance = media::allowance(members, &[Span::Day, Span::Month], notes)?;
    let foreign = match &scope {
        OrdinaryScope::Overall | OrdinaryScope::SignIn(_) => false,
        OrdinaryScope::Alfonso(id) => *id != asked.agent_id,
        OrdinaryScope::Project(id) => asked.project_id() != Some(id.as_str()),
    };
    Ok(OrdinaryLimit {
        scope,
        allowance,
        foreign,
    })
}

/// Reads `ordinary_limits` row by row. Two rows for the same scope and
/// period can't both be the limit, so each is dropped.
fn ordinary(
    value: Option<&Value>,
    asked: &CheckParams,
    unreadable: &mut Vec<String>,
) -> Sent<Listed<OrdinaryLimit>> {
    let entries = match value {
        None => return Sent::Absent,
        Some(Value::Array(entries)) => entries,
        Some(_) => {
            unreadable.push("cannot read ordinary_limits: not a list".into());
            return Sent::Unreadable;
        }
    };
    let mut read = Vec::new();
    let mut dropped = 0;
    for (at, entry) in entries.iter().enumerate() {
        let mut notes = Vec::new();
        match ordinary_limit(entry, asked, &mut notes) {
            Ok(limit) => {
                unreadable.extend(
                    notes
                        .into_iter()
                        .map(|note| format!("ordinary limit {at}: {note}")),
                );
                read.push((at, limit));
            }
            Err(error) => {
                unreadable.push(format!("cannot read ordinary limit {at}: {error}"));
                dropped += 1;
            }
        }
    }
    let mut seen: BTreeMap<(&OrdinaryScope, Span), usize> = BTreeMap::new();
    for (_, limit) in &read {
        *seen
            .entry((&limit.scope, limit.allowance.span))
            .or_default() += 1;
    }
    let repeated: BTreeSet<usize> = read
        .iter()
        .filter(|(_, limit)| seen[&(&limit.scope, limit.allowance.span)] > 1)
        .map(|(at, _)| *at)
        .collect();
    for at in &repeated {
        unreadable.push(format!(
            "cannot read ordinary limit {at}: it has the scope and period of another"
        ));
    }
    dropped += repeated.len();
    let items = read
        .into_iter()
        .filter(|(at, _)| !repeated.contains(at))
        .map(|(_, limit)| limit)
        .collect();
    Sent::Read(Listed { items, dropped })
}

/// The check, with a line for each part this app can't read. `asked` is
/// what the check was asked for, which every limit is compared with. The
/// lines go to the log: they name members, kinds and row positions, never
/// ids or amounts.
pub fn media_check_reply(
    body: &[u8],
    asked: &CheckParams,
) -> Result<(MediaCheck, Vec<String>), String> {
    let refused = |why: &str| format!("a media check this app cannot read: {why}");
    let reply: Value = decode(body).map_err(|_| refused("invalid reply"))?;
    let members = reply.as_object().ok_or_else(|| refused("not an object"))?;
    let Some(Value::Object(answers)) = members.get("media") else {
        return Err(refused("media is not an object"));
    };
    let mut unreadable = Vec::new();
    let workspace_id = match media::id(members, "workspace_id") {
        Ok(id) => id,
        Err(error) => {
            unreadable.push(format!("cannot read the workspace: {error}"));
            None
        }
    };
    let mut kinds = BTreeMap::new();
    let mut dropped_kinds = 0;
    for (at, (word, value)) in answers.iter().enumerate() {
        let Some(which) = MediaKind::of(word) else {
            unreadable.push(format!(
                "cannot read media answer {at}: a kind this app doesn't know"
            ));
            dropped_kinds += 1;
            continue;
        };
        match kind(
            which,
            value,
            asked,
            workspace_id.as_deref(),
            &mut unreadable,
        ) {
            Ok(check) => {
                kinds.insert(which, check);
            }
            Err(error) => {
                unreadable.push(format!("cannot read the {word} answer: {error}"));
                dropped_kinds += 1;
            }
        }
    }
    divergent(&mut kinds);
    let check = MediaCheck {
        kinds,
        dropped_kinds,
        ordinary: ordinary(members.get("ordinary_limits"), asked, &mut unreadable),
        workspace_id,
    };
    Ok((check, unreadable))
}

/// Checks what media would meet for `asked`, on this computer only.
pub async fn media_check(
    consumer: &SubcConsumer,
    asked: &CheckParams,
) -> Result<MediaCheck, Unread> {
    let (target, identity, body) = request(Op::SpendLimitsMediaCheck, asked);
    let bytes = crate::wire::call(consumer, target, identity, body, call_options())
        .await
        .map_err(|error| super::unread(&error))?;
    let (check, unreadable) = media_check_reply(&bytes, asked).map_err(|why| {
        crate::log_line!("spend limits: {why}");
        Unread::Refused(
            concat!(
                crate::module_name!(ASTROCYTE),
                " sent a media check this app can\u{2019}t read."
            )
            .into(),
        )
    })?;
    for line in unreadable {
        crate::log_line!("spend limits: {line}");
    }
    Ok(check)
}

#[cfg(test)]
mod tests;
