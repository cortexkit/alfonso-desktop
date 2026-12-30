//! The dialog for one of Service Connections' connections, opened from its
//! row in Sign-ins & keys (`crate::wire::connection_rules`), without a
//! window: what Alfonsos may do with the connection (one setting per
//! action), its rules, and what was done in the person's name; the second
//! view that adds a rule, and the third that shows one call of the history.
//!
//! Every change goes out at one press the input gate lets through, as the
//! exact operation named here, and is never sent again by itself. Moving an
//! action to Allow and adding a rule that allows make Service Connections
//! ask this computer's own check, which the words here name by the system
//! the app runs on.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::clock::Zone;
use crate::gate::Operation;
use crate::panes::computer_check;
use crate::phrases::capitalized;
use crate::wire::Op;
use crate::wire::connection_rules::{
    Added, Effect, Entry, Holder, HolderKind, Listed, NewRule, Page, Policy, Refusal, Rule,
    RuleEffect, Scope, Verdict, Words,
};
use crate::wire::connections::{Connection, Health, Overview};

pub mod all_computers;

/// The button on a connection's opened row in Sign-ins & keys that opens
/// the dialog.
pub const RULES_AND_HISTORY: &str = "Rules and history\u{2026}";

/// The heading over the services that need no sign-in, below the saved
/// sign-ins and keys.
pub const WITHOUT_SIGN_IN: &str = "Services without a sign-in";

/// How many of the overview's connections have each id. An id is one
/// connection's own only when one row has it and it isn't blank.
fn id_counts(overview: &Overview) -> BTreeMap<&str, usize> {
    let mut counts = BTreeMap::new();
    for connection in &overview.connections {
        *counts.entry(connection.connection_id.as_str()).or_insert(0) += 1;
    }
    counts
}

fn own_id(counts: &BTreeMap<&str, usize>, id: &str) -> bool {
    !id.trim().is_empty() && counts.get(id) == Some(&1)
}

/// The credentials search providers name on behalf of the connection `id`,
/// whose own row may name none.
fn search_credentials<'a>(overview: &'a Overview, id: &str) -> impl Iterator<Item = &'a str> {
    overview
        .search
        .iter()
        .filter(move |row| row.connection_id.as_deref() == Some(id))
        .filter_map(|row| row.credential.as_deref())
}

/// A sign-in can serve several services. Keep the overview's order and
/// never guess which service a duplicated connection id refers to.
pub fn connections_for<'a>(overview: &'a Overview, credential: &str) -> Vec<&'a Connection> {
    let counts = id_counts(overview);
    overview
        .connections
        .iter()
        .filter(|connection| {
            let id = &connection.connection_id;
            if credential.trim().is_empty() || !own_id(&counts, id) {
                return false;
            }
            if let Some(own) = &connection.credential {
                return own == credential;
            }
            // Conflicting references don't identify a saved key.
            let mut keys = search_credentials(overview, id);
            keys.next() == Some(credential) && keys.all(|key| key == credential)
        })
        .collect()
}

/// The connections that need no sign-in, in the overview's order. Service
/// Connections proves it by reaching the service while the row names no
/// credential, so only a row it has checked counts: a working one, or one
/// that answered and whose last checks failed. Any other row may still be
/// waiting for a sign-in, or have lost one, and a search provider may name
/// the credential its connection leaves out. Those are left out here, as is
/// a row whose id is blank or shared, which no dialog could open for sure.
pub fn without_sign_in(overview: &Overview) -> Vec<&Connection> {
    let counts = id_counts(overview);
    overview
        .connections
        .iter()
        .filter(|connection| {
            let id = &connection.connection_id;
            let checked = match connection.state {
                Health::Active | Health::Degraded => true,
                Health::Pending
                | Health::AuthRequired
                | Health::Revoked
                | Health::Disabled
                | Health::Unknown => false,
            };
            checked
                && connection.credential.is_none()
                && own_id(&counts, id)
                && search_credentials(overview, id).next().is_none()
        })
        .collect()
}

// ---- Words

pub const SUBTITLE: &str = "What Fonsos may do with this connection";
pub const MAY_DO: &str = "What Fonsos may do";
pub const RULES: &str = "Rules";
pub const DONE: &str = "Done in your name";
pub const OTHER_ACTIONS: &str = "Other actions";
pub const DEFAULT: &str = "Default";
pub const SAME_AS_OTHERS: &str = "Same as other actions";
pub const ADD_A_RULE: &str = "Add a rule\u{2026}";
pub const NO_RULES: &str = "No rules. Every call follows the setting above.";
pub const RULES_NOTE: &str = "A rule decides one address, one site or one whole action, whatever the setting above says. \u{201c}Not allowed\u{201d} always wins; otherwise the most exact rule decides. A blocked action stays blocked.";
pub const ALLOWED: &str = "Allowed";
pub const NOT_ALLOWED: &str = "Not allowed";
pub const REVOKE: &str = "Revoke";
pub const REMOVE: &str = "Remove";
pub const UNAVAILABLE: &str = "Unavailable";
/// On a permission that has no effect while a "Don't allow" covers it.
pub const STOPPED: &str = "Stopped by a \u{201c}Don\u{2019}t allow\u{201d}";
/// Under a rule that counts on several computers.
pub const SHARED: &str = "Counts on your other computers, too. Change it in Permissions.";
pub const UNAVAILABLE_SETTING: &str = "Unavailable · Saved setting: Allow";
pub const CHOOSE_ANOTHER: &str = "This action is unavailable. Choose another action.";
pub const NOTHING_YET: &str = "Nothing yet. Each time a Fonso uses this connection, it shows here.";
pub const KEPT: &str = "Kept for 30 days. The message itself is never recorded.";
pub const SHOW_OLDER: &str = "Show older";
/// Words for a read that didn't answer, while nothing is held to show.
pub const UNREAD: &str =
    "Service Connections couldn\u{2019}t be read just now, so this can\u{2019}t be shown.";

/// The menu's name, as a screen reader says it.
pub const SETTING_MENU: &str = "Setting";

