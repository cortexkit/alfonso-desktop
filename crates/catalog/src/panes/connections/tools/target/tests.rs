use serde_json::{Value, json};

use super::*;
use crate::wire::connections::overview_and_targets;

const NAME: &str = "@demo/demo-service";
const FROM_SERVER: Option<Plugin> = Some(Plugin::Discovery {
    tools: ToolSource::FromServer,
});

fn package(version: &str, plugin: Option<Plugin>) -> Package {
    Package {
        name: NAME.into(),
        title: None,
        icon: None,
        kind: Kind::Plugin,
        version: version.into(),
        summary: "Search and manage items in the demo service.".into(),
        first_party: false,
        published_at: "2026-12-01T09:00:00Z".into(),
        memory: None,
        plugin,
        ability: None,
    }
}

fn record(name: &str, kind: &str, version: &str) -> Installed {
    serde_json::from_value(json!({
        "kind": kind,
        "name": name,
        "version": version,
        "publisher": { "scope": "demo" },
        "used_by": { "agents": [], "projects": [] },
    }))
    .unwrap()
}

fn overview(connections: Value) -> (Overview, ToolTargets) {
    let body = json!({ "digest": "d1", "connections": connections, "bots": [], "search": [] });
    overview_and_targets(Ok(serde_json::to_vec(&body).unwrap())).unwrap()
}

fn connection(id: &str, plugin: &str, state: &str) -> Value {
    json!({
        "connection_id": id,
        "plugin": plugin,
        "credential": "vault-row-1",
        "account": "person@example.com",
        "state": state,
    })
}

fn no_facts(_: Option<&str>) -> KeyFacts<'static> {
    KeyFacts::default()
}

/// The target of the demo plugin at `version` installed at `installed`,
/// through the connections `connections`.
fn select_with(package: &Package, installed: &[Installed], connections: Value) -> Option<Target> {
    let (overview, targets) = overview(connections);
    select(package, installed, &overview, &targets, no_facts)
}

#[test]
fn added_servers_use_the_saved_address_not_an_install_or_an_invented_release() {
    use crate::panes::connections::added::{find, matching};
    let row: Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/connections-app-v1.13/mcp-overview-row.json"
    ))
    .unwrap();
    let id = row["connection_id"].as_str().unwrap();
    let mut other = row.clone();
    other["plugin"] = json!("@local/plugin-other");
    other["connection_id"] = json!("other");
    other["url"] = json!("https://example.test/other");
    other["state"] = json!("disabled");
    let (body, targets) = overview(json!([row, other, connection("published", NAME, "active")]));
    assert_eq!(matching(&body, &targets, " TEAM DOCS ").len(), 2);
    assert_eq!(matching(&body, &targets, "docs.example.test").len(), 1);
    assert!(matching(&body, &targets, "team=dev").is_empty());
    let saved = find(&body, &targets, id).unwrap();
    assert_eq!(saved.name, "Team docs");
    assert_eq!(saved.address(), "https://Docs.Example.test:443/MCP");
    let t = saved.target(no_facts);
    assert_eq!(t.source, Source::Added("Team docs".into()));
    assert_eq!(t.url.unwrap(), row["url"]);
    assert_eq!(t.connection_id, id);
    for (field, value) in [
        ("connection_id", json!(id)),
        ("plugin", row["plugin"].clone()),
        ("url", row["url"].clone()),
    ] {
        let mut conflict = other.clone();
        conflict[field] = value;
        let (body, targets) = overview(json!([row, conflict]));
        assert!(matching(&body, &targets, "").is_empty(), "{field}");
        assert!(find(&body, &targets, id).is_none(), "{field}");
    }
    for field in ["origin", "name", "url", "plugin"] {
        let mut incomplete = row.clone();
        incomplete.as_object_mut().unwrap().remove(field);
        let (body, targets) = overview(json!([incomplete]));
        assert!(matching(&body, &targets, "").is_empty(), "{field}");
        assert!(find(&body, &targets, id).is_none(), "{field}");
    }
}

#[test]
fn a_server_listed_plugin_installed_at_the_public_version_has_its_connection() {
    let (overview, targets) = overview(json!([
        connection("conn-1", NAME, "active"),
        connection("conn-2", "@demo/other", "active"),
    ]));
    let mut asked = None;
    let target = select(
        &package("2.3.0", FROM_SERVER),
        &[
            record("@demo/other", "plugin", "1.0.0"),
            record(NAME, "plugin", "2.3.0"),
        ],
        &overview,
        &targets,
        |credential| {
            asked = credential.map(str::to_owned);
            KeyFacts {
                name: Some("Demo"),
                account: Some("person"),
                opens_browser: true,
            }
        },
    );
    assert_eq!(asked.as_deref(), Some("vault-row-1"));
    assert_eq!(
        target,
        Some(Target {
            package: NAME.into(),
            source: Source::Catalog("2.3.0".into()),
            connection_id: "conn-1".into(),
            url: None,
            credential: Some("vault-row-1".into()),
            account: Some("person@example.com".into()),
            identity: VaultIdentity {
                name: Some("Demo".into()),
                account: Some("person".into()),
            },
        })
    );
}

#[test]
fn health_never_selects_or_rejects_a_target() {
    let installed = [record(NAME, "plugin", "2.3.0")];
    let package = package("2.3.0", FROM_SERVER);
    let expected = select_with(
        &package,
        &installed,
        json!([connection("conn-1", NAME, "active")]),
    );
    assert!(expected.is_some());
    for state in [
        json!("pending"),
        json!("degraded"),
        json!("auth_required"),
        json!("revoked"),
        json!("disabled"),
        json!("a-state-from-later"),
    ] {
        let mut row = connection("conn-1", NAME, "active");
        row["state"] = state.clone();
        assert_eq!(
            select_with(&package, &installed, json!([row])),
            expected,
            "{state}"
        );
    }
    let mut stateless = connection("conn-1", NAME, "active");
    stateless.as_object_mut().unwrap().remove("state");
    assert_eq!(
        select_with(&package, &installed, json!([stateless])),
        expected
    );
}

