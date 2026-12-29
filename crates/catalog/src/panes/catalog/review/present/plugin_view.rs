//! A plugin's part of the review in the dialog's words: the sign-in
//! permissions it requests, or how an update changes them; the actions an
//! update adds, changes or removes; what happens to the Fonsos' permission to use it; and
//! the card of the service it connects to, of the one an update removes,
//! or of the one an update connects to for the first time, with the
//! sign-ins an update adds, removes or replaces.
//!
//! A permission is shown by its label, and by its exact scope only when the
//! service gives none; an action by its title, and by its exact name only
//! when it has none. The exact name behind such a label or title is kept with
//! the row, for its tooltip and for a screen reader. An update lists its new permissions, then its removed
//! ones, then the ones it keeps, each scope once. These words say what the
//! plugin asks for and what its update changes; they never say the account
//! granted anything, and a plugin whose change couldn't be checked keeps
//! saying so.

use std::collections::BTreeSet;

use super::{
    ACCESS_UNCHECKED, ADDRESS, AFTER, BEFORE, DASH, FROM_SERVER, Fact, PluginView, READ_TOOLS,
    TOOLS, WRITE_TOOLS,
};
use crate::panes::catalog::review::{Assessment, FleetChange, PluginAccess, PluginCard};
use crate::wire::projects::review::{
    AccessChange, AccessRow, ActionAccess, ActionChange, ActionRisk, ActionTarget, ConnectorUpdate,
    FactNeed, PreviousConnector, Scope, Tools,
};

/// The caption over the permissions an install requests.
pub const REQUESTED_ACCESS: &str = "Requested sign-in access";
/// The caption over how an update changes them.
pub const ACCESS_CHANGES: &str = "Changes to sign-in access";
/// The caption over the actions an update adds, changes or removes.
pub const ACTION_CHANGES: &str = "Changes to plugin actions";
/// The caption over the card of a plugin that has permissions or action
/// changes to show, and over the card of the service an update removes.
pub const SERVICE_CONNECTION: &str = "Service connection";
pub const REMOVED_CONNECTION: &str = "Removed connection";
/// The caption over the card of the service an update connects to for the
/// first time.
pub const NEW_CONNECTION: &str = "New connection";
/// The row of a card that names a removed connection's sign-in, or a
/// sign-in an update no longer needs.
pub const SIGN_IN: &str = "Sign-in";
pub const REMOVED_SIGN_IN: &str = "Removed sign-in";
/// The row of a card that names a sign-in an update newly needs.
pub const NEW_SIGN_IN: &str = "New sign-in";
/// The two rows of a card whose update needs one sign-in in place of
/// another: the one it needed, then the one it needs now.
pub const SIGN_IN_BEFORE: &str = "Sign-in before";
pub const SIGN_IN_AFTER: &str = "Sign-in after";
/// The label of the line that says what happens to the Fonsos' permission
/// to use the plugin, and its three answers.
pub const FONSO_ACCESS: &str = "Fonso access";
pub const FONSOS_LOSE_ACCESS: &str =
    "The plugin will no longer give Fonsos access to this service.";
pub const FONSOS_KEEP_ACCESS: &str = "Existing permissions to use the plugin stay in place.";
pub const FONSOS_NEED_ACCESS: &str =
    "You\u{2019}ll need to allow each Fonso to use the updated plugin.";
/// What an update with no other title says of a plugin with no server.
pub const NO_CONNECTION: &str = "Adds no service connection.";

const OPEN_APPROVALS_NOTE: &str =
    "Your settings let most changes run without asking. Deleting and email still ask.";

/// Older releases still ask even when the effective setting is Open.
pub fn supports_open_approvals(version: &str) -> bool {
    alfonso_wire::versions::numbers(version).is_some_and(|version| version >= [0, 1, 20])
}

/// Whether any side of a listed action says "Asks first".
pub fn has_asking_actions(card: &PluginCard) -> bool {
    card.update
        .iter()
        .flat_map(|update| &update.rows)
        .any(|row| match row {
            AccessRow::AddedAction { after, .. } => asks_first(after),
            AccessRow::ChangedAction { before, after, .. } => {
                asks_first(before) || asks_first(after)
            }
            AccessRow::RemovedAction { before, .. } => asks_first(before),
            _ => false,
        })
}

