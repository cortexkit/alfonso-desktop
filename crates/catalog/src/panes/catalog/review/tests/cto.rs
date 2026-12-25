//! The CTO persona's review (`cto-pair.json`, and the same review on a
//! paired phone in `phone.json`): two typed flow cards beside the persona's
//! plain report, and board-tidy's 20,033-byte script, read only once its
//! disclosure opens and then in exactly two ranges.

use super::*;
use crate::wire::projects::review::PackageRef;

const BOARD_TIDY: &str = "@example/flow-board-tidy";
const REMIND_AT: &str = "@example/flow-remind-at";
const CTO: &str = "@example/persona-cto";
const BOARD_TIDY_SHA256: &str = "24c0034600c59abbf747a307e16e975f19fc93f02a0b0e0753d482361864f23c";

/// board-tidy's whole script, from the two recorded ranges.
fn board_tidy_script() -> String {
    String::from_utf8(
        [
            range_bytes("cto-pair.json", "source-first-chunk"),
            range_bytes("cto-pair.json", "source-last-chunk"),
        ]
        .concat(),
    )
    .unwrap()
}

/// What the CTO review shows, prepared in `name` by `case`.
fn assert_cto(name: &str, case: &str) {
    let reviewed = reviewed(name, case);
    let assessment = reviewed.assessment();
    assert_eq!(assessment.blockers, []);
    let cards: Vec<&FlowCard> = assessment.cards().collect();
    let shown: Vec<_> = cards
        .iter()
        .map(|card| {
            (
                card.package.as_str(),
                card.version.as_str(),
                card.title.as_str(),
                card.change.clone(),
                card.access.as_ref(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (
                BOARD_TIDY,
                "1.0.0",
                "Flow board-tidy",
                Some(FleetChange::AlreadyInstalled),
                None
            ),
            (
                REMIND_AT,
                "1.0.0",
                "Flow remind-at",
                Some(FleetChange::Added),
                None
            ),
        ]
    );
    for card in &cards {
        // Each card's publisher comes from its own package's row.
        assert_eq!(
            card.origin,
            Some(Origin {
                scope: "@example".into(),
                first_party: false
            })
        );
        assert_eq!(card.can_read, ["Project board"]);
        assert!(card.can_change.is_empty() && card.warnings.is_empty());
    }
    // Each card's script is declared, never carried.
    let scripts: Vec<_> = cards
        .iter()
        .map(|card| {
            let declared = card.script.as_ref().unwrap();
            (
                declared.package.as_str(),
                declared.bytes,
                declared.language.as_str(),
            )
        })
        .collect();
    assert_eq!(
        scripts,
        [
            (BOARD_TIDY, 20_033, "javascript"),
            (REMIND_AT, 75, "javascript")
        ]
    );
    // No line of the script is in the answer or in what the rules made of
    // it.
    let answer = row(name, case)["reply_bytes"].as_str().unwrap().to_owned();
    let made = format!("{assessment:?}");
    let script = board_tidy_script();
    let lines: Vec<&str> = script
        .lines()
        .map(str::trim)
        .filter(|line| line.len() >= 24 && !line.contains(['"', '\\']))
        .collect();
    assert!(lines.len() > 10, "the script has lines to look for");
    for line in lines {
        assert!(!answer.contains(line) && !made.contains(line), "{line}");
    }
    // The persona's plain report covers the persona alone: its flows are on
    // their cards, not repeated in it.
    match assessment.parts.as_slice() {
        [
            Part::Flows {
                module_id, cards, ..
            },
            Part::Report {
                module_id: report,
                text,
                packages,
                ..
            },
        ] => {
            assert_eq!((module_id.as_str(), cards.len()), ("basal", 2));
            assert_eq!(report, "prefrontal");
            assert_eq!(
                packages,
                &[PackageRef {
                    package: CTO.into(),
                    version: "1.0.0".into()
                }]
            );
            assert!(!text.contains("board-tidy") && !text.contains("remind-at"));
        }
        other => panic!("{other:?}"),
    }
    let lines: Vec<_> = assessment
        .packages
        .iter()
        .map(|line| {
            (
                line.name.as_str(),
                line.change.as_ref().map(FleetChange::words),
            )
        })
        .collect();
    assert_eq!(
        lines,
        [
            (BOARD_TIDY, Some("Already installed".into())),
            (REMIND_AT, Some("Added".into())),
            (CTO, Some("Added".into())),
        ]
    );
    // None of them is CortexKit's, and each says so by its own row.
    let outside: Vec<_> = assessment
        .outside
        .iter()
        .map(|outside| (outside.scope.as_str(), outside.package.as_str()))
        .collect();
    assert_eq!(
        outside,
        [
            ("@example", BOARD_TIDY),
            ("@example", REMIND_AT),
            ("@example", CTO)
        ]
    );
    assert_eq!(applies(&reviewed), 1);
}

#[test]
fn the_cto_review_reads_as_two_flow_cards_with_no_script_text() {
    assert_cto("cto-pair.json", "prepare-cto");
}

#[test]
fn the_cto_review_prepared_on_a_phone_reads_the_same() {
    assert_cto("phone.json", "phone-prepare-cto");
}

/// Reads board-tidy's script from the review `prepare` in `name`, whose
/// two ranges are recorded as `first` and `last`.
fn read_board_tidy(name: &str, prepare: &str, first: &str, last: &str) {
    let mut reviewed = reviewed(name, prepare);
    let board = reviewed
        .assessment()
        .cards()
        .next()
        .and_then(|card| card.script.clone())
        .unwrap()
        .source_ref;
    // Nothing is read while the disclosure is closed.
    assert_eq!(reviewed.script(&board), Disclosure::Closed);
    assert_eq!(applies(&reviewed), 1);

    let mut sent = Vec::new();
    let asked = reviewed.open_script(&board).unwrap();
    assert_eq!(asked.route, ROUTE);
    assert_eq!(body(&asked.request), request(name, first));
    sent.push(asked.clone());
    // While the read is out, it holds approval.
    assert_eq!(reviewed.script(&board), Disclosure::Loading);
    assert_eq!(applies(&reviewed), 0);

    let asked = reviewed
        .script_answered(&here(), asked.ticket, recorded_range(name, first))
        .unwrap();
    assert_eq!(body(&asked.request), request(name, last));
    sent.push(asked.clone());
    assert_eq!(reviewed.script(&board), Disclosure::Loading);
    assert_eq!(
        reviewed.script_answered(&here(), asked.ticket, recorded_range(name, last)),
        None
    );
    assert_eq!(sent.len(), 2);

    // The last range is 3,649 bytes at offset 16,384.
    let Reply::Read(chunk) = recorded_range(name, last) else {
        panic!("{name}: {last}");
    };
    assert_eq!((chunk.offset, chunk.bytes.len()), (16_384, 3_649));
    let Disclosure::Shown(text) = reviewed.script(&board) else {
        panic!("{name}: not read");
    };
    assert_eq!(text.len(), 20_033);
    assert_eq!(digest(text.as_bytes()), BOARD_TIDY_SHA256);
    assert_eq!(text, board_tidy_script());

    // Read in full, it holds nothing, and opening it again reads nothing.
    assert_eq!(applies(&reviewed), 1);
    reviewed.close_script(&board);
    assert_eq!(reviewed.script(&board), Disclosure::Closed);
    assert_eq!(reviewed.open_script(&board), None);
    assert!(matches!(reviewed.script(&board), Disclosure::Shown(_)));
}

#[test]
fn board_tidys_script_is_read_only_once_opened_and_in_exactly_two_ranges() {
    read_board_tidy(
        "cto-pair.json",
        "prepare-cto",
        "source-first-chunk",
        "source-last-chunk",
    );
}

#[test]
fn board_tidys_script_reads_the_same_on_a_phone() {
    read_board_tidy(
        "phone.json",
        "phone-prepare-cto",
        "phone-source-first-chunk",
        "phone-source-last-chunk",
    );
}

#[test]
fn opening_a_review_asks_only_for_its_preparation() {
    let opening = opened("cto-pair.json", "prepare-cto");
    let prepare = opening.prepare(None);
    assert_eq!(prepare.op(), Op::CatalogReviewPrepare);
    assert_eq!(body(&prepare), request("cto-pair.json", "prepare-cto"));
}

#[test]
fn an_approval_names_the_review_and_its_digest_and_no_selections() {
    let reviewed = reviewed("cto-pair.json", "prepare-cto");
    let approval = reviewed.approval().unwrap();
    assert_eq!(
        (approval.route.as_str(), approval.opening),
        (ROUTE, OPENING)
    );
    let apply = approval.request("cto-apply");
    assert_eq!(apply.op(), Op::CatalogReviewApply);
    assert_eq!(body(&apply), request("cto-pair.json", "apply"));
    let members: Vec<&String> = apply.params().as_object().unwrap().keys().collect();
    assert_eq!(members, ["request_key", "review_digest", "review_id"]);
}
