//! What each row is called, pictured and told apart by. The rows and
//! connections are recorded ones where the vault and Service Connections
//! recorded such a row, and otherwise made up.

use serde_json::{Value, json};

use super::*;
use crate::clock::Zone;
use crate::sign_ins::search;
use crate::wire::cloud_catalog::browse;
use crate::wire::connections::decode_overview;
use crate::wire::connectors::decode_list;

const LINEAR_ICON: &str = "f68d581ed440b1aae9ecccd7e7696c3d3157c81fae0e39e9eccd073af648c73e";

fn list(rows: Vec<Value>) -> Vec<Connector> {
    decode_list(&serde_json::to_vec(&json!({"result": {"rows": rows}})).unwrap()).unwrap()
}

/// A sign-in to a generic MCP server, as the vault lists one.
fn sign_in(id: &str, address: &str) -> Value {
    let code = server::address_label(address).unwrap();
    json!({
        "id": format!("oauth:mcp:{id}"), "incarnation": "1", "kind": "account",
        "name": "MCP server", "category": "connector", "groups": ["connector", "mcp-native"],
        "status": {"state": "ok"}, "setup": [], "permissions": [],
        "identity": code, "label": code, "resource": address,
    })
}

fn key(id: &str, name: &str, label: Option<&str>) -> Value {
    json!({
        "id": id, "incarnation": "1", "kind": "api_key", "name": name, "label": label,
        "status": {"state": "ok"}, "setup": [], "permissions": [],
    })
}

fn connection(id: &str, credential: &str, name: &str, plugin: &str, account: &str) -> Value {
    json!({
        "connection_id": id, "app_key": id, "owner": "direct", "credential": credential,
        "name": name, "plugin": plugin, "account": account, "state": "active",
    })
}

fn overview(connections: Vec<Value>) -> Overview {
    let body =
        json!({"digest": "sha256:made-up", "connections": connections, "bots": [], "search": []});
    decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap()
}

fn packages() -> Vec<Package> {
    let row = |name: &str, title: Option<&str>, icon: Option<&str>| {
        json!({
            "name": name, "title": title, "kind": "plugin", "latest_version": "1.0.0",
            "summary": "A plugin.", "first_party": true, "published_at": "2030-10-08T09:00:00Z",
            "icon": icon.map(|sha256| json!({"sha256": sha256})),
        })
    };
    let body = json!({"schema": "ck-catalog-browse/v1", "packages": [
        row("@cortexkit/plugin-linear", Some("Linear"), Some(LINEAR_ICON)),
        row("@cortexkit/plugin-sentry", Some("Sentry"), None),
        row("@cortexkit/plugin-untitled", None, None),
    ]});
    browse::decode(body.to_string().as_bytes())
        .unwrap()
        .packages
}

/// The names of `rows` on a page being shown.
fn names(rows: &[Connector], overview: Option<&Overview>, packages: Option<&[Package]>) -> Names {
    let mut names = Names::default();
    names.follow(
        rows,
        1,
        Sources {
            overview,
            packages,
            stamp: [0; 2],
            showing: true,
        },
    );
    names
}

const LINEAR: &str = "https://mcp.linear.app/mcp";

fn linear() -> (Vec<Connector>, Overview) {
    (
        list(vec![sign_in("mcp.linear.app-fb39103c", LINEAR)]),
        overview(vec![connection(
            "linear",
            "oauth:mcp:mcp.linear.app-fb39103c",
            "linear issues",
            "@cortexkit/plugin-linear",
            "mcp.linear.app-fb39103c",
        )]),
    )
}

#[test]
fn a_company_gateway_keeps_the_name_it_was_given() {
    let rows = decode_list(fixture_bytes!("connectors-v1/gateway.metadata.json")).unwrap();
    let gateway = rows.iter().find(|row| row.gateway.is_some()).unwrap();
    assert_eq!(names(&rows, None, None).name(gateway), "acme");
}

#[test]
fn one_plugins_sign_in_is_called_by_the_plugins_title() {
    let (rows, overview) = linear();
    let packages = packages();
    let names = names(&rows, Some(&overview), Some(&packages));
    assert_eq!(names.name(&rows[0]), "Linear");
    assert_eq!(names.title(&rows[0]), Some("Linear"));
}

