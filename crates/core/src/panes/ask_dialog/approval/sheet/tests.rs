use super::*;
use crate::wire::consent::{self, Change, Compared, Input};
use serde_json::Value;

mod left_out;

fn read(bytes: &[u8]) -> Card {
    consent::card(&serde_json::from_slice(bytes).unwrap()).unwrap()
}

fn view<'a>(card: &'a Card, ask: &'a Ask, folds: &Folds) -> Sheet<'a> {
    view_at(card, ask, folds, 0)
}

fn view_at<'a>(card: &'a Card, ask: &'a Ask, folds: &Folds, now: i64) -> Sheet<'a> {
    view_lines(card, ask, folds, now, &|_| 1)
}

/// The sheet with a headline that `lines` measures, as the window would.
fn view_lines<'a>(
    card: &'a Card,
    ask: &'a Ask,
    folds: &Folds,
    now: i64,
    lines: &dyn Fn(&str) -> usize,
) -> Sheet<'a> {
    view_with_danger(card, ask, folds, now, lines, false)
}

pub(super) fn view_with_danger<'a>(
    card: &'a Card,
    ask: &'a Ask,
    folds: &Folds,
    now: i64,
    lines: &dyn Fn(&str) -> usize,
    danger_open: bool,
) -> Sheet<'a> {
    // The plan borrows the card, not the temporary control state.
    show(
        Some(card),
        ask,
        Some("Maple"),
        State {
            now,
            clock: Default::default(),
            folds,
            vault: &grants::VaultChoices::at(ask, now),
            vault_stop: None,
            hide_decline: false,
            armed: None,
            sending: None,
            can_act: true,
            danger_open,
            secret_field: true,
            notice: None,
            computer: None,
            connect_here: true,
            settings_here: false,
            picks: None,
            flow_keys: None,
            headline_lines: lines,
        },
    )
}

fn browser_permission() -> Card {
    let list: serde_json::Value =
        serde_json::from_slice(fixture_bytes!("consent-phone-v1/other-list-pending.json")).unwrap();
    consent::card(&list["result"]["records"][2]).unwrap()
}

fn labels<'a>(facts: &[&'a (String, String)]) -> Vec<&'a str> {
    facts.iter().map(|(label, _)| label.as_str()).collect()
}

#[test]
fn new_flow_has_ordered_facts_and_separately_folded_dry_run_and_source() {
    let card = read(fixture_bytes!(
        "basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json"
    ));
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    assert_eq!(sheet.question.title, Some("New flow"));
    assert!(matches!(
        &sheet.sections[..],
        [
            Section::Capabilities(..),
            Section::Text {
                fold: Some(TextFold {
                    limit: Some(4),
                    label: "Show all"
                }),
                ..
            }
        ]
    ));
    let details = sheet.details.unwrap();
    assert!(!details.open);
    assert!(sheet.question.target.is_none());
    assert_eq!(details.target, Some(("sample-queue v1", Some("flow"))));
    assert_eq!(labels(&details.in_sight), ["Flow", "Author"]);
    assert_eq!(labels(&details.facts), ["Code hash", "Version"]);
    assert!(matches!(
        details.dry_run,
        Some(Disclosure {
            open: false,
            content: DryRun::Structured { .. },
            ..
        })
    ));
    let source = details.source.unwrap();
    assert!(!source.open);
    assert_eq!(source.label, "Source (JavaScript)");
    assert_eq!(source.content.text, "return 1;");
}

#[test]
fn the_vault_declared_flow_keeps_its_corrected_words_and_fact_rows() {
    let book: Value = serde_json::from_slice(fixture_bytes!(
        "flow-install-grants-v1.4/vault-declared.json"
    ))
    .unwrap();
    let served = &book["routes"]["local-desktop"]["get"]["reply"]["result"];
    let card = consent::card(served).unwrap();
    let facts: Vec<(String, String)> = vec![
        (
            "Code hash".into(),
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into(),
        ),
        ("Flow".into(), "daily-fetch".into()),
        ("Version".into(), "7".into()),
        ("Author".into(), "Sample Agent (verified)".into()),
    ];
    let capabilities: Vec<(String, String)> = vec![
        ("Runs".into(), "Every hour".into()),
        ("Can read".into(), "Nothing".into()),
        ("Can change".into(), "Nothing".into()),
        ("Reaches the web".into(), "api.example.test (GET)".into()),
        (
            "Uses secrets".into(),
            "release-key for api.example.test".into(),
        ),
        ("Notifies".into(), "Nothing".into()),
    ];
    assert_eq!(card.title, "New flow");
    assert_eq!(card.prompt, "Install daily fetch?");
    assert_eq!(card.facts, facts);
    assert_eq!(card.capabilities, capabilities);
}

