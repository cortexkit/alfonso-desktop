//! How a model is named to the person: by Occipital's catalog name for it
//! where one is held, and by its id otherwise. The reads that bring the
//! names are `alfonso-wire`'s, which passes this module on under its own.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::transcript::{ModelFallback, ModelFallbackCause, ModelFallbackReason};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct ModelName {
    pub name: String,
    pub provider: Option<String>,
    pub variant: Option<String>,
}

/// `None` is an answered lookup with no catalog name, not a failed lookup.
pub type Names = BTreeMap<String, Option<ModelName>>;

/// The catalog takes the routing provider and model together, unless the
/// model already carries that provider. Bare ids have no prefix to add.
pub fn id(model: &str, provider: Option<&str>) -> String {
    match provider {
        Some(provider)
            if model
                .strip_prefix(provider)
                .is_none_or(|rest| !rest.starts_with('/')) =>
        {
            format!("{provider}/{model}")
        }
        _ => model.to_owned(),
    }
}

/// A model as the held catalog answer for its exact id names it, with its
/// variant, or the id itself when no held answer names it. Provider labels
/// are not part of a model's name.
fn named(id: &str, names: &Names) -> String {
    match names.get(id).and_then(Option::as_ref) {
        Some(name) => match name
            .variant
            .as_deref()
            .filter(|variant| !variant.is_empty())
        {
            Some(variant) => format!("{} ({variant})", name.name),
            None => name.name.clone(),
        },
        None => id.to_string(),
    }
}

/// Uses only held catalog answers; provider labels are not part of a model's name.
pub fn fallback_words(requested: &str, answered: &str, names: &Names) -> String {
    format!(
        "Answered by {} instead of {}",
        named(answered, names),
        named(requested, names)
    )
}

/// The one sentence under a reply that another model wrote: which model
/// answered, which one was asked for, and, when the host recorded it, that
/// the first refused this request or an earlier one in the same run, on
/// cybersecurity grounds when the provider named that category. A cause this
/// app has no words for, or no recorded reason, says only which model
/// answered instead of which. Each model is named by the catalog answers held
/// now, and by its stored id where none names it.
pub fn fallback_note(fallback: &ModelFallback, names: &Names) -> String {
    let refused = match fallback.reason.as_ref().map(|reason| &reason.cause) {
        Some(ModelFallbackCause::RefusedHere) => "this request",
        Some(ModelFallbackCause::Round) => "an earlier request",
        Some(ModelFallbackCause::Other(_)) | None => {
            return format!(
                "{}.",
                fallback_words(&fallback.requested, &fallback.answered, names)
            );
        }
    };
    let grounds = match fallback
        .reason
        .as_ref()
        .and_then(|reason| reason.category.as_deref())
    {
        Some("cyber") => " on cybersecurity grounds",
        _ => "",
    };
    format!(
        "{} answered after {} refused {refused}{grounds}.",
        named(&fallback.answered, names),
        named(&fallback.requested, names)
    )
}