/// The line under the settings' card. Allow always asks. Taking Block away
/// asks from the version after Service Connections' 0.1.0 on, and nothing it
/// serves says which one runs, hence "can".
pub fn settings_note() -> String {
    concat!(
        "Ask first: you get a card each time. Allow: it runs without asking. Block: it is always refused. Allowing more can ask you to ",
        computer_check::verify_its_you!(mid),
        "; Block is saved at once."
    )
    .into()
}

/// A setting as its menu button and menu name it.
pub fn effect_words(effect: Effect) -> &'static str {
    match effect {
        Effect::AskFirst => "Ask first",
        Effect::Allow => "Allow",
        Effect::Block => "Block",
        // A setting newer than this app: nothing to name it by.
        Effect::Other => "\u{2014}",
    }
}

/// The line under a setting in its menu.
pub fn effect_line(effect: Effect) -> String {
    match effect {
        Effect::AskFirst => "You get a card each time".into(),
        Effect::Allow => computer_check::verify_to("Set"),
        Effect::Block => "Always refused".into(),
        Effect::Other => String::new(),
    }
}

/// The most characters a title has. A server reached over MCP can send its
/// tool's whole description where a title belongs, and a paragraph fits in
/// no row, menu or sentence.
const LONGEST_TITLE: usize = 80;

fn is_title(words: &str) -> bool {
    !words.is_empty()
        && words.chars().count() <= LONGEST_TITLE
        && !words.chars().any(char::is_control)
}

/// An action's title: the one Service Connections serves ("Send mail"),
/// else the action's own name ("Send"), when none is served or what is
/// served is no title but a longer text.
pub fn action_title(title: Option<&str>, name: &str) -> String {
    if let Some(title) = title.map(str::trim).filter(|title| is_title(title)) {
        return title.to_owned();
    }
    let name = name.trim();
    if name.is_empty() || is_title(name) {
        return capitalized(&name.replace('_', " "));
    }
    // A history entry names its action only by a label, which can be that
    // same long text: its first words stand for it.
    let line = name.lines().next().unwrap_or_default().trim();
    let mut short = String::new();
    for word in line.split_whitespace() {
        if short.chars().count() + word.chars().count() >= LONGEST_TITLE - 1 {
            break;
        }
        if !short.is_empty() {
            short.push(' ');
        }
        short.push_str(word);
    }
    if short.is_empty() {
        short = line.chars().take(LONGEST_TITLE - 1).collect();
    }
    if short.len() < name.len() {
        short.push('\u{2026}');
    }
    capitalized(&short)
}

fn policy_title(policy: &Policy) -> String {
    action_title(policy.title.as_deref(), &policy.action)
}

/// The action's title as the dialog names it anywhere: the settings' row,
/// or for `*`, "Every action".
fn named(listed: Option<&Listed>, action: &str) -> String {
    if action == "*" {
        return "Every action".into();
    }
    listed
        .and_then(|listed| {
            listed
                .policies
                .iter()
                .find(|policy| policy.action == action)
        })
        .map_or_else(|| capitalized(action), policy_title)
}

// ---- What Alfonsos may do

/// One action's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionRow {
    /// The action's name, which the write names; `*` for Other actions.
    pub action: String,
    pub title: String,
    /// Where an inherited setting comes from, or why a saved Allow is inactive.
    pub from: Option<&'static str>,
    pub available: bool,
    email_send: bool,
    /// The setting in force, which the menu button shows. None only for
    /// Other actions with no setting of its own, for which nothing is
    /// served.
    pub shown: Option<Effect>,
}

impl ActionRow {
    pub fn choices(&self) -> &'static [Effect] {
        if self.available && !self.email_send {
            &Effect::CHOICES
        } else {
            &[Effect::AskFirst, Effect::Block]
        }
    }
}

/// A disabled action stays in the settings list only to narrow its own
/// saved Allow. Neither an inherited Allow nor a target rule is that setting.
fn show_setting(policy: &Policy) -> bool {
    policy.available || policy.setting == Some(Effect::Allow)
}

/// The action rows in the order served, then Other actions.
pub fn action_rows(listed: &Listed) -> Vec<ActionRow> {
    let others = listed
        .policies
        .iter()
        .find(|policy| policy.action == "*")
        .and_then(|policy| policy.setting);
    let row = |policy: &Policy| {
        let star = policy.action == "*";
        ActionRow {
            action: policy.action.clone(),
            // The served words ("Actions without their own setting"), or the
            // fallback's own when a build serves none.
            title: match policy.title.as_deref().filter(|title| !title.is_empty()) {
                Some(title) if star => title.to_owned(),
                None if star => OTHER_ACTIONS.into(),
                _ => policy_title(policy),
            },
            available: policy.available,
            email_send: policy.email_send,
            from: if !policy.available {
                Some(UNAVAILABLE_SETTING)
            } else if policy.email_send {
                Some("Allowed by address, on an email\u{2019}s card. Permissions lists them.")
            } else if policy.setting.is_none() {
                // The service can require a narrower rule than Other actions.
                // Only describe it as inherited when both effects agree.
                match others {
                    Some(effect) if !star => (policy.in_force.or(policy.default) == Some(effect))
                        .then_some(SAME_AS_OTHERS),
                    _ => Some(DEFAULT),
                }
            } else {
                None
            },
            // A general Allow never authorizes a send. Service Connections
            // can report that raw inherited setting even when it still asks.
            shown: if policy.email_send {
                match policy.in_force.or(policy.setting).or(policy.default) {
                    Some(Effect::Allow) => Some(Effect::AskFirst),
                    effect => effect,
                }
            } else {
                policy.setting.or(policy.in_force).or(policy.default)
            },
        }
    };
    let mut rows: Vec<_> = listed
        .policies
        .iter()
        .filter(|policy| policy.action != "*" && show_setting(policy))
        .map(row)
        .collect();
    rows.extend(
        listed
            .policies
            .iter()
            .filter(|policy| policy.action == "*")
            .map(row),
    );
    rows
}

// ---- Rules

