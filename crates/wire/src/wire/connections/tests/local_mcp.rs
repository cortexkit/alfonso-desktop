//! The overview with local servers, pinned by
//! `fixtures/connections-local-mcp-v1.6`: a local program the person added
//! (`kind: "local"`, `origin: "added"`), and a program in the settings of the
//! adapter that runs local servers which no connection uses yet
//! (`origin: "adapter"`, `state: "not_added"`). That second row has no
//! `connection_id`, `name`, `plugin` or credential: it is not a connection,
//! and is read into the overview's own list of programs not added yet.

use serde_json::{Value, json};

use crate::wire::connections::{
    Connection, Origin, Overview, ServerKind, ToolTargets, decode_overview, overview_and_targets,
};

const OVERVIEW: &[u8] = fixture_bytes!("connections-local-mcp-v1.6/overview.json");
const FILES: &str = "@local/plugin-acme-files";

fn sample() -> Value {
    serde_json::from_slice(OVERVIEW).expect("a pinned sample")
}

/// The sample without its not-added rows: the overview as a module that
/// lists no adapter servers answers it.
fn without_not_added(mut body: Value) -> Value {
    body["connections"]
        .as_array_mut()
        .unwrap()
        .retain(|row| row["state"] != "not_added");
    body
}

fn bytes(body: &Value) -> Vec<u8> {
    serde_json::to_vec(body).unwrap()
}

#[test]
fn the_sample_holds_one_added_local_row_and_one_not_added_row_after_it() {
    let body = sample();
    let rows = body["connections"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["origin"], "added");
    assert_eq!(rows[0]["kind"], "local");
    assert_eq!(rows[1]["origin"], "adapter");
    assert_eq!(rows[1]["state"], "not_added");
    for member in [
        "connection_id",
        "app_key",
        "name",
        "owner",
        "plugin",
        "credential",
    ] {
        assert!(rows[1].get(member).is_none(), "{member}");
    }
}

#[test]
fn the_added_local_row_reads_exactly_as_it_does_without_the_not_added_row() {
    let body = sample();
    let lines = crate::log::capture(|| {
        let with = decode_overview(OVERVIEW).unwrap();
        let without = decode_overview(&bytes(&without_not_added(body.clone()))).unwrap();
        assert_eq!(with.connections, without.connections);
        assert_eq!(with.bots, without.bots);
        assert_eq!(with.search, without.search);
        assert_eq!(with.digest, body["digest"]);
    });
    let overview = decode_overview(OVERVIEW).unwrap();
    let [files] = overview.connections.as_slice() else {
        panic!("{:?}", overview.connections);
    };
    assert_eq!(files.connection_id, "plugin-added__acme_files");
    assert_eq!(files.name.as_deref(), Some("Files"));
    assert_eq!(files.plugin.as_deref(), Some(FILES));
    assert_eq!(files.origin, Some(Origin::Added));
    assert_eq!(files.credential, None);
    assert_eq!(files.url, None, "a local program has no address");
    assert_eq!(overview.not_added.len(), 1);
    assert!(
        !lines
            .iter()
            .any(|line| line.contains("connections.overview: unreadable")),
        "{lines:?}"
    );
}

#[test]
fn malformed_rows_keep_their_kind_and_position_after_a_program() {
    let mut body = sample();
    let rows = body["connections"].as_array_mut().unwrap();
    let mut program = rows[1].clone();
    program.as_object_mut().unwrap().remove("command");
    rows.push(program);
    let mut connection = rows[0].clone();
    connection.as_object_mut().unwrap().remove("connection_id");
    rows.push(connection);
    let lines = crate::log::capture(|| {
        let overview = decode_overview(&bytes(&body)).unwrap();
        assert_eq!(overview.connections.len(), 1);
        assert_eq!(overview.not_added.len(), 1);
        assert!(!overview.connections_complete);
    });
    let warnings: Vec<_> = lines
        .iter()
        .filter(|line| line.contains("connections.overview: unreadable"))
        .collect();
    assert_eq!(warnings.len(), 2, "{lines:?}");
    assert!(warnings[0].contains("unreadable local program on connections row 2"));
    assert!(warnings[1].contains("unreadable connections row 3: missing field `connection_id`"));
}

