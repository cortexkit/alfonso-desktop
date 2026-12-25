//! The importer on raw text: what each kind of text is read as, the grammar of
//! an `mcp.json`, the header rules, the programs the stdio form takes, the
//! previews, and what filling the form keeps and erases.

use serde_json::Value;
use zeroize::Zeroizing;

use super::super::stdio::form::{Blocked, Form};
use super::*;

fn text(raw: &str) -> Zeroizing<String> {
    Zeroizing::new(raw.to_owned())
}

fn rows(raw: &str) -> Vec<Row> {
    match read(text(raw)) {
        Read::Rows(rows) => rows,
        other => panic!("{raw} read as {other:?}"),
    }
}

/// Each row as a short word: `http <url>`, `local` or `unsupported`.
fn kinds(raw: &str) -> Vec<String> {
    rows(raw)
        .iter()
        .map(|row| match &row.entry {
            Entry::Http(http) => format!("http {}", http.url),
            Entry::Local => "local".into(),
            Entry::Unsupported => "unsupported".into(),
        })
        .collect()
}

/// Whether `raw` is no `mcp.json`.
fn unreadable(raw: &str) -> bool {
    matches!(json(raw), Read::Unreadable)
}

/// The one program that `raw` fills the form with.
fn program_of(raw: &str) -> ReviewedProgram {
    match Import::default().paste(text(raw)) {
        Some(Chosen::Program(program)) => program,
        other => panic!("{raw} filled in {other:?}"),
    }
}

/// Every text is told from the others by how it starts, and one that is none
/// of them says so.
#[test]
fn each_kind_of_text_is_read_as_what_it_is() {
    assert_eq!(
        kinds("\u{feff}  {\"mcpServers\": {\"a\": {\"url\": \"https://a.test/mcp\"}}}\n"),
        ["http https://a.test/mcp"]
    );
    assert_eq!(
        kinds(" https://a.test/mcp?team=dev\n"),
        ["http https://a.test/mcp?team=dev"]
    );
    assert_eq!(kinds("[mcp_servers.a]\ncommand = \"a\""), ["local"]);
    assert_eq!(kinds("npx -y a"), ["local"]);
    for (raw, said) in [
        ("", UNREADABLE),
        (" \n", UNREADABLE),
        ("{\"servers\": {}}", UNREADABLE),
        ("[1, 2]", UNREADABLE),
        ("[profile]\nmodel = \"x\"", UNREADABLE),
        ("Install it:\nnpx -y a", UNREADABLE),
        ("npx \"-y", OPEN_QUOTE),
        ("http://a.test/mcp", URL_RULE),
        ("HTTPS://a.test/mcp", URL_RULE),
        ("https://user:sentinel@a.test/mcp", URL_RULE),
        ("{\"mcpServers\": {}}", NO_SERVERS),
        (
            "{\"mcpServers\": {\"a\": {\"command\": \"a\", \"disabled\": true}}}",
            UNSUPPORTED,
        ),
    ] {
        let mut import = Import::default();
        assert!(import.paste(text(raw)).is_none(), "{raw:?}");
        assert_eq!(import.problem(), Some(said), "{raw:?}");
        assert!(
            import.rows().is_empty() && import.filled().is_none(),
            "{raw:?}"
        );
    }
}

/// A pasted address is a server named after its host, reached with no key.
#[test]
fn a_pasted_address_fills_in_its_url_and_a_name() {
    let mut import = Import::default();
    let Some(Chosen::Server(server)) = import.paste(text("https://MCP.Example.com/mcp")) else {
        panic!("{import:?}");
    };
    assert_eq!(
        server.url, "https://MCP.Example.com/mcp",
        "exactly as pasted"
    );
    assert_eq!(server.name, "mcp.example.com");
    assert!(server.header.is_none());
    assert_eq!(
        import.filled().as_deref(),
        Some("Filled in from the configuration: mcp.example.com.")
    );
}

