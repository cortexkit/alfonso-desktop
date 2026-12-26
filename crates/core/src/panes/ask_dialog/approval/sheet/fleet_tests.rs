//! Approvals' fleet secret-use cards, replayed from the samples it publishes
//! in `fixtures/secret-use-fleet-statements-v1.9` through the approval sheet.
//! This app reads them: each form of destination shows as its own statement
//! says, with Decline, and with Allow beside it only while the app answers
//! fleet cards; nothing else on the sheet follows that. The same cards with
//! a statement this app can't read show only the notice in place of the
//! request, and Decline.

use super::*;
use crate::fleet_secret_card::samples::{card as served, changed, record};
use crate::fleet_secret_card::switched_for_tests;
use serde_json::json;

/// The sheet as the window builds it when the app knows no name for the
/// card's Alfonso, so the asker comes from the card alone.
fn sheet<'a>(card: &'a Card, ask: &'a Ask, choices: &'a grants::VaultChoices) -> Sheet<'a> {
    show(
        Some(card),
        ask,
        None,
        State {
            now: card.created_at,
            clock: Default::default(),
            folds: &Folds::default(),
            vault: choices,
            vault_stop: None,
            hide_decline: false,
            armed: None,
            sending: None,
            can_act: true,
            danger_open: false,
            secret_field: true,
            notice: None,
            computer: None,
            connect_here: true,
            settings_here: false,
            picks: None,
            flow_keys: None,
            headline_lines: &|_| 1,
        },
    )
}

/// What a person reads on one card's sheet.
#[derive(Debug, PartialEq)]
struct Shown {
    asker: String,
    headline: String,
    module: Option<String>,
    /// The notices in place of the request, when it can't be read.
    problems: Vec<String>,
    /// The request's rows and its lines about the destination.
    rows: Vec<(String, String)>,
    lines: Vec<String>,
    facts: Option<Vec<(String, String)>>,
    answers: Vec<String>,
}

fn shown(card: &Card) -> Shown {
    let ask = crate::live::tests_approval(card);
    let choices = grants::VaultChoices::at(&ask, card.created_at);
    let sheet = sheet(card, &ask, &choices);
    let mut problems = Vec::new();
    let mut rows = Vec::new();
    let mut lines = Vec::new();
    for section in &sheet.sections {
        match section {
            Section::Unreadable(words) => problems.push(words.to_string()),
            Section::Request { item, .. } => {
                rows.extend(item.rows.iter().cloned());
                lines.extend(item.use_lines.iter().cloned());
            }
            _ => panic!(
                "{}: a section other than the request or its notice",
                card.id
            ),
        }
    }
    let answers: Vec<String> = sheet
        .foot
        .ordinary
        .iter()
        .map(|choice| {
            assert!(
                match &*choice.label {
                    "Allow" => matches!(choice.effect, Effect::Grant),
                    _ => matches!(choice.effect, Effect::Decline),
                },
                "{}",
                choice.label
            );
            choice.label.to_string()
        })
        .collect();
    let allows = answers.iter().any(|answer| answer == "Allow");
    assert_eq!(sheet.foot.durations.is_empty(), !allows, "{answers:?}");
    assert!(sheet.foot.danger.is_none());
    Shown {
        asker: sheet.asker,
        headline: sheet.question.prompt.to_owned(),
        module: sheet.question.module,
        problems,
        rows,
        lines,
        facts: sheet
            .details
            .map(|details| details.in_sight.into_iter().cloned().collect()),
        answers,
    }
}

/// What a readable card the vault filed for a named Fonso offers, with the
/// app's answers to fleet cards `on` or off.
fn offered(on: bool) -> &'static [&'static str] {
    if on {
        &["Allow", "Decline"]
    } else {
        &["Decline"]
    }
}

/// The served card of `name` with a duration this app can't take, so its
/// statement can't be read.
fn unsupported(name: &str) -> Card {
    served(&changed(&record(name), |statement| {
        statement["durations"] = json!(["hour"]);
    }))
}

