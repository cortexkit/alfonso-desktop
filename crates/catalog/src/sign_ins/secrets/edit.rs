//! Review and presentation of one saved secret's websites or value.

use std::borrow::Cow;

use serde::Serialize;

use super::{State, deposit, key_path, key_place};
use crate::gate::Operation;
use crate::wire::secrets::{Entry, Failure, HostRule, Kind, PutRequest, Unusable, edit as wire};

pub const MAX_WEBSITES: usize = 8;
pub const TOO_MANY_ADDITIONS: &str = "Add fewer websites at once.";
pub const ROW_GONE: &str = "This key doesn’t exist any more.";

const REPLACE_LOGIN: bool = true;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Websites,
    Key,
    Password,
}

impl Part {
    pub fn button(self) -> &'static str {
        match self {
            Self::Websites => "Edit…",
            Self::Key | Self::Password => "Replace…",
        }
    }

    pub fn save(self) -> &'static str {
        match self {
            Self::Websites => "Save",
            Self::Key | Self::Password => "Replace",
        }
    }

    pub fn uncertain(self) -> &'static str {
        match self {
            Self::Websites => {
                "It isn’t clear whether this was saved. Press Save again to find out."
            }
            Self::Key | Self::Password => {
                "It isn’t clear whether this was saved. Press Replace again to find out."
            }
        }
    }
}

/// A row that can be acted on, with every field that affects what is reviewed.
/// A permission's countdown or an unrelated row changing isn't a new review.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Reviewed {
    pub target: wire::Target,
    pub kind: Kind,
    pub websites: Vec<String>,
    pub keeps: Option<wire::Keeps>,
    pub location: Option<String>,
    pub this_computer_only: bool,
}

impl State {
    pub fn reviewed_edit(&self, name: &str, part: Part) -> Option<Reviewed> {
        let entry = self.entry(name)?;
        let websites = addresses(entry);
        let supported = match part {
            Part::Websites => {
                matches!(entry.kind, Kind::AgentApiKey | Kind::SiteLogin)
                    && !websites.is_empty()
                    && websites.len() <= MAX_WEBSITES
            }
            Part::Key => entry.kind == Kind::AgentApiKey,
            Part::Password => REPLACE_LOGIN && entry.kind == Kind::SiteLogin,
        };
        if !self.writable()
            || !supported
            || entry.edit.awaits.is_some()
            || entry.sync_conflict.is_some()
            || entry.unusable_reason == Some(Unusable::OtherComputer)
        {
            return None;
        }
        Some(Reviewed {
            target: wire::Target::from_entry(entry)?,
            kind: entry.kind,
            websites,
            keeps: entry.edit.edit_keeps,
            location: entry.location.clone(),
            this_computer_only: entry.this_computer_only,
        })
    }
}

