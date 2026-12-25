//! A plugin in a review, as Service Connections (`plexus`) describes it:
//! the service it connects to at its exact address, what its tools may do
//! there when the package lists them, the sign-ins it needs, and for an
//! update, what changes in what it can reach.
//!
//! Only what the service's recorded plugin reviews show is shown as
//! checked. A plugin whose tools are listed must give both counts, and one
//! whose server lists its tools once connected gives neither: a missing
//! count is never read as zero. An update must say exactly how its access
//! changes, as rows whose every word the recordings show: a new address
//! the new version connects to, a sign-in added, removed or replaced, a
//! connection added or removed, or an action added, changed or removed.
//! Anything else, including a change to where its tools come from, holds
//! approval with the words for an access change that couldn't be checked.

use super::assess::{Blocker, FleetChange, Line, Origin, push, visible};
use crate::wire::projects::review::{
    AccessChange, AccessRow, Connector, ConnectorFact, ConnectorUpdate, Fact, FactNeed, Need,
};

/// The label of the row that moves the plugin to another server address.
const ADDRESS: &str = "url";
/// How a row says the address changes.
const CHANGED: &str = "changed";

/// What an update of a plugin changes in what it can reach.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginAccess {
    /// The service says the new version keeps the access the installed one
    /// had.
    Kept,
    /// The new version reaches something else, and every row says what in
    /// a way the review checked and shows: the address rows as the service
    /// wrote them, none when only its sign-ins, connection or actions
    /// change.
    Changes(Vec<AccessChange>),
    /// It couldn't be checked; never shown as kept.
    Unchecked,
}

/// One plugin, as its module describes it for the review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginCard {
    pub package: String,
    pub version: String,
    /// From the package's own fleet row; none when the review doesn't list
    /// the package at this version.
    pub origin: Option<Origin>,
    /// From the package's own fleet row, never from the module's fact.
    pub change: Option<FleetChange>,
    /// The complete connection, or none for a plugin with no server.
    pub connector: Option<Connector>,
    /// The sign-ins it needs, each with its handle for connecting from this
    /// review.
    pub needs: Vec<Need>,
    pub warnings: Vec<String>,
    /// Only for a package the change updates.
    pub access: Option<PluginAccess>,
    /// The update exactly as the plugin's fact gives it, for showing what
    /// changes in its permissions and actions. What approval may rely on is
    /// `access`; this is never read as checked.
    pub update: Option<ConnectorUpdate>,
}

/// The card of the plugin `fact` describes, whose fleet row is `line`.
/// `needs` is every sign-in the review lists.
pub(super) fn card(
    fact: &Fact,
    connector: &ConnectorFact,
    line: Option<&Line>,
    needs: &[Need],
    blockers: &mut Vec<Blocker>,
) -> PluginCard {
    let unrecognized = || Blocker::UnrecognizedFact {
        package: fact.package.clone(),
        version: fact.version.clone(),
    };
    if let Some(server) = &connector.connector {
        if !server.counted() {
            push(blockers, unrecognized());
        }
    } else if !connector.warnings.is_empty() {
        push(blockers, unrecognized());
    }
    // What the plugin asks the person to choose shows up as the review's
    // lists to pick from; a choice of its own has a shape no recording
    // shows.
    if !connector.choices.is_empty() {
        push(blockers, unrecognized());
    }
    let mine: Vec<Need> = needs
        .iter()
        .filter(|need| need.package == fact.package && need.version == fact.version)
        .cloned()
        .collect();
    // Two matching sign-in lists can still name a different server from
    // the one the plugin will contact. Each address is an exact resource.
    let wrong_server = match &connector.connector {
        Some(server) => mine.iter().any(|need| {
            need.provider == crate::wire::login::server::PROVIDER
                && need.resource.as_deref() != Some(server.url.as_str())
        }),
        None => !mine.is_empty(),
    };
    if wrong_server
        || mine.iter().any(|need| need.consumer != "plexus")
        || !same_needs(&connector.needs, &mine)
    {
        push(blockers, Blocker::Connections(fact.package.clone()));
    }
    let change = line.and_then(|line| line.change.clone());
    let access = if checked_permissions(connector, &mine) {
        access(connector, &change)
    } else {
        Some(PluginAccess::Unchecked)
    };
    if access == Some(PluginAccess::Unchecked) {
        push(blockers, Blocker::AccessUnchecked(fact.package.clone()));
    }
    PluginCard {
        package: fact.package.clone(),
        version: fact.version.clone(),
        origin: line.map(|line| line.origin.clone()),
        change,
        connector: connector.connector.clone(),
        needs: mine,
        warnings: connector.warnings.clone(),
        access,
        update: connector.update.clone(),
    }
}

