use super::*;

mod flows;
mod reuse;
mod world;

/// Every character the name rules turn away, beside a neighbour each that
/// they let through.
#[test]
fn the_name_rules_turn_away_exactly_the_characters_that_disguise_text() {
    for refused in [
        '\u{0000}', '\u{0009}', '\u{001f}', '\u{007f}', '\u{0085}', '\u{061c}', '\u{200e}',
        '\u{200f}', '\u{2028}', '\u{2029}', '\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}',
        '\u{202e}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
    ] {
        let name = format!("Team{refused}docs");
        assert_eq!(imported_name(&name), "", "{:04x}", refused as u32);
    }
    for allowed in [
        '\u{061b}', '\u{061d}', '\u{200d}', '\u{2027}', '\u{202f}', '\u{2065}', '\u{206a}', 'é',
        '"', '\\',
    ] {
        let name = format!("Team{allowed}docs");
        assert_eq!(imported_name(&name), name, "{:04x}", allowed as u32);
    }
    // Kept as typed: never trimmed, so a name with spaces at its ends is
    // refused rather than changed.
    for refused in [" Team docs", "Team docs ", "", " "] {
        assert_eq!(imported_name(refused), "");
    }
    let longest = "é".repeat(64);
    assert_eq!(imported_name(&longest), longest);
    assert_eq!(imported_name(&"é".repeat(65)), "");
}

/// The three ways the name field fills: an imported name that passes the
/// rules, one that doesn't (empty, and Add waits), and a typed address's
/// host, brackets kept for IPv6, unless the host is longer than a name.
#[test]
fn the_name_fills_from_an_import_or_a_typed_address_only_when_it_passes() {
    assert_eq!(imported_name("Team docs"), "Team docs");
    assert_eq!(imported_name("Team\u{202e}docs"), "");
    assert_eq!(typed_name("http://[::1]:8080/mcp"), "[::1]");
    assert_eq!(
        typed_name("https://Docs.Example.test:443/MCP?team=dev"),
        "docs.example.test"
    );
    let host = format!("{}.test", "a".repeat(60));
    assert_eq!(host.chars().count(), 65);
    assert_eq!(typed_name(&format!("https://{host}/mcp")), "");
    let host = format!("{}.test", "a".repeat(59));
    assert_eq!(typed_name(&format!("https://{host}/mcp")), host);
    assert_eq!(typed_name("not an address"), "");
}

fn plan(way: Way) -> Plan {
    Plan {
        name: "Team docs".into(),
        url: "https://Docs.Example.test:443/MCP?team=dev".into(),
        way,
        picks: vec!["two-picks-ada".into(), "two-picks-bo".into()],
    }
}

/// A press approves exactly the reviewed name, address, way and picks; a
/// new key's press also names the create and the key field's revision,
/// never the key.
#[test]
fn the_operation_names_every_reviewed_fact_and_no_key() {
    let key = Way::NewKey {
        header_name: "X-API-Key".into(),
    };
    let browser = operation(&plan(Way::Browser), 3);
    assert_eq!(browser.kind, "connections.add_mcp");
    assert_eq!(browser.target, "https://Docs.Example.test:443/MCP?team=dev");
    assert_eq!(
        browser.choice,
        "9:Team docs5:oauth13:two-picks-ada12:two-picks-bo"
    );
    assert_eq!(
        operation(&plan(Way::Browser), 4),
        browser,
        "the key field doesn't matter to a browser add"
    );
    let anonymous = operation(&plan(Way::Anonymous), 3);
    assert_eq!(anonymous.kind, "connections.add_mcp");
    assert_ne!(anonymous, browser);
    let created = operation(&plan(key.clone()), 3);
    assert_eq!(created.kind, CREATE_AND_ADD);
    assert_eq!(
        created.choice,
        "9:Team docs3:key9:X-API-Key1:313:two-picks-ada12:two-picks-bo"
    );
    assert_ne!(
        operation(&plan(key.clone()), 4),
        created,
        "a key changed after the press was drawn"
    );
    let saved = operation(
        &plan(Way::SavedKey {
            header_name: "X-API-Key".into(),
            receipt: Receipt::for_test(
                "apikey:mcp-remote:docs.example.test-7c95f1ba",
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            ),
        }),
        3,
    );
    assert_eq!(saved.kind, "connections.add_mcp");
    assert!(saved.choice.contains("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
    for changed in [
        Plan {
            name: "Team docs 2".into(),
            ..plan(key.clone())
        },
        Plan {
            url: "https://Docs.Example.test:443/mcp?team=dev".into(),
            ..plan(key.clone())
        },
        Plan {
            way: Way::NewKey {
                header_name: "X-Api-Key".into(),
            },
            ..plan(key.clone())
        },
        Plan {
            picks: vec!["two-picks-ada".into()],
            ..plan(key.clone())
        },
        Plan {
            picks: vec!["two-picks-bo".into(), "two-picks-ada".into()],
            ..plan(key.clone())
        },
    ] {
        assert_ne!(operation(&changed, 3), created, "{changed:?}");
    }
}