#[test]
fn flat_destination_cards_show_exactly_what_the_extended_v4_card_shows() {
    for on in [false, true] {
        let _set = switched_for_tests(on);
        flat_destinations(on);
    }
}

fn flat_destinations(on: bool) {
    let issued = [
        ("Computer".to_string(), "This computer".to_string()),
        ("Issued by".to_string(), "Study computer".to_string()),
    ];
    for (name, lines) in [
        (
            "v4-get.json",
            &[
                "*.example.test/repos/a",
                "Covers any one name directly under example.test.",
                "Key goes in the X-Api-Key header",
            ][..],
        ),
        (
            "v4-flat-host-get.json",
            &[
                "Used on api.example.test, every path",
                "Key goes in the Authorization header, as a bearer token",
            ],
        ),
        (
            "v4-flat-prefix-get.json",
            &[
                "Used on api.example.test, under /repos/a",
                "Key goes in the X-Api-Key header",
            ],
        ),
        (
            "v4-flat-login-get.json",
            &["Signs in at https://login.example.test."],
        ),
    ] {
        let read = shown(&served(&record(name)));
        assert_eq!(read.asker, "Cedar asks", "{name}");
        assert_eq!(read.headline, "A Fonso wants to use a secret", "{name}");
        assert!(read.problems.is_empty(), "{name}");
        assert_eq!(read.rows, issued, "{name}");
        assert_eq!(read.lines, lines, "{name}");
        assert_eq!(read.answers, offered(on), "{name}, on {on}");
    }
    // A statement this app can't read: only the notice, and Decline, for
    // every form alike.
    let extended = shown(&unsupported("v4-get.json"));
    assert_eq!(extended.asker, "Cedar asks");
    assert_eq!(extended.headline, "Review the vault's requested access.");
    assert_eq!(
        extended.problems.len(),
        1,
        "one notice in place of the request"
    );
    assert_eq!(extended.answers, ["Decline"]);
    for name in [
        "v4-flat-host-get.json",
        "v4-flat-prefix-get.json",
        "v4-flat-login-get.json",
    ] {
        assert_eq!(shown(&unsupported(name)), extended, "{name}");
    }
}

#[test]
fn a_card_the_vault_files_for_a_worker_names_the_alfonso_not_the_vault() {
    for on in [false, true] {
        let _set = switched_for_tests(on);
        worker_cards(on);
    }
}

fn worker_cards(on: bool) {
    let vault = crate::module_names::CLAUSTRUM;
    let flat = shown(&served(&record("v4-flat-host-get.json")));
    for card in [
        served(&record("vault-worker-get.json")),
        unsupported("vault-worker-get.json"),
    ] {
        let Shown {
            asker,
            headline,
            module,
            problems,
            rows,
            lines,
            facts,
            answers,
        } = shown(&card);
        assert_eq!(asker, "One of Cedar's workers asks");
        for internal in ["reserved:", "claustrum", vault] {
            assert!(!asker.contains(internal), "{asker} names {internal}");
        }
        assert!(!asker.to_lowercase().contains("vault"), "{asker}");
        // The module that filed the card keeps its own line, as on every
        // card an Alfonso asks through a module.
        assert_eq!(module, Some(format!("From {vault}")));
        if matches!(card.vault, Some(Ok(_))) {
            assert_eq!(answers, offered(on), "on {on}");
            // The worker's statement is the flat one, for the worker.
            assert_eq!(
                (headline, problems, rows, lines, facts),
                (
                    flat.headline.clone(),
                    flat.problems.clone(),
                    flat.rows.clone(),
                    flat.lines.clone(),
                    flat.facts.clone()
                )
            );
            let ask = crate::live::tests_approval(&card);
            let item = &ask.vault.as_ref().unwrap().items[0];
            assert_eq!(item.coverage.as_deref(), Some("Covers only this worker."));
        } else {
            assert_eq!(answers, ["Decline"]);
            assert_eq!(problems.len(), 1);
            assert!(rows.is_empty() && lines.is_empty());
            assert_eq!(headline, "Review the vault's requested access.");
        }
    }
}