/// What leads a rule's or a call's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lead {
    /// The Alfonso's creature, by its id.
    Alfonso(String),
    /// The mark of a group: every Alfonso, a module or another computer.
    Group,
}

/// Who a rule is for, or who made a call, in words, with `name` giving the
/// fleet's name of an Alfonso by its id.
pub fn who(holder: &Holder, name: &dyn Fn(&str) -> Option<String>) -> String {
    match holder.kind {
        HolderKind::Agent => holder
            .agent_id
            .as_deref()
            .and_then(name)
            .unwrap_or_else(|| "A Fonso".into()),
        HolderKind::AnyLocal => "Any Fonso".into(),
        HolderKind::Paired => holder
            .label
            .clone()
            .unwrap_or_else(|| "Another computer".into()),
        HolderKind::Module => "A module".into(),
        HolderKind::Other => holder.label.clone().unwrap_or_else(|| "A Fonso".into()),
    }
}

/// The creature of an Alfonso the fleet knows, or the group mark.
pub fn lead(holder: &Holder, name: &dyn Fn(&str) -> Option<String>) -> Lead {
    match (&holder.kind, holder.agent_id.as_deref()) {
        (HolderKind::Agent, Some(agent)) if name(agent).is_some() => {
            Lead::Alfonso(agent.to_owned())
        }
        _ => Lead::Group,
    }
}

/// A domain as a rule names it: "Anyone at example.com" for mail, "Anywhere
/// on example.com" for sites.
fn domain_words(kind: &str, value: &str, start: bool) -> String {
    let words = if kind == "web.host" {
        "anywhere on"
    } else {
        "anyone at"
    };
    let words = if start {
        capitalized(words)
    } else {
        words.to_owned()
    };
    format!("{words} {value}")
}

/// One rule's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleRow {
    pub id: String,
    pub lead: Lead,
    /// What it covers: "abc@example.com", "Anyone at example.com", "Every time", or
    /// "Every action".
    pub title: String,
    /// Who and which action, and the card it came from.
    pub under: String,
    pub allows: bool,
    /// Where the rule is taken back, when it isn't here.
    pub elsewhere: Option<&'static str>,
}

impl RuleRow {
    /// The words of the row's button; none for a rule that this page can't
    /// take back.
    pub fn button(&self) -> Option<&'static str> {
        match (self.elsewhere, self.allows) {
            (Some(_), _) => None,
            (None, true) => Some(REVOKE),
            (None, false) => Some(REMOVE),
        }
    }

    pub fn tag(&self) -> &'static str {
        if self.allows { ALLOWED } else { NOT_ALLOWED }
    }
}

pub fn rule_row(rule: &Rule, name: &dyn Fn(&str) -> Option<String>) -> RuleRow {
    let every = rule.action == "*";
    let title = match &rule.target {
        Some(target) => match target.scope {
            Scope::Exact => target.value.clone(),
            Scope::Domain => domain_words(&target.kind, &target.value, true),
        },
        // `*` on a shared rule may stand for several actions, not for all: only
        // its title says which.
        None if every && rule.shared => (rule.title.clone())
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| "Several actions".into()),
        None if every => "Every action".into(),
        None => "Every time".into(),
    };
    let mut under = vec![who(&rule.holder, name)];
    if !every {
        under.push(action_title(rule.title.as_deref(), &rule.action));
    }
    if rule.card_ref.is_some() {
        under.push("From your answer to a card".into());
    }
    if !rule.available {
        under.push(UNAVAILABLE.into());
    }
    if rule.stopped_by.is_some() {
        under.push(STOPPED.into());
    }
    RuleRow {
        id: rule.id.clone(),
        lead: lead(&rule.holder, name),
        title,
        under: under.join(" \u{b7} "),
        allows: rule.effect == RuleEffect::Allow,
        elsewhere: rule.shared.then_some(SHARED),
    }
}

/// The line under the rules' card when some didn't fit in the answer.
pub fn omitted(count: u64) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 more rule isn\u{2019}t shown here. Permissions lists them all.".into()),
        n => Some(format!(
            "{n} more rules aren\u{2019}t shown here. Permissions lists them all."
        )),
    }
}

// ---- Done in your name

/// The mark leading a call's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// A check.
    Allowed,
    /// A clock: held for the person's answer.
    Held,
    /// A cross.
    Refused,
    /// A plain dot: a verdict this app doesn't know.
    Unknown,
}

/// A card that ended without an answer, for a service that doesn't say so in
/// a sentence of its own.
const EXPIRED: &str = "The request ended without an answer.";
/// The same for a card that was withdrawn.
const WITHDRAWN: &str = "The request was withdrawn.";

/// Why a call came to what it did, in the row's words; none for a call
/// that simply passed. Stands on the verdict and the reason's code alone:
/// a rule's id isn't enough, as a refusal carries the rule that refused.
/// Nobody refused a call whose card ended without an answer or was withdrawn,
/// so there the service's own sentence stands.
pub fn why(entry: &Entry) -> Option<&str> {
    let said = |otherwise: &'static str| {
        let said = entry.reason.as_deref().map(str::trim);
        said.filter(|said| !said.is_empty()).unwrap_or(otherwise)
    };
    match entry.verdict_code {
        Verdict::Allowed => entry.rule_id.is_some().then_some("A rule allows it"),
        Verdict::Held => Some("Waiting for your answer"),
        Verdict::Refused => Some(match entry.reason_code.as_deref().unwrap_or_default() {
            "target_denied" => "A rule says no",
            "policy_blocked" => "Blocked by the setting",
            "consent_denied" => "You declined",
            "policy_ask_first" | "consent_unavailable" => "Couldn\u{2019}t ask you",
            "consent_expired" => said(EXPIRED),
            "consent_withdrawn" => said(WITHDRAWN),
            "approval_expired" => "The card ran out",
            "approval_withdrawn" => "The card was withdrawn",
            "sign_in_needed" => "Not signed in",
            "connection_disabled" | "connection_revoked" | "connection_not_found" => {
                "The connection is off"
            }
            "federated_pairing_ended" => "The other computer is no longer paired",
            _ => "Refused",
        }),
        Verdict::Other => None,
    }
}