#[test]
fn the_mixed_vault_batch_reads_a_provider_secret_without_manifest_aliases() {
    let book: Value = serde_json::from_slice(fixture_bytes!(
        "flow-install-grants-v1.4/vault-mixed-flow-and-connection-batch.json"
    ))
    .unwrap();
    let served = &book["routes"]["local-desktop"]["get"]["reply"]["result"];
    // Since v1.4 the batch card names its flow and derives its web and
    // secret rows from the manifest, as the declared card does.
    let whole = consent::card(served).unwrap();
    assert_eq!(whole.prompt, "Install weekly report?");
    let capability = |label: &str| {
        whole
            .capabilities
            .iter()
            .find(|(name, _)| name == label)
            .map(|(_, value)| value.clone())
    };
    assert_eq!(
        capability("Reaches the web").as_deref(),
        Some("api.anthropic.com (GET)\napi.openai.com (GET)")
    );
    assert_eq!(
        capability("Uses secrets").as_deref(),
        Some(
            "anthropic provider for api.anthropic.com\nfetch-key (credential apikey:openai) for api.openai.com"
        )
    );
    let manifest: Value =
        serde_json::from_str(served["flowInstall"]["manifest_json"].as_str().unwrap()).unwrap();
    let provider = &manifest["secrets"][1];
    assert_eq!(
        provider,
        &serde_json::json!({
            "methods": ["GET"],
            "provider": "anthropic",
            "target": {"host": "api.anthropic.com", "path": "/v1", "scheme": "https"},
        })
    );
    assert!(provider.get("connect_ref").is_none());
    assert!(provider.get("name").is_none());

    // The grant carrier has its own renderer replay. The vault statement
    // reader accepts statement entries, so isolate the recorded connection
    // statement before building its card, as the existing statement replays do.
    let mut statement_card = served.clone();
    let statements: Vec<_> = served["flowInstall"]["secrets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry.get("statement_b64url").is_some())
        .cloned()
        .collect();
    assert_eq!(statements.len(), 1);
    statement_card["flowInstall"]["secrets"] = Value::Array(statements);
    let card = consent::card(&statement_card).unwrap();
    assert!(matches!(
        &card.vault,
        Some(Ok(crate::wire::vault_cards::VaultCard::FlowSecrets { items, .. }))
            if items.len() == 1
    ));
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    let rows: Vec<_> = sheet
        .sections
        .iter()
        .filter_map(|section| match section {
            Section::Connect(needs) => Some(needs),
            _ => None,
        })
        .collect();
    assert_eq!(rows.len(), 1);
    // The manifest declares the provider and its use. Its signed vault
    // statement supplies the reference under which the person connects it.
    assert_eq!(
        rows[0].as_slice(),
        [crate::connect::Need {
            provider: "anthropic".into(),
            connect_ref: "new-key".into(),
            resource: None,
        }]
    );
}

#[test]
fn an_update_draws_its_comparison_instead_of_the_author_changes() {
    let card = read(fixture_bytes!(
        "basal-flow-install-cards-served-v1.2/agent-update-v2-desktop-get.json"
    ));
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    let Section::Comparison { caption, rows, .. } = &sheet.sections[0] else {
        panic!("missing comparison")
    };
    assert_eq!(*caption, "What changed");
    assert!(!rows.is_empty());
    assert_eq!(
        sheet
            .sections
            .iter()
            .filter(|section| matches!(section, Section::Text { .. }))
            .count(),
        1
    );
}

/// Basal captured filing requests, not desktop replies. Copy just `capabilities`
/// or `comparison` onto an existing desktop card. The paired requests and
/// replies in `basal-flow-install-cards-served-v1.2` show that Cingulate passes
/// those members through; the test keeps the rest of the reply intact.
fn read_basal_grant_rows(mut served_card: Value, capture: &[u8], member: &str) -> Card {
    let request: Value = serde_json::from_slice(capture).unwrap();
    assert_eq!(request["provider"], "cingulate");
    assert_eq!(request["method"], "consent.request");
    served_card[member] = request["params"]
        .get(member)
        .unwrap_or_else(|| panic!("the filing request has no {member}"))
        .clone();
    consent::card(&served_card).unwrap()
}

#[test]
fn basals_builtin_grants_keep_hosts_methods_roots_and_secret_names() {
    let install: Value = serde_json::from_slice(fixture_bytes!(
        "basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json"
    ))
    .unwrap();
    // The desktop list captured in development includes a flow install that
    // needs separate secret approvals. Use that card to test its grant rows.
    let list: Value = serde_json::from_slice(fixture_bytes!(
        "basal-flow-install-cards-served-v1.2/desktop-list-pending.json"
    ))
    .unwrap();
    let vault_install = list["result"]["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|card| card["flowInstall"].get("secrets").is_some())
        .expect("a served flow install that needs secrets");

    let cases = [
        (
            "net",
            fixture_bytes!("basal-flow-install-cards-v1.8/net.json").as_slice(),
            &install["result"],
            [
                ("Runs", "Every hour"),
                ("Can read", "Nothing"),
                ("Can change", "Nothing"),
                ("Reaches the web", "github.com (GET, HEAD)"),
                ("Notifies", "Nothing"),
            ]
            .as_slice(),
        ),
        (
            "fs-read-write",
            fixture_bytes!("basal-flow-install-cards-v1.8/fs-read-write.json").as_slice(),
            &install["result"],
            [
                ("Runs", "Every hour"),
                ("Can read", "Files under ~"),
                ("Can change", "Files under ~"),
                ("Notifies", "Nothing"),
            ]
            .as_slice(),
        ),
        (
            "git-read",
            fixture_bytes!("basal-flow-install-cards-v1.8/git-read.json").as_slice(),
            &install["result"],
            [
                ("Runs", "Every hour"),
                ("Can read", "Git repository at ~"),
                ("Can change", "Nothing"),
                ("Notifies", "Nothing"),
            ]
            .as_slice(),
        ),
        (
            "secret",
            fixture_bytes!("basal-flow-install-cards-v1.8/secret.json").as_slice(),
            vault_install,
            [
                ("Runs", "Every hour"),
                ("Can read", "Nothing"),
                ("Can change", "Nothing"),
                ("Reaches the web", "service.test (GET)"),
                (
                    "Uses secrets",
                    "inventory-token for service.test\nstatus-token for service.test",
                ),
                ("Notifies", "Nothing"),
            ]
            .as_slice(),
        ),
    ];
    for (name, capture, host, expected) in cases {
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|&(label, value)| (label.into(), value.into()))
            .collect();
        let card = read_basal_grant_rows(host.clone(), capture, "capabilities");
        assert_eq!(
            card.capabilities, expected,
            "{name}: decoded capability rows"
        );

        let ask = crate::live::tests_approval(&card);
        let sheet = view_at(&card, &ask, &Folds::default(), card.created_at);
        let Some(Section::Capabilities(caption, rows)) = sheet.sections.first() else {
            panic!("{name}: missing capability section");
        };
        assert_eq!(*caption, "What it can do", "{name}");
        assert_eq!(*rows, expected, "{name}: capability rows on the sheet");
    }
}

#[test]
fn basals_builtin_grants_update_shows_removed_and_added_web_targets() {
    let update: Value = serde_json::from_slice(fixture_bytes!(
        "basal-flow-install-cards-served-v1.2/agent-update-v2-desktop-get.json"
    ))
    .unwrap();
    let card = read_basal_grant_rows(
        update["result"].clone(),
        fixture_bytes!("basal-flow-install-cards-v1.8/net-update-v2.json"),
        "comparison",
    );
    assert_eq!(
        card.comparison,
        Some(Comparison {
            against: "version 1, which you approved".into(),
            note: Some("Uses the API host for release notes.".into()),
            rows: vec![
                Compared {
                    label: "Reaches the web".into(),
                    change: Change::Removed("github.com (GET, HEAD)".into()),
                },
                Compared {
                    label: "Reaches the web".into(),
                    change: Change::Added("api.github.com (GET)".into()),
                },
            ],
        })
    );

    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    let Some(Section::Comparison {
        caption,
        rows,
        note,
        otherwise,
    }) = sheet.sections.first()
    else {
        panic!("missing web target comparison");
    };
    assert_eq!(*caption, "What changed");
    assert_eq!(*note, Some("Uses the API host for release notes."));
    assert_eq!(
        otherwise,
        "Everything else is the same as version 1, which you approved."
    );
    let words: Vec<_> = rows
        .iter()
        .map(|row| {
            (
                row.parts
                    .iter()
                    .map(|(words, _)| words.as_str())
                    .collect::<String>(),
                row.spoken.as_str(),
            )
        })
        .collect();
    assert_eq!(
        words,
        [
            (
                "Reaches the web: − github.com (GET, HEAD)".to_owned(),
                "Reaches the web: removed github.com (GET, HEAD)",
            ),
            (
                "Reaches the web: + api.github.com (GET)".to_owned(),
                "Reaches the web: added api.github.com (GET)",
            ),
        ]
    );
}

#[test]
fn permission_has_no_title_and_places_the_target_and_module_before_its_facts() {
    let mut card = consent::tests::app_control_card();
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    assert_eq!(sheet.question.title, None);
    // The question names the app already.
    assert_eq!(sheet.question.target, None);
    card.prompt = "May Cedar read and act there?".into();
    let sheet = view(&card, &ask, &Folds::default());
    assert_eq!(sheet.question.target, Some(("Editor".into(), Some("app"))));
    assert_eq!(
        sheet.question.module.as_deref(),
        Some("From Browser and Computer Use")
    );
    assert_eq!(sheet.asker, "One of Maple’s workers asks");
    assert!(sheet.details.is_none());
    let browser = browser_permission();
    let ask = crate::live::tests_approval(&browser);
    let details = view(&browser, &ask, &Folds::default()).details.unwrap();
    assert_eq!(details.in_sight[0].0, "Origin");
    assert!(details.facts.is_empty());
}

/// Cingulate's browser consent card, an ordinary card, with a dry run and
/// its source. No ordinary card in the sample replies under fixtures/
/// carries either, so both are set here.
#[test]
fn an_ordinary_card_shows_its_dry_run_folded_after_its_first_lines_and_its_source_in_details() {
    let mut card = browser_permission();
    card.dry_run = Some(DryRun::Structured {
        summary: "Reading the page in a private tab worked.".into(),
        would: vec!["Would read the page's text".into()],
        problems: vec!["The page asked to show notifications".into()],
    });
    card.source = Some(Source {
        language: Some("python".into()),
        text: "print(page.text)".into(),
    });
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    let runs: Vec<_> = sheet
        .sections
        .iter()
        .filter_map(|section| match section {
            Section::DryRun {
                caption,
                content,
                fold,
            } => Some((*caption, *content, fold.limit, fold.label)),
            _ => None,
        })
        .collect();
    assert_eq!(
        runs,
        [(DRY_RUN, card.dry_run.as_ref().unwrap(), Some(4), "Show all")],
        "the dry run is one section among the card's sections, folded after its first lines"
    );
    let all = view(
        &card,
        &ask,
        &Folds {
            dry_run_all: true,
            ..Folds::default()
        },
    );
    assert!(all.sections.iter().any(|section| matches!(
        section,
        Section::DryRun {
            fold: TextFold {
                limit: None,
                label: "Show less"
            },
            ..
        }
    )));
    let details = sheet.details.unwrap();
    assert!(
        details.dry_run.is_none(),
        "the open dry run is not repeated in Details"
    );
    let source = details.source.expect("the source folded in Details");
    assert!(!source.open);
    assert_eq!(source.label, "Source (Python)");
    assert_eq!(source.content.text, "print(page.text)");
    assert_eq!(details.in_sight[0].0, "Origin");
}

/// A source alone is enough to give an ordinary card with no facts its
/// Details, and a dry run served as one sentence is still shown open.
#[test]
fn an_ordinary_card_without_facts_offers_its_source_and_a_plain_dry_run() {
    let mut card = consent::tests::app_control_card();
    card.source = Some(Source {
        language: None,
        text: "open -a Editor".into(),
    });
    card.dry_run = Some(DryRun::Text("Editor opened and closed again.".into()));
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    assert!(sheet.sections.iter().any(|section| matches!(
        section,
        Section::DryRun {
            content: DryRun::Text(words),
            ..
        } if words == "Editor opened and closed again."
    )));
    let details = sheet.details.expect("Details for the source");
    assert_eq!(details.source.unwrap().label, "Source");
    assert!(details.facts.is_empty() && details.dry_run.is_none());
}

#[test]
fn typed_card_has_a_caption_and_its_field_in_the_foot() {
    let card = consent::tests::sudo_password_card();
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    assert_eq!(sheet.question.title, Some(card.title.as_str()));
    assert_eq!(sheet.question.prompt, card.prompt);
    assert_eq!(sheet.foot.field, Some("Sudo password"));
}

/// The recorded cards that ask for a password, a passphrase or a sign-in for
/// a command: what the answer turns on stands in sight, the command first,
/// and nothing is folded away.
#[test]
fn a_card_for_a_command_shows_the_command_first_and_folds_nothing_away() {
    let cards: [(&str, &[u8], &[&str]); 4] = [
        (
            "/usr/bin/sudo -S -k -- id",
            fixture_bytes!("local-secret-cards-served-v1.3/sudo-typed-desktop-get-pending.json"),
            &[
                "Folder",
                "The Fonso says",
                "The Fonso expects",
                "The Fonso says it can be undone",
            ],
        ),
        (
            "ssh alice@example.test",
            fixture_bytes!(
                "local-secret-cards-served-v1.3/ssh-passphrase-desktop-get-pending.json"
            ),
            &["Folder"],
        ),
        (
            "ssh alice@example.test",
            fixture_bytes!("local-secret-cards-served-v1.3/ssh-agent-desktop-get-pending.json"),
            &["What it allows", "Folder"],
        ),
        (
            "git-remote-https origin https://example.test/org/repo.git",
            fixture_bytes!("local-secret-cards-served-v1.3/git-push-desktop-get-pending.json"),
            &["How it works", "Folder", "The Fonso says"],
        ),
    ];
    for (command, bytes, rest) in cards {
        let card = read(bytes);
        let ask = crate::live::tests_approval(&card);
        let details = view(&card, &ask, &Folds::default()).details.unwrap();
        assert_eq!(details.in_sight[0], &(COMMAND.into(), command.into()));
        assert_eq!(labels(&details.in_sight[1..]), rest, "{command}");
        assert!(details.facts.is_empty() && details.source.is_none());
    }
}

/// What a Fonso left empty has no heading; the card's other rows stay.
#[test]
fn a_fonsos_empty_words_have_no_heading() {
    let bytes =
        fixture_bytes!("local-secret-cards-served-v1.3/sudo-typed-desktop-get-pending.json");
    let text = std::str::from_utf8(bytes).unwrap();
    let said = r#""label":"The Fonso expects","value":"The fake change succeeds""#;
    assert_eq!(text.matches(said).count(), 1);
    let empty = text.replace(said, r#""label":"The Fonso expects","value":" ""#);
    let card = read(empty.as_bytes());
    let ask = crate::live::tests_approval(&card);
    let details = view(&card, &ask, &Folds::default()).details.unwrap();
    assert_eq!(
        labels(&details.in_sight[1..]),
        [
            "Folder",
            "The Fonso says",
            "The Fonso says it can be undone"
        ]
    );
}

/// Only a hash, a version and a moment are folded away, by what they are and
/// not by what a module calls them.
#[test]
fn a_fact_is_folded_away_by_its_value_and_never_by_its_label() {
    let folded = |label: &str, value: &str| only_names(&(label.into(), value.into()));
    for (label, value) in [
        (
            "Code hash",
            "573f4326786897de505ecf9557d8622f1cad3c6e3fe0a27083ba17064739f2eb",
        ),
        ("Version", "4"),
        ("Disabled at", "2026-05-01 00:00 UTC"),
        ("Run", "2026-05-01T00:00:00Z"),
    ] {
        assert!(folded(label, value), "{label}: {value}");
    }
    for (label, value) in [
        ("Code hash", "rm -rf /example"),
        ("Version", "rm -rf /example"),
        ("Run", "make install"),
        (
            "Disabled at",
            "2026-05-01, after which every Fonso may read it",
        ),
        ("Port", "22"),
        ("Maximum cost", "$1.68"),
        ("Ops", ""),
    ] {
        assert!(!folded(label, value), "{label}: {value}");
    }
}

#[test]
fn unreadable_input_has_no_grant_or_field() {
    let mut card = consent::tests::sudo_password_card();
    card.inputs = vec![Input::Unsupported];
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    assert!(matches!(
        &sheet.sections[..],
        [Section::Unreadable(UNSUPPORTED)]
    ));
    assert_eq!(sheet.foot.field, None);
    assert_eq!(sheet.foot.ordinary.len(), 1);
    assert!(matches!(sheet.foot.ordinary[0].effect, Effect::Decline));
}

#[test]
fn an_informational_card_starts_with_details_open() {
    let mut card = browser_permission();
    card.options.clear();
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    assert!(sheet.details.unwrap().open);
    assert!(sheet.foot.ordinary.is_empty());
}

#[test]
fn secrets_are_inline_and_all_expired_leaves_only_decline() {
    let card = read(fixture_bytes!(
        "cingulate-secret-use-approval-v1/batch-phone-get.json"
    ));
    let mut ask = crate::live::tests_approval(&card);
    let items = &mut ask.vault.as_mut().unwrap().items;
    items[0].expires_at = 10;
    items[1].expires_at = 20;
    let sheet = view_at(&card, &ask, &Folds::default(), 10);
    assert!(sheet.details.is_none());
    assert!(matches!(
        &sheet.sections[..],
        [
            Section::Request {
                expired: true,
                switch: Some(false),
                ..
            },
            Section::Request {
                expired: false,
                switch: Some(true),
                ..
            }
        ]
    ));
    let expired = view_at(&card, &ask, &Folds::default(), 20);
    assert_eq!(expired.foot.ordinary.len(), 1);
    assert!(matches!(expired.foot.ordinary[0].effect, Effect::Decline));
}

/// A flow card whose every vault statement names a provider to connect
/// reads as what it can do, the Connect rows, what it does, and its
/// Details, with no request blocks and no paragraph about
/// secrets.
#[test]
fn a_card_that_only_connects_shows_its_rows_and_no_requests() {
    let card = crate::connect::test_data::flow_card(
        &[("appstoreconnect", "r"), ("notion", "r"), ("linear", "r")],
        1_700_000_000_000,
    );
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    let [
        Section::Capabilities(..),
        Section::Connect(needs),
        Section::Text { .. },
    ] = &sheet.sections[..]
    else {
        panic!("capabilities, the rows, then what it does");
    };
    assert_eq!(
        needs
            .iter()
            .map(|n| n.provider.as_str())
            .collect::<Vec<_>>(),
        ["appstoreconnect", "notion", "linear"]
    );
    assert!(sheet.details.is_some());
    assert_eq!(sheet.question.explanation, None);
}

/// A statement naming a stored key keeps its request block and the
/// paragraph; a connect statement on the same card is a row.
#[test]
fn a_stored_key_beside_a_need_keeps_its_request() {
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;

    let pinned: serde_json::Value = serde_json::from_slice(fixture_bytes!(
        "secret-flow-credential-v1/secret-flow-credential-v1.json"
    ))
    .unwrap();
    let bytes = |at: usize| -> Vec<u8> {
        let hex = pinned["vectors"][at]["statement_jcs_hex"].as_str().unwrap();
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    };
    let mut json = serde_json::from_slice::<serde_json::Value>(fixture_bytes!(
        "basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json"
    ))
    .unwrap()["result"]
        .clone();
    let statement: serde_json::Value = serde_json::from_slice(&bytes(0)).unwrap();
    json["flowInstall"]["flow_identity"] = statement["flow"].clone();
    json["flowInstall"]["secrets"] = serde_json::json!([
        {"request_id": "01HF7YAT000000000000000001", "statement_b64url": URL_SAFE_NO_PAD.encode(bytes(0))},
        {"request_id": "01HF7YAT000000000000000002", "statement_b64url": URL_SAFE_NO_PAD.encode(bytes(1))},
    ]);
    json["expiresAtMs"] = statement["request_expires_at_ms"].clone();
    let card = consent::card(&json).unwrap();
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    let requests: Vec<_> = sheet
        .sections
        .iter()
        .filter_map(|section| match section {
            Section::Request { caption, item, .. } => Some((caption.clone(), item)),
            _ => None,
        })
        .collect();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].0, None, "one request: no \"Request 1 of 1\"");
    assert_eq!(
        requests[0].1.secret,
        Some(("crash-key".into(), "Key: release".into()))
    );
    assert!(
        sheet
            .sections
            .iter()
            .any(|s| matches!(s, Section::Connect(n) if n.len() == 1))
    );
    assert!(sheet.question.explanation.is_some());
    let details = sheet.details.expect("what is installed, and whose it is");
    assert_eq!(labels(&details.in_sight), ["Flow", "Author"]);
}

