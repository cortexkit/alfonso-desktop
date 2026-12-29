//! Pictures of a plugin's permissions and action changes in the review, in
//! each of its reference states, and Slack's long list. Each is Service
//! Connections' published example (`fixtures/plugin-review-v2`), its one
//! plugin fact set into the recorded plugin review of
//! `fixtures/catalog-review-v2/sections.json` (the install of a plugin
//! whose server lists its tools, or the update to a new address), moved to
//! the fact's package and version with its sign-ins. The review is read
//! through the live decoder and checked by core's rules. The sample vault
//! reports Google Workspace signed in for the updates, but not for the
//! first install. Nothing is sent.

use alfonso_core::panes::catalog::review::Operation;
use alfonso_core::wire::projects::review as wire;
use serde_json::{Value, json};

use super::{SECTIONS, Then, open_change};
use crate::panes::sign_ins::connect_samples::{Accounts, Installed};
use crate::state::App;

pub(crate) const FIRST_INSTALL: &str =
    include_str!("../../../../fixtures/plugin-review-v2/scopes-first-install.json");
pub(crate) const WIDENED: &str =
    include_str!("../../../../fixtures/plugin-review-v2/scopes-widened.json");
pub(crate) const NARROWED: &str =
    include_str!("../../../../fixtures/plugin-review-v2/scopes-narrowed.json");
pub(crate) const DROPPED: &str =
    include_str!("../../../../fixtures/plugin-review-v2/scopes-dropped.json");
pub(crate) const CONNECTOR_DROPPED: &str =
    include_str!("../../../../fixtures/plugin-review-v2/scopes-connector-dropped.json");
pub(crate) const ACTION_REMOVED: &str =
    include_str!("../../../../fixtures/plugin-review-v2/update-keeps-access.json");
pub(crate) const SLACK: &str =
    include_str!("../../../../fixtures/plugin-review-v2/slack-first-install.json");
pub(crate) const SIGN_IN_CHANGED: &str =
    include_str!("../../../../fixtures/plugin-review-v2/update-sign-in-changed.json");
pub(crate) const SIGN_IN_ADDED: &str =
    include_str!("../../../../fixtures/plugin-review-v2/update-sign-in-added.json");
pub(crate) const CONNECTOR_ADDED: &str =
    include_str!("../../../../fixtures/plugin-review-v2/update-connector-added.json");
pub(crate) const ACTION_ROWS: &str =
    include_str!("../../../../fixtures/plugin-review-v2/update-action-rows.json");
pub(crate) const ACTION_ROWS_KEPT: &str =
    include_str!("../../../../fixtures/plugin-review-v2/update-action-rows-keeps-access.json");

/// The one plugin fact of the published example `sample`.
pub(crate) fn fact(sample: &str) -> Value {
    let raw: Value = serde_json::from_str(sample).expect("a published example");
    raw["result"]["facts"][0].clone()
}

