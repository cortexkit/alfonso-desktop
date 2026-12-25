use serde_json::json;

use super::*;
use crate::wire::connectors::decode_list;

/// The rule's own examples: the sanitized host, a dash, and the first
/// eight hex digits of the SHA-256 of the address exactly as written.
#[test]
fn a_new_id_is_the_host_and_the_digest_of_the_whole_address() {
    let id = |address: &str| new_id(address).expect("an id");
    let digest = |address: &str| hex::encode(&Sha256::digest(address.as_bytes())[..4]);
    // Worked out apart from this code, with `shasum -a 256`.
    assert_eq!(
        id("https://Mcp.example.com/team-a"),
        "oauth:mcp:mcp.example.com-5b81bd10"
    );
    assert_eq!(
        id("https://Mcp.example.com/team-b"),
        "oauth:mcp:mcp.example.com-e6c08829"
    );
    assert_eq!(
        id("https://mcp.example.com/team-b"),
        "oauth:mcp:mcp.example.com-f8c27520"
    );
    assert_eq!(
        id("https://Mcp.example.com/team-b/"),
        "oauth:mcp:mcp.example.com-5d93b7b4"
    );
    // Case, a final slash or the path change only the digits, never the
    // host's part, and each address keeps its own id.
    let same_host = [
        "https://Mcp.example.com/team-b",
        "https://mcp.example.com/team-b",
        "https://Mcp.example.com/team-b/",
        "https://Mcp.example.com/team-a",
    ];
    let ids: Vec<String> = same_host.iter().map(|address| id(address)).collect();
    for (address, id) in same_host.iter().zip(&ids) {
        assert_eq!(
            id,
            &format!("oauth:mcp:mcp.example.com-{}", digest(address))
        );
    }
    let mut distinct = ids.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), same_host.len());
    // Nothing but letters, digits, `.`, `_` and `-` stays in the host's part.
    assert_eq!(
        id("http://[::1]:8080/mcp"),
        format!("oauth:mcp:---1--{}", digest("http://[::1]:8080/mcp"))
    );
    assert_eq!(
        id("https://xn--bcher-kva.example/mcp"),
        format!(
            "oauth:mcp:xn--bcher-kva.example-{}",
            digest("https://xn--bcher-kva.example/mcp")
        )
    );
    // The host's part keeps its first 55 bytes.
    let host = format!("{}.example", "a".repeat(60));
    let address = format!("https://{host}/mcp");
    assert_eq!(
        id(&address),
        format!("oauth:mcp:{}-{}", &host[..55], digest(&address))
    );
    assert_eq!(id(&address).len(), ID_PREFIX.len() + 55 + 1 + 8);
}

#[test]
fn only_a_whole_secure_or_loopback_address_without_a_fragment_or_user_is_admissible() {
    for address in [
        "https://Mcp.example.com/team-a",
        "https://mcp.example.com",
        "https://mcp.example.com/team/?a=b",
        "http://127.0.0.1:8080/mcp",
        "http://127.7.0.1/mcp",
        "http://[::1]/mcp",
        "http://localhost:3000/mcp",
    ] {
        assert!(admissible(address), "{address}");
        assert!(new_id(address).is_some(), "{address}");
    }
    for address in [
        // As the vault refuses them in its recorded replies.
        "http://mcp.example.test/team/mcp",
        "https://mcp.example.test/team/mcp#fragment",
        "https://mcp.example.test/team/mcp#",
        // No user or password, not even an empty one.
        "https://user:secret@mcp.example.com/mcp",
        "https://user@mcp.example.com/mcp",
        "https://@mcp.example.com/mcp",
        // Never trimmed or mended into an address.
        " https://mcp.example.com/mcp",
        "https://mcp.example.com/mcp ",
        "https://mcp.example.com/a b",
        "https://mcp.example.com/a\tb",
        "https://mcp.example.com/a\u{7}b",
        "https://mcp.example.com/\u{202e}pcm",
        "HTTPS://mcp.example.com/mcp",
        "https:mcp.example.com/mcp",
        "https:\\\\mcp.example.com/mcp",
        "ftp://mcp.example.com/mcp",
        "mcp.example.com/mcp",
        "",
    ] {
        assert!(!admissible(address), "{address:?}");
        assert_eq!(new_id(address), None, "{address:?}");
    }
}