#[test]
fn before_the_catalogs_list_a_plugins_sign_in_has_its_connections_name() {
    let (rows, overview) = linear();
    let names = names(&rows, Some(&overview), None);
    assert_eq!(names.name(&rows[0]), "linear issues");
    assert_eq!(names.title(&rows[0]), None);
}

#[test]
fn a_plugin_with_no_title_leaves_the_connections_name() {
    let rows = list(vec![sign_in("notes", "https://notes.example.test/mcp")]);
    let packages = packages();
    for plugin in ["@cortexkit/plugin-untitled", "@cortexkit/plugin-unlisted"] {
        let overview = overview(vec![connection(
            "n",
            "oauth:mcp:notes",
            "Notes",
            plugin,
            "",
        )]);
        let names = names(&rows, Some(&overview), Some(&packages));
        assert_eq!(names.name(&rows[0]), "Notes", "{plugin}");
    }
}

/// The recorded overview's Team A, whose plugin the Catalog doesn't list,
/// and its Team Docs, which the person added by its address.
#[test]
fn an_added_servers_sign_in_has_its_connections_name() {
    let rows = list(vec![
        sign_in("team-a", "https://Mcp.example.com/team-a"),
        sign_in("docs", "https://docs.example.test/mcp"),
    ]);
    let packages = packages();
    let overview = decode_overview(fixture_bytes!(
        "connections-app-v1.17/overview-two-addresses.json"
    ))
    .unwrap();
    let shown = names(&rows, Some(&overview), Some(&packages));
    assert_eq!(shown.name(&rows[0]), "Team A");

    let mut body: Value = serde_json::from_slice(fixture_bytes!(
        "connections-app-v1.17/overview-enabled-for.json"
    ))
    .unwrap();
    let docs = body["connections"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["name"] == "Team Docs")
        .unwrap();
    docs["credential"] = json!("oauth:mcp:docs");
    let overview = decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap();
    let shown = names(&rows, Some(&overview), Some(&packages));
    assert_eq!(shown.name(&rows[1]), "Team Docs");
    assert_eq!(
        shown.picture(&rows[1]),
        Some(Picture::Website("docs.example.test"))
    );
}

/// The vault's own recorded list of generic sign-ins, with nothing else
/// read: the host, never "MCP server".
#[test]
fn a_servers_sign_in_with_no_connection_is_called_by_its_host() {
    let cases: Value =
        serde_json::from_slice(fixture_bytes!("desktop-mcp-signin-v1/cases.json")).unwrap();
    let body = cases["cases"]["list_connectors_after_notice"]["replies"][0]["body_utf8"]
        .as_str()
        .unwrap();
    let rows = decode_list(body.as_bytes()).unwrap();
    let names = names(&rows, None, None);
    let shown: Vec<_> = rows.iter().map(|row| names.name(row)).collect();
    assert_eq!(
        shown,
        ["Claude", "mcp.example.test", "mcp.example.test", "Notion"]
    );
}

#[test]
fn a_servers_sign_in_with_no_address_is_called_by_its_id() {
    let mut rows = vec![
        sign_in("personal", LINEAR),
        sign_in("mcp.linear.app-fb39103c", LINEAR),
        sign_in("intranet-0123abcd", LINEAR),
    ];
    for row in &mut rows {
        row["resource"] = Value::Null;
    }
    let rows = list(rows);
    let names = names(&rows, None, None);
    let shown: Vec<_> = rows.iter().map(|row| names.name(row)).collect();
    assert_eq!(shown, ["personal", "mcp.linear.app", "intranet"]);
}

#[test]
fn a_sign_in_of_several_plugins_is_called_by_its_host() {
    let (rows, _) = linear();
    let id = rows[0].id.as_str();
    let overview = overview(vec![
        connection("a", id, "Linear", "@cortexkit/plugin-linear", ""),
        connection("b", id, "Sentry", "@cortexkit/plugin-sentry", ""),
    ]);
    let packages = packages();
    let names = names(&rows, Some(&overview), Some(&packages));
    assert_eq!(names.name(&rows[0]), "mcp.linear.app");
    assert_eq!(names.picture(&rows[0]), None);
}