pub fn mark(entry: &Entry) -> Mark {
    match entry.verdict_code {
        Verdict::Allowed => Mark::Allowed,
        Verdict::Held => Mark::Held,
        Verdict::Refused => Mark::Refused,
        Verdict::Other => Mark::Unknown,
    }
}

fn entry_action(entry: &Entry) -> String {
    action_title(entry.title.as_deref(), &entry.action_label)
}

/// The call's title: the action and its targets, "Send mail · abc@example.com",
/// or how many with two or more, "Send mail · 3 addresses".
pub fn entry_title(entry: &Entry) -> String {
    let action = entry_action(entry);
    match entry.targets.as_slice() {
        [] => action,
        [one] => format!("{action} \u{b7} {}", one.value),
        many => {
            let all = |kind: &str| many.iter().all(|target| target.kind == kind);
            let noun = if all("email") {
                "addresses"
            } else if all("web.host") {
                "sites"
            } else {
                "targets"
            };
            format!("{action} \u{b7} {} {noun}", many.len())
        }
    }
}

/// One call's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryRow {
    pub id: i64,
    pub mark: Mark,
    pub lead: Lead,
    pub title: String,
    /// Who, when, and why when it didn't simply pass.
    pub under: String,
}

/// The row of `entry`, as of `now` in `zone`.
pub fn entry_row(
    entry: &Entry,
    name: &dyn Fn(&str) -> Option<String>,
    now: i64,
    zone: Zone,
) -> EntryRow {
    let mut under = vec![
        who(&entry.holder, name),
        crate::times::reply_time(entry.ts, now, zone),
    ];
    under.extend(why(entry).map(str::to_owned));
    EntryRow {
        id: entry.journal_id,
        mark: mark(entry),
        lead: lead(&entry.holder, name),
        title: entry_title(entry),
        under: under
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" \u{b7} "),
    }
}

/// One fact of an opened call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub label: &'static str,
    pub value: String,
}

/// What an opened call shows: when, who, the action, each target (marked
/// when a rule let it through), the verdict, and a refusal's code.
pub fn entry_facts(entry: &Entry, name: &dyn Fn(&str) -> Option<String>, zone: Zone) -> Vec<Fact> {
    let fact = |label, value: String| Fact { label, value };
    let when = [
        crate::model::day(entry.ts, zone),
        crate::model::clock(entry.ts, zone),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    let mut facts = vec![
        fact("When", when),
        fact("Who", who(&entry.holder, name)),
        fact("Action", entry_action(entry)),
    ];
    facts.extend(entry.targets.iter().map(|target| {
        fact(
            "To",
            if target.rule_id.is_some() {
                format!("{} \u{b7} by a rule", target.value)
            } else {
                target.value.clone()
            },
        )
    }));
    let verdict = match entry.verdict_code {
        Verdict::Allowed => "Allowed",
        Verdict::Held => "Held",
        Verdict::Refused => "Refused",
        Verdict::Other => "Not known",
    };
    let verdict = match why(entry).filter(|why| *why != "Refused") {
        Some(why) => format!("{verdict} \u{b7} {why}"),
        None => verdict.to_owned(),
    };
    facts.push(fact("Verdict", verdict));
    if entry.verdict_code == Verdict::Refused
        && let Some(code) = entry.reason_code.as_deref().filter(|code| !code.is_empty())
    {
        facts.push(fact("Code", code.to_owned()));
    }
    facts
}

/// How many calls show at first, and how many more each Show older adds.
pub const FIRST: usize = 5;
pub const OLDER: usize = 50;

// ---- Adding a rule

pub const ADD_TITLE: &str = "Add a rule";
pub const ALLOW: &str = "Allow";
pub const DONT_ALLOW: &str = "Don\u{2019}t allow";
pub const WHO: &str = "Who";
pub const WHAT: &str = "What";
pub const TO: &str = "To";
pub const CHOOSE: &str = "Choose\u{2026}";
pub const ANY_ALFONSO: &str = "Any Fonso";
pub const EVERY_ACTION: &str = "Every action";
pub const CHOOSE_WHO: &str = "Choose who this rule is for.";
pub const ALREADY_THERE: &str = "That rule is already there.";
pub const ADD_RULE: &str = "Add rule";
pub const APPROVALS_NOT_SET_UP: &str = "Approvals aren\u{2019}t set up yet.";

/// Who a new rule is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    Any,
    /// One Alfonso, by its id.
    Alfonso(String),
}

/// The line an answer leaves on the form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddLine {
    /// Quiet footer status: nothing went wrong.
    Quiet(String),
    /// A refusal in the footer, or a notice about an earlier shared rule.
    Danger(String),
    /// Red, under the field, which is marked too: the value was refused.
    Field(String),
}

/// The form that adds a rule, the dialog's second view. The text typed in
/// its To field lives in the window's text editor, not here; the methods
/// that need it (the sentence, the rule to send) take it as an argument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddForm {
    pub effect: RuleEffect,
    /// None until the person picks.
    pub who: Option<Who>,
    /// The action, or `*` for every action.
    pub what: String,
    /// The tick: the value is a domain, and covers anyone at it.
    pub domain: bool,
    /// The write on its way, by its number, with the value it named.
    sending: Option<(u64, String)>,
    /// The last answer's line, until the form changes.
    pub line: Option<AddLine>,
}

impl AddForm {
    /// Whether the person changed the form from what [`Self::new`] gives, with
    /// `typed` in its To field, and it isn't on its way.
    pub fn changed(&self, listed: Option<&Listed>, typed: &str) -> bool {
        let new = Self::new(listed);
        self.sending.is_none()
            && (!typed.trim().is_empty()
                || self.who.is_some()
                || self.domain
                || self.effect != new.effect
                || self.what != new.what)
    }
}

fn named_choices(listed: Option<&Listed>) -> impl Iterator<Item = &Policy> {
    listed
        .into_iter()
        .flat_map(|listed| &listed.policies)
        // Both Allow and Don't allow for a named send need an email rule.
        .filter(|policy| policy.available && !policy.email_send && policy.action != "*")
}