/// The pinned browser card, which carries a short preview, with its preview
/// text replaced when one is given.
fn previewed(text: Option<String>) -> Card {
    let mut card = browser_permission();
    if let Some(text) = text {
        card.preview.as_mut().unwrap().text = text;
    }
    card
}

fn preview_section<'a>(sheet: &'a Sheet<'_>) -> (&'a str, &'a str) {
    let [Section::Preview { caption, text }] = &sheet.sections[..] else {
        panic!("the preview should be the card's one section");
    };
    (caption, text)
}

/// Allowing the card sends this text, so none of it is folded away.
#[test]
fn what_a_card_will_send_shows_whole_however_long_it_is() {
    let long = "word ".repeat(1000);
    for (text, shown) in [
        (None, "Documentation index"),
        (Some(long.clone()), long.as_str()),
    ] {
        let card = previewed(text);
        let ask = crate::live::tests_approval(&card);
        let sheet = view(&card, &ask, &Folds::default());
        assert_eq!(preview_section(&sheet), ("Page preview", shown));
        assert!(
            sheet.details.unwrap().preview.is_none(),
            "a plain card shows its preview above the answers, not again in Details"
        );
    }
}

/// A package card is laid out in sections; like the phone, it keeps its
/// preview whole in Details instead of above the answers.
#[test]
fn a_package_card_keeps_its_preview_whole_in_details() {
    let answered: serde_json::Value =
        serde_json::from_slice(fixture_bytes!("consent-phone-v1/answer-success.json")).unwrap();
    let card = consent::card(&answered["result"]["elicitation"]).unwrap();
    assert_eq!(card.kind, "package");
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    assert!(
        !sheet
            .sections
            .iter()
            .any(|section| matches!(section, Section::Preview { .. }))
    );
    let preview = sheet.details.unwrap().preview.unwrap();
    assert_eq!(preview.label, "Summary and package source");
    assert!(
        preview
            .text
            .ends_with("Flow source:\n// package script bytes\n")
    );
}

