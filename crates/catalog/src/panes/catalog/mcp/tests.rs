//! The MCP servers' words and membership, over the recorded overviews of
//! `fixtures/connections-local-mcp-v1.4` and `connections-app-v1.17`.

use serde_json::{Value, json};

use super::*;
use crate::panes::catalog::Here;
use crate::wire::connections::{decode_overview, overview_and_targets};

const LOCAL: &[u8] = fixture_bytes!("connections-local-mcp-v1.4/overview.json");

fn read(body: &Value) -> (Overview, ToolTargets) {
    overview_and_targets(Ok(serde_json::to_vec(body).unwrap())).unwrap()
}

fn local() -> Value {
    serde_json::from_slice(LOCAL).unwrap()
}

#[test]
fn each_word_has_one_meaning() {
    assert_eq!(INSTALLED, "Installed");
    assert_eq!(NOT_INSTALLED, "Not installed");
    assert_eq!(enabled(0), "No Fonso enabled");
    assert_eq!(enabled(1), "Enabled for 1 Fonso");
    assert_eq!(enabled(3), "Enabled for 3 Fonsos");
    assert_eq!(installed_line(None), "Installed");
    assert_eq!(
        installed_line(Some(2)),
        "Installed \u{b7} Enabled for 2 Fonsos"
    );
    assert_eq!(installed_line(Some(0)), "Installed \u{b7} No Fonso enabled");
}

#[test]
fn a_plugins_line_says_whether_it_is_installed_before_what_it_can_do() {
    assert_eq!(
        plugin_line(Here::NotInstalled, Some(4), "Reads 4"),
        "Not installed \u{b7} Reads 4"
    );
    assert_eq!(plugin_line(Here::Unknown, Some(4), "Reads 4"), "Reads 4");
    assert_eq!(plugin_line(Here::NotYet, None, "Reads 4"), "Reads 4");
}

#[test]
fn only_all_and_mcp_servers_list_servers_and_mcp_servers_lists_no_package() {
    for chip in Chip::ALL {
        assert_eq!(
            shows_servers(chip),
            matches!(chip, Chip::All | Chip::McpServers),
            "{chip:?}"
        );
    }
    assert_eq!(Chip::ALL[2], Chip::McpServers, "after Plugins");
    assert_eq!(Chip::McpServers.label(), "MCP servers");
}

/// `enabled_for` is read member by member: a whole number is the count,
/// anything else, or nothing, says nothing.
#[test]
fn a_count_is_read_only_when_it_is_a_whole_number() {
    for (value, read) in [
        (Some(json!(2)), Some(2)),
        (Some(json!(0)), Some(0)),
        (Some(json!(-1)), None),
        (Some(json!(1.5)), None),
        (Some(json!("2")), None),
        (Some(Value::Null), None),
        (None, None),
    ] {
        let mut body = local();
        let row = body["connections"][0].as_object_mut().unwrap();
        match &value {
            Some(value) => row.insert("enabled_for".into(), value.clone()),
            None => row.remove("enabled_for"),
        };
        let overview = decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap();
        assert_eq!(overview.connections.len(), 1, "{value:?} keeps the row");
        assert_eq!(overview.connections[0].enabled_for, read, "{value:?}");
    }
}

#[test]
fn the_installed_local_program_is_a_local_server_with_its_program_and_count() {
    let mut body = local();
    body["connections"][0]["enabled_for"] = json!(1);
    let (overview, targets) = read(&body);
    let servers = local_servers(&overview, &targets, "");
    let [files] = servers.as_slice() else {
        panic!("one local server");
    };
    let files = *files;
    assert_eq!(files.id(), "plugin-added__acme_files");
    assert_eq!((files.server, files.name), ("acme-files", "Files"));
    assert_eq!(
        files.program().as_deref(),
        Some("npx -y @acme/mcp-files /home/example/notes")
    );
    assert_eq!(files.enabled_for(), Some(1));
    assert!(find_local(&overview, &targets, "plugin-added__acme_files").is_some());
    assert_eq!(local_servers(&overview, &targets, "MCP-FILES").len(), 1);
    assert!(local_servers(&overview, &targets, "notes-x").is_empty());
    assert_eq!(
        plugin_enabled_for(&overview, &targets, "@local/plugin-acme-files"),
        Some(1)
    );
    // A row naming another package than its slug's is not one.
    let mut odd = local();
    odd["connections"][0]["plugin"] = json!("@local/plugin-other");
    let (overview, targets) = read(&odd);
    assert!(local_servers(&overview, &targets, "").is_empty());
    // Nor is the server installed by its address.
    let mut remote = local();
    let row: Value =
        serde_json::from_str(fixture!("connections-app-v1.17/mcp-overview-row.json")).unwrap();
    remote["connections"] = json!([row]);
    let (overview, targets) = read(&remote);
    assert!(local_servers(&overview, &targets, "").is_empty());
}

/// The replies Service Connections recorded with 135 tools waiting, with
/// none waiting, and for a plugin whose whole list its server replaced.
#[test]
fn a_row_says_how_many_tools_wait_for_approval() {
    let sample = |text: &str| -> Value { serde_json::from_str(text).unwrap() };
    let line = |body: &Value| held_line(&read(body).0.connections[0]);
    let held = sample(fixture!("connections-app-v1.17/overview-tools-held.json"));
    assert_eq!(line(&held).as_deref(), Some("135 tools need your approval"));
    let none = sample(fixture!(
        "connections-app-v1.17/overview-tools-none-held.json"
    ));
    assert_eq!(line(&none), None);

    let mut one = held.clone();
    one["connections"][0]["tools"]["held"] = json!(1);
    assert_eq!(line(&one).as_deref(), Some("1 tool needs your approval"));
    // A count that isn't one says nothing and keeps the row.
    for odd in [json!(-1), json!("135"), Value::Null] {
        let mut body = held.clone();
        body["connections"][0]["tools"]["held"] = odd.clone();
        assert_eq!(read(&body).0.connections.len(), 1, "{odd}");
        assert_eq!(line(&body), None, "{odd}");
    }
    // A connection that needs the person for another reason says that alone.
    let mut signed_out = held;
    signed_out["connections"][0]["state"] = json!("auth_required");
    assert_eq!(line(&signed_out), None);

    // A plugin's row finds its own connection.
    let plugin = "@cortexkit/plugin-demo-mcp";
    let mut changed = sample(fixture!(
        "connections-app-v1.17/overview-tools-changed.json"
    ));
    let of_plugin = |body: &Value| {
        let (overview, targets) = read(body);
        plugin_held_line(&overview, &targets, plugin)
    };
    assert_eq!(of_plugin(&changed), None);
    changed["connections"][0]["tools"]["held"] = json!(135);
    assert_eq!(
        of_plugin(&changed).as_deref(),
        Some("135 tools need your approval")
    );
}

/// The tool list and each change to a tool of a local program are bound to
/// its one connection and the name it was installed under.
#[test]
fn a_local_programs_tools_are_its_own_connections() {
    let (overview, targets) = read(&local());
    let server = find_local(&overview, &targets, "plugin-added__acme_files").unwrap();
    assert_eq!(server.row().server.as_deref(), Some("acme-files"));
    let target = server.target(|credential| {
        assert_eq!(credential, None, "its keys aren't the connection's");
        KeyFacts::default()
    });
    assert_eq!(
        target,
        Target {
            package: "@local/plugin-acme-files".into(),
            source: Source::Added("Files".into()),
            connection_id: "plugin-added__acme_files".into(),
            url: None,
            credential: None,
            account: None,
            identity: VaultIdentity::default(),
        }
    );
}