/// The recorded plugin review set to review `fact`, and the change it
/// reviews: the install of a plugin whose server lists its tools when the
/// fact has no update, the update to a new address otherwise, moved to the
/// fact's package and version, its service's name, its sign-ins and, for
/// an update, the version it moves from and its archives.
pub(crate) fn review(fact: Value) -> ((Operation, String, String), Vec<u8>) {
    let package = fact["package"].as_str().expect("a package").to_owned();
    let version = fact["version"].as_str().expect("a version").to_owned();
    let from = fact["update"]["from_version"].as_str().map(str::to_owned);
    let case = if from.is_some() {
        "app-plugin-update-url"
    } else {
        "app-plugin-from-server"
    };
    let rows: Vec<Value> = serde_json::from_str(SECTIONS).expect("a recording");
    let row = rows
        .into_iter()
        .find(|row| row["case"] == case)
        .expect("the recorded plugin review");
    let mut json: Value =
        serde_json::from_str(row["reply_bytes"].as_str().expect("reply bytes")).unwrap();
    let result = &mut json["result"];
    let named = json!({"name": package, "version": version});
    let operation = match from {
        Some(_) => {
            result["change"] = json!({ "update": named });
            Operation::Update
        }
        None => {
            result["change"] = json!({ "add": named });
            Operation::Add
        }
    };
    // The recording's summary names its own service: the plugin's names
    // its service, or the one its update removes.
    let service = fact["connector"]["name"]
        .as_str()
        .or_else(|| {
            fact["update"]["rows"]
                .as_array()?
                .iter()
                .find(|row| row["label"] == "connector")?["before"]["name"]
                .as_str()
        })
        .unwrap_or("Plugin");
    let summary = format!("{service} service connection");
    result["subject"]["name"] = json!(package);
    result["subject"]["version"] = json!(version);
    result["subject"]["summary"] = json!(summary);
    let line = &mut result["packages"][0];
    line["name"] = json!(package);
    line["version"] = json!(version);
    line["summary"] = json!(summary);
    if let Some(from) = &from {
        line["from_version"] = json!(from);
        let update = &mut result["update"];
        update["package"] = json!(package);
        let pair = &mut update["rows"][0];
        pair["package"] = json!(package);
        pair["from"]["version"] = json!(from);
        pair["to"]["version"] = json!(version);
    }
    let needs: Vec<Value> = fact["needs"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|need| {
            let mut listed = json!({
                "connect_ref": "<connect-ref-1>",
                "consumer": "plexus",
                "package": package,
                "provider": need["provider"],
                "version": version,
            });
            if let Some(resource) = need.get("resource") {
                listed["resource"] = resource.clone();
            }
            listed
        })
        .collect();
    if let Some(members) = result.as_object_mut() {
        if needs.is_empty() {
            members.remove("needs");
        } else {
            members.insert("needs".into(), json!(needs));
        }
    }
    result["sections"][0]["facts"] = json!([fact]);
    (
        (operation, package, version),
        serde_json::to_vec(&json).expect("a review"),
    )
}

/// The review of `fact` over the scene's window, as it reads.
pub(crate) fn show_fact(s: &mut App, fact: Value) {
    let (change, review) = review(fact);
    open_change(s, None, change, review, Then::Read);
}

/// The review of the published example `sample` over the scene's window.
pub(crate) fn show(s: &mut App, sample: &str) {
    let fact = fact(sample);
    let update = fact["update"].is_object();
    let workspace = fact["needs"][0]["provider"] == "google-workspace";
    show_fact(s, fact);
    if workspace {
        crate::panes::sign_ins::connect_samples::workspace_row(s, update);
    }
}

/// The same review and stored settings in Light, with the effective setting
/// set separately so the picture shows what is actually in force.
pub(crate) fn action_approvals(s: &mut App, effective: &str) {
    show(s, ACTION_ROWS);
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    approval_roster(s);
    approval_setting(s, effective);
}

#[cfg(test)]
pub(crate) fn paired_action_approvals(s: &mut App) {
    let (change, reply) = review(fact(ACTION_ROWS));
    let route = crate::source::catalog_reads::reviews::remote::route(
        "test-device-workshop",
        "fedcba0987654321fedcba0987654321",
    );
    super::open_change_on(s, None, &route, change, reply, Then::Read);
    approval_roster(s);
    approval_setting(s, "allow");
}

fn approval_roster(s: &mut App) {
    use alfonso_core::wire::health::ModuleNames;

    let catalog = json!({"op": "catalog.list", "generation": 1, "modules": [{
        "module_id": "plexus", "state": "running", "ready": true,
        "module_version": "0.1.20", "roles": [], "control_ops": []
    }]});
    *s.data.module_names = ModuleNames::from_catalog(&serde_json::from_value(catalog).unwrap());
}