/// Actions eligible for a general rule, then Every action, for both effects.
pub fn what_choices(listed: Option<&Listed>) -> Vec<(String, String)> {
    let mut choices: Vec<_> = named_choices(listed)
        .map(|policy| (policy.action.clone(), policy_title(policy)))
        .collect();
    choices.push(("*".into(), EVERY_ACTION.into()));
    choices
}

/// Extracts a domain for the tick's label, without validating or changing the
/// value sent to Service Connections. Only the service can refuse a shared domain.
pub fn domain_tick(kind: &str, typed: &str) -> (String, bool) {
    let value = typed.trim();
    let address_domain = value.rsplit_once('@').map(|(_, domain)| domain);
    let site = (kind == "web.host")
        .then(|| url::Url::parse(value).ok())
        .flatten();
    let domain = site
        .as_ref()
        .and_then(url::Url::domain)
        .or(address_domain)
        .unwrap_or(value);
    let complete = matches!(url::Host::parse(domain), Ok(url::Host::Domain(host))
    if host.contains('.') && host.split('.').all(|label| {
        !label.is_empty() && !label.starts_with('-') && !label.ends_with('-')
            && label.bytes().all(|ch| ch.is_ascii_alphanumeric() || ch == b'-')
    }));
    let domain = if complete { domain } else { "this domain" };
    (format!("Everyone at {domain}"), complete)
}

fn policy<'a>(listed: Option<&'a Listed>, action: &str) -> Option<&'a Policy> {
    listed?
        .policies
        .iter()
        .find(|policy| policy.action == action)
}

impl AddForm {
    /// A new form: Allow, nobody picked, and the first action that names
    /// targets.
    pub fn new(listed: Option<&Listed>) -> Self {
        let what = named_choices(listed)
            .find(|policy| !policy.targets.is_empty())
            .or_else(|| named_choices(listed).next())
            .map_or_else(|| "*".to_owned(), |policy| policy.action.clone());
        Self {
            effect: RuleEffect::Allow,
            who: None,
            what,
            domain: false,
            sending: None,
            line: None,
        }
    }

    /// The kind of target the action names, which shows the To field; none
    /// for an action that names none, and for every action.
    pub fn kind<'a>(&self, listed: Option<&'a Listed>) -> Option<&'a str> {
        policy(listed, &self.what)?
            .targets
            .first()
            .map(String::as_str)
    }

    /// The empty field covers every target; name its kind when the action has
    /// reviewed wording, rather than describing an unreviewed target as an address.
    pub fn placeholder(&self, listed: Option<&Listed>) -> &'static str {
        match policy(listed, &self.what)
            .filter(|policy| policy.words.is_some())
            .and_then(|policy| policy.targets.first())
            .map(String::as_str)
        {
            Some("web.host") => "Every site",
            Some("email") => "Every address",
            _ => "Everyone",
        }
    }

    /// The target `typed` names; none while the field is empty, when the
    /// rule covers every call of the action.
    pub fn target(&self, listed: Option<&Listed>, typed: &str) -> Option<(String, Scope, String)> {
        let kind = self.kind(listed)?;
        let value = typed.trim();
        (!value.is_empty()).then(|| {
            (
                kind.to_owned(),
                if self.domain {
                    Scope::Domain
                } else {
                    Scope::Exact
                },
                value.to_owned(),
            )
        })
    }

    /// A vanished choice is never a request for the wildcard.
    pub fn available(&self, listed: Option<&Listed>) -> bool {
        self.what == "*" || named_choices(listed).any(|p| p.action == self.what)
    }

    /// The rule the button would add, only for a current choice.
    pub fn rule(&self, listed: Option<&Listed>, typed: &str) -> Option<NewRule> {
        if !self.available(listed) {
            return None;
        }
        let who = self.who.as_ref()?;
        Some(NewRule {
            action: self.what.clone(),
            agent: match who {
                Who::Any => None,
                Who::Alfonso(agent) => Some(agent.clone()),
            },
            target: self.target(listed, typed),
            effect: self.effect,
        })
    }

    /// The Add rule button's spoken description: what will be saved,
    /// built from the served words. None until Who is chosen.
    pub fn sentence(
        &self,
        listed: Option<&Listed>,
        name: &dyn Fn(&str) -> Option<String>,
        typed: &str,
    ) -> Option<String> {
        if !self.available(listed) {
            return None;
        }
        let who = match self.who.as_ref()? {
            Who::Any => None,
            Who::Alfonso(agent) => Some(name(agent).unwrap_or_else(|| "A Fonso".into())),
        };
        let verb = if self.what == "*" {
            match self.effect {
                RuleEffect::Allow
                    if listed.is_some_and(|list| list.policies.iter().any(|p| p.email_send)) =>
                {
                    "use every action except sending email".to_owned()
                }
                RuleEffect::Allow => "use every action".to_owned(),
                RuleEffect::Deny => "use any action".to_owned(),
            }
        } else {
            let target = self
                .target(listed, typed)
                .map(|(kind, scope, value)| match scope {
                    Scope::Exact => value,
                    Scope::Domain => domain_words(&kind, &value, false),
                });
            verb(
                policy(listed, &self.what).and_then(|policy| policy.words.as_ref()),
                &named(listed, &self.what),
                target.as_deref(),
            )
        };
        Some(match (self.effect, who) {
            (RuleEffect::Allow, who) => {
                format!("{} may {verb}.", who.as_deref().unwrap_or(ANY_ALFONSO))
            }
            (RuleEffect::Deny, None) => format!("No Fonso may {verb}."),
            (RuleEffect::Deny, Some(who)) => format!("{who} may not {verb}."),
        })
    }

    /// Something on the form changed: the last answer's line no longer
    /// speaks of it.
    pub fn edited(&mut self) {
        self.line = None;
    }

    pub fn sending(&self) -> bool {
        self.sending.is_some()
    }
}