#[test]
fn silence_line_uses_served_text_instead_of_the_default() {
    let reply: serde_json::Value = serde_json::from_slice(fixture_bytes!(
        "consent-card-no-answer-v1/operator-get-reply.json"
    ))
    .unwrap();
    let words = reply["result"]["noAnswer"]
        .as_str()
        .expect("the served silence line");
    let card = consent::card(&reply).unwrap();
    let ask = crate::live::tests_approval(&card);
    assert_eq!(ask.default.as_deref(), Some("Keep disabled"));
    let sheet = view(&card, &ask, &Folds::default());
    assert_eq!(
        sheet.foot.no_answer.as_deref(),
        Some(words),
        "the served silence line replaces the default, without an app prefix"
    );
}

#[test]
fn silence_line_keeps_the_default_on_an_ordinary_card() {
    let card = browser_permission();
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    assert_eq!(
        sheet.foot.no_answer.as_deref(),
        Some("If you don’t answer: Not now"),
        "without served wording, an ordinary card still shows its default"
    );
}

#[test]
fn silence_line_keeps_the_default_on_reconcile() {
    let card = read(fixture_bytes!(
        "flow-decision-phone-v1/decision-reconcile-phone-get.json"
    ));
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    assert_eq!(
        sheet.foot.no_answer.as_deref(),
        Some("If you don’t answer: Leave it unresolved"),
        "reconcile must still say what silence does"
    );
    assert_eq!(sheet.foot.ordinary.len(), card.options.len());
}

