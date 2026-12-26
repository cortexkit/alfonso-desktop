//! Cards of paired computers whose clocks are wrong, among this computer's:
//! each ends when its own computer says, wherever its end is shown.

use crate::computer_labels::Machines;
use std::collections::HashMap;
use std::time::Instant;

use serde_json::{Value, json};

use super::*;
use crate::live::{Sources, build};
use crate::panes::ask_dialog::approval::{
    grants::VaultChoices,
    sheet::{self, Folds},
};
use crate::wire::consent::{self, Update, served_time::Reading};

const MINUTE: i64 = 60_000;
/// This computer's time.
const NOW: i64 = 1_800_000_000_000;
/// A computer whose clock is ten minutes behind this one's.
const BEHIND: &str = "behind-fingerprint";
/// A computer whose clock is ten minutes ahead of this one's.
const AHEAD: &str = "ahead-fingerprint";

fn theirs(computer: Option<&str>) -> i64 {
    match computer {
        Some(BEHIND) => NOW - 10 * MINUTE,
        Some(_) => NOW + 10 * MINUTE,
        None => NOW,
    }
}

/// The recorded card as `computer` serves it, ending `minutes` from now and
/// a moment more, so that the time a test takes never drops a minute.
fn card(id: &str, computer: Option<&str>, minutes: i64) -> consent::Card {
    let book: Value = serde_json::from_str(fixture!("served-time-v1/phone-consent.json")).unwrap();
    let mut record = book["get"]["reply"]["result"].clone();
    record["elicitationId"] = json!(id);
    record["expiresAtMs"] = json!(theirs(computer) + minutes * MINUTE + 2_000);
    consent::card(&record).unwrap()
}

/// Four cards: this computer's ending in three and seven minutes, and one
/// on each paired computer, ending in five and in six minutes.
fn approvals() -> Approvals {
    let mut approvals = Approvals::default();
    approvals.apply(Update::All(vec![
        card("here-3", None, 3),
        card("here-7", None, 7),
    ]));
    for (computer, id, minutes) in [(BEHIND, "behind-5", 5), (AHEAD, "ahead-6", 6)] {
        approvals.apply_there(
            computer,
            Update::All(vec![card(id, Some(computer), minutes)]),
        );
        assert!(approvals.learn_clock(
            Some(computer),
            Some(Reading::for_tests(theirs(Some(computer)), Instant::now())),
            NOW,
        ));
    }
    approvals
}

fn model(approvals: &Approvals, now: i64) -> Model {
    build(
        &Sources {
            fleet: &Default::default(),
            residences: &Default::default(),
            places: &Default::default(),
            steps: &Default::default(),
            stored_steps: &Default::default(),
            boards: &Default::default(),
            asks: &Default::default(),
            approvals,
            module_names: &Default::default(),
            details: &Default::default(),
            machines: &Machines::default(),
            this_computer: None,
            paired_names: &HashMap::new(),
            holder: &|_| None,
            read_elsewhere: &HashMap::new(),
        },
        now,
    )
}

/// The list's cards in order, each with the time left its row says.
fn rows(approvals: &Approvals, now: i64) -> Vec<(String, String)> {
    let model = model(approvals, now);
    ordered(&model, &[], None, false, &[])
        .into_iter()
        .map(|approval| {
            let Approval::Card(ask) = approval else {
                panic!("only cards")
            };
            let row = row(
                &model,
                approvals,
                approval,
                crate::clock::Zone::Utc,
                None,
                &|_| 1,
                &|_| false,
            );
            (ask.id.clone(), row.time.expect("a time left").words)
        })
        .collect()
}

#[test]
fn cards_stand_in_the_order_they_really_end_and_say_the_time_they_really_have() {
    let approvals = approvals();
    let said = |rows: Vec<(String, String)>| -> Vec<String> {
        rows.into_iter()
            .map(|(id, left)| format!("{id}: {left}"))
            .collect()
    };
    assert_eq!(
        said(rows(&approvals, NOW)),
        [
            "here-3: 3m left",
            "behind-5: 5m left",
            "ahead-6: 6m left",
            "here-7: 7m left",
        ]
    );
    // Each stays until it ends there, and goes then.
    assert_eq!(
        said(rows(&approvals, NOW + 4 * MINUTE)),
        ["behind-5: 1m left", "ahead-6: 2m left", "here-7: 3m left"]
    );
    assert_eq!(
        said(rows(&approvals, NOW + 5 * MINUTE + 3_000)),
        ["ahead-6: under 1m left", "here-7: 1m left"]
    );
    assert_eq!(
        said(rows(&approvals, NOW + 6 * MINUTE + 3_000)),
        ["here-7: under 1m left"]
    );
}

#[test]
fn a_card_above_its_chat_opens_until_it_ends_on_its_own_computer() {
    let approvals = approvals();
    let model = model(&approvals, NOW);
    for (id, minutes) in [("behind-5", 5), ("ahead-6", 6), ("here-7", 7)] {
        let ask = model.asks.iter().find(|ask| ask.id == id).unwrap();
        let review = Review {
            agent: ask.agent.clone(),
            computer: ask.approval.as_ref().unwrap().computer.clone(),
            id: id.into(),
            round: 0,
            created: ask.at,
        };
        assert!(review.is_current(&approvals, NOW + minutes * MINUTE));
        assert!(!review.is_current(&approvals, NOW + minutes * MINUTE + 3_000));
    }
}

/// The dialog says the same time left as the list, from the card and from
/// an ask whose card has gone.
#[test]
fn the_dialog_counts_down_as_the_list_does() {
    let approvals = approvals();
    let model = model(&approvals, NOW);
    for (id, computer, left) in [
        ("behind-5", Some(BEHIND), "5m left"),
        ("ahead-6", Some(AHEAD), "6m left"),
        ("here-7", None, "7m left"),
    ] {
        let ask = model.asks.iter().find(|ask| ask.id == id).unwrap();
        let clock = approvals.clock_on(computer);
        let now = clock.their_time(NOW);
        for card in [approvals.cards.get(id), None] {
            let sheet = sheet::show(
                card,
                ask,
                None,
                sheet::State {
                    now,
                    clock,
                    folds: &Folds::default(),
                    vault: &VaultChoices::at(ask, now),
                    vault_stop: None,
                    hide_decline: false,
                    armed: None,
                    sending: None,
                    can_act: true,
                    danger_open: false,
                    secret_field: false,
                    notice: None,
                    computer,
                    connect_here: false,
                    settings_here: false,
                    picks: None,
                    flow_keys: None,
                    headline_lines: &|_| 1,
                },
            );
            assert_eq!(sheet.deadline.unwrap().0, left, "{id}");
        }
    }
}