/// The verb phrase of the sentence: the served "send mail to" with the
/// target, or without its "to" when there is none; "use Inspect" for an
/// action with no served words.
fn verb(words: Option<&Words>, title: &str, target: Option<&str>) -> String {
    let to = words
        .and_then(|words| words.to.as_deref())
        .map(str::trim)
        .filter(|to| !to.is_empty());
    match (to, target) {
        (Some(to), Some(target)) => format!("{to} {target}"),
        (Some(to), None) => to.strip_suffix(" to").unwrap_or(to).to_owned(),
        (None, Some(target)) => format!("use {title} for {target}"),
        (None, None) => format!("use {title}"),
    }
}

/// Why a tool that sends email takes no "Always allow", in Service Connections'
/// own words.
macro_rules! sends_email {
    () => {
        "This tool sends email. You can allow that on the card of an email, or block the tool here."
    };
}

/// The line an answer to adding a rule leaves; none once it was added. The
/// value it sent and its kind word the refusals of the value.
pub fn add_line(
    answer: &Result<Added, Refusal>,
    kind: Option<&str>,
    value: &str,
) -> Option<AddLine> {
    Some(match answer {
        Ok(Added::Added(_)) => return None,
        Ok(Added::Unchanged) => AddLine::Quiet(ALREADY_THERE.into()),
        Err(Refusal::EmailRuleRequired) => {
            AddLine::Danger(concat!("Not added. ", sends_email!()).into())
        }
        Err(Refusal::ActionUnavailable) => {
            AddLine::Danger("Not added. This action is unavailable.".into())
        }
        Err(Refusal::Declined) => AddLine::Danger(
            concat!(
                "Not added. ",
                computer_check::verify_its_you!(did_not_complete),
                "."
            )
            .into(),
        ),
        Err(Refusal::CheckUnavailable) => AddLine::Danger(
            concat!(
                "Not added. This computer couldn\u{2019}t ",
                computer_check::verify_its_you!(mid),
                "."
            )
            .into(),
        ),
        Err(Refusal::PublicMailDomain) => {
            let domain = value.rsplit('@').next().unwrap_or(value).trim();
            AddLine::Field(format!(
                "Many people share {domain}, so only an exact address can be allowed."
            ))
        }
        Err(Refusal::NotATarget) => AddLine::Field(
            if kind == Some("web.host") {
                "This isn\u{2019}t a site."
            } else {
                "This isn\u{2019}t an address."
            }
            .into(),
        ),
        Err(Refusal::StoppedByDeny) => AddLine::Danger(
            "Not added. A \u{201c}Don\u{2019}t allow\u{201d} that covers this is in force. It has \
             to go first."
                .into(),
        ),
        Err(Refusal::Other) => AddLine::Danger("Not added. Try again.".into()),
    })
}

/// The line under an action's row after its setting wasn't changed.
pub fn setting_line(refusal: &Refusal) -> String {
    match refusal {
        Refusal::EmailRuleRequired => concat!("Not changed. ", sends_email!()).into(),
        Refusal::ActionUnavailable => "Not changed. This action is unavailable.".into(),
        Refusal::Declined => concat!(
            "Not changed. ",
            computer_check::verify_its_you!(did_not_complete),
            "."
        )
        .into(),
        Refusal::CheckUnavailable => concat!(
            "Not changed. This computer couldn\u{2019}t ",
            computer_check::verify_its_you!(mid),
            "."
        )
        .into(),
        Refusal::StoppedByDeny => {
            "Not changed. A \u{201c}Don\u{2019}t allow\u{201d} that covers this \
             is in force. It has to go first."
                .into()
        }
        _ => "Not changed. Try again.".into(),
    }
}

/// The line under a rule's row after it wasn't removed.
pub fn revoke_line(allows: bool) -> &'static str {
    if allows {
        "Not revoked. Try again."
    } else {
        "Not removed. Try again."
    }
}

// ---- What a press authorises

/// The operation a pick in an action's menu authorises: that one action of
/// that connection set to exactly that setting.
pub fn set_operation(connection: &str, action: &str, effect: Effect) -> Operation {
    Operation {
        kind: Op::ConnectionPolicySet.name(),
        target: format!("{}:{connection}{action}", connection.len()),
        choice: effect.wire().into(),
    }
}

/// The operation the Add rule button authorises: exactly the rule its
/// sentence reads, on that connection.
pub fn add_operation(connection: &str, rule: &NewRule) -> Operation {
    Operation {
        kind: Op::ConnectionRuleAdd.name(),
        target: connection.to_owned(),
        choice: rule.params(connection).to_string(),
    }
}

/// The operation of the button that sends what the person signed for `rule`
/// once more: exactly that rule on that connection, with that one signed
/// permission.
pub fn add_signed_operation(connection: &str, rule: &NewRule, container: &str) -> Operation {
    Operation {
        kind: Op::ConnectionRuleAdd.name(),
        target: connection.to_owned(),
        choice: rule.signed_params(connection, container).to_string(),
    }
}

/// The operation a rule's Revoke or Remove authorises.
pub fn revoke_operation(rule: &str) -> Operation {
    Operation {
        kind: Op::ConnectionRuleRevoke.name(),
        target: format!("{}/{rule}", crate::wire::connection_rules::MODULE_ID),
        choice: "revoke".into(),
    }
}

// ---- The dialog

/// Which of the dialog's views shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    Overview,
    Add(AddForm),
    /// One call of the history, by its journal id.
    Entry(i64),
}

/// A write on its way from a row, by its number, or why the last one
/// didn't change anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowWrite {
    Sending(u64),
    Refused(String),
}

/// A read's place: wanted at the next poll, out (with another wanted once
/// it answers), or neither.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Read {
    #[default]
    Wanted,
    Out {
        again: bool,
    },
    Idle,
}

/// The history page wanted, out or neither.
#[derive(Clone, Debug, PartialEq)]
enum PageRead {
    /// The page this cursor names; none for the newest.
    Wanted(Option<Value>),
    Out,
    Idle,
}

