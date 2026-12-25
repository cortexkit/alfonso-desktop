//! A Codex configuration read by the rules of an `mcp.json`.

use super::super::{Entry, Row, UNREADABLE};
use super::*;

const CONFIG: &str = r#"
model = "gpt-5"

[mcp_servers.notes]
command = "npx"
args = ["-y", "@acme/notes"]
cwd = "/home/ada/Notes"
env = { NOTES_TOKEN = "sentinel-1", REGION = "eu" }

[profiles.fast]
model = "small"

[mcp_servers."Team docs"]
url = "https://docs.test/mcp"
http_headers = { "X-API-Key" = "sentinel-2" }

[mcp_servers.old]
command = "old"
enabled = false

[mcp_servers.calendar.env]
CALENDAR = "work"

[mcp_servers.calendar]
command = "calendar"
"#;

fn rows(text: &str) -> Vec<Row> {
    assert!(names_servers(text), "{text}");
    match read(text) {
        Read::Rows(rows) => rows,
        other => panic!("{text} read as {other:?}"),
    }
}

#[test]
fn its_servers_are_read_as_those_of_an_mcp_json() {
    let rows = rows(CONFIG);
    assert!(!format!("{rows:?}").contains("sentinel"), "{rows:?}");
    let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(
        names,
        ["notes", "Team docs", "old", "calendar"],
        "in the file's order"
    );
    let notes = rows[0].program.as_ref().unwrap();
    assert_eq!(notes.command, "npx");
    assert_eq!(*notes.args, ["-y", "@acme/notes"]);
    assert_eq!(notes.cwd.as_deref(), Some("/home/ada/Notes"));
    let env: Vec<_> = notes
        .env
        .iter()
        .map(|one| (one.name.as_str(), one.value.reveal()))
        .collect();
    assert_eq!(env, [("NOTES_TOKEN", "sentinel-1"), ("REGION", "eu")]);
    let Entry::Http(docs) = &rows[1].entry else {
        panic!("{:?}", rows[1]);
    };
    assert_eq!(docs.url, "https://docs.test/mcp");
    let header = docs.header.as_ref().unwrap();
    assert_eq!(
        (header.name.as_str(), header.value.reveal()),
        ("X-API-Key", "sentinel-2")
    );
    // One turned off, as one with any member the form has no place for.
    assert!(!rows[2].takes());
    assert_eq!(rows[3].program.as_ref().unwrap().env.len(), 1);
}

#[test]
fn a_member_the_form_has_no_place_for_leaves_its_server_out() {
    for member in [
        "startup_timeout_sec = 20",
        "bearer_token_env_var = \"TOKEN\"",
        "http_headers = { A = \"1\" }\nheaders = { B = \"2\" }",
        "args = [1]",
        "args = [2026-12-22]",
    ] {
        let rows = rows(&format!(
            "[mcp_servers.a]\nurl = \"https://a.test\"\n{member}"
        ));
        assert!(!rows[0].takes(), "{member}");
    }
}

#[test]
fn toml_that_cant_be_read_says_so() {
    for text in [
        "[mcp_servers.a]\ncommand = \"a",
        "[mcp_servers.a]\ncommand = \"a\"\ncommand = \"b\"",
        "mcp_servers = 7",
    ] {
        assert!(names_servers(text), "{text}");
        assert_eq!(read(text).said(), Some(UNREADABLE), "{text}");
    }
    for text in [
        "npx mcp_servers",
        "[mcp_serversx.a]",
        "[other]\nmcp = 1",
        "mcp_servers --local",
    ] {
        assert!(!names_servers(text), "{text}");
    }
    assert_eq!(rows("mcp_servers = { a = { command = \"a\" } }").len(), 1);
}