/// The sentence under [`fallback_words`] that says why another model
/// answered: the first model refused this reply, or an earlier one in the
/// same run. Any other cause has no sentence. Only a category this app has
/// words for is named; any other, and a reason with no category, leaves the
/// plain sentence.
pub fn fallback_reason_words(reason: Option<&ModelFallbackReason>) -> Option<&'static str> {
    let reason = reason?;
    match (&reason.cause, reason.category.as_deref()) {
        (ModelFallbackCause::RefusedHere, Some("cyber")) => {
            Some("It refused this reply on cybersecurity grounds.")
        }
        (ModelFallbackCause::Round, Some("cyber")) => {
            Some("It refused an earlier reply on cybersecurity grounds.")
        }
        (ModelFallbackCause::RefusedHere, _) => Some("It refused this reply."),
        (ModelFallbackCause::Round, _) => Some("It refused an earlier reply."),
        (ModelFallbackCause::Other(_), _) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opus_names() -> Names {
        Names::from([
            (
                "claude-opus-4-8".into(),
                Some(ModelName {
                    name: "Claude Opus 4.8".into(),
                    provider: Some("Anthropic".into()),
                    variant: None,
                }),
            ),
            (
                "claude-opus-5-5".into(),
                Some(ModelName {
                    name: "Claude Opus 5.5".into(),
                    provider: Some("Anthropic".into()),
                    variant: None,
                }),
            ),
        ])
    }

    #[test]
    fn fallback_reason_words_follow_the_reported_cause_and_category() {
        let page = crate::transcript::page(include_bytes!(
            "../../../fixtures/phone-reader-fallback-reason-v2/01-newest-page.json"
        ))
        .unwrap();
        let mut reasons = page
            .messages
            .iter()
            .map(|row| row.model_fallback.as_ref().unwrap().reason.clone());
        for (expected, plain) in [
            (
                "It refused this reply on cybersecurity grounds.",
                "It refused this reply.",
            ),
            (
                "It refused an earlier reply on cybersecurity grounds.",
                "It refused an earlier reply.",
            ),
        ] {
            let mut reason = reasons.next().flatten().unwrap();
            assert_eq!(fallback_reason_words(Some(&reason)), Some(expected));
            reason.category = Some("future_category".into());
            assert_eq!(fallback_reason_words(Some(&reason)), Some(plain));
            reason.cause = ModelFallbackCause::Other("future_cause".into());
            reason.category = Some("cyber".into());
            assert_eq!(fallback_reason_words(Some(&reason)), None);
        }
        assert_eq!(
            fallback_reason_words(reasons.next().unwrap().as_ref()),
            None
        );
        // The provider named no category: the plain sentence, as for one
        // this app has no words for.
        let uncategorized = reasons.next().flatten().unwrap();
        assert_eq!(uncategorized.category, None);
        assert_eq!(
            fallback_reason_words(Some(&uncategorized)),
            Some("It refused this reply.")
        );
    }

    #[test]
    fn fallback_note_names_both_models_and_why_in_one_sentence() {
        let page = crate::transcript::page(include_bytes!(
            "../../../fixtures/phone-reader-fallback-reason-v2/01-newest-page.json"
        ))
        .unwrap();
        let fallbacks: Vec<ModelFallback> = page
            .messages
            .iter()
            .map(|row| row.model_fallback.clone().unwrap())
            .collect();
        let names = opus_names();
        let said: Vec<String> = fallbacks
            .iter()
            .map(|fallback| fallback_note(fallback, &names))
            .collect();
        assert_eq!(
            said,
            [
                "Claude Opus 4.8 answered after Claude Opus 5.5 refused this request on cybersecurity grounds.",
                "Claude Opus 4.8 answered after Claude Opus 5.5 refused an earlier request on cybersecurity grounds.",
                "Answered by Claude Opus 4.8 instead of Claude Opus 5.5.",
                "Claude Opus 4.8 answered after Claude Opus 5.5 refused this request.",
            ]
        );
        // With no held catalog answer each model is its stored id.
        assert_eq!(
            fallback_note(&fallbacks[1], &Names::new()),
            "claude-opus-4-8 answered after claude-opus-5-5 refused an earlier request on cybersecurity grounds."
        );
        // An explicit no-name answer is not a name either.
        let unnamed = Names::from([("claude-opus-5-5".into(), None)]);
        assert_eq!(
            fallback_note(&fallbacks[3], &unnamed),
            "claude-opus-4-8 answered after claude-opus-5-5 refused this request."
        );

        // A category this app has no words for leaves the cause alone, and a
        // cause it has no words for leaves the plain sentence.
        let mut round = fallbacks[1].clone();
        round.reason.as_mut().unwrap().category = Some("future_category".into());
        assert_eq!(
            fallback_note(&round, &names),
            "Claude Opus 4.8 answered after Claude Opus 5.5 refused an earlier request."
        );
        let mut unknown = fallbacks[0].clone();
        unknown.reason.as_mut().unwrap().cause = ModelFallbackCause::Other("future_cause".into());
        assert_eq!(
            fallback_note(&unknown, &names),
            "Answered by Claude Opus 4.8 instead of Claude Opus 5.5."
        );

        // A catalog variant is part of the name, as everywhere a model is named.
        let mut variant = names.clone();
        variant.insert(
            "claude-opus-5-5".into(),
            Some(ModelName {
                name: "Claude Opus 5.5".into(),
                provider: None,
                variant: Some("xhigh".into()),
            }),
        );
        assert_eq!(
            fallback_note(&fallbacks[3], &variant),
            "Claude Opus 4.8 answered after Claude Opus 5.5 (xhigh) refused this request."
        );
    }
}