/// Put the computer's effective approval note beneath the first qualifying
/// action list on the page, without changing any of the package's own rows.
pub fn note_open_approvals<'a, 'r: 'a>(
    plugins: impl Iterator<Item = &'a mut PluginView<'r>>,
    effective: Option<&str>,
    version: Option<&str>,
) {
    if effective != Some("allow") || !version.is_some_and(supports_open_approvals) {
        return;
    }
    for plugin in plugins.filter(|plugin| has_asking_actions(plugin.card)) {
        if let Some(group) = plugin
            .groups
            .iter_mut()
            .find(|group| group.caption == ACTION_CHANGES)
        {
            group.note = Some(OPEN_APPROVALS_NOTE.into());
            break;
        }
    }
}

impl PluginView<'_> {
    /// A service can use a familiar name, even when an outside publisher
    /// supplied it as a dependency. Name that package's own publisher here,
    /// not the review's subject or the service's display name.
    pub fn publisher(&self) -> String {
        match &self.card.origin {
            Some(origin) if origin.first_party => {
                format!("Publisher: {} (CortexKit)", origin.scope)
            }
            Some(origin) => format!("Publisher: {} (not CortexKit)", origin.scope),
            None => "Publisher unavailable".into(),
        }
    }
}

/// The sign-in providers the review names in words, by the provider name
/// Service Connections gives, with the service's name and the short name of
/// the account its permissions belong to. Any other provider is named as
/// given, and its account is "your account".
const PROVIDERS: [(&str, &str, &str); 2] = [
    ("google-workspace", "Google Workspace", "Google"),
    ("slack", "Slack", "Slack"),
];

/// How an update changes one permission or action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowChange {
    New,
    /// Only an action changes in place; a permission is new or removed.
    Changed,
    Removed,
    Kept,
}

impl RowChange {
    pub fn words(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::Changed => "Changed",
            Self::Removed => "Removed",
            Self::Kept => "Kept",
        }
    }
}

/// One permission or action of a group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupRow {
    /// None for a permission an install requests.
    pub change: Option<RowChange>,
    /// A permission's label or an action's title, or the exact name where
    /// the service gives neither.
    pub title: String,
    /// Whether the title is a label or a name, drawn stronger than a scope
    /// standing alone.
    pub strong: bool,
    /// The lines under the title: what an action could do before the update
    /// and can do after it.
    pub lines: Vec<String>,
    /// The permission's exact scope or the action's exact name, where the
    /// title stands in its place.
    pub exact: Option<String>,
}

/// A plugin's permissions or action changes, under their caption, with the
/// note under them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub caption: &'static str,
    pub rows: Vec<GroupRow>,
    pub note: Option<String>,
}

/// The name of a sign-in provider and the short name of its account, when
/// the review can name them.
fn provider(name: &str) -> Option<(&'static str, &'static str)> {
    PROVIDERS
        .iter()
        .find(|(id, ..)| *id == name)
        .map(|(_, service, account)| (*service, *account))
}

/// The service's name for a sign-in, or the provider as given.
fn provider_words(need: &FactNeed) -> String {
    let name = provider(&need.provider).map_or(need.provider.as_str(), |(service, _)| service);
    match &need.resource {
        Some(resource) => format!("{name}\n{resource}"),
        None => name.to_owned(),
    }
}

/// The connector an update removes, when it removes one.
fn removed_connector(update: Option<&ConnectorUpdate>) -> Option<&PreviousConnector> {
    update?.rows.iter().find_map(|row| match row {
        AccessRow::RemovedConnector { before } => Some(before),
        _ => None,
    })
}

/// Whether an update connects the plugin to a service for the first time.
fn adds_connector(update: Option<&ConnectorUpdate>) -> bool {
    update.is_some_and(|update| {
        update
            .rows
            .iter()
            .any(|row| matches!(row, AccessRow::AddedConnector { .. }))
    })
}

/// The sign-ins an update newly needs, in its order.
fn added_sign_ins(update: Option<&ConnectorUpdate>) -> Vec<&FactNeed> {
    update.map_or_else(Vec::new, |update| {
        update
            .rows
            .iter()
            .filter_map(|row| match row {
                AccessRow::AddedSignIn { after } => Some(after),
                _ => None,
            })
            .collect()
    })
}