pub fn addresses(entry: &Entry) -> Vec<String> {
    match entry.kind {
        Kind::AgentApiKey => entry.key_rules().iter().map(HostRule::text).collect(),
        Kind::SiteLogin if entry.origins.is_empty() => entry.origin.iter().cloned().collect(),
        Kind::SiteLogin => entry.origins.clone(),
        _ => Vec::new(),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Change {
    Websites(wire::Websites),
    Key,
    Password,
}

impl Change {
    pub fn part(&self) -> Part {
        match self {
            Self::Websites(_) => Part::Websites,
            Self::Key => Part::Key,
            Self::Password => Part::Password,
        }
    }

    pub fn request(&self, target: &wire::Target, id: &str, value: &str) -> PutRequest {
        match self {
            Self::Websites(scope) => target.edit_websites(id, scope),
            Self::Key => target.replace_key(id, value),
            Self::Password => target.replace_password(id, value),
        }
    }

    /// A list is evidence only for a scope change. Revision alone says
    /// nothing about a replacement value, and a new incarnation may be
    /// another key saved under the same name.
    pub fn observed(&self, sent: &wire::Target, entry: &Entry) -> bool {
        let Self::Websites(scope) = self else {
            return false;
        };
        entry.name == sent.name
            && entry.incarnation == sent.incarnation
            && entry
                .edit
                .revision
                .is_some_and(|revision| revision > sent.revision)
            && match (scope, entry.kind) {
                (wire::Websites::Key { rules }, Kind::AgentApiKey) => same_addresses(
                    &addresses(entry),
                    &rules.iter().map(HostRule::text).collect::<Vec<_>>(),
                ),
                (wire::Websites::Login { origins }, Kind::SiteLogin) => {
                    same_addresses(&addresses(entry), origins)
                }
                _ => false,
            }
    }
}

/// The operation binds both the row now shown and the original request when
/// checking a lost answer. The generation changes on each edit to a field;
/// neither the text of a replacement nor its hash belongs in the gate.
pub fn operation(
    shown: &Reviewed,
    target: &wire::Target,
    change: &Change,
    generation: u64,
) -> Operation {
    Operation {
        kind: wire::OP,
        target: shown.target.name.clone(),
        choice: serde_json::json!({
            "shown": shown.target,
            "target": target,
            "this_computer_only": shown.this_computer_only,
            "location": shown.location,
            "used_on": shown.websites,
            "generation": generation,
            "part": change.part(),
            "websites": match change { Change::Websites(scope) => Some(scope), _ => None },
        })
        .to_string(),
    }
}

pub struct WebsiteChanges {
    pub change: Option<Change>,
    pub problems: Vec<Option<&'static str>>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub too_many_additions: bool,
}

pub fn websites(shown: &Reviewed, fields: &[&str], takes_ports: bool) -> WebsiteChanges {
    let mut keys = Vec::new();
    let mut origins = Vec::new();
    let mut next = Vec::new();
    let mut problems = Vec::with_capacity(fields.len());
    for &typed in fields {
        let result = if shown.kind == Kind::SiteLogin {
            login_origin(typed).inspect(|origin| {
                origins.push(origin.clone());
            })
        } else {
            (|| {
                let place = key_place(typed, true).or_else(|why| {
                    if takes_ports {
                        Err(why)
                    } else {
                        key_place(typed, false)
                    }
                })?;
                let rule = HostRule {
                    host: place.host,
                    path_prefix: key_path(place.path)?,
                    port: place.port,
                };
                let address = rule.text();
                if !takes_ports && !shown.websites.contains(&address) {
                    key_place(typed, false)?;
                }
                keys.push(rule);
                Ok(address)
            })()
        };
        match result {
            Ok(address) if !next.contains(&address) => {
                next.push(address);
                problems.push(None);
            }
            Ok(_) => problems.push(Some("Each website can only be listed once.")),
            Err(error) => problems.push(Some(error)),
        }
    }
    let added_chars = next
        .iter()
        .filter(|address| !shown.websites.contains(address))
        .map(|address| address.chars().count())
        .sum::<usize>();
    let removed = shown.websites.iter().any(|address| !next.contains(address));
    let too_many_additions = added_chars > 120;
    let change = ((added_chars > 0 || removed)
        && !too_many_additions
        && !fields.is_empty()
        && fields.len() <= MAX_WEBSITES
        && problems.iter().all(Option::is_none))
    .then(|| {
        Change::Websites(if shown.kind == Kind::SiteLogin {
            wire::Websites::Login { origins }
        } else {
            wire::Websites::Key { rules: keys }
        })
    });
    let before = hosts(shown.kind, shown.websites.iter());
    let after = hosts(shown.kind, next.iter());
    let added = after
        .iter()
        .filter(|host| !before.contains(host))
        .cloned()
        .collect();
    // An invalid field may still become the old website again. Also, a path
    // change on a host doesn't remove that entire site or introduce a new one.
    let removed = if problems.iter().all(Option::is_none) {
        before
            .into_iter()
            .filter(|host| !after.contains(host))
            .collect()
    } else {
        Vec::new()
    };
    WebsiteChanges {
        change,
        added,
        removed,
        problems,
        too_many_additions,
    }
}

fn hosts<'a>(kind: Kind, addresses: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut hosts = Vec::new();
    for address in addresses {
        let host = if kind == Kind::SiteLogin {
            url::Url::parse(address)
                .ok()
                .and_then(|origin| origin.host_str().map(str::to_owned))
        } else {
            key_place(address, true).ok().map(|place| place.host)
        };
        if let Some(host) = host.filter(|host| !hosts.contains(host)) {
            hosts.push(host);
        }
    }
    hosts
}

fn login_origin(typed: &str) -> Result<String, &'static str> {
    let origin = deposit::site_origin(typed)?;
    Ok(origin.to_ascii_lowercase())
}