#[test]
fn a_connection_may_name_no_credential_or_account() {
    let target = select_with(
        &package("2.3.0", FROM_SERVER),
        &[record(NAME, "plugin", "2.3.0")],
        json!([{ "connection_id": "conn-1", "plugin": NAME, "credential": null, "state": "active" }]),
    )
    .unwrap();
    assert_eq!((target.credential, target.account), (None, None));
    assert_eq!(target.identity, VaultIdentity::default());
}

#[test]
fn only_a_plugin_whose_server_lists_its_tools_has_a_target() {
    let installed = [record(NAME, "plugin", "2.3.0")];
    let connections = json!([connection("conn-1", NAME, "active")]);
    for plugin in [
        None,
        Some(Plugin::Counts {
            reads: 3,
            writes: 1,
        }),
    ] {
        assert_eq!(
            select_with(&package("2.3.0", plugin), &installed, connections.clone()),
            None,
            "{plugin:?}"
        );
    }
    let mut skill = package("2.3.0", FROM_SERVER);
    skill.kind = Kind::Skill;
    assert_eq!(select_with(&skill, &installed, connections), None);
}

#[test]
fn a_server_tool_list_requires_a_locally_active_plugin() {
    let package = package("2.3.0", FROM_SERVER);
    let run = |local| {
        let mut installed = record(NAME, "plugin", "2.3.0");
        installed.local = local;
        select_with(
            &package,
            &[installed],
            json!([connection("conn-1", NAME, "active")]),
        )
    };
    assert!(run(Local::Selected(Readiness::Active)).is_some());
    for local in [
        Local::Selected(Readiness::Waiting),
        Local::Selected(Readiness::Skipped),
        Local::Selected(Readiness::Unknown),
        Local::Previous,
        Local::Unclear,
    ] {
        assert!(run(local).is_none(), "offered tools for {local:?}");
    }
}

#[test]
fn a_public_version_other_than_the_installed_one_gives_no_target() {
    let connections = json!([connection("conn-1", NAME, "active")]);
    for (public, installed) in [("2.4.0", "2.3.0"), ("2.3.0", "2.4.0"), ("2.3.0", "2.3.0 ")] {
        assert_eq!(
            select_with(
                &package(public, FROM_SERVER),
                &[record(NAME, "plugin", installed)],
                connections.clone(),
            ),
            None,
            "{public} public, {installed} installed"
        );
    }
}

#[test]
fn the_installed_record_must_be_the_one_plugin_named_exactly() {
    let package = package("2.3.0", FROM_SERVER);
    let connections = json!([connection("conn-1", NAME, "active")]);
    let cases: [&[Installed]; 6] = [
        &[],
        &[
            record(NAME, "plugin", "2.3.0"),
            record(NAME, "plugin", "2.3.0"),
        ],
        &[
            record(NAME, "plugin", "2.3.0"),
            record(NAME, "plugin", "2.2.0"),
        ],
        &[
            record(NAME, "plugin", "2.3.0"),
            record(NAME, "flow", "2.3.0"),
        ],
        &[record(NAME, "skill", "2.3.0")],
        &[
            record("@Demo/demo-service", "plugin", "2.3.0"),
            record("@demo/demo-service-2", "plugin", "2.3.0"),
        ],
    ];
    for installed in cases {
        assert_eq!(
            select_with(&package, installed, connections.clone()),
            None,
            "{installed:?}"
        );
    }
}

#[test]
fn no_target_unless_the_overview_gives_the_plugin_exactly_one_connection() {
    let package = package("2.3.0", FROM_SERVER);
    let installed = [record(NAME, "plugin", "2.3.0")];
    let cases = [
        json!([]),
        json!([connection("conn-1", "@demo/other", "active")]),
        json!([
            connection("conn-1", NAME, "active"),
            connection("conn-2", NAME, "active"),
        ]),
        // A second row that can't be read names the plugin.
        json!([
            connection("conn-1", NAME, "active"),
            { "connection_id": 42, "plugin": NAME },
        ]),
        // One repeats the connection id.
        json!([
            connection("conn-1", NAME, "active"),
            { "connection_id": "conn-1", "plugin": "@demo/other", "name": 5 },
        ]),
        // One might be any plugin's.
        json!([
            connection("conn-1", NAME, "active"),
            { "connection_id": 42 },
        ]),
    ];
    for connections in cases {
        let (overview, targets) = overview(connections.clone());
        assert_eq!(
            select(&package, &installed, &overview, &targets, no_facts),
            None,
            "{connections}"
        );
    }
}

#[test]
fn a_row_that_cant_be_read_takes_the_target_but_not_health_or_search() {
    let (overview, targets) = overview(json!([
        connection("conn-1", NAME, "degraded"),
        { "connection_id": 42, "plugin": NAME },
    ]));
    assert_eq!(
        select(
            &package("2.3.0", FROM_SERVER),
            &[record(NAME, "plugin", "2.3.0")],
            &overview,
            &targets,
            no_facts,
        ),
        None
    );
    // The readable row still shows its health on the Catalog.
    assert_eq!(
        crate::panes::connections::plugin(&overview, NAME).map(|matched| matched.shown),
        Some(crate::panes::connections::Shown::NotWorking)
    );
}