/// The sign-ins an update needs in place of others, each with the one it
/// replaces, in its order.
fn changed_sign_ins(update: Option<&ConnectorUpdate>) -> Vec<(&FactNeed, &FactNeed)> {
    update.map_or_else(Vec::new, |update| {
        update
            .rows
            .iter()
            .filter_map(|row| match row {
                AccessRow::ChangedSignIn { before, after } => Some((before, after)),
                _ => None,
            })
            .collect()
    })
}

/// The sign-ins an update no longer needs, in its order.
fn removed_sign_ins(update: Option<&ConnectorUpdate>) -> Vec<&FactNeed> {
    update.map_or_else(Vec::new, |update| {
        update
            .rows
            .iter()
            .filter_map(|row| match row {
                AccessRow::RemovedSignIn { before } => Some(before),
                _ => None,
            })
            .collect()
    })
}

/// The short name of the account the plugin's permissions belong to: only
/// when every sign-in it needs, or an update removes, is the one provider
/// the review names.
fn account(card: &PluginCard) -> Option<&'static str> {
    let mut providers: BTreeSet<&str> = card
        .needs
        .iter()
        .map(|need| need.provider.as_str())
        .collect();
    providers.extend(
        removed_sign_ins(card.update.as_ref())
            .into_iter()
            .map(|need| need.provider.as_str()),
    );
    match providers.into_iter().collect::<Vec<_>>().as_slice() {
        [one] => provider(one).map(|(_, account)| account),
        _ => None,
    }
}

/// "your Google account", or "your account".
fn your_account(account: Option<&str>) -> String {
    match account {
        Some(name) => format!("your {name} account"),
        None => "your account".to_owned(),
    }
}

fn scope_row(change: Option<RowChange>, scope: &Scope) -> GroupRow {
    match scope
        .label
        .as_deref()
        .filter(|label| !label.trim().is_empty())
    {
        Some(label) => GroupRow {
            change,
            title: label.to_owned(),
            strong: true,
            lines: Vec::new(),
            exact: Some(scope.scope.clone()),
        },
        None => GroupRow {
            change,
            title: scope.scope.clone(),
            strong: false,
            lines: Vec::new(),
            exact: None,
        },
    }
}

/// The permissions the plugin requests, or how its update changes them,
/// with the note under them; none when it requests none and its update
/// changes none.
fn permissions(card: &PluginCard) -> Option<Group> {
    let current: &[Scope] = card
        .connector
        .as_ref()
        .and_then(|server| server.scopes.as_deref())
        .unwrap_or_default();
    let update = card.update.as_ref();
    let delta = update.and_then(|update| {
        Some((
            update.added_scopes.as_deref()?,
            update.removed_scopes.as_deref()?,
        ))
    });
    let account = account(card);
    let Some((added, removed)) = delta else {
        if current.is_empty() {
            return None;
        }
        // An update that leaves the permissions as they were lists them
        // with no note: there is nothing new to grant or give back.
        let installs = update.is_none() && card.change == Some(FleetChange::Added);
        return Some(Group {
            caption: REQUESTED_ACCESS,
            rows: current.iter().map(|scope| scope_row(None, scope)).collect(),
            note: installs.then(|| {
                format!(
                    "Installing the plugin doesn\u{2019}t grant these permissions in {}.",
                    your_account(account)
                )
            }),
        });
    };
    // New first, then removed, then the ones kept, each scope once.
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    let listed = added
        .iter()
        .map(|scope| (RowChange::New, scope))
        .chain(removed.iter().map(|scope| (RowChange::Removed, scope)))
        .chain(current.iter().map(|scope| (RowChange::Kept, scope)));
    for (change, scope) in listed {
        if seen.insert(scope.scope.as_str()) {
            rows.push(scope_row(Some(change), scope));
        }
    }
    let note = if removed_connector(update).is_some() {
        let sign_in = match account {
            Some(name) => format!("Your {name} sign-in"),
            None => "Your sign-in".to_owned(),
        };
        format!("This version removes the connection. {sign_in} and its permissions stay in place.")
    } else if !added.is_empty() {
        let permission = if added.len() == 1 {
            "the new permission"
        } else {
            "the new permissions"
        };
        format!(
            "Updating the plugin doesn\u{2019}t grant {permission} in {}.",
            your_account(account)
        )
    } else {
        format!(
            "The plugin requests less access. This update doesn\u{2019}t revoke permissions in {}.",
            your_account(account)
        )
    };
    Some(Group {
        caption: ACCESS_CHANGES,
        rows,
        note: Some(note),
    })
}

