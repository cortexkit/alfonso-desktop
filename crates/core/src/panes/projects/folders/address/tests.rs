use super::*;

#[test]
fn project_folders_address_takes_https_host_port_and_path_exactly_as_typed() {
    for text in [
        "https://example.org/studio/garden.git",
        "https://example.org/garden",
        "https://example.org:8443/studio/garden.git",
        "https://git.example.org/a/b/c/",
        "https://[2001:db8::1]/studio/garden.git",
        "https://[2001:db8::1]:8443/garden",
        "https://example.org/@scope/garden",
        "https://example.org/Studio/Garden%20Notes.git",
    ] {
        let address = check(text).unwrap_or_else(|rule| panic!("{text}: {rule:?}"));
        assert_eq!(address.as_str(), text, "never rewritten");
    }
}

#[test]
fn project_folders_address_refuses_everything_else() {
    let cases: &[(&str, AddressRule)] = &[
        ("", AddressRule::Empty),
        ("https://example.org/gar den", AddressRule::Whitespace),
        (" https://example.org/garden", AddressRule::Whitespace),
        ("https://example.org/garden\n", AddressRule::Whitespace),
        ("https://example.org/gar\u{0}den", AddressRule::Control),
        ("https://example.org/gar\u{85}den", AddressRule::Whitespace),
        ("https://example.org/gar\u{9b}den", AddressRule::Control),
        ("http://example.org/garden", AddressRule::NotHttps),
        ("HTTPS://example.org/garden", AddressRule::NotHttps),
        ("git@example.org:studio/garden.git", AddressRule::NotHttps),
        ("ssh://example.org/garden", AddressRule::NotHttps),
        ("example.org/garden", AddressRule::NotHttps),
        ("https://user@example.org/garden", AddressRule::UserInfo),
        (
            "https://user:secret@example.org/garden",
            AddressRule::UserInfo,
        ),
        ("https://example.org/garden?token=1", AddressRule::Query),
        ("https://example.org/garden?", AddressRule::Query),
        ("https://example.org/garden#main", AddressRule::Fragment),
        ("https://example.org\\garden", AddressRule::Backslash),
        ("https:///garden", AddressRule::Host),
        ("https://exa$mple.org/garden", AddressRule::Host),
        ("https://[2001:db8::1/garden", AddressRule::Host),
        ("https://example.org:/garden", AddressRule::Port),
        ("https://example.org:0/garden", AddressRule::Port),
        ("https://example.org:65536/garden", AddressRule::Port),
        ("https://example.org:84a3/garden", AddressRule::Port),
        ("https://example.org", AddressRule::Path),
        ("https://example.org/", AddressRule::Path),
        ("https://example.org//", AddressRule::Path),
    ];
    for (text, rule) in cases {
        assert_eq!(check(text).map(|_| ()), Err(*rule), "{text:?}");
    }
}

#[test]
fn project_folders_an_address_never_shows_in_a_debug_print() {
    let address = check("https://example.org/studio/garden.git").unwrap();
    let printed = format!("{address:?}");
    assert!(!printed.contains("example"), "{printed}");
    assert_eq!(address.last_segment(), "garden.git");
}