#[test]
fn silence_line_keeps_the_default_on_reenable() {
    let card = read(fixture_bytes!(
        "flow-decision-phone-v1/decision-reenable-phone-get.json"
    ));
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    assert_eq!(
        sheet.foot.no_answer.as_deref(),
        Some("If you don’t answer: Keep disabled"),
        "reenable must still say what silence does"
    );
    assert_eq!(sheet.foot.ordinary.len(), card.options.len());
}

/// Browser and Computer Use's card for turning an ability on
/// (`fixtures/ability-access-v8/ability-turn-on.json`) as Approvals lists
/// it: the request's members in the record's camel case, pending.
fn ability_card() -> Card {
    let request: serde_json::Value =
        serde_json::from_str(fixture!("ability-access-v8/ability-turn-on.json")).unwrap();
    let params = &request["params"];
    consent::card(&serde_json::json!({
        "elicitationId": "el_ability",
        "kind": params["kind"],
        "title": params["title"],
        "prompt": params["prompt"],
        "options": params["options"],
        "default": params["default"],
        "cardPicks": params["card_picks"],
        "picksDigest": params["picks_digest"],
        "requirePresence": params["require_presence"],
        "target": params["target"],
        "scope": params["scope"],
        "state": "pending",
        "subject": {"agentId": "agent-alf", "headAgentId": "agent-alf", "label": "Alma"},
    }))
    .unwrap()
}

fn picks_view<'a>(card: &'a Card, ask: &'a Ask, chosen: &picks::Chosen) -> Sheet<'a> {
    show(
        Some(card),
        ask,
        Some("Maple"),
        State {
            now: 0,
            clock: Default::default(),
            folds: &Folds::default(),
            vault: &grants::VaultChoices::at(ask, 0),
            vault_stop: None,
            hide_decline: false,
            armed: None,
            sending: None,
            can_act: true,
            danger_open: false,
            secret_field: false,
            notice: None,
            computer: None,
            connect_here: true,
            settings_here: false,
            picks: Some(chosen),
            flow_keys: None,
            headline_lines: &|_| 1,
        },
    )
}