fn risk_words(risk: ActionRisk) -> &'static str {
    match risk {
        ActionRisk::Read => "Only reads",
        ActionRisk::Write => "Changes things",
        // A destructive action need not delete anything.
        ActionRisk::Destructive => "Can delete or overwrite things",
    }
}

fn target_words(target: ActionTarget) -> &'static str {
    match target {
        ActionTarget::Email => "Reaches an email address",
        ActionTarget::WebHost => "Reaches a website",
    }
}

fn change_words(reason: ActionChange) -> &'static str {
    match reason {
        ActionChange::Inputs => "Input requirements changed.",
        ActionChange::Destinations => "The fields used to identify destinations changed.",
        ActionChange::Wording => "Approval wording changed.",
        ActionChange::Preview => "Approval preview changed.",
        ActionChange::RiskSource => "The source of the risk rating changed.",
        ActionChange::Other => "Other details changed.",
    }
}

fn asks_first(access: &ActionAccess) -> bool {
    !access.email_send && access.ask_first
}

/// A block is in addition to the action's risk. A mail action has its own
/// approval rule instead of the usual Ask first choice.
fn side_lines(lines: &mut Vec<String>, prefix: &str, access: &ActionAccess, title: Option<&str>) {
    let mut words: Vec<&str> = title.into_iter().collect();
    words.push(risk_words(access.risk));
    if !access.email_send {
        words.push(if asks_first(access) {
            "Asks first"
        } else {
            "Doesn\u{2019}t ask first"
        });
    }
    for &target in &access.targets {
        words.push(target_words(target));
    }
    if access.unavailable || access.returns_credentials {
        words.push("Blocked");
    }
    lines.push(format!("{prefix}{}", words.join(" · ")));
    if access.email_send {
        lines.push(
            "Sends email. The Fonso asks on a card, unless you allowed the address before.".into(),
        );
    }
    if access.unavailable {
        lines.push("Not available in this version.".into());
    }
    if access.returns_credentials {
        lines.push("Blocked because it can return credentials.".into());
    }
    if access.limited_inputs {
        lines.push("The plugin sets or limits some inputs.".into());
    }
}

/// An action under its title, the one it has after the update where the two
/// differ. Show the shared state once when the change is outside the visible
/// fields. A title that changes is itself a change: the earlier one stands
/// with what the action could do before.
fn action_row(
    change: RowChange,
    id: &str,
    before: Option<&ActionAccess>,
    after: Option<&ActionAccess>,
    reasons: &[ActionChange],
) -> GroupRow {
    let title = |side: Option<&ActionAccess>| side.and_then(|side| side.title.clone());
    let shown = title(after).or_else(|| title(before));
    let earlier = before
        .zip(after)
        .and_then(|(before, _)| before.title.as_deref())
        .filter(|earlier| Some(*earlier) != shown.as_deref());
    let mut lines = Vec::new();
    match (before, after) {
        // Apart from a name, both sides say the same.
        (Some(a), Some(b))
            if earlier.is_none()
                && *b
                    == (ActionAccess {
                        title: b.title.clone(),
                        ..a.clone()
                    }) =>
        {
            side_lines(&mut lines, "", b, None);
            if a.title.is_some() != b.title.is_some() {
                lines.push(
                    if b.title.is_some() {
                        "It had no name of its own before."
                    } else {
                        "It no longer has a name of its own."
                    }
                    .into(),
                );
            }
        }
        (Some(a), Some(b)) => {
            side_lines(&mut lines, "Before: ", a, earlier);
            side_lines(&mut lines, "After: ", b, None);
        }
        // Only a change has two sides to tell apart.
        (Some(one), None) | (None, Some(one)) => side_lines(&mut lines, "", one, None),
        (None, None) => {}
    }
    lines.extend(
        reasons
            .iter()
            .map(|&reason| change_words(reason).to_owned()),
    );
    GroupRow {
        change: Some(change),
        exact: shown.is_some().then(|| id.to_owned()),
        title: shown.unwrap_or_else(|| id.to_owned()),
        strong: true,
        lines,
    }
}