/// What the dialog holds of one connection.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub connection: String,
    /// The last settings and rules that answered; none before one has.
    pub listed: Option<Listed>,
    /// The last read of them failed.
    pub listed_failed: bool,
    listed_read: Read,
    /// The calls read so far, newest first; none before the first page.
    pub history: Option<Vec<Entry>>,
    pub history_failed: bool,
    next_cursor: Option<Value>,
    page: PageRead,
    /// How many calls show.
    shown: usize,
    /// Each action's setting on its way, or its last refusal.
    pub settings: BTreeMap<String, RowWrite>,
    /// Each rule's removal on its way, or its last refusal.
    pub revokes: BTreeMap<String, RowWrite>,
    pub view: View,
}

/// A stop of the keyboard's one list, top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    Action(String),
    AddRule,
    Rule(String),
    Entry(i64),
    ShowOlder,
}

impl State {
    /// A dialog just opened: both reads wanted, nothing shown yet.
    pub fn new(connection: &str) -> Self {
        Self {
            connection: connection.to_owned(),
            listed: None,
            listed_failed: false,
            listed_read: Read::Wanted,
            history: None,
            history_failed: false,
            next_cursor: None,
            page: PageRead::Wanted(None),
            shown: FIRST,
            settings: BTreeMap::new(),
            revokes: BTreeMap::new(),
            view: View::Overview,
        }
    }

    /// Whether a read waits to start.
    pub fn wants_read(&self) -> bool {
        self.listed_read == Read::Wanted || matches!(self.page, PageRead::Wanted(_))
    }

    /// The reads to start now, marked as out: the settings, and the history
    /// page with its cursor (none for the newest).
    pub fn take_reads(&mut self) -> (bool, Option<Option<Value>>) {
        let listed = self.listed_read == Read::Wanted;
        if listed {
            self.listed_read = Read::Out { again: false };
        }
        let page = match std::mem::replace(&mut self.page, PageRead::Idle) {
            PageRead::Wanted(cursor) => {
                self.page = PageRead::Out;
                Some(cursor)
            }
            other => {
                self.page = other;
                None
            }
        };
        (listed, page)
    }

    /// A read noted as out could not go: it is wanted again at the next
    /// poll that can send it.
    pub fn not_sent(&mut self, listed: bool, page: Option<Option<Value>>) {
        if listed {
            self.listed_read = Read::Wanted;
        }
        if let Some(cursor) = page {
            self.page = PageRead::Wanted(cursor);
        }
    }

    /// Reads the settings and rules again, as after a write: at once, or
    /// once the read that is out answers.
    pub fn read_again(&mut self) {
        self.listed_read = match self.listed_read {
            Read::Out { .. } => Read::Out { again: true },
            _ => Read::Wanted,
        };
    }

    /// The settings and rules answered, or didn't. A failed read keeps the
    /// last that did. True when the dialog shows something new.
    pub fn listed_answered(&mut self, result: Result<Listed, String>) -> bool {
        self.listed_read = match self.listed_read {
            Read::Out { again: true } => Read::Wanted,
            _ => Read::Idle,
        };
        match result {
            Ok(listed) => {
                let changed = self.listed_failed || self.listed.as_ref() != Some(&listed);
                // If the action returns later, the person still has to
                // choose it again before Add can send the draft.
                if let Some(form) = self.form_mut()
                    && !form.available(Some(&listed))
                {
                    form.what.clear();
                }
                self.listed_failed = false;
                self.listed = Some(listed);
                changed
            }
            Err(reason) => {
                crate::log_line!("policies.list: {reason}");
                let changed = !self.listed_failed;
                self.listed_failed = true;
                changed
            }
        }
    }

    /// A page of the history answered, or didn't: the newest replaces what
    /// is held, an older one adds to it. A failed read keeps what is held.
    pub fn page_answered(&mut self, newest: bool, result: Result<Page, String>) -> bool {
        self.page = PageRead::Idle;
        match result {
            Ok(page) => {
                let held = self.history.get_or_insert_with(Vec::new);
                if newest {
                    held.clear();
                }
                for entry in page.entries {
                    if !held.iter().any(|kept| kept.journal_id == entry.journal_id) {
                        held.push(entry);
                    }
                }
                self.next_cursor = page.next_cursor;
                self.history_failed = false;
                true
            }
            Err(reason) => {
                crate::log_line!("audit.list: {reason}");
                let changed = !self.history_failed;
                self.history_failed = true;
                changed
            }
        }
    }

    /// The calls that show.
    pub fn entries(&self) -> &[Entry] {
        let held = self.history.as_deref().unwrap_or_default();
        &held[..held.len().min(self.shown)]
    }

    /// Whether Show older has more to show: calls held beyond those shown,
    /// or an older page.
    pub fn has_older(&self) -> bool {
        let held = self.history.as_ref().map_or(0, Vec::len);
        held > self.shown || self.next_cursor.is_some()
    }

    /// Whether an older page is on its way.
    pub fn reading_older(&self) -> bool {
        matches!(self.page, PageRead::Out | PageRead::Wanted(Some(_)))
    }

    /// Show older: a page of 50 more, read when fewer are held. False when
    /// there is nothing older, or a page is on its way.
    pub fn show_older(&mut self) -> bool {
        if !self.has_older() || self.reading_older() {
            return false;
        }
        self.shown += OLDER;
        let held = self.history.as_ref().map_or(0, Vec::len);
        if held < self.shown
            && let Some(cursor) = self.next_cursor.clone()
        {
            self.page = PageRead::Wanted(Some(cursor));
        }
        true
    }

    /// Notes the setting numbered `id` of `action` as on its way. False,
    /// and nothing to send, while one of that action's is: one press sends
    /// one write.
    pub fn set_sending(&mut self, action: &str, id: u64) -> bool {
        if matches!(self.settings.get(action), Some(RowWrite::Sending(_))) {
            return false;
        }
        self.settings
            .insert(action.to_owned(), RowWrite::Sending(id));
        true
    }