/// Whatever is pasted, nothing the page holds, says or prints has a key of it
/// once it filled the form or couldn't be read.
#[test]
fn a_paste_leaves_no_secret_behind() {
    for raw in [
        r#"{"mcpServers": {"A": {"command": "a", "env": {"TOKEN": "sentinel-1"}}}}"#,
        r#"{"mcpServers": {"A": {"url": "https://a.test/mcp", "headers": {"X-Key": "sentinel-1"}}}}"#,
        "[mcp_servers.a]\ncommand = \"a\"\nenv = { TOKEN = \"sentinel-1\" }",
        "TOKEN=sentinel-1 npx -y a",
        // None of these can be read.
        r#"{"mcpServers": {"A": {"command": "a", "env": {"TOKEN": "sentinel-1"}}}"#,
        "[mcp_servers.a]\nenv = { TOKEN = \"sentinel-1\"",
        "TOKEN='sentinel-1 npx -y a",
        "TOKEN=sentinel-1",
        "Authorization: Bearer sentinel-1",
        "Bearer sentinel-1",
        "sentinel-1-as-long-as-a-key",
    ] {
        let mut import = Import::default();
        let chosen = import.paste(text(raw));
        let printed = format!("{chosen:?}");
        assert!(!printed.contains("sentinel"), "{raw}: {printed}");
        drop(chosen);
        for held in [
            format!("{import:?}"),
            import.problem().unwrap_or_default().to_owned(),
            import.filled().unwrap_or_default(),
        ] {
            assert!(!held.contains("sentinel"), "{raw}: {held}");
        }
        assert!(import.rows().is_empty(), "{raw}: no row stays");
    }
    // Of several servers the ones not picked go with their keys.
    let mut import = Import::default();
    let raw = r#"{"mcpServers": {
        "A": {"command": "a", "env": {"TOKEN": "sentinel-1"}},
        "B": {"command": "b", "env": {"TOKEN": "sentinel-2"}}
    }}"#;
    assert!(import.paste(text(raw)).is_none(), "the person picks one");
    assert_eq!(import.rows().len(), 2);
    assert!(!format!("{import:?}").contains("sentinel"));
    assert!(import.pick(1).is_some());
    assert!(import.rows().is_empty());
}

#[test]
fn the_top_level_holds_exactly_one_mcp_servers_object() {
    for raw in [
        "",
        "not json",
        "[]",
        "null",
        r#""mcpServers""#,
        "{}",
        r#"{"servers": {}}"#,
        r#"{"mcpServers": []}"#,
        r#"{"mcpServers": "x"}"#,
        r#"{"mcpServers": null}"#,
        // Named twice, even with the same value.
        r#"{"mcpServers": {}, "mcpServers": {}}"#,
        r#"{"mcpServers": {"a": {"url": "https://a.test/mcp"}}, "mcpServers": {}}"#,
        // Text after the object.
        r#"{"mcpServers": {}} {}"#,
    ] {
        assert!(unreadable(raw), "{raw:?}");
    }
    // Other members are passed over unread, even repeated ones.
    assert_eq!(
        kinds(
            r#"{"other": 1, "mcpServers": {"a": {"url": "https://a.test/mcp"}}, "other": [true]}"#
        ),
        ["http https://a.test/mcp"]
    );
    assert!(rows(r#"{"mcpServers": {}}"#).is_empty());
}

#[test]
fn same_named_servers_are_separate_rows_each_with_its_own_address() {
    let rows = rows(
        r#"{"mcpServers": {
            "Docs": {"url": "https://one.test/mcp"},
            "Docs": {"url": "https://two.test/mcp", "headers": {"X-Key": "k2"}},
            "Docs": {"command": "docs"}
        }}"#,
    );
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row.name == "Docs"));
    let Entry::Http(first) = &rows[0].entry else {
        panic!("{:?}", rows[0]);
    };
    let Entry::Http(second) = &rows[1].entry else {
        panic!("{:?}", rows[1]);
    };
    assert_eq!(first.url, "https://one.test/mcp");
    assert!(first.header.is_none(), "no header borrowed from the second");
    assert_eq!(second.url, "https://two.test/mcp");
    assert_eq!(second.header.as_ref().unwrap().value.reveal(), "k2");
    assert!(matches!(rows[2].entry, Entry::Local));
}