fn same_addresses(a: &[String], b: &[String]) -> bool {
    a.len() == b.len()
        && a.iter().all(|address| b.contains(address))
        && b.iter().all(|address| a.contains(address))
}

pub fn replacement(shown: &Reviewed, value: &str) -> Result<Change, &'static str> {
    if shown.kind == Kind::SiteLogin {
        if value.is_empty() {
            return Err("Enter the password.");
        }
        deposit::check_password_len(value)?;
        return Ok(Change::Password);
    }
    let basic = shown
        .location
        .as_deref()
        .is_some_and(|location| location.starts_with("authorization_basic:"));
    if value.is_empty() {
        Err("The key is empty.")
    } else if !basic && value.len() < super::MIN_SERVICE_KEY_BYTES {
        Err(super::TOO_SHORT)
    } else if value.len() > 8_192 {
        Err("A key can be at most 8,192 bytes long.")
    } else {
        Ok(Change::Key)
    }
}

pub fn changed(part: Part) -> &'static str {
    match part {
        Part::Websites => {
            "This key was changed on another device. Look at it again; your websites are still in the fields."
        }
        Part::Key => {
            "This key was changed on another device. Look at it again; your new key is still in the field."
        }
        Part::Password => {
            "This key was changed on another device. Look at it again; your new password is still in the field."
        }
    }
}

pub fn outdated(part: Part) -> &'static str {
    match part {
        Part::Websites => {
            "This key changed meanwhile. Look at it again; your websites are still in the fields."
        }
        Part::Key => {
            "This key changed meanwhile. Look at it again; your new key is still in the field."
        }
        Part::Password => {
            "This key changed meanwhile. Look at it again; your new password is still in the field."
        }
    }
}

pub fn refusal(error: wire::Refusal) -> Option<Cow<'static, str>> {
    use wire::Refusal::*;

    Some(match error {
        ApprovalDeclined | ApprovalUnavailable | ApprovalStale | StatementOutdated | Conflict => {
            return None;
        }
        UpdateNeeded => {
            "This key was changed by a newer CortexKit. Update CortexKit on this computer first."
                .into()
        }
        QuestionTooLong => TOO_MANY_ADDITIONS.into(),
        LastWebsite => "A key needs at least one website.".into(),
        KeyUnusable(reason) => super::put_refusal(
            Kind::AgentApiKey,
            &Failure::Refused {
                code: "secret_key_unusable".into(),
                remedy_member: None,
                key_unusable: reason,
            },
        ),
        Rejected => "The Credential Vault couldn’t save this. Nothing was changed.".into(),
        Unknown => "The Credential Vault couldn’t save this.".into(),
    })
}

pub fn keeps(kept: wire::Keeps, part: Part) -> Option<String> {
    let total = kept.permissions.saturating_add(kept.automations);
    let value = if part == Part::Password {
        "password"
    } else {
        "key"
    };
    Some(match (total, kept.at_least) {
        (0, _) => return None,
        (1, true) => format!("At least 1 permission stays and uses the new {value}."),
        (n, true) => format!("At least {n} permissions stay and use the new {value}."),
        (1, false) => format!("The permission stays and uses the new {value}."),
        (2, false) => format!("Both permissions stay and use the new {value}."),
        (n, false) => format!("{n} permissions stay and use the new {value}."),
    })
}

pub fn waiting(name: Option<&str>) -> String {
    format!(
        "Changing… Waiting for {}.",
        name.unwrap_or("another computer")
    )
}

pub fn behind(names: &[String]) -> Option<String> {
    let (last, first) = names.split_last()?;
    Some(if first.is_empty() {
        format!("{last} still has the old one.")
    } else {
        format!("{} and {last} still have the old one.", first.join(", "))
    })
}

pub fn coverage(covers: &wire::Coverage, entry: Option<&Entry>) -> Option<String> {
    let confirmed = match (&covers.rules, &covers.origins) {
        (Some(rules), _) => rules.iter().map(HostRule::text).collect::<Vec<_>>(),
        (None, Some(origins)) => origins.clone(),
        (None, None) => return None,
    };
    if confirmed.is_empty() {
        Some("On no website any more".into())
    } else if entry.is_some_and(|entry| same_addresses(&addresses(entry), &confirmed)) {
        None
    } else {
        Some(format!("Only on {}", confirmed.join(", ")))
    }
}

#[cfg(test)]
mod tests;