    /// The answer to the setting numbered `id`. Saved, the settings are read
    /// again, and the row shows what Service Connections has once they
    /// answer; refused, the row stays as it was with its line. An answer to
    /// a write the row no longer waits for changes nothing.
    pub fn set_answered(&mut self, action: &str, id: u64, answer: &Result<(), Refusal>) -> bool {
        if self.settings.get(action) != Some(&RowWrite::Sending(id)) {
            return false;
        }
        match answer {
            Ok(()) => {
                self.settings.remove(action);
                self.read_again();
            }
            Err(refusal) => {
                self.settings
                    .insert(action.to_owned(), RowWrite::Refused(setting_line(refusal)));
            }
        }
        true
    }

    /// Notes the removal numbered `id` of `rule` as on its way; false while
    /// one is.
    pub fn revoke_sending(&mut self, rule: &str, id: u64) -> bool {
        if matches!(self.revokes.get(rule), Some(RowWrite::Sending(_))) {
            return false;
        }
        self.revokes.insert(rule.to_owned(), RowWrite::Sending(id));
        true
    }

    /// The answer to the removal numbered `id`: done, the rules are read
    /// again; refused, the row says so.
    pub fn revoke_answered(&mut self, rule: &str, id: u64, answer: &Result<(), Refusal>) -> bool {
        if self.revokes.get(rule) != Some(&RowWrite::Sending(id)) {
            return false;
        }
        match answer {
            Ok(()) => {
                self.revokes.remove(rule);
                self.read_again();
            }
            Err(reason) => {
                let allows = self
                    .listed
                    .iter()
                    .flat_map(|listed| &listed.rules)
                    .find(|held| held.id == rule)
                    .is_none_or(|held| held.effect == RuleEffect::Allow);
                let line = match reason {
                    Refusal::CheckUnavailable if !allows => crate::permission_words::BLOCK_KEPT,
                    _ => revoke_line(allows),
                };
                self.revokes
                    .insert(rule.to_owned(), RowWrite::Refused(line.into()));
            }
        }
        true
    }

    /// The form on the second view, if it shows.
    pub fn form(&self) -> Option<&AddForm> {
        match &self.view {
            View::Add(form) => Some(form),
            _ => None,
        }
    }

    pub fn form_mut(&mut self) -> Option<&mut AddForm> {
        match &mut self.view {
            View::Add(form) => Some(form),
            _ => None,
        }
    }

    /// Opens the form to add a rule. False while it shows already.
    pub fn open_form(&mut self) -> bool {
        if matches!(self.view, View::Add(_)) {
            return false;
        }
        self.view = View::Add(AddForm::new(self.listed.as_ref()));
        true
    }

    /// Notes adding the rule numbered `id`, which names `value`, as on its
    /// way. False while one is, or the form doesn't show.
    pub fn add_sending(&mut self, id: u64, value: &str) -> bool {
        match self.form_mut() {
            Some(form) if form.sending.is_none() => {
                form.sending = Some((id, value.to_owned()));
                form.line = None;
                true
            }
            _ => false,
        }
    }

    /// The answer to adding the rule numbered `id`. Added, the dialog goes
    /// back to its first view and reads the rules again, and the answer is
    /// `Some(true)`; otherwise the form stays with the answer's line
    /// (`Some(false)`). An answer to a write the form doesn't wait for
    /// changes nothing (`None`).
    pub fn add_answered(&mut self, id: u64, answer: &Result<Added, Refusal>) -> Option<bool> {
        let listed = self.listed.clone();
        let form = self.form_mut()?;
        let value = match &form.sending {
            Some((sent, value)) if *sent == id => value.clone(),
            _ => return None,
        };
        form.sending = None;
        match add_line(answer, form.kind(listed.as_ref()), &value) {
            Some(line) => {
                form.line = Some(line);
                if matches!(answer, Err(Refusal::ActionUnavailable)) {
                    form.what.clear();
                    self.read_again();
                }
                if matches!(answer, Ok(Added::Unchanged)) {
                    self.read_again();
                }
                Some(false)
            }
            None => {
                self.view = View::Overview;
                self.read_again();
                Some(true)
            }
        }
    }

    /// The press numbered `id` ended without adding the rule, for the reason
    /// in `line`, if there is one to say. False when the form doesn't wait
    /// for it.
    pub fn add_ended(&mut self, id: u64, line: Option<AddLine>) -> bool {
        match self.form_mut() {
            Some(form) if form.sending.as_ref().is_some_and(|(sent, _)| *sent == id) => {
                form.sending = None;
                form.line = line;
                true
            }
            _ => false,
        }
    }

    /// The number of the rule on its way.
    pub fn adding(&self) -> Option<u64> {
        let (id, _) = self.form()?.sending.as_ref()?;
        Some(*id)
    }

    /// The call `id` of the history, if held.
    pub fn entry(&self, id: i64) -> Option<&Entry> {
        self.history
            .as_ref()?
            .iter()
            .find(|entry| entry.journal_id == id)
    }

    /// The first view's stops for the keyboard, top to bottom: each action,
    /// Add a rule…, each rule, each call shown, then Show older.
    pub fn stops(&self) -> Vec<Stop> {
        let mut stops: Vec<Stop> = self
            .listed
            .iter()
            .flat_map(action_rows)
            .map(|row| Stop::Action(row.action))
            .collect();
        stops.push(Stop::AddRule);
        stops.extend(
            self.listed
                .iter()
                .flat_map(|listed| &listed.rules)
                .map(|rule| Stop::Rule(rule.id.clone())),
        );
        stops.extend(
            self.entries()
                .iter()
                .map(|entry| Stop::Entry(entry.journal_id)),
        );
        if self.has_older() {
            stops.push(Stop::ShowOlder);
        }
        stops
    }
}

/// The stop `by` steps from `from` (the first, going down from none; the
/// last, going up), held at the ends.
pub fn step(stops: &[Stop], from: Option<&Stop>, by: isize) -> Option<Stop> {
    let last = stops.len().checked_sub(1)?;
    let at = match from.and_then(|from| stops.iter().position(|stop| stop == from)) {
        Some(at) => at.saturating_add_signed(by).min(last),
        None if by < 0 => last,
        None => 0,
    };
    stops.get(at).cloned()
}

#[cfg(test)]
mod tests;
