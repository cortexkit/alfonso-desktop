//! Disconnected pictures of a plugin's connection on the Catalog: those of
//! the reference pictures (`catalog-ok`, `catalog-degraded`,
//! `catalog-signin`), and the states those don't draw. The plugin is
//! `@cortexkit/plugin-linear`, installed and used by two sample Fonsos,
//! Clio and Alma. Its connection is in the state each picture shows from
//! the Credential Vault's recorded overview sample, using a Linear sign-in
//! that sample lists.
//! The pictures of a sign-in that lacks permissions are Service Connections'
//! own recording of it (`fixtures/connections-missing-scopes-v1`).

use alfonso_core::panes::catalog::{Chip, Pick};
use alfonso_core::wire::profile::Savviness;
use serde_json::json;

use super::lifecycle_scenes::{add, catalog_version, installed, used_by};
use super::scenes::{level, story};
use crate::panes::sign_ins::scenes::outside::{account, hold_overview, hold_rows};
use crate::state::App;

const LINEAR: &str = "@cortexkit/plugin-linear";

pub(crate) const SCENES: &[crate::Scene] = &[
    ("catalog-ok", |s| linear(s, "active", false)),
    ("catalog-degraded", |s| linear(s, "degraded", false)),
    ("catalog-signin", |s| linear(s, "auth_required", false)),
    ("catalog-switched-off", |s| linear(s, "revoked", false)),
    // Long words where the sign-in's name and account go.
    ("catalog-signin-long", |s| linear(s, "auth_required", true)),
    ("catalog-permission", |s| gmail(s, "ada@example.com")),
    ("catalog-permission-long", |s| {
        gmail(
            s,
            "someone.with.a.very.long.address.that.must.wrap@long-company-names.example",
        )
    }),
    ("catalog-ask-for-access-on", |s| access(s, ACCESS_ON)),
    ("catalog-ask-for-access-off", |s| access(s, ACCESS_OFF)),
    ("catalog-ask-for-access-open", access_open),
    ("catalog-ask-for-access-refused", access_refused),
    ("catalog-ask-for-access-warm", |s| {
        access_open(s);
        s.pick_theme(alfonso_core::appearance::Theme::Warm);
    }),
    ("catalog-ask-for-access-long", |s| {
        access_open(s);
        let rows = &mut s.data.connections.overview.as_mut().unwrap().connections;
        rows[0]
            .needs_access
            .as_mut()
            .unwrap()
            .scopes
            .push("read-access-for-a-long-service-name".repeat(6));
        for package in s
            .data
            .cloud_catalog
            .packages
            .iter_mut()
            .flatten()
            .filter(|row| row.name == CLOUDFLARE)
        {
            package.title = Some("CloudflareWithANameThatWillNotFitOnOneLine".repeat(3));
        }
        hold_rows(
            s,
            vec![account(
                "oauth:mcp:mcp.example.test",
                "Cloudflare",
                &"a-very-long-sign-in-name".repeat(5),
            )],
        );
    }),
];

const CLOUDFLARE: &str = "@cortexkit/plugin-cloudflare";
pub(super) const ACCESS_ON: &[u8] =
    include_bytes!("../../../fixtures/plugin-more-access-v1.1/overview-nothing-open.json");
pub(super) const ACCESS_OFF: &[u8] =
    include_bytes!("../../../fixtures/plugin-more-access-v1.1/overview-switched-off.json");
const ACCESS_OPEN: &[u8] =
    include_bytes!("../../../fixtures/plugin-more-access-v1.1/overview-open-request.json");

fn access(s: &mut App, overview: &[u8]) {
    level(s, Savviness::Technical);
    story(s, Chip::Plugins, Some(Pick::Package(CLOUDFLARE.into())));
    s.data.connections.overview =
        Some(alfonso_core::wire::connections::decode_overview(overview).unwrap());
    installed_as_counted(s);
    hold_rows(
        s,
        vec![account(
            "oauth:mcp:mcp.example.test",
            "Cloudflare",
            "mcp.example.test",
        )],
    );
}

fn access_open(s: &mut App) {
    use crate::panes::ask_dialog::more_access_scenes as cards;
    access(s, ACCESS_OPEN);
    let card = cards::card(s, &cards::cloudflare());
    s.data
        .approvals
        .apply(alfonso_core::wire::consent::Update::All(vec![card]));
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
}

fn access_refused(s: &mut App) {
    use alfonso_core::panes::catalog::ask_for_access::SignIn;
    use alfonso_core::wire::connections::ask_for_access::SetError;
    access(s, ACCESS_OFF);
    let held = &mut s.data.connections;
    let sign_in = SignIn::of(&held.overview.as_ref().unwrap().connections[0]);
    held.access_preferences.sending(sign_in.clone());
    held.access_preferences.settled(
        &sign_in,
        Err(SetError::Refused {
            code: "not_found".into(),
            message: "The sign-in was removed.".into(),
        }),
        None,
    );
}