#[test]
fn a_member_named_twice_makes_its_row_unsupported_and_leaves_its_sibling() {
    let ok = r#""ok": {"url": "https://ok.test/mcp"}"#;
    for bad in [
        r#"{"url": "https://a.test/mcp", "url": "https://b.test/mcp"}"#,
        r#"{"url": "https://a.test/mcp", "url": "https://a.test/mcp"}"#,
        r#"{"url": "https://a.test/mcp", "headers": {"X-Key": "k"}, "headers": {"X-Key": "k"}}"#,
        r#"{"url": "https://a.test/mcp", "headers": {"X-Key": "k", "X-Key": "k"}}"#,
        r#"{"url": "https://a.test/mcp", "type": "http", "type": "http"}"#,
        r#"{"command": "a", "command": "a"}"#,
    ] {
        let raw = format!(r#"{{"mcpServers": {{"bad": {bad}, {ok}}}}}"#);
        assert_eq!(
            kinds(&raw),
            ["unsupported", "http https://ok.test/mcp"],
            "{bad}"
        );
    }
}

#[test]
fn only_an_address_this_app_can_add_with_an_http_type_is_a_server() {
    let ok = r#""ok": {"url": "https://ok.test/mcp", "type": "streamable-http"}"#;
    for bad in [
        // Both a program and an address.
        r#"{"url": "https://a.test/mcp", "command": "a"}"#,
        r#"{"type": "sse", "url": "https://a.test/mcp"}"#,
        r#"{"type": "stdio", "url": "https://a.test/mcp"}"#,
        r#"{"type": "HTTP", "url": "https://a.test/mcp"}"#,
        r#"{"type": null, "url": "https://a.test/mcp"}"#,
        r#"{"url": "https://a.test/mcp", "args": []}"#,
        r#"{"url": "https://a.test/mcp", "env": {}}"#,
        r#"{"url": 7}"#,
        r#"{"url": null}"#,
        r#"{"url": ["https://a.test/mcp"]}"#,
        r#"{"url": "http://a.test/mcp"}"#,
        r#"{"url": "https://user@a.test/mcp"}"#,
        r#"{"url": "https://a.test/mcp#top"}"#,
        r#"{"url": "https://a.test\\b.test/mcp"}"#,
        r#"{"url": "https://a.test/\u061cmcp"}"#,
        r#"{}"#,
        r#"{"type": "http"}"#,
        r#""https://a.test/mcp""#,
        r#"["https://a.test/mcp"]"#,
        "null",
        "7",
    ] {
        let raw = format!(r#"{{"mcpServers": {{"bad": {bad}, {ok}}}}}"#);
        assert_eq!(
            kinds(&raw),
            ["unsupported", "http https://ok.test/mcp"],
            "{bad}"
        );
    }
    // A program with no address is this computer's, whatever else it holds.
    assert_eq!(
        kinds(r#"{"mcpServers": {"x": {"command": "x", "args": ["--stdio"], "env": {"A": "1"}}}}"#),
        ["local"]
    );
    let rows = rows(r#"{"mcpServers": {"a": {"type": "http", "url": "http://[::1]:8080/mcp"}}}"#);
    let Entry::Http(http) = &rows[0].entry else {
        panic!("{rows:?}");
    };
    assert_eq!(http.transport, Some(Transport::Http));
    assert_eq!(http.url, "http://[::1]:8080/mcp");
}

#[test]
fn a_header_is_exactly_one_token_named_member_holding_a_key() {
    let ok = r#""ok": {"url": "https://ok.test/mcp", "headers": {"X-Key": "fine"}}"#;
    for headers in [
        "{}",
        r#"{"X-Key": "k", "X-Other": "k"}"#,
        r#"{"Bad Header": "k"}"#,
        r#"{"": "k"}"#,
        r#"{"X:Key": "k"}"#,
        r#"{"X-Key": ""}"#,
        r#"{"X-Key": "   "}"#,
        r#"{"X-Key": "a\u0007b"}"#,
        r#"{"X-Key": "line\nbreak"}"#,
        r#"{"X-Key": 7}"#,
        r#"{"X-Key": null}"#,
        r#"{"X-Key": ["k"]}"#,
        r#"{"X-Key": {"v": "k"}}"#,
        r#""X-Key: k""#,
        "[]",
        "null",
    ] {
        let raw = format!(
            r#"{{"mcpServers": {{"bad": {{"url": "https://a.test/mcp", "headers": {headers}}}, {ok}}}}}"#
        );
        let rows = rows(&raw);
        // Never cut down to an address alone, which would sign in through
        // the browser instead.
        assert!(matches!(rows[0].entry, Entry::Unsupported), "{headers}");
        let Entry::Http(http) = &rows[1].entry else {
            panic!("{headers}: {rows:?}");
        };
        let header = http.header.as_ref().unwrap();
        assert_eq!(
            (header.name.as_str(), header.value.reveal()),
            ("X-Key", "fine")
        );
    }
    // Every token character, letter case kept.
    let rows = rows(
        r#"{"mcpServers": {"a": {"url": "https://a.test/mcp", "headers": {"x-API_key.v1!#$%&'*+^`|~": "k"}}}}"#,
    );
    let Entry::Http(Http {
        header: Some(header),
        ..
    }) = &rows[0].entry
    else {
        panic!("{rows:?}");
    };
    assert_eq!(header.name, "x-API_key.v1!#$%&'*+^`|~");
}

#[test]
fn text_over_a_mebibyte_is_not_read() {
    let filler = " ".repeat(MAX_BYTES);
    let raw = format!(r#"{{"mcpServers": {{}}}}{filler}"#);
    assert!(matches!(read(text(&raw)), Read::TooLarge));
    assert!(matches!(
        read_bytes(Zeroizing::new(raw.into_bytes())),
        Read::TooLarge
    ));
    let head = r#"{"mcpServers": {}}"#;
    let at_limit = format!("{head}{}", " ".repeat(MAX_BYTES - head.len()));
    assert_eq!(at_limit.len(), MAX_BYTES);
    assert!(matches!(read(text(&at_limit)), Read::Rows(_)));
    assert!(matches!(
        read_bytes(Zeroizing::new(vec![0xff, b'{', b'}'])),
        Read::Unreadable
    ));
}

/// The recorded paste samples: each row reads as the sample's preview says.
#[test]
fn the_recorded_pastes_read_as_recorded() {
    let samples: [&[u8]; 4] = [
        fixture_bytes!("connections-app-v1.17/paste-parse/inline-header.json"),
        fixture_bytes!("connections-app-v1.17/paste-parse/mixed.json"),
        fixture_bytes!("connections-app-v1.17/paste-parse/single-command.json"),
        fixture_bytes!("connections-app-v1.17/paste-parse/single-remote.json"),
    ];
    for sample in samples {
        let sample: Value = serde_json::from_slice(sample).unwrap();
        let raw = serde_json::to_string_pretty(&sample["paste"]).unwrap();
        let rows = rows(&raw);
        let expected = sample["preview"].as_array().unwrap();
        assert_eq!(rows.len(), expected.len());
        for (row, expected) in rows.iter().zip(expected) {
            assert_eq!(row.name, expected["name"]);
            match &row.entry {
                Entry::Http(http) => {
                    assert_eq!(http.url, expected["url"]);
                    assert_eq!(
                        http.header.as_ref().map(|header| header.name.as_str()),
                        expected["header_name"].as_str()
                    );
                    assert_eq!(http.header.is_some(), expected["needs_vault_key"] == true);
                }
                Entry::Local => {
                    assert_eq!(expected["refusal"], "local_servers_not_supported_yet");
                }
                Entry::Unsupported => panic!("{row:?}"),
            }
        }
    }
}

#[test]
fn the_preview_of_one_address_is_the_approved_code_block() {
    let rows = rows(r#"{"mcpServers": {"Demo service": {"url": "https://demo.example/mcp"}}}"#);
    assert_eq!(
        preview(&rows),
        [
            "{",
            "  \"mcpServers\": {",
            "    \"Demo service\": {",
            "      \"url\": \"https://demo.example/mcp\"",
            "    }",
            "  }",
            "}",
        ]
    );
}

#[test]
fn the_preview_draws_reviewable_rows_only_with_the_header_value_masked() {
    let sentinel = "sentinel-key-4f1c";
    let raw = format!(
        r#"{{"mcpServers": {{
            "Team \"docs\"": {{"url": "https://docs.example.test/MCP?team=dev", "type": "http", "headers": {{"X-API-Key": "{sentinel}"}}}},
            "Local command": {{"command": "demo-mcp", "args": ["--token", "{sentinel}"]}},
            "Broken": {{"url": "https://b.test/mcp", "headers": {{"X-API-Key": "{sentinel}", "X-Two": "{sentinel}"}}}},
            "Line\nbreak": {{"url": "https://c.test/mcp"}},
            "Plain": {{"url": "http://[::1]:8000/mcp", "type": "streamable-http"}},
            "\u202eevil": {{"command": "x"}}
        }}}}"#
    );
    let rows = rows(&raw);
    let lines = preview(&rows);
    assert_eq!(
        lines,
        [
            "{",
            "  \"mcpServers\": {",
            "    \"Team \\\"docs\\\"\": {",
            "      \"url\": \"https://docs.example.test/MCP?team=dev\",",
            "      \"type\": \"http\",",
            "      \"headers\": {",
            "        \"X-API-Key\": \"\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\"",
            "      }",
            "    },",
            "    Entry 4: {",
            "      \"url\": \"https://c.test/mcp\"",
            "    },",
            "    \"Plain\": {",
            "      \"url\": \"http://[::1]:8000/mcp\",",
            "      \"type\": \"streamable-http\"",
            "    }",
            "  }",
            "}",
        ]
    );
    assert!(lines.iter().all(|line| !line.contains(sentinel)));
    assert!(
        !format!("{rows:?}").contains(sentinel),
        "nothing prints a key"
    );
    // The rows that can't be reviewed are listed, by name only when a
    // server may take it.
    let labels: Vec<String> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| !row.reviewable())
        .map(|(index, row)| row.label(index).words())
        .collect();
    assert_eq!(labels, ["Local command", "Broken", "Entry 6"]);
    // No row that can be reviewed draws no code block.
    assert!(preview(&rows_of_kind_only()).is_empty());
}

fn rows_of_kind_only() -> Vec<Row> {
    rows(r#"{"mcpServers": {"a": {"command": "a"}, "b": {"url": "ftp://b.test"}}}"#)
}

/// Several servers are listed for the person to pick one, whichever kind they
/// are, and the rest is erased with it.
#[test]
fn one_of_several_is_picked_and_the_rest_erased() {
    let raw = r#"{"mcpServers": {
        "A": {"url": "https://a.test/mcp", "headers": {"X-Key": "key-a"}},
        "B": {"command": "b", "disabled": true},
        "C\u2028": {"command": "c", "env": {"TOKEN": "key-c"}}
    }}"#;
    let mut import = Import::default();
    assert!(import.is_empty());
    assert!(import.paste(text(raw)).is_none());
    assert_eq!(import.rows().len(), 3);
    assert_eq!((import.problem(), import.filled()), (None, None));
    assert!(import.pick(1).is_none(), "one that can't be installed");
    assert!(import.pick(9).is_none());
    assert_eq!(import.rows().len(), 3, "nothing picked erases nothing");
    let Some(Chosen::Program(program)) = import.pick(2) else {
        panic!("{import:?}");
    };
    assert_eq!(program.program.command, "c");
    assert_eq!(
        program.name, "",
        "a name that fails the rules isn't filled in"
    );
    assert_eq!(
        import.filled().as_deref(),
        Some("Filled in from the configuration.")
    );
    assert!(import.rows().is_empty() && import.pick(0).is_none());

    import.paste(text(raw));
    let Some(Chosen::Server(server)) = import.pick(0) else {
        panic!("{import:?}");
    };
    assert_eq!(
        (server.name.as_str(), server.url.as_str()),
        ("A", "https://a.test/mcp")
    );
    let header = server.header.unwrap();
    assert_eq!(
        (header.name.as_str(), header.value.reveal()),
        ("X-Key", "key-a")
    );
    import.clear();
    assert!(import.is_empty() && import.filled().is_none());
}

