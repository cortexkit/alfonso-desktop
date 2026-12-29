//! Disconnected pictures of the rows Sign-ins & keys names by what Service
//! Connections and the Catalog say of them: a plugin's sign-in by its title
//! and picture, two sign-ins to one service, servers added by their address,
//! an account two plugins use, a key the vault has no provider for and a
//! model provider's key. The rows, accounts and pictures are invented, and
//! go through the live decoders.

use alfonso_core::wire::cloud_catalog::browse;
use alfonso_core::wire::login::server;
use serde_json::{Value, json};

use super::{Preview, connector, inventory};
use crate::source::catalog_reads::Icon;
use crate::state::App;

const LINEAR_MARK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><path d="M4 18 14 28A13 13 0 0 1 4 18zM4 12 20 28l3-1L5 9zM8 6l18 18 2-3L11 4zM16 3a13 13 0 0 1 13 13z" fill="#56d"/></svg>"##;
const SENTRY_MARK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><path d="M16 5 28 26H4z" fill="none" stroke="#325" stroke-width="3.5" stroke-linejoin="round"/></svg>"##;
const FIELD_NOTES_MARK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="7" fill="#285"/><path d="M9 10h14M9 16h14M9 22h8" stroke="#fff" stroke-width="3"/></svg>"##;

const LINEAR: &str = "https://mcp.linear.app/mcp";
const SENTRY: &str = "https://mcp.sentry.dev/mcp";
const FIELD_NOTES: &str = "https://mcp.fieldnotes.example/mcp";
const HARBOR: &str = "https://docs.harbor.example/mcp";

/// What a picture shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::panes::sign_ins) enum Look {
    Closed,
    /// Linear's row is open.
    Opened,
    /// Only the vault has answered.
    Unread,
    /// Long words in every place a name goes, a row open.
    Long,
    /// A key five connections of one name use, open, one of them failing.
    Purposes,
}

pub(super) fn show(s: &mut App, look: Look) {
    super::show(s, Preview::Rest);
    if look == Look::Purposes {
        let mut github = connector("apikey:github", "GitHub", "connector", "ok", None, true);
        github["groups"] = json!(["connector"]);
        let mut vault = inventory(vec![github], false);
        assert!(vault.open_row("apikey:github"));
        s.panes.sign_ins.vault = vault;
        hold_purposes(s, &["conn-github-prs"]);
        return;
    }
    let mut vault = inventory(rows(look == Look::Long), false);
    if matches!(look, Look::Opened | Look::Long) {
        assert!(vault.open_row("oauth:mcp:linear"));
    }
    s.panes.sign_ins.vault = vault;
    if look == Look::Unread {
        return;
    }
    super::outside::hold_overview(s, |body| {
        body["connections"] = connections(look == Look::Long);
        body["bots"] = json!([]);
        body["search"] = json!([]);
    });
    hold_catalog(s, look == Look::Long);
    crate::source::site_icons::show_saved(s, "fieldnotes.example", png(FIELD_NOTES_MARK));
}

/// The closed look, for a test that changes what was read.
#[cfg(test)]
pub(in crate::panes::sign_ins) fn show_for_test(s: &mut App) {
    show(s, Look::Closed);
}

const TAIL: &str = "WithANameLongEnoughToRunPastTheEdgeOfItsRow";

fn tailed(name: &str, long: bool) -> String {
    if long {
        format!("{name}{TAIL}")
    } else {
        name.to_owned()
    }
}

fn png(svg: &str) -> Vec<u8> {
    crate::source::site_icons::icon_png(alfonso_core::site_icons::body::Format::Svg, svg.as_bytes())
        .expect("the scene's picture draws")
}

/// The Catalog's list as read, and the pictures of two of its plugins.
pub(in crate::panes::sign_ins) fn hold_catalog(s: &mut App, long: bool) {
    let mut package = |name: &str, title: &str, svg: Option<(&str, &str)>| {
        // The picture is held as already checked, so its digest is invented.
        let digest = svg.map(|(svg, digit)| {
            let digest = digit.repeat(64);
            if let Some(image) = s.creatures.picture(png(svg).into()) {
                s.data
                    .cloud_catalog
                    .icons
                    .insert(digest.clone(), Icon::Ready(image));
            }
            json!({"sha256": digest})
        });
        json!({
            "name": format!("@cortexkit/plugin-{name}"), "title": tailed(title, long),
            "kind": "plugin", "latest_version": "1.0.0", "summary": "A plugin.",
            "first_party": true, "published_at": "2026-10-01T09:00:00Z", "icon": digest,
        })
    };
    let body = json!({"schema": "ck-catalog-browse/v1", "packages": [
        package("linear", "Linear", Some((LINEAR_MARK, "a"))),
        package("sentry", "Sentry", Some((SENTRY_MARK, "b"))),
        package("gmail", "Gmail", None),
        package("google-calendar", "Google Calendar", None),
    ]});
    let page = browse::decode(body.to_string().as_bytes()).expect("the scene's packages");
    s.data.cloud_catalog.packages = Some(page.packages);
}