#[test]
fn an_ability_card_asks_its_title_and_shows_its_list_and_the_check_as_a_badge_on_allow() {
    let card = ability_card();
    let ask = crate::live::tests_approval(&card);
    let mut chosen = picks::Chosen::default();
    let Some(Ok(lists)) = &card.picks else {
        panic!("the card's picks read");
    };
    chosen.take(Some(lists));
    let sheet = picks_view(&card, &ask, &chosen);
    assert_eq!(sheet.question.prompt, "Allow Calendar?");
    assert_eq!(
        sheet.question.extra,
        Some("@cortexkit \u{b7} version 1.0.0\nIt can read.")
    );
    let Some(Section::Picks(shown)) = sheet
        .sections
        .iter()
        .find(|section| matches!(section, Section::Picks(_)))
    else {
        panic!("the card shows its list");
    };
    assert_eq!(shown.sections[0].label, "Calendars it may read");
    assert_eq!(shown.sections[0].hint, "Choose up to 1");
    assert_eq!(shown.sections[0].options[0].label, "Work");
    let allow = &sheet.foot.ordinary[0];
    // The check is a badge at the choice's end, as on every card that asks
    // for it, and the choice keeps its owner's words whole.
    assert_eq!(allow.label, "Allow");
    assert_eq!(allow.check, Some(crate::panes::computer_check::badge()));
    assert!(
        matches!(allow.state, ChoiceState::Ready),
        "a list of none-or-one needs no pick"
    );
    assert_eq!(sheet.foot.ordinary[1].label, "Decline");
    assert_eq!(sheet.foot.ordinary[1].check, None);
}

/// Allow stays greyed, saying which list needs a pick, until every list
/// has its fewest; Decline is always there.
#[test]
fn allow_is_greyed_with_the_named_list_until_its_fewest_is_picked() {
    let cases: serde_json::Value =
        serde_json::from_str(fixture!("consent-card-picks-v1.1/cases.json")).unwrap();
    let card = consent::card(&cases["desktop_pending"]["reply"]["body"]).unwrap();
    let ask = crate::live::tests_approval(&card);
    let mut chosen = picks::Chosen::default();
    let Some(Ok(lists)) = &card.picks else {
        panic!("the card's picks read");
    };
    chosen.take(Some(lists));
    let sheet = picks_view(&card, &ask, &chosen);
    let allow = &sheet.foot.ordinary[0];
    assert!(matches!(allow.state, ChoiceState::Quiet));
    assert_eq!(
        allow.wait.as_deref(),
        Some("Choose in \u{201c}Calendars for River Example\u{201d} first.")
    );
    assert!(matches!(sheet.foot.ordinary[1].state, ChoiceState::Ready));
    chosen.toggle("calendars", "orchard");
    let sheet = picks_view(&card, &ask, &chosen);
    assert!(matches!(sheet.foot.ordinary[0].state, ChoiceState::Ready));
    assert_eq!(sheet.foot.ordinary[0].wait, None);
}

/// A card from its owner's served shape, as Cingulate lists it.
fn served(value: serde_json::Value) -> Card {
    consent::card(&value).unwrap()
}

/// Model Runner records a filing, not a desktop reply. Wrap the filed
/// fields in a pending card with a synthetic subject and requester.
fn private_content(bytes: &[u8]) -> Card {
    let filing: Value = serde_json::from_slice(bytes).unwrap();
    served(serde_json::json!({
        "createdAtMs": 1000,
        "elicitationId": "el_private",
        "state": "pending",
        "subject": {"agentId": "agent-example", "headAgentId": "agent-example", "label": "Navigator"},
        "kind": filing["kind"],
        "title": filing["title"],
        "prompt": filing["prompt"],
        "options": filing["options"],
        "default": filing["default"],
        "target": filing["target"],
        "scope": filing["scope"],
        "requesterName": "Model Runner",
        "requesterLabel": "reserved:broca"
    }))
}

/// Automations' card for a flow it disabled: one long sentence of prompt.
fn disabled_flow() -> Card {
    served(serde_json::json!({
        "createdAtMs": 10000,
        "elicitationId": "el_2",
        "expiresAtMs": 86410000,
        "kind": "flow_decision",
        "options": [
            {"effect": "choose", "id": "reenable", "label": "Re-enable the flow"},
            {"effect": "decline", "id": "keep", "label": "Keep disabled"}
        ],
        "default": "keep",
        "prompt": "basal disabled host-flow at 2026-05-01 00:00 UTC: it reached its limit of 1 call per 60-second window in 1 window in a row.",
        "requesterLabel": "reserved:basal",
        "requesterName": "Basal",
        "state": "pending",
        "subject": {"label": "operator decision"},
        "target": {"kind": "flow", "label": "host-flow"},
        "title": "host-flow was disabled"
    }))
}

/// AFT's tool permission on a card that needs the person's own check.
fn checked_permission() -> Card {
    served(serde_json::json!({
        "createdAtMs": 1000,
        "default": "deny",
        "elicitationId": "acc_9",
        "kind": "tool_permission",
        "options": [
            {"effect": "grant", "id": "allow_once", "label": "Allow once"},
            {"effect": "grant", "id": "allow_scope", "label": "Allow for this task"},
            {"effect": "decline", "id": "deny", "label": "Don't allow"}
        ],
        "prompt": "Navigator wants to read 1 path: /example/notes",
        "requesterLabel": "reserved:aft",
        "requesterName": "AFT",
        "state": "pending",
        "subject": {"agentId": "agent-example", "headAgentId": "agent-example", "label": "Navigator"},
        "title": "Agent permission",
        "requirePresence": true
    }))
}

/// Connected Devices' settings plan, which only the phone can sign today.
fn settings_plan(kind: &str) -> Card {
    served(serde_json::json!({
        "configPlan": {"changes": [{
            "apply": "live", "module_id": "example-module", "new": true,
            "new_source": "project", "old": false, "old_source": "default",
            "path": "settings.enabled", "project_id": "example-project"
        }]},
        "createdAtMs": 10000,
        "default": "decline",
        "elicitationId": "el_1",
        "expiresAtMs": 310000,
        "kind": kind,
        "options": [
            {"effect": "choose", "id": "approve", "label": "Approve"},
            {"effect": "decline", "id": "decline", "label": "Decline"}
        ],
        "prompt": "Review this computer's settings changes.",
        "requesterLabel": "reserved:callosum",
        "requesterName": "This computer's settings",
        "state": "pending",
        "target": {"kind": "config_plan", "label": "This computer's settings"},
        "title": "Settings change approval"
    }))
}

/// Its sentence was written for the computer that filed it, and a paired one
/// shows the same card.
#[test]
fn a_settings_card_never_calls_another_computer_this_one() {
    let card = settings_plan("config_plan");
    let said = "Review these settings changes.";
    assert_eq!(super::super::heading(&card, None).question, said);
    assert_eq!(super::super::headline(&card, |_| 1).headline, said);
    let mut reworded = card.clone();
    reworded.prompt = "Review two changes.".into();
    assert_eq!(super::super::prompt(&reworded), "Review two changes.");
}

