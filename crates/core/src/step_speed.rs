//! The speed words shared by the step log and the Cache pane.

use alfonso_wire::model_options::Options;

use crate::wire::steps::ServiceTiers;

pub const LABEL: &str = "Speed";

/// A compact row only says what the provider confirmed, not what the
/// request asked for.
pub fn compact(tiers: &ServiceTiers) -> Option<String> {
    let served = tiers.served.as_deref().filter(|tier| *tier != "standard")?;
    Some(Options::Speed.words(served))
}

#[derive(Debug, PartialEq, Eq)]
pub struct Fact {
    pub words: String,
    pub note: Option<&'static str>,
}

pub fn fact(tiers: &ServiceTiers) -> Option<Fact> {
    let words = |tier| Options::Speed.words(tier);
    let mut note = None;
    let words = match (tiers.applied.as_deref(), tiers.served.as_deref()) {
        (Some(applied), Some(served)) if applied != served => {
            format!("{} asked for, {} used", words(applied), words(served))
        }
        (_, Some(served)) => words(served),
        (Some(applied), None) => {
            note = Some("The provider didn’t say which speed it used.");
            format!("{} asked for", words(applied))
        }
        (None, None) => return None,
    };
    Some(Fact { words, note })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_speed_words_distinguish_what_was_requested_from_what_was_used() {
        let cases = [
            (None, None, None, None, None),
            (None, Some("standard"), None, Some("Standard"), None),
            (Some("fast"), Some("fast"), Some("Fast"), Some("Fast"), None),
            (
                Some("fast"),
                Some("standard"),
                None,
                Some("Fast asked for, Standard used"),
                None,
            ),
            (
                Some("flex"),
                None,
                None,
                Some("Flex asked for"),
                Some("The provider didn’t say which speed it used."),
            ),
            (
                Some("fast"),
                Some("provider-special"),
                Some("Provider-special"),
                Some("Fast asked for, Provider-special used"),
                None,
            ),
            (
                Some("newTier"),
                None,
                None,
                Some("NewTier asked for"),
                Some("The provider didn’t say which speed it used."),
            ),
            (
                None,
                Some("priority"),
                Some("Priority"),
                Some("Priority"),
                None,
            ),
        ];
        for (applied, served, suffix, detail, note) in cases {
            let tiers = ServiceTiers {
                applied: applied.map(Into::into),
                served: served.map(Into::into),
            };
            assert_eq!(compact(&tiers).as_deref(), suffix);
            assert_eq!(
                fact(&tiers),
                detail.map(|words| Fact {
                    words: words.into(),
                    note
                })
            );
        }
    }
}