fn connections(long: bool) -> Value {
    let one = |id: &str, credential: &str, name: &str, plugin: &str, account: &str| {
        json!({
            "connection_id": id, "app_key": id, "owner": "direct", "state": "active",
            "credential": credential, "name": tailed(name, long),
            "plugin": format!("@cortexkit/plugin-{plugin}"),
            "account": tailed(account, long),
        })
    };
    let added = |id: &str, name: &str, url: &str| {
        let mut row = one(id, &format!("oauth:mcp:{id}"), name, id, "");
        row["origin"] = json!("added");
        row["url"] = json!(url);
        row["account"] = json!(server::address_label(url));
        row
    };
    let google = "oauth:google-workspace:person";
    json!([
        one(
            "linear",
            "oauth:mcp:linear",
            "linear",
            "linear",
            "person@example.com"
        ),
        one(
            "sentry-a",
            "oauth:mcp:sentry-a",
            "sentry",
            "sentry",
            "person@example.com"
        ),
        one(
            "sentry-b",
            "oauth:mcp:sentry-b",
            "sentry",
            "sentry",
            "work@example.com"
        ),
        added("field-notes", "Field Notes", FIELD_NOTES),
        added("harbor", "Harbor Docs", HARBOR),
        one("gmail", google, "Gmail", "gmail", "person@example.com"),
        one(
            "calendar",
            google,
            "Google Calendar",
            "google-calendar",
            "person@example.com"
        ),
    ])
}

/// The vault's rows. It calls every server's sign-in "MCP server" and gives
/// its own code for the address as the account and the label.
pub(in crate::panes::sign_ins) fn rows(long: bool) -> Vec<Value> {
    // Counted back from noon on 17 Dec 2026.
    let day = |days: i64| json!(1_797_508_800_000_i64 - days * 86_400_000);
    let sign_in = |id: &str, address: &str, days: i64| {
        let mut row = connector(
            &format!("oauth:mcp:{id}"),
            "MCP server",
            "connector",
            "ok",
            None,
            false,
        );
        let code = server::address_label(address).expect("the scene's address");
        row["groups"] = json!(["connector", "mcp-native"]);
        row["identity"] = json!(code);
        row["label"] = json!(code);
        row["resource"] = json!(address);
        row["added_at_ms"] = day(days);
        row
    };
    let mut google = connector(
        "oauth:google-workspace:person",
        &tailed("Google Workspace", long),
        "communication",
        "ok",
        None,
        false,
    );
    google["added_at_ms"] = day(21);
    let id = tailed("apikey:artificial-analysis", long);
    let mut unlisted = connector(&id, &id, "other", "ok", None, true);
    unlisted["added_at_ms"] = day(40);
    let mut openai = connector(
        "apikey:openai",
        "OpenAI",
        "ai_models",
        "ok",
        Some("openai"),
        true,
    );
    openai["added_at_ms"] = day(60);
    vec![
        unlisted,
        openai,
        google,
        sign_in("field-notes", FIELD_NOTES, 3),
        sign_in("harbor", HARBOR, 2),
        sign_in("linear", LINEAR, 0),
        sign_in("sentry-a", SENTRY, 1),
        sign_in("sentry-b", SENTRY, 1),
    ]
}

/// The recorded overview of connections that share a name and a key, the
/// ones named in `failing` answering with errors.
pub(in crate::panes::sign_ins) fn hold_purposes(s: &mut App, failing: &[&str]) {
    let mut body: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/connections-app-v1.19-pretag/overview-github-purposes.json"
    ))
    .expect("the recorded overview");
    for row in body["connections"].as_array_mut().expect("its rows") {
        if failing.iter().any(|id| row["connection_id"] == *id) {
            row["state"] = json!("degraded");
        }
    }
    let body = serde_json::to_vec(&body).expect("the sample overview");
    s.data.connections.overview =
        Some(alfonso_core::wire::connections::decode_overview(&body).expect("it reads"));
}