#[test]
fn model_runner_private_content_uses_the_title_and_only_the_filed_choices() {
    use sha2::{Digest, Sha256};

    for (bytes, digest, project) in [
        (
            fixture_bytes!("broca-private-content-v0.4.217/private-content-card.json").as_slice(),
            "8602253af2e83c3fec1620220af3e8049a6805b40a2e1e0671b18b9cdbda6a77",
            false,
        ),
        (
            fixture_bytes!("broca-private-content-v0.4.217/private-content-card-project.json")
                .as_slice(),
            "461e83a1cc787d12826ab4809bf46174dfaa68e38c640cabf372102a17d1ade2",
            true,
        ),
    ] {
        assert_eq!(hex::encode(Sha256::digest(bytes)), digest);
        let card = private_content(bytes);
        let ask = crate::live::tests_approval(&card);
        // The stub always reports one line. The paragraph breaks in
        // card.prompt alone must put the full text below the filed title.
        let sheet = view_lines(&card, &ask, &Folds::default(), 0, &|_| 1);
        assert_eq!(
            sheet.question.prompt,
            "Send what the agent read to TypeSafe?"
        );
        assert_eq!(sheet.question.body, Some(card.prompt.as_str()));
        assert_eq!(sheet.question.title, None, "the title isn't said twice");
        let mut expected = vec!["Allow for this program run", "Allow for 24 hours"];
        if project {
            expected.push("Always allow for the agent in this project");
        }
        expected.push("Deny");
        let labels: Vec<&str> = sheet.foot.ordinary.iter().map(|c| &*c.label).collect();
        assert_eq!(labels, expected);
        assert!(sheet.foot.danger.is_none());
    }
}

#[test]
fn a_prompt_longer_than_two_headline_lines_goes_under_the_title() {
    let card = disabled_flow();
    let ask = crate::live::tests_approval(&card);
    let long = view_lines(&card, &ask, &Folds::default(), 0, &|_| 3);
    assert_eq!(long.question.prompt, "host-flow was disabled");
    assert_eq!(long.question.body, Some(card.prompt.as_str()));
    // One short question stays the headline, with nothing under it.
    let short = view_lines(&card, &ask, &Folds::default(), 0, &|_| 2);
    assert_eq!(short.question.prompt, card.prompt);
    assert_eq!(short.question.body, None);
    // Who asks is the module, by its plain name.
    assert_eq!(asker(Some(&card), None, None), "Automations asks");
}

#[test]
fn decline_never_carries_the_check_and_each_allow_that_runs_it_does() {
    let card = checked_permission();
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    let shown: Vec<(&str, Option<&str>)> = sheet
        .foot
        .ordinary
        .iter()
        .map(|choice| (&*choice.label, choice.check))
        .collect();
    let badge = Some(crate::panes::computer_check::badge());
    assert_eq!(
        shown,
        [
            ("Allow once", badge),
            ("Allow for this task", badge),
            ("Don't allow", None)
        ],
        "the owner's words stay whole and only the allows carry the check"
    );
    // A card that doesn't ask for the check marks no choice.
    let mut plain = card.clone();
    plain.require_presence = None;
    let ask = crate::live::tests_approval(&plain);
    let sheet = view(&plain, &ask, &Folds::default());
    assert!(
        sheet
            .foot
            .ordinary
            .iter()
            .all(|choice| choice.check.is_none())
    );
}

#[test]
fn a_settings_plan_shows_its_changes_and_offers_only_decline_saying_where_to_answer() {
    let card = settings_plan("config_plan");
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    let Some(Section::Settings(fields, ..)) = sheet.sections.first() else {
        panic!("the plan's changes come first");
    };
    assert_eq!(
        (
            fields[0].path.as_str(),
            fields[0].old.clone(),
            fields[0].new.clone()
        ),
        (
            "settings.enabled",
            Some(serde_json::json!(false)),
            Some(serde_json::json!(true))
        )
    );
    let labels: Vec<&str> = sheet.foot.ordinary.iter().map(|c| &*c.label).collect();
    assert_eq!(
        labels,
        ["Don’t use the new settings"],
        "no Approve that would fail here"
    );
    assert!(matches!(
        sheet.foot.notice,
        Some(Notice::Guidance(super::super::ON_YOUR_PHONE))
    ));
    assert_eq!(sheet.foot.no_answer, None);
    assert_eq!(sheet.asker, "This computer's settings");
    assert!(sheet.question.target.is_none());
    assert_eq!(
        asker(Some(&card), None, Some("Studio")),
        "Settings on Studio"
    );
    let mut distinct = card.clone();
    distinct.target = Some("Project permissions".into());
    let folds = Folds::default();
    let other = view(&distinct, &ask, &folds);
    assert_eq!(
        other
            .question
            .target
            .as_ref()
            .map(|(label, _)| label.as_ref()),
        Some("Project permissions")
    );

    // A recovery passkey card, as Cingulate serves it to this computer,
    // offers only its Decline too: the phone makes the recovery file an
    // Allow stands for.
    let served: serde_json::Value = serde_json::from_str(fixture!(
        "vault-recovery-passkey-served-v1.1/desktop-get-reply.json"
    ))
    .unwrap();
    let passkey = crate::wire::consent::card(&served["result"]).unwrap();
    let ask = crate::live::tests_approval(&passkey);
    let sheet = view(&passkey, &ask, &Folds::default());
    let labels: Vec<&str> = sheet.foot.ordinary.iter().map(|c| &*c.label).collect();
    assert_eq!(labels, ["Decline"], "no Allow from here");
    assert!(sheet.foot.danger.is_none());
    assert!(matches!(
        sheet.foot.notice,
        Some(Notice::Guidance(super::super::ON_YOUR_PHONE))
    ));
}

/// An automation that asks for a key at another port shows every address with
/// its port, and can be allowed here.
#[test]
fn a_key_for_a_port_is_shown_in_full_and_can_be_allowed() {
    let book: Value =
        serde_json::from_str(fixture!("secret-rule-port-v1/install-card.json")).unwrap();
    let card = consent::card(&book["local-desktop"]["get"]["reply"]["result"]).unwrap();
    let ask = crate::live::tests_approval(&card);
    let sheet = view(&card, &ask, &Folds::default());
    let lines: Vec<&str> = sheet
        .sections
        .iter()
        .filter_map(|section| match section {
            Section::Request { item, .. } => Some(&*item.use_lines[0]),
            _ => None,
        })
        .collect();
    assert_eq!(
        lines,
        [
            "Used on api.example.com, under /v1",
            "Used on nas.home.example:8443, every path"
        ]
    );
    let labels: Vec<&str> = sheet.foot.ordinary.iter().map(|c| &*c.label).collect();
    assert_eq!(labels, ["Install", "Decline"]);
    assert!(sheet.foot.notice.is_none());
}