/// A Google account two plugins use is no server's sign-in: the vault names
/// it.
#[test]
fn an_account_of_a_known_provider_keeps_the_vaults_name() {
    let mut google = key("oauth:google:work", "Google Workspace", None);
    google["kind"] = json!("account");
    let rows = list(vec![google]);
    let overview = overview(vec![
        connection(
            "a",
            "oauth:google:work",
            "Gmail",
            "@cortexkit/plugin-gmail",
            "",
        ),
        connection(
            "b",
            "oauth:google:work",
            "Calendar",
            "@cortexkit/plugin-calendar",
            "",
        ),
    ]);
    let packages = packages();
    let names = names(&rows, Some(&overview), Some(&packages));
    assert_eq!(names.name(&rows[0]), "Google Workspace");
}

#[test]
fn a_name_that_is_only_the_id_loses_its_kind_and_its_label() {
    for (id, label, shown) in [
        ("apikey:artificial-analysis", None, "artificial-analysis"),
        (
            "apikey:openai-admin:research",
            Some("research"),
            "openai-admin",
        ),
        (
            "cookie:platform.example.com:ada",
            Some("ada"),
            "platform.example.com",
        ),
        // Another label, or none, leaves the last part, which nothing else says.
        (
            "apikey:openai-admin:research",
            Some("work"),
            "openai-admin:research",
        ),
        (
            "apikey:openai-admin:research",
            None,
            "openai-admin:research",
        ),
        ("apikey:research", Some("research"), "research"),
        ("claude:anthropic", None, "claude:anthropic"),
    ] {
        let rows = list(vec![key(id, id, label)]);
        assert_eq!(
            names(&rows, None, None).name(&rows[0]),
            shown,
            "{id} {label:?}"
        );
    }
    // A name the vault gives stays, also beside such an id.
    let rows = list(vec![key("apikey:brave", "Brave Search", None)]);
    assert_eq!(names(&rows, None, None).name(&rows[0]), "Brave Search");
}

/// The recorded key for a server the person added by its address.
#[test]
fn an_added_servers_key_is_called_by_its_connection_then_its_host() {
    let sample: Value =
        serde_json::from_slice(fixture_bytes!("mcp-remote-key-v1/mcp-remote-key.json")).unwrap();
    fn find(value: &Value) -> Option<&Value> {
        match value {
            Value::Object(fields) => fields
                .get("connectors.list")
                .map(|reply| &reply["body"])
                .or_else(|| fields.values().find_map(find)),
            _ => None,
        }
    }
    let body = find(&sample).expect("the recorded list");
    let rows = decode_list(&serde_json::to_vec(body).unwrap()).unwrap();
    let shown = names(&rows, None, None);
    assert_eq!(shown.name(&rows[0]), "example.com");
    assert_eq!(shown.who(&rows[0]), Some("API key"));
    assert_eq!(shown.label(&rows[0]), None, "the label is the vault's code");
    assert_eq!(
        shown.picture(&rows[0]),
        Some(Picture::Website("example.com"))
    );

    let mut added = connection("d", &rows[0].id, "Team Docs", "@local/plugin-teamdocs", "");
    added["origin"] = json!("added");
    let overview = overview(vec![added]);
    assert_eq!(
        names(&rows, Some(&overview), None).name(&rows[0]),
        "Team Docs"
    );
}

#[test]
fn a_plugins_row_shows_the_catalogs_picture_and_asks_no_website() {
    let (rows, overview) = linear();
    let packages = packages();
    assert_eq!(
        names(&rows, Some(&overview), Some(&packages)).picture(&rows[0]),
        Some(Picture::Catalog(LINEAR_ICON))
    );
    // Before the list, and for a plugin with no picture there, the letter
    // stands: the server isn't one the person added.
    assert_eq!(names(&rows, Some(&overview), None).picture(&rows[0]), None);
    let sentry = overview_of(&rows[0].id, "@cortexkit/plugin-sentry", false);
    assert_eq!(
        names(&rows, Some(&sentry), Some(&packages)).picture(&rows[0]),
        None
    );
}

fn overview_of(credential: &str, plugin: &str, added: bool) -> Overview {
    let mut row = connection("one", credential, "One", plugin, "");
    if added {
        row["origin"] = json!("added");
    }
    overview(vec![row])
}