/// A permission list describes one sign-in, not every connection to the
/// service. The wire reader already checks the two change lists against
/// each other and against every permission requested by the new version.
fn checked_permissions(fact: &ConnectorFact, needs: &[Need]) -> bool {
    let current = fact.connector.as_ref().and_then(|c| c.scopes.as_deref());
    let update = fact.update.as_ref();
    let added = update
        .and_then(|u| u.added_scopes.as_deref())
        .unwrap_or_default();
    let removed = update
        .and_then(|u| u.removed_scopes.as_deref())
        .unwrap_or_default();
    if current.is_none() && added.is_empty() && removed.is_empty() {
        // Every Google Workspace and Slack package we can review declares
        // scopes. A deliberate removal is reported in the change lists.
        return !needs
            .iter()
            .any(|n| matches!(n.provider.as_str(), "google-workspace" | "slack"));
    }
    let current = current.unwrap_or_default();
    if current.iter().chain(removed).any(|s| {
        !visible(&s.scope)
            || s.scope
                .chars()
                .any(|c| c.is_whitespace() || crate::code_text::is_invisible(c))
            || s.label
                .as_deref()
                .is_some_and(|label| !label.is_empty() && !visible(label))
    }) {
        return false;
    }
    // Narrowing alone preserves Fonso access. An addition cannot do so.
    if let Some(update) = update
        && ((!added.is_empty() && update.keeps_access)
            || (added.is_empty() && update.rows.is_empty() && !update.keeps_access))
    {
        return false;
    }
    match &fact.connector {
        Some(server) => visible(&server.name) && visible(&server.url)
            && matches!(needs, [need] if visible(&need.provider) && need.resource.is_none()),
        // A removed connection leaves no current need. Its previous sign-in
        // and address must still be there to explain the removed permissions.
        None => needs.is_empty() && update.is_some_and(|u| {
            let mut old = u.rows.iter().filter_map(|row| match row {
                AccessRow::RemovedSignIn { before } => Some(before),
                _ => None,
            });
            old.next().is_some_and(|need| visible(&need.provider) && need.resource.is_none())
                && old.next().is_none()
                && u.rows.iter().any(|row| matches!(row,
                    AccessRow::RemovedConnector { before } if visible(&before.name) && visible(&before.url)))
        }),
    }
}

/// Whether the sign-ins the plugin's fact names are exactly the ones the
/// review lists for its package and version, each once.
fn same_needs(named: &[FactNeed], listed: &[Need]) -> bool {
    let key =
        |provider: &str, resource: Option<&str>| (provider.to_owned(), resource.map(str::to_owned));
    let mut named: Vec<_> = named
        .iter()
        .map(|need| key(&need.provider, need.resource.as_deref()))
        .collect();
    let mut listed: Vec<_> = listed
        .iter()
        .map(|need| key(&need.provider, need.resource.as_deref()))
        .collect();
    named.sort();
    listed.sort();
    let distinct = listed.windows(2).all(|pair| pair[0] != pair[1]);
    distinct && named == listed
}