pub(super) fn linear(s: &mut App, state: &str, long: bool) {
    level(s, Savviness::Technical);
    story(s, Chip::Plugins, Some(Pick::Package(LINEAR.into())));
    catalog_version(s, LINEAR, "2.3.0", "2026-12-02T09:00:00Z");
    installed(s, |rows| add(rows, LINEAR, "plugin", "2.3.0"));
    used_by(s, LINEAR, &["Clio", "Alma"], "plexus");
    let (name, identity) = if long {
        (
            "LinearWithANameLongEnoughToRunPastTheEdgeOfTheSide",
            "someone.with.a.very.long.address.that.must.wrap@long-company-names.example",
        )
    } else {
        ("Linear", "ada@example.com")
    };
    hold_rows(s, vec![account("oauth:linear", name, identity)]);
    hold_overview(s, |body| {
        for connection in body["connections"].as_array_mut().into_iter().flatten() {
            if connection["plugin"] == LINEAR {
                connection["credential"] = json!("oauth:linear");
                connection["state"] = json!(state);
            }
        }
    });
}

pub(super) const GMAIL: &str = "@cortexkit/plugin-google-gmail";
const CALENDAR: &str = "@cortexkit/plugin-google-calendar";
/// Calendar and Gmail on one Google sign-in, which was made for Calendar.
const LACKING: &str = include_str!("../../../fixtures/connections-missing-scopes-v1/overview.json");
/// The overview read once the permissions were added.
#[cfg(test)]
const ADDED: &str =
    include_str!("../../../fixtures/connections-missing-scopes-v1/watch-permission-added.json");

/// Calendar and Gmail installed, as Service Connections recorded them: they
/// use one sign-in, to `identity`, which lacks Gmail's permissions.
fn gmail(s: &mut App, identity: &str) {
    level(s, Savviness::Technical);
    story(s, Chip::Plugins, Some(Pick::Package(GMAIL.into())));
    for package in s.data.cloud_catalog.packages.iter_mut().flatten() {
        if package.name == "@cortexkit/plugin-gmail" {
            package.name = GMAIL.into();
        } else if package.name == CALENDAR {
            package.title = Some("Google Calendar".into());
        }
    }
    installed(s, |rows| {
        add(rows, CALENDAR, "plugin", "1.0.0");
        add(rows, GMAIL, "plugin", "1.0.0");
    });
    used_by(s, GMAIL, &["Clio", "Alma"], "plexus");
    let mut row = account("oauth:google-workspace", "Google Workspace", identity);
    row["provider"] = json!("google-workspace");
    hold_rows(s, vec![row]);
    lacking(s, |_| {});
    super::scenes::gmail_listed(s, GMAIL, "Gmail");
}

/// The recorded overview, its Gmail row changed by `change`, as a read of it
/// answered.
pub(super) fn lacking(s: &mut App, change: impl FnOnce(&mut serde_json::Value)) {
    let mut body: serde_json::Value = serde_json::from_str(LACKING).expect("the recorded overview");
    change(&mut body["connections"][1]);
    hold(s, &body);
}

/// The recorded overview read after the permissions were added.
#[cfg(test)]
pub(super) fn permissions_added(s: &mut App) {
    let recorded: serde_json::Value = serde_json::from_str(ADDED).expect("the recorded notice");
    hold(s, &recorded["overview"]);
}

fn hold(s: &mut App, body: &serde_json::Value) {
    let body = serde_json::to_vec(body).expect("an overview");
    s.data.connections.overview =
        Some(alfonso_core::wire::connections::decode_overview(&body).expect("the overview reads"));
}

/// The record of what is installed and what uses it, made to agree with the
/// overview held: every catalog plugin whose connection the overview counts
/// (`enabled_for`) is installed, and used by that many of the fleet's
/// Fonsos, in the fleet's order. A plugin the overview counts that the
/// story's catalog doesn't list is listed, drawn from the story's Linear
/// with its own name, so its count shows on a row too.
pub(crate) fn installed_as_counted(s: &mut App) {
    let counted: Vec<(String, u64)> = s
        .data
        .connections
        .overview
        .iter()
        .flat_map(|overview| &overview.connections)
        .filter_map(|row| {
            let plugin = row.plugin.as_deref()?;
            if !plugin.starts_with("@cortexkit/") || row.origin.is_some() {
                return None;
            }
            Some((plugin.to_owned(), row.enabled_for?))
        })
        .collect();
    let packages = s.data.cloud_catalog.packages.get_or_insert_with(Vec::new);
    for (plugin, _) in &counted {
        if packages.iter().any(|package| &package.name == plugin) {
            continue;
        }
        let Some(mut listed) = packages
            .iter()
            .find(|package| package.name == LINEAR)
            .cloned()
        else {
            continue;
        };
        let short = plugin.trim_start_matches("@cortexkit/plugin-");
        let mut letters = short.chars();
        let Some(first) = letters.next() else {
            continue;
        };
        let title = first.to_uppercase().chain(letters).collect::<String>();
        listed.summary = format!("Read and write your team\u{2019}s {short}.");
        listed.name = plugin.clone();
        listed.title = Some(title);
        packages.push(listed);
    }
    let fleet: Vec<String> = s
        .model
        .agents
        .iter()
        .map(|agent| agent.name.clone())
        .collect();
    for (plugin, count) in &counted {
        installed(s, |rows| {
            if !rows.iter().any(|row| row["name"] == plugin.as_str()) {
                add(rows, plugin, "plugin", "2.3.0");
            }
        });
        let names: Vec<&str> = fleet
            .iter()
            .take(usize::try_from(*count).unwrap_or(usize::MAX))
            .map(String::as_str)
            .collect();
        used_by(s, plugin, &names, "plexus");
    }
}