/// A not-added row names no plugin and no connection, so it can't be the
/// plugin's: every plugin keeps the connection its tools are read through.
#[test]
fn a_not_added_row_leaves_every_plugin_its_connection() {
    let read = |body: &Value| overview_and_targets(Ok(bytes(body))).unwrap();
    // What the plugins' connections rest on: the connections and targets.
    // The not-added row goes to the overview's own list of programs not
    // added yet, never among the connections.
    let plugins = |(overview, targets): (Overview, ToolTargets)| (overview.connections, targets);
    let (overview, targets) = read(&sample());
    assert_eq!(targets.connection(FILES), Some("plugin-added__acme_files"));
    assert_eq!(overview.not_added.len(), 1);
    assert_eq!(
        plugins((overview, targets)),
        plugins(read(&without_not_added(sample())))
    );

    // Beside the remote connections of an older overview too.
    let not_added = sample()["connections"][1].clone();
    let mut older: Value =
        serde_json::from_slice(fixture_bytes!("connections-app-v1.4/overview.json")).unwrap();
    let before = read(&older);
    older["connections"].as_array_mut().unwrap().push(not_added);
    let after = read(&older);
    assert_eq!(after.0.not_added.len(), 1);
    assert_eq!(
        before.1.connection("@cortexkit/plugin-linear"),
        Some("plugin-ck__linear")
    );
    assert_eq!(plugins(after), plugins(before));
}

/// Only the state `not_added` says a row is no connection. The same row with
/// another state, or none, may be one: as with any row this app can't read
/// and that names no plugin, no plugin can be told to be its own.
#[test]
fn a_row_that_may_still_be_a_connection_leaves_every_plugin_none() {
    for state in [Some(json!("active")), Some(json!("not-added")), None] {
        let mut body = sample();
        let row = body["connections"][1].as_object_mut().unwrap();
        match &state {
            Some(state) => row.insert("state".into(), state.clone()),
            None => row.remove("state"),
        };
        let (_, targets) = overview_and_targets(Ok(bytes(&body))).unwrap();
        assert_eq!(targets.connection(FILES), None, "{state:?}");
    }
}

/// A program not added yet is no connection, so it never makes the
/// connections look incomplete: a permission's connection name may still
/// be shown beside it. The same row with any other state, or none, may be
/// a connection this app can't read, and then the list is incomplete.
#[test]
fn a_not_added_row_leaves_the_connections_complete() {
    assert!(decode_overview(OVERVIEW).unwrap().connections_complete);
    let older: Value =
        serde_json::from_slice(fixture_bytes!("connections-app-v1.4/overview.json")).unwrap();
    let mut with_program = older.clone();
    with_program["connections"]
        .as_array_mut()
        .unwrap()
        .push(sample()["connections"][1].clone());
    let read = decode_overview(&bytes(&with_program)).unwrap();
    assert_eq!(read.not_added.len(), 1);
    assert!(read.connections_complete);
    assert_eq!(
        read.connections,
        decode_overview(&bytes(&older)).unwrap().connections
    );
    for state in [Some(json!("active")), Some(json!("not-added")), None] {
        let mut body = sample();
        let row = body["connections"][1].as_object_mut().unwrap();
        match &state {
            Some(state) => row.insert("state".into(), state.clone()),
            None => row.remove("state"),
        };
        let read = decode_overview(&bytes(&body)).unwrap();
        assert!(!read.connections_complete, "{state:?}");
    }
}

/// The added local row names its kind and the digest of its settings
/// entry; a server the person added by its address names neither. A kind
/// or digest that isn't text reads as no local server and no digest,
/// never leaving the row out.
#[test]
fn the_added_local_row_names_its_kind_and_digest() {
    let overview = decode_overview(OVERVIEW).unwrap();
    let [files] = overview.connections.as_slice() else {
        panic!("{:?}", overview.connections);
    };
    assert!(files.local());
    assert_eq!(files.kind, Some(ServerKind::Local));
    assert_eq!(
        files.server_digest.as_deref(),
        sample()["connections"][0]["server_digest"].as_str()
    );
    let remote: Connection =
        serde_json::from_str(fixture!("connections-app-v1.17/mcp-overview-row.json")).unwrap();
    assert!(!remote.local());
    assert_eq!((remote.kind, remote.server_digest), (None, None));
    let mut odd = sample()["connections"][0].clone();
    odd["kind"] = json!(7);
    odd["server_digest"] = json!(42);
    let odd: Connection = serde_json::from_value(odd).unwrap();
    assert!(!odd.local());
    assert_eq!(
        (odd.kind, odd.server_digest),
        (Some(ServerKind::Other), None)
    );
}
