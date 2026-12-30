//! Words and rows of the approval to give away a vault recovery key.

use crate::{permission_words, recovery_transfer_card as transfer, wire::consent::Card};

pub const UNREADABLE: &str = "This approval can’t be read here, so it can only be declined.";
pub const CLOCK_BACK: &str = "This computer’s clock is wrong. Set it right, then open this again.";
pub const READING: &str = "Reading this again…";
pub const EXPIRED: &str = "This ended without an answer. Nothing was given.";
pub const WITHDRAWN: &str = "The Credential Vault withdrew this. Nothing was given.";
pub const UNKNOWN: &str = "It isn’t clear whether your answer arrived. This is being read again.";
pub const VAULT_NO_REPLY: &str = "The Credential Vault didn’t return an answer. Nothing was given.";
pub const NOTHING_GIVEN: &str = "Nothing was given.";
const GIVE: &str = "Give recovery key";
const FROM: &str = "From";
const TO: &str = "To";
const OPENS: &str = "What it opens";
const LATER: &str = "Later";

pub fn vault_refusal(refusal: transfer::VaultRefusal) -> Option<&'static str> {
    use crate::panes::approval_key as check;
    match refusal {
        transfer::VaultRefusal::Declined | transfer::VaultRefusal::TextNotSignable => None,
        transfer::VaultRefusal::CheckUnavailable => Some(check::CHECK_UNAVAILABLE),
        transfer::VaultRefusal::NoReply => Some(VAULT_NO_REPLY),
        transfer::VaultRefusal::ApprovalsUnavailable => Some("Try again later."),
        transfer::VaultRefusal::Unreadable => Some(NOTHING_GIVEN),
    }
}
const KEY_OPENS: &str = "Any cloud backup or copy of a vault that this key protects, including keys in it that are kept on one computer only";

pub fn outcome(
    outcome: transfer::Outcome,
    receiver: &str,
    choice: Option<&str>,
    delivered: bool,
) -> String {
    match outcome {
        transfer::Outcome::Ours if delivered => {
            format!("You allowed it. {receiver} has the recovery key.")
        }
        transfer::Outcome::Ours => {
            format!("You allowed it. {receiver} may still have to take the key.")
        }
        transfer::Outcome::Elsewhere => match choice {
            Some(choice) => format!("Answered on another device: {choice}"),
            None => "Answered on another device.".into(),
        },
        transfer::Outcome::Expired => EXPIRED.into(),
        transfer::Outcome::Withdrawn => WITHDRAWN.into(),
        transfer::Outcome::Unknown => UNKNOWN.into(),
    }
}

pub fn answer<'a>(card: &'a Card, id: &str) -> &'a str {
    card.options
        .iter()
        .find(|choice| choice.id == id)
        .map(|choice| choice.label.as_str())
        .filter(|label| !label.is_empty())
        .unwrap_or(if id == transfer::ALLOW {
            GIVE
        } else {
            permission_words::DECLINE
        })
}

pub fn silence(card: &Card) -> String {
    format!("If you don’t answer: {}", answer(card, transfer::DECLINE))
}

pub fn deadline(left_ms: i64) -> (String, bool) {
    (crate::model::left_phrase(left_ms, 0), left_ms < 300_000)
}

/// Desktop shows the English supplied by Approvals rather than rendering the
/// card’s phrases itself. Those words must describe the signed parties and the
/// scope of the key before the person can approve them.
pub fn words_match(card: &Card) -> bool {
    let Some(filing) = &card.recovery_transfer else {
        return false;
    };
    let transfer = filing.transfer();
    let giver = &transfer.sender.name;
    let receiver = &transfer.receiver.name;
    card.prompt == format!("Give the recovery key of {giver} to {receiver}?")
        && card
            .facts
            .get(2)
            .is_some_and(|(_, opens)| opens == KEY_OPENS)
        && card.facts.get(3).is_some_and(|(_, later)| {
            later == &format!("Removing {receiver} doesn't take the key back")
                || later == &format!("Removing {receiver} doesn’t take the key back")
        })
        && answer(card, crate::recovery_transfer_card::ALLOW) == GIVE
        && answer(card, crate::recovery_transfer_card::DECLINE) == permission_words::DECLINE
}

#[derive(Debug, PartialEq, Eq)]
pub struct Row {
    pub label: &'static str,
    pub value: String,
    pub fingerprint: Option<String>,
}

/// A checked card's computer names come from the statement, not from its
/// English summary or this app’s inventory. Full fingerprints get their own line.
pub fn rows(card: &Card) -> Vec<Row> {
    let Some(filing) = &card.recovery_transfer else {
        return Vec::new();
    };
    let transfer = filing.transfer();
    let (a, b) = transfer.short_ids();
    let computer = |label, name: &str, id: String| {
        let (value, fingerprint) = if id.len() > 8 {
            (name.to_owned(), Some(id))
        } else {
            (format!("{name} (…{id})"), None)
        };
        Row {
            label,
            value,
            fingerprint,
        }
    };
    let mut rows = vec![
        computer(FROM, &transfer.sender.name, a),
        computer(TO, &transfer.receiver.name, b),
    ];
    for (index, label) in [(2, OPENS), (3, LATER)] {
        if let Some((_, value)) = card.facts.get(index) {
            let value = value
                .strip_suffix(" doesn't take the key back")
                .map_or_else(
                    || value.clone(),
                    |name| format!("{name} doesn’t take the key back"),
                );
            rows.push(Row {
                label,
                value,
                fingerprint: None,
            });
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn recovery_transfer_rows_name_two_distinct_computers_even_with_the_same_name() {
        let value: Value = serde_json::from_str(include_str!(
            "../../../../../../fixtures/vault-recovery-transfer-served-v1/local-wins.json"
        ))
        .unwrap();
        let mut card = crate::wire::consent::card(&value["cases"][1]["reply"]).unwrap();
        assert!(words_match(&card));
        let details = rows(&card);
        assert_eq!(details.len(), 4);
        assert_eq!(details[0].value, "Café Oak");
        assert_eq!(details[1].value, "Café Oak");
        assert_eq!(
            details[0].fingerprint.as_deref(),
            Some("9a1b770246dc582398a10d395abc782d")
        );
        assert_eq!(
            details[1].fingerprint.as_deref(),
            Some("cc397b399340c1ac6b296d735abc782d")
        );
        card.prompt = "Give the recovery key of Café Oak to Lake Desk?".into();
        assert!(
            !words_match(&card),
            "the supplied question must name the signed receiver"
        );
    }
}