#[test]
fn an_address_shows_unless_it_holds_a_user_or_a_character_that_hides_what_it_is() {
    for address in [
        "https://Mcp.example.com/team-a",
        "http://mcp.example.test/team/mcp",
        "https://mcp.example.test/team/mcp#fragment",
        "https://mcp.example.com/a b",
        "https://mcp.example.com/path@here",
    ] {
        assert!(displayable(address), "{address}");
    }
    for address in [
        "https://user:secret@mcp.example.com/mcp",
        "https://@mcp.example.com/mcp",
        "user:secret@mcp.example.com",
        "https://mcp.example.com/a\nb",
        "https://mcp.example.com/a\u{7}b",
        "https://mcp.example.com/\u{202e}pcm",
        "https://mcp.example.com/\u{2066}x",
    ] {
        assert!(!displayable(address), "{address:?}");
    }
}

fn listed() -> Vec<Connector> {
    let pack: serde_json::Value =
        serde_json::from_slice(fixture_bytes!("desktop-mcp-signin-v1/cases.json")).unwrap();
    let body = pack["cases"]["list_connectors_after_notice"]["replies"][0]["body_utf8"]
        .as_str()
        .unwrap();
    decode_list(body.as_bytes()).unwrap()
}

/// The vault's recorded list: its two generic records carry no provider
/// and are known by their ids; the hosted Notion row has a catalog address
/// but is an ordinary sign-in, and so is the Claude row with none.
#[test]
fn the_recorded_generic_records_are_told_apart_by_their_ids_and_keep_their_addresses() {
    let rows = listed();
    assert_eq!(
        rows.iter().map(stored).collect::<Vec<_>>(),
        [
            Stored::Ordinary,
            Stored::Server {
                resource: "https://mcp.example.test/team/mcp"
            },
            Stored::Server {
                resource: "https://mcp.example.test/personal/mcp"
            },
            Stored::Ordinary,
        ]
    );
    assert_eq!(rows[1].provider, None);
    assert_eq!(
        rows[3].resource.as_deref(),
        Some("https://mcp.notion.com/mcp")
    );
    assert_eq!(rows[0].resource, None);
}

#[test]
fn a_generic_record_without_a_usable_address_or_with_facts_that_disagree_is_unusable() {
    let base = || listed().remove(1);
    let with = |change: fn(&mut Connector)| {
        let mut row = base();
        change(&mut row);
        row
    };
    for row in [
        with(|row| row.resource = None),
        with(|row| row.resource = Some("http://mcp.example.test/team/mcp".into())),
        with(|row| row.resource = Some("https://mcp.example.test/team/mcp#x".into())),
        with(|row| row.provider = Some("notion".into())),
        with(|row| row.kind = Kind::ApiKey),
        with(|row| {
            row.id = "oauth:other".into();
            row.provider = Some(PROVIDER.into());
        }),
    ] {
        assert_eq!(stored(&row), Stored::Unusable, "{:?}", row.id);
    }
    // The provider may be named too, when it agrees.
    assert_eq!(
        stored(&with(|row| row.provider = Some(PROVIDER.into()))),
        Stored::Server {
            resource: "https://mcp.example.test/team/mcp"
        }
    );
    // A hosted provider's row with a catalog address stays ordinary.
    let hosted: Connector = serde_json::from_value(json!({
        "id": "oauth:notion", "incarnation": "1", "kind": "account", "name": "Notion",
        "provider": "notion", "resource": "https://mcp.notion.com/mcp",
        "status": {"state": "ok"}, "setup": [], "permissions": []
    }))
    .unwrap();
    assert_eq!(stored(&hosted), Stored::Ordinary);
}