#[test]
fn a_model_providers_row_keeps_the_bundled_mark() {
    let mut openai = key("apikey:openai", "OpenAI", None);
    openai["fusiform_provider_id"] = json!("openai");
    let rows = list(vec![openai]);
    let names = names(&rows, None, None);
    assert_eq!(names.picture(&rows[0]), None);
    assert_eq!(
        row_tile(&rows[0], names.name(&rows[0])),
        Tile::Logo("openai")
    );
}

#[test]
fn an_added_server_asks_its_website_without_the_servers_prefix() {
    for (address, site) in [
        ("https://mcp.example.com/mcp", Some("example.com")),
        ("https://API.example.com/v1", Some("example.com")),
        ("https://docs.example.com/mcp", Some("docs.example.com")),
        ("https://mcp.example/mcp", Some("mcp.example")),
        ("https://203.0.113.4/mcp", None),
        ("http://localhost:4000/mcp", None),
    ] {
        let rows = list(vec![sign_in("one", address)]);
        let overview = overview_of("oauth:mcp:one", "@local/plugin-one", true);
        assert_eq!(
            names(&rows, Some(&overview), None).picture(&rows[0]),
            site.map(Picture::Website),
            "{address}"
        );
        // No website hears of a server nobody says the person added.
        assert_eq!(names(&rows, None, None).picture(&rows[0]), None);
    }
}

#[test]
fn the_letter_is_the_first_of_the_name_shown() {
    let (rows, overview) = linear();
    let packages = packages();
    let names = names(&rows, Some(&overview), Some(&packages));
    assert_eq!(
        row_tile(&rows[0], names.name(&rows[0])),
        Tile::Initial(Some('L'))
    );
}

#[test]
fn the_vaults_code_for_a_server_is_never_shown() {
    assert!(is_code("mcp.linear.app-fb39103c"));
    assert!(is_code("localhost-0123abcd"));
    for words in [
        "work",
        "team-fb39103c",
        "mcp.linear.app",
        "mcp.linear.app-fb3910",
    ] {
        assert!(!is_code(words), "{words}");
    }
    let (rows, overview) = linear();
    let shown = names(&rows, Some(&overview), None);
    assert_eq!(shown.who(&rows[0]), None);
    assert_eq!(shown.account(&rows[0]), None);
    assert_eq!(shown.label(&rows[0]), None);
    // On any other row too.
    let mut other = key("oauth:notion", "Notion", None);
    other["kind"] = json!("account");
    other["identity"] = json!("mcp.notion.com-0123abcd");
    let rows = list(vec![other]);
    assert_eq!(names(&rows, None, None).who(&rows[0]), None);
}

#[test]
fn the_connections_account_takes_the_codes_place() {
    let (rows, _) = linear();
    let overview = overview(vec![connection(
        "linear",
        &rows[0].id,
        "Linear",
        "@cortexkit/plugin-linear",
        "person@example.com",
    )]);
    let names = names(&rows, Some(&overview), None);
    assert_eq!(names.who(&rows[0]), Some("person@example.com"));
}

#[test]
fn an_api_key_stays_an_api_key() {
    let rows = list(vec![key("apikey:x:work", "X", Some("work"))]);
    let names = names(&rows, None, None);
    assert_eq!(names.who(&rows[0]), Some("API key"));
    assert_eq!(names.label(&rows[0]), Some("work"));
}

#[test]
fn rows_that_read_the_same_are_told_apart_by_their_hosts() {
    let ids = ["us", "eu", "other"];
    let rows = list(vec![
        sign_in("us", "https://us.sentry.example/mcp"),
        sign_in("eu", "https://eu.sentry.example/mcp"),
        sign_in("other", "https://mcp.sentry.example/mcp"),
    ]);
    let accounts = ["", "", "person@example.com"];
    let overview = overview(
        ids.iter()
            .zip(accounts)
            .map(|(id, account)| {
                connection(
                    id,
                    &format!("oauth:mcp:{id}"),
                    "Sentry",
                    "@cortexkit/plugin-sentry",
                    account,
                )
            })
            .collect(),
    );
    let names = names(&rows, Some(&overview), None);
    let line = |row: &Connector| {
        format!(
            "{} {:?} {:?}",
            names.name(row),
            names.who(row),
            crate::sign_ins::rows::added(0, 0, Zone::Utc)
        )
    };
    let alike: Vec<_> = names
        .alike(&rows, line)
        .into_iter()
        .map(|(_, id)| id)
        .collect();
    assert_eq!(alike, ["oauth:mcp:eu", "oauth:mcp:us"]);
    assert_eq!(host(&rows[0]), Some("us.sentry.example"));
}