#[test]
fn a_file_read_after_the_page_changed_is_discarded() {
    let file = |name: &str| Zeroizing::new(format!("{name} --stdio").into_bytes());
    let mut import = Import::default();
    let ticket = import.file_opened();
    let Some(Chosen::Program(read)) = import.file_read(ticket, file("first")) else {
        panic!("{import:?}");
    };
    assert_eq!(read.program.command, "first");
    assert!(
        import.file_read(ticket, file("late")).is_none(),
        "the same ticket twice"
    );

    // A paste after the file was asked for wins.
    let ticket = import.file_opened();
    import.paste(text("second"));
    assert!(import.file_read(ticket, file("late")).is_none());
    assert_eq!(
        import.filled().as_deref(),
        Some("Filled in from the configuration: second.")
    );
    // So does clearing.
    let ticket = import.file_opened();
    import.clear();
    assert!(import.file_read(ticket, file("late")).is_none());
    assert!(import.is_empty());
    // Another opening's ticket lands nowhere else.
    let ticket = Import::default().file_opened();
    assert!(import.file_read(ticket, file("late")).is_none());
    assert!(import.is_empty());
}

// Programs.

/// The row of a program that uses everything the stdio form can take.
const NOTES: &str = r#"{"mcpServers": {"Notes index": {
    "type": "stdio",
    "command": "notes-index",
    "args": ["--local", "", "two  words", "caf\u00e9 \"x\""],
    "cwd": "/home/ada/Notes",
    "env": {"ZED": "sentinel-zed", "API_TOKEN": "sentinel-token", "EMPTY": ""}
}}}"#;

