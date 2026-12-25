use super::*;
use crate::panes::projects::folders::address;

#[test]
fn project_folders_name_rules_take_ordinary_names_as_typed() {
    for name in [
        "garden",
        "Garden Notes",
        "notes.v2",
        "año",
        "CONSOLE",
        "COM10",
        "com0",
        "LPT",
        ".hidden",
        "a..b",
        &"x".repeat(255),
    ] {
        assert_eq!(check(name), Ok(()), "{name:?}");
    }
}

#[test]
fn project_folders_name_rules_refuse_each_case_in_plain_words() {
    let cases: &[(&str, NameRule)] = &[
        ("", NameRule::Empty),
        (" garden", NameRule::EdgeSpace),
        ("garden ", NameRule::EdgeSpace),
        ("\tgarden", NameRule::EdgeSpace),
        ("garden\u{a0}", NameRule::EdgeSpace),
        (".", NameRule::Dots),
        ("..", NameRule::Dots),
        ("gar\u{7}den", NameRule::Control),
        ("gar\u{7f}den", NameRule::Control),
        ("a/b", NameRule::Forbidden),
        ("a\\b", NameRule::Forbidden),
        ("a<b", NameRule::Forbidden),
        ("a>b", NameRule::Forbidden),
        ("a:b", NameRule::Forbidden),
        ("a\"b", NameRule::Forbidden),
        ("a|b", NameRule::Forbidden),
        ("a?b", NameRule::Forbidden),
        ("a*b", NameRule::Forbidden),
        ("garden.", NameRule::TrailingDot),
    ];
    for (name, rule) in cases {
        assert_eq!(check(name), Err(*rule), "{name:?}");
    }
    let long = "é".repeat(128);
    assert_eq!(long.len(), 256, "128 characters of two bytes each");
    assert_eq!(check(&long), Err(NameRule::TooLong));
    assert_eq!(check(&"é".repeat(127)), Ok(()));
}

#[test]
fn project_folders_name_rules_refuse_windows_device_names_in_any_case_and_with_an_extension() {
    let mut reserved = vec!["CON", "PRN", "AUX", "NUL"];
    let numbered: Vec<String> = (1..=9)
        .flat_map(|n| [format!("COM{n}"), format!("LPT{n}")])
        .chain(
            ["\u{b9}", "\u{b2}", "\u{b3}"]
                .into_iter()
                .flat_map(|n| [format!("COM{n}"), format!("LPT{n}")]),
        )
        .collect();
    reserved.extend(numbered.iter().map(String::as_str));
    assert_eq!(reserved.len(), 28);
    for name in reserved {
        for spelled in [
            name.to_owned(),
            name.to_lowercase(),
            format!("{name}.txt"),
            format!("{}.tar.gz", name.to_lowercase()),
            format!("{name} .txt"),
        ] {
            assert_eq!(check(&spelled), Err(NameRule::Reserved), "{spelled:?}");
        }
    }
}

#[test]
fn project_folders_a_refused_name_shows_the_exists_notice_with_its_rule() {
    let note = check(" garden").unwrap_err().note();
    assert_eq!(note.title, "Choose a valid folder name.");
    assert_eq!(
        note.body.as_deref(),
        Some("The name can\u{2019}t start or end with a space.")
    );
    assert!(note.warning);
    for rule in [
        NameRule::Empty,
        NameRule::EdgeSpace,
        NameRule::TooLong,
        NameRule::Dots,
        NameRule::Control,
        NameRule::Forbidden,
        NameRule::TrailingDot,
        NameRule::Reserved,
    ] {
        assert_eq!(rule.note().title, INVALID);
        assert!(!rule.words().is_empty());
    }
}

#[test]
fn project_folders_a_name_is_suggested_from_a_repository_or_an_address() {
    assert_eq!(
        from_repository("studio-labs/garden").as_deref(),
        Some("garden")
    );
    assert_eq!(from_repository("studio-labs/con"), None, "reserved");
    assert_eq!(from_repository("garden"), None, "not owner/name");
    let address = |text| address::check(text).unwrap();
    assert_eq!(
        from_address(&address("https://example.org/studio/garden.git")).as_deref(),
        Some("garden")
    );
    assert_eq!(
        from_address(&address("https://example.org/studio/garden/")).as_deref(),
        Some("garden")
    );
    assert_eq!(
        from_address(&address("https://example.org:8443/garden")).as_deref(),
        Some("garden")
    );
    assert_eq!(from_address(&address("https://example.org/.git")), None);
    assert_eq!(from_address(&address("https://example.org/aux.git")), None);
}

#[test]
fn project_folders_a_suggestion_never_replaces_a_name_the_person_typed() {
    let mut field = NameField::default();
    field.suggest(from_repository("studio-labs/garden"));
    assert_eq!(field.text(), "garden");
    field.suggest(from_repository("studio-labs/seeds"));
    assert_eq!(field.text(), "seeds", "still the suggestion: it follows");
    field.edit("my seeds");
    field.suggest(from_repository("studio-labs/tools"));
    assert_eq!(field.text(), "my seeds", "an edited name stays");
    field.edit("");
    field.suggest(from_repository("studio-labs/tools"));
    assert_eq!(field.text(), "tools", "an emptied field takes it again");
    field.suggest(from_repository("studio-labs/nul"));
    assert_eq!(field.text(), "", "a refused suggestion leaves it empty");
}

#[test]
fn project_folders_a_name_is_never_trimmed() {
    let mut field = NameField::default();
    field.edit(" garden ");
    assert_eq!(field.text(), " garden ");
    assert_eq!(field.check(), Err(NameRule::EdgeSpace));
}