fn found(rows: &[Connector], names: &Names, typed: &str) -> Vec<String> {
    search::groups(rows, typed, names, |_| None)
        .into_iter()
        .flat_map(|group| group.rows.into_iter().map(|row| row.id.clone()))
        .collect()
}

#[test]
fn the_search_finds_the_name_the_host_and_the_vaults_name() {
    let (rows, overview) = linear();
    let packages = packages();
    let names = names(&rows, Some(&overview), Some(&packages));
    for typed in ["linear", "LINEAR", "mcp.linear.app", "mcp server"] {
        assert_eq!(
            found(&rows, &names, typed),
            [rows[0].id.as_str()],
            "{typed}"
        );
    }
    assert!(found(&rows, &names, "sentry").is_empty());
}

#[test]
fn a_section_is_in_the_order_of_the_names_shown() {
    let rows = list(vec![
        key("apikey:zeta", "Alpha", None),
        key("apikey:a:work", "beta", Some("work")),
        key("apikey:a:home", "Beta", Some("home")),
        key("apikey:gamma", "apikey:gamma", None),
    ]);
    let names = names(&rows, None, None);
    assert_eq!(
        found(&rows, &names, ""),
        [
            "apikey:zeta",
            "apikey:a:home",
            "apikey:a:work",
            "apikey:gamma"
        ]
    );
}

/// A name that comes late changes no place while the page is shown. The
/// next opening, or a row that comes or goes, puts the rows in order.
#[test]
fn a_late_name_keeps_the_rows_place_until_the_page_opens_again() {
    let mut meta = key("apikey:meta", "Meta", None);
    meta["groups"] = json!(["connector"]);
    let mut acme = key("apikey:acme", "Acme", None);
    acme["groups"] = json!(["connector"]);
    let zebra = sign_in("zebra", "https://zebra.example/mcp");
    let two = list(vec![meta.clone(), zebra.clone()]);
    let three = list(vec![acme, meta, zebra]);
    let overview = overview_of("oauth:mcp:zebra", "@cortexkit/plugin-linear", false);
    let packages = packages();
    let mut shown = Names::default();
    let mut follow = |rows: &[Connector], read: u64, answered: bool, showing: bool| {
        let sources = Sources {
            overview: answered.then_some(&overview),
            packages: answered.then_some(&packages[..]),
            stamp: [u64::from(answered); 2],
            showing,
        };
        let changed = shown.follow(rows, read, sources);
        let order: Vec<_> = search::groups(rows, "", &shown, |_| None)
            .into_iter()
            .flat_map(|group| group.rows)
            .map(|row| shown.name(row).to_owned())
            .collect();
        (changed, order.join(", "))
    };
    assert_eq!(
        follow(&two, 1, false, true),
        (true, "Meta, zebra.example".into())
    );
    assert_eq!(follow(&two, 1, true, true), (true, "Meta, Linear".into()));
    // Nothing new, and the same rows read again, change nothing.
    assert_eq!(follow(&two, 1, true, true), (false, "Meta, Linear".into()));
    assert_eq!(follow(&two, 2, true, true), (false, "Meta, Linear".into()));
    // Another page and back.
    assert_eq!(follow(&two, 2, true, false), (true, "Linear, Meta".into()));
    assert_eq!(follow(&two, 2, true, true), (false, "Linear, Meta".into()));

    let mut shown = Names::default();
    let mut read = |rows: &[Connector], list: u64, answered: bool| {
        let sources = Sources {
            overview: answered.then_some(&overview),
            packages: answered.then_some(&packages[..]),
            stamp: [u64::from(answered); 2],
            showing: true,
        };
        shown.follow(rows, list, sources);
        found(rows, &shown, "")
    };
    read(&two, 1, false);
    assert_eq!(read(&two, 1, true), ["apikey:meta", "oauth:mcp:zebra"]);
    assert_eq!(
        read(&three, 2, true),
        ["apikey:acme", "oauth:mcp:zebra", "apikey:meta"],
        "a row that comes puts them all in order"
    );
}