/// The actions the plugin's update adds, changes or removes, in the order
/// the service lists them.
fn actions(card: &PluginCard) -> Option<Group> {
    let rows: Vec<GroupRow> = card
        .update
        .iter()
        .flat_map(|update| &update.rows)
        .filter_map(|row| match row {
            AccessRow::AddedAction { id, after } => {
                Some(action_row(RowChange::New, id, None, Some(after), &[]))
            }
            AccessRow::ChangedAction {
                id,
                before,
                after,
                also_changed,
            } => Some(action_row(
                RowChange::Changed,
                id,
                Some(before),
                Some(after),
                also_changed,
            )),
            AccessRow::RemovedAction { id, before } => {
                Some(action_row(RowChange::Removed, id, Some(before), None, &[]))
            }
            _ => None,
        })
        .collect();
    (!rows.is_empty()).then_some(Group {
        caption: ACTION_CHANGES,
        rows,
        note: None,
    })
}

/// What an update does to the Fonsos' permission to use the plugin, from
/// whether it keeps access and whether it removes the connection alone.
fn fonso_access(update: &ConnectorUpdate) -> &'static str {
    if removed_connector(Some(update)).is_some() {
        FONSOS_LOSE_ACCESS
    } else if update.keeps_access {
        FONSOS_KEEP_ACCESS
    } else {
        FONSOS_NEED_ACCESS
    }
}

fn count(value: Option<u64>) -> String {
    value.map_or_else(|| DASH.to_owned(), |value| value.to_string())
}

/// A single plugin with access details or an incomplete review uses one
/// version heading and one warning, even if no change row could be read.
pub(super) fn grouped(card: &PluginCard) -> bool {
    card.access == Some(PluginAccess::Unchecked)
        || permissions(card).is_some()
        || actions(card).is_some()
        || removed_connector(card.update.as_ref()).is_some()
        || adds_connector(card.update.as_ref())
}

/// Whether a package's `summary` only names the plugin's own service again:
/// its name, or its name and "service connection". The card already shows
/// that name.
pub(super) fn names_its_service(card: &PluginCard, summary: &str) -> bool {
    let name = card.connector.as_ref().map_or_else(
        || removed_connector(card.update.as_ref()).map(|before| before.name.as_str()),
        |server| Some(server.name.as_str()),
    );
    let summary = summary.trim();
    name.is_some_and(|name| {
        summary.eq_ignore_ascii_case(name)
            || summary.eq_ignore_ascii_case(&format!("{name} service connection"))
    })
}

