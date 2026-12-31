//! The words of the automatic package updates switch and of each offer's
//! eligibility. What may be shown and changed is decided in `auto_updates`.

use super::service::Projection;
use crate::clock::Zone;
use crate::wire::projects::automatic::{Answer, Eligibility};
use crate::wire::projects::kinds::Installed;

pub const TITLE: &str = "Automatic package updates";
pub const SCOPE: &str = "Applies to all computers. Updates can install 24 hours after publication.";
pub const ACCESS: &str = "CortexKit updates can add access. Other publishers’ updates need prior approval and can’t add access.";
pub const UNAVAILABLE: &str = "Couldn’t check this setting. Refresh Updates to try again.";
pub const CHANGED: &str =
    "The setting changed on another device. Check the current setting before changing it again.";

pub fn explanation(on: bool) -> &'static str {
    if on {
        "Major versions, choices, new connections and removals still need review."
    } else {
        "Turning this on or off asks you to verify it\u{2019}s you."
    }
}

/// No receipt is used as the current switch value. A replay, for example,
/// can report an earlier successful change after someone switched it back.
pub fn feedback(
    answer: &Answer,
    prompt: Option<&crate::wire::settings::lifecycle::OperatorPrompt>,
) -> Option<std::borrow::Cow<'static, str>> {
    Some(
        match answer {
            Answer::Recorded(_) => return None,
            Answer::Changed(_) => CHANGED,
            Answer::Declined => "The change was declined.",
            Answer::Unavailable => {
                return Some(crate::wire::projects::cannot_ask_words(
                    "This computer couldn’t ask you to verify it’s you.",
                    prompt,
                ));
            }
            Answer::Blocked => "This computer couldn’t ask you to verify it’s you.",
            Answer::TimedOut => "Verifying it\u{2019}s you took too long.",
            Answer::NotReady => "This computer is still catching up. Refresh Updates to try again.",
            Answer::KeyConflict | Answer::NotSent => {
                "The setting didn’t change. Refresh Updates to try again."
            }
            Answer::Unknown => "Couldn’t tell if the change was saved. Refresh Updates to check.",
        }
        .into(),
    )
}

/// Eligibility can be reported with the switch off. It never tells us
/// whether or when a particular version will be installed.
pub fn reason(eligibility: Eligibility, zone: Zone) -> Option<String> {
    use Eligibility::*;
    let words = match eligibility {
        Unclassified => return None,
        Eligible => "Can update by itself",
        After(ms) => match zone.at(ms) {
            Some(time) => {
                return Some(format!(
                    "Can update by itself after {}",
                    time.format("%-d %b, %H:%M")
                ));
            }
            None => "Needs your review",
        },
        Major => "Major version change",
        Publisher => "Publisher approval required",
        Access => "Review access",
        Choices => "Choices required",
        Connection => "New connection required",
        Removal => "Removes a package",
        Tried => "Already tried",
        Incomplete => "Review incomplete",
        NeedsPerson => "Needs your review",
    };
    Some(words.into())
}

/// What an offer's row says of its eligibility while the automatic updates
/// switch is known to be `on`, or not. When an update becomes eligible
/// matters only then: with the switch off, the time reads as if the update
/// weren't possible before it. The other reasons say what a person meets in
/// the review, whichever way the switch stands.
pub fn offer_reason(eligibility: Eligibility, on: bool, zone: Zone) -> Option<String> {
    match eligibility {
        Eligibility::After(ms) if !on && zone.at(ms).is_some() => None,
        _ => reason(eligibility, zone),
    }
}

/// A pending local approval can leave both the old and new release in
/// inventory. Attach the date only to the same selected row, never by name.
pub fn installed(offers: &Projection, selected: &Installed, zone: Zone) -> Option<String> {
    let mut matching = offers.rows().iter().filter(|row| {
        row.inventory.pinned == Some(true) && row.inventory.installed.as_ref() == Some(selected)
    });
    let change = matching.next()?.inventory.updated_automatically.as_ref()?;
    if matching.next().is_some() {
        return None;
    }
    let date = zone.at(change.at_ms)?;
    Some(format!(
        "Updated automatically on {}",
        date.format("%-d %b")
    ))
}

#[cfg(test)]
mod tests {
    use super::super::service::Freshness;
    use super::*;
    use crate::wire::projects::kinds::ApprovalHere;
    use crate::wire::projects::update_check::installed_reply;

    #[test]
    fn dates_describe_the_offer_or_selected_version_without_claiming_an_approval() {
        use super::super::service::DiscoveryStamp;
        let records: Vec<serde_json::Value> =
            serde_json::from_str(fixture!("catalog-auto-updates-v1/inventory.json")).unwrap();
        let snapshot = |case: &str| {
            let row = records.iter().find(|row| row["case"] == case).unwrap();
            installed_reply(row["reply_bytes"].as_str().unwrap().as_bytes()).unwrap()
        };
        let view = |case: &str| {
            Projection::from_read(
                snapshot(case),
                DiscoveryStamp {
                    generation: 1,
                    target: "local".into(),
                    accepted_read: 1,
                },
                Freshness::Current,
            )
        };
        let offers = view("terminal-too_new");
        let first = &offers.rows()[0];
        assert!(first.choice().is_some());
        // The offer is judged even while the switch is off.
        assert!(!snapshot("terminal-too_new").automatic.unwrap().on());
        assert_eq!(
            reason(first.inventory.eligibility.unwrap(), Zone::Utc).as_deref(),
            Some("Can update by itself after 15 Oct, 09:00")
        );
        let too_new = first.inventory.eligibility.unwrap();
        assert_eq!(offer_reason(too_new, false, Zone::Utc), None);
        assert_eq!(
            offer_reason(too_new, true, Zone::Utc).as_deref(),
            Some("Can update by itself after 15 Oct, 09:00")
        );
        for on in [false, true] {
            assert_eq!(
                offer_reason(Eligibility::Access, on, Zone::Utc).as_deref(),
                Some("Review access")
            );
        }
        assert_eq!(reason(Eligibility::Unclassified, Zone::Utc), None);
        assert_eq!(
            reason(Eligibility::After(i64::MAX), Zone::Utc).as_deref(),
            Some("Needs your review")
        );
        let offers = view("terminal-waiting-for-local-approval");
        let [old, new] = offers.rows() else {
            panic!("expected both records")
        };
        assert_eq!(
            installed(
                &offers,
                old.inventory.installed.as_ref().unwrap(),
                Zone::Utc
            ),
            None
        );
        assert_eq!(
            installed(
                &offers,
                new.inventory.installed.as_ref().unwrap(),
                Zone::Utc
            )
            .as_deref(),
            Some("Updated automatically on 25 Oct")
        );
        assert_eq!(new.inventory.approval_here, Some(ApprovalHere::Needed));
    }
}