/// The one program in `raw` by a paste, and by the same text from a file.
fn pasted_and_opened(raw: &str) -> [ReviewedProgram; 2] {
    let mut import = Import::default();
    let ticket = import.file_opened();
    let bytes = Zeroizing::new(raw.as_bytes().to_vec());
    let Some(Chosen::Program(opened)) = import.file_read(ticket, bytes) else {
        panic!("{raw} isn't taken from a file");
    };
    [program_of(raw), opened]
}

/// The one program in `row`, which the stdio form must take.
fn program(row: &str) -> Program {
    program_of(&format!(r#"{{"mcpServers": {{"P": {row}}}}}"#)).program
}

/// A form filled from an imported program.
fn fill(form: &mut Form, reviewed: &ReviewedProgram) {
    let program = &reviewed.program;
    let cwd = program.cwd.as_deref().unwrap_or_default();
    form.fill(&reviewed.name, &program.command, &program.args, cwd);
}

#[test]
fn a_full_program_row_fills_the_stdio_form_by_paste_and_by_file() {
    for reviewed in pasted_and_opened(NOTES) {
        let env: Vec<(&str, &str)> = reviewed
            .program
            .env
            .iter()
            .map(|variable| (variable.name.as_str(), variable.value.reveal()))
            .collect();
        assert_eq!(
            env,
            [
                ("ZED", "sentinel-zed"),
                ("API_TOKEN", "sentinel-token"),
                ("EMPTY", ""),
            ],
            "in the file's order"
        );
        let mut form = Form::default();
        fill(&mut form, &reviewed);
        assert_eq!(form.name(), "Notes index");
        assert_eq!(form.program(), "notes-index");
        assert_eq!(
            form.args(),
            ["--local", "", "two  words", "caf\u{e9} \"x\""]
        );
        assert_eq!(form.working_folder(), "/home/ada/Notes");
    }
    // A command alone is enough.
    let bare = program(r#"{"command": "notes-index"}"#);
    assert_eq!(bare.command, "notes-index");
    assert!(bare.args.is_empty() && bare.cwd.is_none() && bare.env.is_empty());
}

#[test]
fn a_file_cannot_choose_the_sandbox() {
    for members in [
        r#""access": "full""#,
        r#""folders": ["/"]"#,
        r#""sandbox": {"network": true}"#,
        r#""access": 7, "folders": "x", "sandbox": null"#,
    ] {
        let raw = format!(
            r#"{{"mcpServers": {{"Notes": {{{members}, "command": "notes", "cwd": "/home/ada"}}}}}}"#
        );
        assert!(
            preview_programs(&rows(&raw))
                .iter()
                .all(|line| !["access", "folders", "sandbox"]
                    .iter()
                    .any(|word| line.contains(word))),
            "{members}"
        );
        for reviewed in pasted_and_opened(&raw) {
            let mut form = Form::default();
            let mut sandbox = form.sandbox().clone();
            assert!(sandbox.add_folder("/home/ada/Notes"));
            form.set_sandbox(sandbox.clone());
            fill(&mut form, &reviewed);
            assert_eq!(form.program(), "notes", "{members}");
            assert_eq!(form.sandbox(), &sandbox, "{members}");
        }
    }
}

#[test]
fn a_program_the_form_cant_take_whole_is_listed_and_not_picked() {
    for bad in [
        // Members this app has no place for.
        r#"{"command": "a", "disabled": true}"#,
        r#"{"command": "a", "disabled": false}"#,
        r#"{"command": "a", "envFile": "/home/ada/.env"}"#,
        r#"{"command": "a", "headers": {"X-Key": "k"}}"#,
        r#"{"command": "a", "headers": {}}"#,
        r#"{"command": "a", "timeout": 5}"#,
        r#"{"command": "a", "Args": []}"#,
        r#"{"command": "a", "url": "https://a.test/mcp"}"#,
        r#"{"command": "a", "url": null}"#,
        // Members named twice, the sandbox's too.
        r#"{"command": "a", "command": "a"}"#,
        r#"{"command": "a", "args": [], "args": []}"#,
        r#"{"command": "a", "env": {}, "env": {}}"#,
        r#"{"command": "a", "access": "full", "access": "full"}"#,
        r#"{"command": "a", "env": {"A": "1", "A": "1"}}"#,
        // A command that isn't text, or is empty.
        r#"{"command": ""}"#,
        r#"{"command": 7}"#,
        r#"{"command": null}"#,
        r#"{"command": ["npx", "-y"]}"#,
        r#"{"command": {"path": "a"}}"#,
        r#"{"args": ["a"]}"#,
        r#"{"command": "\ud800"}"#,
        // Arguments that aren't all text.
        r#"{"command": "a", "args": ["--port", 8080]}"#,
        r#"{"command": "a", "args": ["--port", null]}"#,
        r#"{"command": "a", "args": [["--port"]]}"#,
        r#"{"command": "a", "args": [1e999]}"#,
        r#"{"command": "a", "args": "--port 8080"}"#,
        r#"{"command": "a", "args": {}}"#,
        r#"{"command": "a", "args": null}"#,
        // Variables that aren't text under a name one may have.
        r#"{"command": "a", "env": {"A": 1}}"#,
        r#"{"command": "a", "env": {"A": null}}"#,
        r#"{"command": "a", "env": {"A": {"value": "1"}}}"#,
        r#"{"command": "a", "env": {"": "1"}}"#,
        r#"{"command": "a", "env": {"A=B": "1"}}"#,
        r#"{"command": "a", "env": {"A\u0000B": "1"}}"#,
        r#"{"command": "a", "env": ["A=1"]}"#,
        r#"{"command": "a", "env": null}"#,
        // A working folder that isn't an absolute path.
        r#"{"command": "a", "cwd": "notes"}"#,
        r#"{"command": "a", "cwd": "./notes"}"#,
        r#"{"command": "a", "cwd": "~/notes"}"#,
        r#"{"command": "a", "cwd": "C:notes"}"#,
        r#"{"command": "a", "cwd": ""}"#,
        r#"{"command": "a", "cwd": 7}"#,
        r#"{"command": "a", "cwd": null}"#,
        // Another way to speak to it.
        r#"{"command": "a", "type": "sse"}"#,
        r#"{"command": "a", "type": "http"}"#,
        r#"{"command": "a", "type": "STDIO"}"#,
        r#"{"command": "a", "type": null}"#,
        "null",
        r#""npx -y a""#,
    ] {
        let raw = format!(r#"{{"mcpServers": {{"Bad": {bad}, "Good": {{"command": "good"}}}}}}"#);
        let mut import = Import::default();
        assert!(import.paste(text(&raw)).is_none(), "{bad}");
        assert_eq!(import.rows().len(), 2, "{bad} is listed");
        assert_eq!(import.rows()[0].label(0), Label::Name("Bad"), "{bad}");
        assert!(!import.rows()[0].takes(), "{bad}");
        assert!(import.pick(0).is_none(), "{bad}");
        // Its sibling is still read.
        let Some(Chosen::Program(good)) = import.pick(1) else {
            panic!("{bad}: {import:?}");
        };
        assert_eq!(good.name, "Good", "{bad}");
    }
}

#[test]
fn an_imported_program_answers_to_the_forms_own_rules() {
    let filled = |row: &str| {
        let raw = format!(r#"{{"mcpServers": {{"Files": {row}}}}}"#);
        let mut form = Form::default();
        fill(&mut form, &program_of(&raw));
        form
    };
    // A command line is one text, which the form turns away.
    let form = filled(r#"{"command": "npx -y files", "args": ["a b"]}"#);
    assert_eq!(form.program(), "npx -y files");
    assert_eq!(form.args(), ["a b"]);
    assert_eq!(form.program_problem(), Some(Blocked::Program));
    // So is a working folder that may lead out of where it seems to be.
    let form = filled(r#"{"command": "files", "cwd": "/home/ada/../bob"}"#);
    assert_eq!(form.working_folder_problem(), Some(Blocked::WorkingFolder));
    // Paths of every system are absolute, whichever one this app runs on.
    for (row, program, folder) in [
        (
            r#"{"command": "C:\\Program Files\\x\\y.exe", "cwd": "C:\\Notes"}"#,
            r"C:\Program Files\x\y.exe",
            r"C:\Notes",
        ),
        (
            r#"{"command": "/opt/my tools/x", "cwd": "\\\\studio\\notes"}"#,
            "/opt/my tools/x",
            r"\\studio\notes",
        ),
    ] {
        let form = filled(row);
        assert_eq!((form.program(), form.working_folder()), (program, folder));
        assert_eq!(form.program_problem(), None, "{row}");
        assert_eq!(form.working_folder_problem(), None, "{row}");
    }
}

#[test]
fn the_program_preview_masks_every_variable_and_nothing_prints_one() {
    let raw = r#"{"mcpServers": {
        "Notes index": {
            "cwd": "/home/ada/Notes",
            "env": {"API_TOKEN": "sentinel-token", "MODE": "sentinel-mode"},
            "access": "full",
            "command": "notes-index",
            "args": ["--local", "say \"hi\""]
        },
        "Docs": {"url": "https://docs.test/mcp", "headers": {"X-Key": "sentinel-key"}},
        "Broken": {"command": "broken", "env": {"TOKEN": "sentinel-broken"}, "disabled": true},
        "\u202eevil": {"command": "exe.\u202etxt", "args": ["a\u2028b", "\u007f"], "env": {}}
    }}"#;
    let mut import = Import::default();
    import.paste(text(raw));
    let lines = preview_programs(import.rows());
    assert_eq!(
        lines,
        [
            "{",
            "  \"mcpServers\": {",
            "    \"Notes index\": {",
            "      \"command\": \"notes-index\",",
            "      \"args\": [\"--local\", \"say \\\"hi\\\"\"],",
            "      \"cwd\": \"/home/ada/Notes\",",
            "      \"env\": {",
            "        \"API_TOKEN\": \"\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\",",
            "        \"MODE\": \"\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\"",
            "      }",
            "    },",
            "    Entry 4: {",
            "      \"command\": \"exe.\\u202etxt\",",
            "      \"args\": [\"a\\u2028b\", \"\\u007f\"]",
            "    }",
            "  }",
            "}",
        ]
    );
    assert!(!format!("{import:?}").contains("sentinel"), "{import:?}");
    let Some(Chosen::Program(reviewed)) = import.pick(0) else {
        panic!("{import:?}");
    };
    let printed = format!("{reviewed:?} {:?}", reviewed.program.env);
    assert!(!printed.contains("sentinel"), "{printed}");
    assert!(
        !format!("{:?}", reviewed.program).contains("notes"),
        "a program prints none of its texts"
    );
    // No row with a program draws no code block.
    assert!(
        preview_programs(&rows(
            r#"{"mcpServers": {"a": {"url": "https://a.test/mcp"}, "b": {"command": ""}}}"#
        ))
        .is_empty()
    );
}