/// The card of a plugin: its service, what it reaches and what its tools
/// may do, or the service its update removes, with every permission,
/// action and access change it has to show before it. `quiet` leaves out of
/// the card the line that its access couldn't be checked, when the review's
/// own warning over this plugin alone already says it.
pub(super) fn plugin(card: &PluginCard, comparable: bool, quiet: bool) -> PluginView<'_> {
    let mut facts = Vec::new();
    let mut warnings = card.warnings.clone();
    if card.access == Some(PluginAccess::Unchecked) && !quiet {
        warnings.push(ACCESS_UNCHECKED.into());
    }
    let groups: Vec<Group> = permissions(card).into_iter().chain(actions(card)).collect();
    let removed = removed_connector(card.update.as_ref());
    let added = adds_connector(card.update.as_ref());
    let gone = removed_sign_ins(card.update.as_ref());
    let new = added_sign_ins(card.update.as_ref());
    let replaced = changed_sign_ins(card.update.as_ref());
    let method_changed = replaced.iter().any(|(before, after)| before == after);
    let shows_more = !groups.is_empty() || removed.is_some() || added || method_changed;
    let fonso_access = card
        .update
        .as_ref()
        .filter(|_| shows_more)
        .map(fonso_access);
    let gone_words = || {
        gone.iter()
            .map(|need| provider_words(need))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let Some(server) = &card.connector else {
        let (title, caption) = match removed {
            Some(before) => {
                facts.push(Fact {
                    label: ADDRESS,
                    words: before.url.clone(),
                });
                if !gone.is_empty() {
                    facts.push(Fact {
                        label: SIGN_IN,
                        words: gone_words(),
                    });
                }
                (before.name.as_str(), Some(REMOVED_CONNECTION))
            }
            None => {
                if !gone.is_empty() {
                    facts.push(Fact {
                        label: REMOVED_SIGN_IN,
                        words: gone_words(),
                    });
                }
                (NO_CONNECTION, shows_more.then_some(SERVICE_CONNECTION))
            }
        };
        return PluginView {
            card,
            title,
            facts,
            warnings,
            comparable,
            groups,
            fonso_access,
            caption,
            show_title: true,
            show_publisher: true,
        };
    };
    match &card.access {
        Some(PluginAccess::Changes(rows)) if !rows.is_empty() => {
            for AccessChange { before, after, .. } in rows {
                facts.push(Fact {
                    label: BEFORE,
                    words: before.clone(),
                });
                facts.push(Fact {
                    label: AFTER,
                    words: after.clone(),
                });
            }
        }
        _ => facts.push(Fact {
            label: ADDRESS,
            words: server.url.clone(),
        }),
    }
    // A sign-in that takes another's place stands beside the address, both
    // named as the address's change names both addresses.
    for (before, after) in replaced {
        if before == after {
            facts.push(Fact {
                label: SIGN_IN,
                words: format!("{}\nSign-in method changed.", provider_words(after)),
            });
            continue;
        }
        facts.push(Fact {
            label: SIGN_IN_BEFORE,
            words: provider_words(before),
        });
        facts.push(Fact {
            label: SIGN_IN_AFTER,
            words: provider_words(after),
        });
    }
    match server.tools {
        Tools::FromServer => facts.push(Fact {
            label: TOOLS,
            words: FROM_SERVER.into(),
        }),
        // Both counts go on the one Tools row of a card with groups; a
        // count the service leaves out is a dash, never zero.
        Tools::Reviewed | Tools::Unrecognized(_) if shows_more => facts.push(Fact {
            label: TOOLS,
            words: format!(
                "Read: {} \u{b7} Change: {}",
                count(server.reads),
                count(server.writes)
            ),
        }),
        // A count the service leaves out is a dash, never zero.
        Tools::Reviewed | Tools::Unrecognized(_) => {
            facts.push(Fact {
                label: READ_TOOLS,
                words: count(server.reads),
            });
            facts.push(Fact {
                label: WRITE_TOOLS,
                words: count(server.writes),
            });
        }
    }
    if !gone.is_empty() {
        facts.push(Fact {
            label: REMOVED_SIGN_IN,
            words: gone_words(),
        });
    }
    // As a removed connection's card names its sign-in plainly, a new
    // connection's card names the sign-in it brings as its own.
    if !new.is_empty() {
        facts.push(Fact {
            label: if added { SIGN_IN } else { NEW_SIGN_IN },
            words: new
                .iter()
                .map(|need| provider_words(need))
                .collect::<Vec<_>>()
                .join("\n"),
        });
    }
    let caption = if added {
        Some(NEW_CONNECTION)
    } else {
        shows_more.then_some(SERVICE_CONNECTION)
    };
    PluginView {
        card,
        title: &server.name,
        facts,
        warnings,
        comparable,
        groups,
        fonso_access,
        caption,
        show_title: true,
        show_publisher: true,
    }
}

/// The line beside a signed-in sign-in `need` of the review: that the
/// account may still have to allow what a plugin's update newly asks for.
/// None for any other need, and while no plugin's update adds a permission
/// under it. A sign-in never says which permissions the account granted.
pub fn still_to_allow(assessment: &Assessment, need: &crate::connect::Need) -> Option<String> {
    let added: usize = assessment
        .plugins()
        .filter(|card| card.connector.is_some())
        .filter(|card| crate::connect::review_needs(&card.needs).contains(need))
        .filter_map(|card| card.update.as_ref()?.added_scopes.as_ref())
        .map(Vec::len)
        .sum();
    match added {
        0 => None,
        1 => Some("You may still need to allow the new permission.".to_owned()),
        _ => Some("You may still need to allow the new permissions.".to_owned()),
    }
}

#[cfg(test)]
mod tests;