/// What the update changes in the plugin's access, for a package the
/// change updates; none for any other.
fn access(connector: &ConnectorFact, change: &Option<FleetChange>) -> Option<PluginAccess> {
    let from = match change {
        Some(FleetChange::Updated { from }) => from,
        // A plugin the change doesn't update has nothing to compare with:
        // update facts for it contradict its fleet row.
        _ => {
            return connector.update.as_ref().map(|_| PluginAccess::Unchecked);
        }
    };
    let Some(update) = &connector.update else {
        return Some(PluginAccess::Unchecked);
    };
    if update.from_version != *from {
        return Some(PluginAccess::Unchecked);
    }
    let server = connector.connector.as_ref();
    let removes_server = update
        .rows
        .iter()
        .any(|row| matches!(row, AccessRow::RemovedConnector { .. }));
    // A skills-only update can have no connection on either side. Then the
    // service holds no Fonso access to change, and there are no service rows.
    if server.is_none() && !removes_server {
        if update.keeps_access
            && update.rows.is_empty()
            && update.added_scopes.is_none()
            && update.removed_scopes.is_none()
            && connector.needs.is_empty()
        {
            return Some(PluginAccess::Kept);
        }
        return Some(PluginAccess::Unchecked);
    }
    // The reader has already checked each sign-in and connector row against
    // the sign-ins and connection the new version has. An action row can't
    // be checked against the fact, which lists no actions, but the review
    // shows each one in words and its digest binds what it shows.
    let mut moves = Vec::with_capacity(1);
    let mut sign_in_moves = Vec::with_capacity(1);
    for row in &update.rows {
        match row {
            AccessRow::Listed(row)
                if row.label == ADDRESS
                    && row.change == CHANGED
                    && row.before != row.after
                    && server.is_some_and(|server| row.after == server.url) =>
            {
                moves.push(row.clone());
            }
            AccessRow::ChangedSignIn { after, .. } => sign_in_moves.push(after),
            // The reader only checks that the new version has a connection;
            // an added one must be exactly that connection.
            AccessRow::AddedConnector { after } if Some(after) == server => {}
            AccessRow::ChangedAction {
                before,
                after,
                also_changed,
                ..
            } if before == after && also_changed.is_empty() => {
                return Some(PluginAccess::Unchecked);
            }
            AccessRow::AddedSignIn { .. }
            | AccessRow::RemovedSignIn { .. }
            | AccessRow::RemovedConnector { .. }
            | AccessRow::AddedAction { .. }
            | AccessRow::ChangedAction { .. }
            | AccessRow::RemovedAction { .. } => {}
            // A row of a shape no recording shows says nothing the review
            // can put in words.
            AccessRow::Unrecognized(_) => return Some(PluginAccess::Unchecked),
            // Another address than the one the new version connects to, a
            // connection other than its own, or a change in where its tools
            // come from, which the review doesn't yet put in words.
            AccessRow::Listed(_)
            | AccessRow::AddedConnector { .. }
            | AccessRow::ChangedTools { .. } => return Some(PluginAccess::Unchecked),
        }
    }
    // The address and the sign-in change once each at most. When both
    // change, the new sign-in belongs to the new address.
    match (moves.as_slice(), sign_in_moves.as_slice()) {
        ([], [] | [_]) | ([_], []) => {}
        ([address], [sign_in]) if sign_in.resource.as_deref() == Some(address.after.as_str()) => {}
        _ => return Some(PluginAccess::Unchecked),
    }
    // Removing actions alone can leave the Fonsos' permission to use the
    // plugin as it was; any other change can't.
    let removes_only_actions = update
        .rows
        .iter()
        .all(|row| matches!(row, AccessRow::RemovedAction { .. }));
    Some(match (update.keeps_access, update.rows.is_empty()) {
        (true, true) => PluginAccess::Kept,
        (true, false) if removes_only_actions => PluginAccess::Kept,
        (false, false) => PluginAccess::Changes(moves),
        // A scope delta is a pair of checked lists with at least one entry.
        (false, true) if update.added_scopes.is_some() => PluginAccess::Changes(moves),
        // Keeping the access while listing other changes, or changing it
        // with nothing listed, says two things at once.
        _ => PluginAccess::Unchecked,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::wire::projects::review::FactBody;

    fn assessed(raw: Value) -> (PluginCard, Vec<Blocker>) {
        let fact: Fact = serde_json::from_value(raw).unwrap();
        let FactBody::Connector(connector) = &fact.body else {
            panic!("expected a plugin fact");
        };
        let line = Line {
            kind: "plugin".into(),
            name: fact.package.clone(),
            version: fact.version.clone(),
            change: Some(match &connector.update {
                Some(update) => FleetChange::Updated {
                    from: update.from_version.clone(),
                },
                None => FleetChange::Added,
            }),
            origin: Origin {
                scope: "@cortexkit".into(),
                first_party: true,
            },
            parents: vec![],
            summary: String::new(),
            bundled_skills: vec![],
        };
        let needs: Vec<_> = connector
            .needs
            .iter()
            .enumerate()
            .map(|(i, need)| Need {
                connect_ref: format!("need-{i}").try_into().unwrap(),
                consumer: "plexus".into(),
                package: fact.package.clone(),
                version: fact.version.clone(),
                provider: need.provider.clone(),
                resource: need.resource.clone(),
            })
            .collect();
        let mut blockers = vec![];
        let card = card(&fact, connector, Some(&line), &needs, &mut blockers);
        (card, blockers)
    }

    fn fact_from_example(sample: &str) -> Value {
        let value: Value = serde_json::from_str(sample).unwrap();
        value["result"]["facts"][0].clone()
    }

    #[test]
    fn complete_account_permissions_allow_install_and_update() {
        for sample in [
            fixture!("plugin-review-v2/scopes-first-install.json"),
            fixture!("plugin-review-v2/slack-first-install.json"),
            fixture!("plugin-review-v2/scopes-widened.json"),
            fixture!("plugin-review-v2/scopes-narrowed.json"),
            fixture!("plugin-review-v2/scopes-dropped.json"),
            fixture!("plugin-review-v2/scopes-connector-dropped.json"),
        ] {
            let (card, blockers) = assessed(fact_from_example(sample));
            assert_ne!(card.access, Some(PluginAccess::Unchecked));
            assert!(blockers.is_empty(), "{sample}: {blockers:?}");
        }

        // Each action an update adds, changes or removes is shown in words,
        // so the update can be approved; removing actions alone can keep
        // the Fonsos' permission to use the plugin.
        for (sample, access) in [
            (
                fixture!("plugin-review-v2/update-action-rows.json"),
                PluginAccess::Changes(vec![]),
            ),
            (
                fixture!("plugin-review-v2/update-action-rows-keeps-access.json"),
                PluginAccess::Kept,
            ),
            (
                fixture!("plugin-review-v2/update-keeps-access.json"),
                PluginAccess::Kept,
            ),
        ] {
            let (card, blockers) = assessed(fact_from_example(sample));
            assert_eq!(card.access, Some(access), "{sample}");
            assert!(blockers.is_empty(), "{sample}: {blockers:?}");
        }

        let (card, blockers) = assessed(fact_from_example(fixture!(
            "plugin-review-v2/update-url.json"
        )));
        assert!(matches!(card.access, Some(PluginAccess::Changes(_))));
        assert!(blockers.is_empty());

        let (card, blockers) = assessed(fact_from_example(fixture!(
            "plugin-review-v2/reviewed-zero.json"
        )));
        assert_eq!(card.access, None);
        assert!(blockers.is_empty());
    }

    const SIGN_IN_CHANGED: &str = fixture!("plugin-review-v2/update-sign-in-changed.json");
    const URL_CHANGED: &str = fixture!("plugin-review-v2/update-url.json");

    /// An update whose every row is a sign-in or connection the reader
    /// checked against the new version, with no address move, changes access
    /// in a way the review can approve. A change of where the tools come from
    /// still holds it.
    #[test]
    fn sign_in_and_connection_rows_approve_and_a_tools_change_holds() {
        for sample in [
            SIGN_IN_CHANGED,
            fixture!("plugin-review-v2/update-sign-in-added.json"),
            fixture!("plugin-review-v2/update-connector-added.json"),
        ] {
            let (card, blockers) = assessed(fact_from_example(sample));
            assert_eq!(card.access, Some(PluginAccess::Changes(vec![])), "{sample}");
            assert!(blockers.is_empty(), "{sample}: {blockers:?}");
        }
        let (card, blockers) = assessed(fact_from_example(fixture!(
            "plugin-review-v2/update-tools-changed.json"
        )));
        assert_eq!(card.access, Some(PluginAccess::Unchecked));
        assert_eq!(blockers, [Blocker::AccessUnchecked(card.package)]);
    }

    /// The address and the sign-in bound to it, moved together from `/sse`
    /// to `/mcp`, built from the address row of `update-url.json` and the
    /// sign-in row of `update-sign-in-changed.json`.
    fn moved_with_its_sign_in() -> Value {
        let mut fact = fact_from_example(SIGN_IN_CHANGED);
        let mut url = fact_from_example(URL_CHANGED)["update"]["rows"][0].clone();
        url["before"] = json!("https://mcp.linear.app/sse");
        url["after"] = json!("https://mcp.linear.app/mcp");
        let mut sign_in = fact["update"]["rows"][0].clone();
        sign_in["before"] = json!({"provider": "mcp", "resource": "https://mcp.linear.app/sse"});
        fact["update"]["rows"] = json!([url, sign_in]);
        fact
    }

    #[test]
    fn an_address_moved_with_its_sign_in_approves_only_when_both_name_the_new_address() {
        let (card, blockers) = assessed(moved_with_its_sign_in());
        let Some(PluginAccess::Changes(moves)) = &card.access else {
            panic!("expected checked changes, got {:?}", card.access);
        };
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].after, "https://mcp.linear.app/mcp");
        assert!(blockers.is_empty(), "{blockers:?}");

        // A sign-in bound to another address than the one the plugin moves to.
        let mut elsewhere = moved_with_its_sign_in();
        let rows = &mut elsewhere["update"]["rows"];
        rows[0]["before"] = json!("https://old.example.com/mcp");
        rows[1]["after"] = json!({"provider": "linear"});
        elsewhere["needs"] = json!([{"provider": "linear"}]);
        let (card, blockers) = assessed(elsewhere);
        assert_eq!(card.access, Some(PluginAccess::Unchecked));
        assert_eq!(blockers, [Blocker::AccessUnchecked(card.package)]);

        // The service claims Fonsos keep their access across the change.
        let mut kept = moved_with_its_sign_in();
        kept["update"]["keeps_access"] = json!(true);
        let (card, _) = assessed(kept);
        assert_eq!(card.access, Some(PluginAccess::Unchecked));

        // Changing access with nothing listed.
        let mut silent = fact_from_example(SIGN_IN_CHANGED);
        silent["update"]["rows"] = json!([]);
        let (card, _) = assessed(silent);
        assert_eq!(card.access, Some(PluginAccess::Unchecked));
    }

    /// An action row of a shape no recording shows, beside action rows the
    /// review shows in words, holds approval: the review can't say what it
    /// changes.
    #[test]
    fn an_action_row_of_an_unrecorded_shape_holds_approval() {
        let mut fact = fact_from_example(fixture!("plugin-review-v2/update-action-rows.json"));
        fact["update"]["rows"].as_array_mut().unwrap().push(json!({
            "label": "close_issue", "change": "added",
            "after": {"risk": "future", "ask_first": true, "targets": []},
        }));
        let (card, blockers) = assessed(fact);
        let rows = &card.update.as_ref().unwrap().rows;
        assert!(matches!(rows.last(), Some(AccessRow::Unrecognized(_))));
        assert_eq!(card.access, Some(PluginAccess::Unchecked));
        assert_eq!(blockers, [Blocker::AccessUnchecked(card.package)]);
    }

    /// An added connection that isn't the one the new version has, here at
    /// another server, holds approval: the reader only checks that the new
    /// version has a connection at all.
    #[test]
    fn an_added_connector_other_than_the_new_versions_holds_approval() {
        let mut fact = fact_from_example(fixture!("plugin-review-v2/update-connector-added.json"));
        fact["update"]["rows"][0]["after"]["url"] = json!("https://other.example.com/mcp");
        let (card, blockers) = assessed(fact);
        let rows = &card.update.as_ref().unwrap().rows;
        assert!(
            matches!(rows[0], AccessRow::AddedConnector { .. }),
            "{rows:?}"
        );
        assert_eq!(card.access, Some(PluginAccess::Unchecked));
        assert_eq!(blockers, [Blocker::AccessUnchecked(card.package)]);
    }

    /// A sign-in row with a member no recording shows could say more about
    /// the access than the review reads, so it is kept whole and holds
    /// approval.
    #[test]
    fn a_sign_in_row_with_an_unexpected_member_holds_approval() {
        let mut fact = fact_from_example(SIGN_IN_CHANGED);
        fact["update"]["rows"][0]["scopes"] = json!(["admin"]);
        let (card, blockers) = assessed(fact);
        let rows = &card.update.as_ref().unwrap().rows;
        assert!(
            matches!(rows.as_slice(), [AccessRow::Unrecognized(_)]),
            "the row was read as {rows:?}"
        );
        assert_eq!(card.access, Some(PluginAccess::Unchecked));
        assert_eq!(blockers, [Blocker::AccessUnchecked(card.package)]);
    }
}