pub(crate) fn approval_setting(s: &mut App, effective: &str) {
    use alfonso_core::panes::settings::levels::{Half, Reads};
    use alfonso_core::wire::settings::{DraftKey, Level, decode_show};

    let key = DraftKey::new("plexus", Level::User);
    let read = Reads::default().begin(key.clone(), None, &[], 0).unwrap();
    let show = |half| {
        let target = read.target(half);
        decode_show(&serde_json::to_vec(&json!({
            "module_id": key.module_id,
            "project_id": target.project_id,
            "through": target.through,
            "base_generation": 1,
            "effective": {"approvals": {"ask_first_writes": effective}},
            "sources": {},
            "layers": [{"layer": "user", "document": {"approvals": {"ask_first_writes": "allow"}}}],
            "stamped": true
        })).unwrap()).unwrap()
    };
    crate::source::settings_reads::Driver::sample_shows(
        &mut s.data,
        &key,
        show(Half::Shown),
        show(Half::Above),
    );
}

/// The widened Google Mail update, its Google Workspace sign-in connected,
/// with the saved accounts and the pick `look` names under its row.
pub(crate) fn rescope(s: &mut App, look: Accounts) {
    show_fact(s, fact(WIDENED));
    crate::panes::sign_ins::connect_samples::workspace_accounts(s, look);
}

/// The permissions the installed Gmail plugin of the pictures needs.
pub(crate) const GMAIL: [(&str, &str); 2] = [
    (
        "https://www.googleapis.com/auth/gmail.modify",
        "Read and change your email, and send email",
    ),
    (
        "https://www.googleapis.com/auth/gmail.settings.basic",
        "See and change your email settings and filters",
    ),
];

/// The install of the sample Catalog's Gmail plugin, saved, with the sign-ins
/// `look` names. Its review is Service Connections' published example of a
/// first install ([`FIRST_INSTALL`]) with that plugin's name and permissions.
pub(crate) fn after_install(s: &mut App, look: Installed) {
    let mut gmail = fact(FIRST_INSTALL);
    gmail["package"] = json!("@cortexkit/plugin-gmail");
    let title = if look == Installed::Long {
        "Gmail for every shared, delegated and archived mailbox of the whole workspace"
    } else {
        "Gmail"
    };
    gmail["connector"]["name"] = json!(title);
    gmail["connector"]["scopes"] = GMAIL
        .iter()
        .map(|(scope, label)| json!({"scope": scope, "label": label}))
        .collect::<Vec<_>>()
        .into();
    let (change, review) = review(gmail);
    let here = json!({"result": {"packages": [{
        "here": "active", "kind": "plugin", "name": change.1, "version": change.2,
        "pinned": true, "publisher": {"scope": "@cortexkit"},
        "used_by": {"agents": [], "computer": [], "projects": []},
    }]}});
    open_change(s, None, change, review, Then::Saved);
    let here = wire::readiness(&serde_json::to_vec(&here).expect("a sample list"));
    crate::shown::Shown::quiet(&mut s.data.cloud_catalog).readiness_here =
        Some(here.map_err(|_| ()));
    crate::panes::sign_ins::connect_samples::workspace_after_install(s, look);
    super::super::scenes::gmail_listed(s, "@cortexkit/plugin-gmail", title);
}

/// The first install with long words in every place a name, a permission
/// or a scope goes.
pub(crate) fn lengthened(s: &mut App) {
    let mut long = fact(FIRST_INSTALL);
    long["connector"]["name"] =
        json!("Google Mail for every shared, delegated and archived mailbox of the workspace");
    long["connector"]["scopes"][0]["label"] = json!(
        "Read, search and export every message, thread, attachment and label in every mailbox \
         this account can open, including shared and delegated ones"
    );
    long["connector"]["scopes"][1]["scope"] = json!(
        "mail.example/metadata/every-mailbox/including-shared-and-delegated-ones/\
         with-headers-labels-and-thread-identifiers"
    );
    show_fact(s, long);
}