/// Where this computer can approve the plan, its card answers as any other:
/// Approve and Decline, the plan above them, and nothing about the phone.
#[test]
fn a_settings_plan_approved_here_offers_both_answers_and_no_phone_line() {
    let card = settings_plan("config_plan");
    let ask = crate::live::tests_approval(&card);
    let sheet = show(
        Some(&card),
        &ask,
        None,
        State {
            now: 0,
            clock: Default::default(),
            folds: &Folds::default(),
            vault: &grants::VaultChoices::at(&ask, 0),
            vault_stop: None,
            hide_decline: false,
            armed: None,
            sending: None,
            can_act: true,
            danger_open: false,
            secret_field: false,
            notice: None,
            computer: None,
            connect_here: true,
            settings_here: true,
            picks: None,
            flow_keys: None,
            headline_lines: &|_| 1,
        },
    );
    assert!(matches!(
        sheet.sections.first(),
        Some(Section::Settings(..))
    ));
    let shown: Vec<_> = sheet
        .foot
        .ordinary
        .iter()
        .map(|choice| (&*choice.label, matches!(choice.effect, Effect::Grant)))
        .collect();
    assert_eq!(
        shown,
        [("Approve", true), ("Don’t use the new settings", false)]
    );
    assert!(sheet.foot.notice.is_none());
}

/// Once a card has gone its rules would answer differently: a settings card
/// approved here would point at the phone. The foot kept from its last draw
/// keeps every row and line, with nothing left to press.
#[test]
fn a_kept_foot_shows_the_same_answers_with_none_to_press() {
    let mut card = browser_permission();
    card.no_answer = Some("If you don’t answer: No".into());
    let ask = crate::live::tests_approval(&card);
    let mut sheet = view(&card, &ask, &Folds::default());
    assert!(!sheet.foot.ordinary.is_empty());
    sheet.foot.ordinary[0].label = "Approve once".into();
    sheet.foot.notice = Some(Notice::Guidance("Approve it on Workshop."));
    let kept = KeptFoot::of(&sheet.foot);
    for sending in [None, Some(0)] {
        let off = kept.off(&ask, sending);
        assert_eq!(off.ordinary.len(), sheet.foot.ordinary.len());
        for (was, now) in sheet.foot.ordinary.iter().zip(&off.ordinary) {
            assert_eq!((now.index, &now.label), (was.index, &was.label));
            assert_eq!(now.check, was.check);
            let sent = sending == Some(now.index);
            assert_eq!(matches!(now.state, ChoiceState::Sending), sent);
            assert_eq!(matches!(now.state, ChoiceState::Quiet), !sent);
        }
        assert_eq!(off.no_answer, sheet.foot.no_answer);
        assert!(matches!(
            off.notice,
            Some(Notice::Guidance("Approve it on Workshop."))
        ));
        assert!(KeptFoot::of(&off) == kept, "kept again, it is the same");
    }
}

/// What the line under a vault card says of the secret follows from what is
/// used: a key goes into requests, a login signs in.
#[test]
fn a_vault_card_says_how_its_kind_of_secret_is_used_unseen() {
    let key = || SecretUse::ApiKey {
        rules: Vec::new(),
        location: "header".into(),
        methods: Vec::new(),
    };
    let login = || SecretUse::Login {
        origins: vec!["https://example.com".into()],
    };
    let other = || SecretUse::Other(Value::Null);
    let says = |uses: &[SecretUse]| unseen(uses);
    assert_eq!(says(&[key(), key()]), Some(KEY_UNSEEN));
    assert_eq!(says(&[login()]), Some(LOGIN_UNSEEN));
    assert_eq!(says(&[key(), login()]), Some(SECRETS_UNSEEN));
    assert_eq!(says(&[other()]), Some(SECRETS_UNSEEN));
}

/// The line with a service's name is where its logo stands.
#[test]
fn a_service_keeps_its_line_where_the_question_names_it() {
    let mut card = consent::tests::app_control_card();
    card.prompt = "Cedar wants to send a message in Gmail. May it?".into();
    card.target = Some("Gmail".into());
    let ask = crate::live::tests_approval(&card);
    for (kind, target) in [
        ("service", Some(("Gmail".into(), Some("service")))),
        ("app", None),
    ] {
        card.target_kind = Some(kind.into());
        assert_eq!(
            view(&card, &ask, &Folds::default()).question.target,
            target,
            "{kind}"
        );
    }
}

/// Which of a card's two texts is the big one.
#[test]
fn a_title_that_asks_leads_over_a_sentence_and_not_over_a_second_question() {
    let mut card = settings_plan("consent");
    let mut shown = |title: &str, prompt: &str| {
        card.title = title.into();
        card.prompt = prompt.into();
        let lead = super::super::headline(&card, |_| 1);
        (lead.headline.to_owned(), lead.body.map(str::to_owned))
    };
    let question = "Allow access to Editor?";
    let covers = "Covers reading and acting inside this app.";
    assert_eq!(
        shown(question, covers),
        (question.into(), Some(covers.into()))
    );
    let again = "Let Cedar read and act in Editor?";
    assert_eq!(shown(question, again), (again.into(), None));
    assert_eq!(shown("App access", covers), (covers.into(), None));
}

#[test]
fn a_target_is_named_only_by_its_whole_name() {
    let named = super::super::names_target;
    assert!(named("Let Cedar type on example.com?", "example.com"));
    assert!(named(
        "Cedar wants example.com. Nothing else.",
        "example.com"
    ));
    assert!(named("Let Cedar use Editor?", "Editor"));
    for other in [
        "Let Cedar type on shop.example.com?",
        "Let Cedar type on example.com.evil.test?",
        "Let Cedar type on my-example.com?",
        "Let Cedar type on example.com:8443?",
        "Let Cedar type on example.com/notes?",
        "Let Cedar write to dana@example.com?",
    ] {
        assert!(!named(other, "example.com"), "{other}");
    }
    assert!(!named("Let Cedar use Editor Pro?", ""));
    assert!(!named("Let Cedar use Editorial?", "Editor"));
}
