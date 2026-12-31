use super::{Failure, Persona, PersonaSource, Versions, persona_computer};
use crate::panes::details_dialog::shown_source::ShownSource;

pub struct PendingPersona {
    pub sentence: String,
    pub link: Option<&'static str>,
    instructions: bool,
}

/// A private version is not necessarily a change made for this Fonso. Only
/// an exact match to the version confirmed by its instructions editor counts.
pub fn pending_persona(
    pending: Option<&Persona>,
    saved_instructions: Option<&Persona>,
    versions: &Versions,
    name: &str,
    offered: bool,
) -> Option<PendingPersona> {
    let pending = pending?;
    let instructions = saved_instructions.is_some_and(|saved| {
        saved.id == pending.id && pending.digest().is_some() && saved.digest() == pending.digest()
    });
    let title = versions.title(pending);
    let sentence = if instructions {
        format!("Your new instructions count from {name}’s next refresh.")
    } else if let PersonaSource::Catalog { version, .. } = &pending.source
        && !pending.is_private()
        && !version.is_empty()
    {
        format!("{title} {version} counts from {name}’s next refresh.")
    } else {
        // A private digest is how the service identifies a version, not a
        // version name to show in the row.
        format!("{title} counts from {name}’s next refresh.")
    };
    let link = (offered && pending.pending_selector().is_some()).then_some(if instructions {
        "Use them now…"
    } else {
        "Use it now…"
    });
    Some(PendingPersona {
        sentence,
        link,
        instructions,
    })
}

impl PendingPersona {
    pub fn question(&self) -> &'static str {
        if self.instructions {
            "Use the new instructions now?"
        } else {
            "Use the new persona now?"
        }
    }

    pub fn confirm(&self) -> &'static str {
        if self.instructions {
            "Use them now"
        } else {
            "Use it now"
        }
    }

    pub fn cost(&self, name: &str) -> String {
        let when = if self.instructions {
            "they count"
        } else {
            "it counts"
        };
        format!(
            "{name} reads its whole prompt again on its next reply. That one reply costs more. Otherwise {when} from its next refresh, at no extra cost."
        )
    }
}

pub fn pending_refusal(failure: &Failure, source: &ShownSource) -> (Option<String>, bool) {
    if super::needs_saved_check(failure) {
        return (Some(super::super::UNANSWERED.into()), true);
    }
    (
        Some(super::change_refusal(failure, persona_computer(source))),
        *failure == Failure::Unanswered,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_instructions_require_evidence_for_the_exact_private_version() {
        let private = |digest: &str| Persona {
            id: "local:assistant-for-vesper".into(),
            title: "Assistant for vesper".into(),
            source: PersonaSource::Local {
                digest: Some(digest.repeat(32)),
            },
        };
        let pending = private("ab");
        let words = pending_persona(
            Some(&pending),
            Some(&pending),
            &Versions::Reading,
            "vesper",
            true,
        )
        .unwrap();
        assert_eq!(
            words.sentence,
            "Your new instructions count from vesper’s next refresh."
        );
        assert_eq!(words.link, Some("Use them now…"));
        let different = private("cd");
        let words = pending_persona(
            Some(&pending),
            Some(&different),
            &Versions::Reading,
            "vesper",
            true,
        )
        .unwrap();
        assert_eq!(
            words.sentence,
            "Assistant for vesper counts from vesper’s next refresh."
        );
        assert_eq!(words.link, Some("Use it now…"));
    }

    #[test]
    fn pending_catalog_persona_names_the_version_even_if_it_cannot_be_applied_now() {
        let pending = Persona {
            id: "@example/persona-notes".into(),
            title: "Notes".into(),
            source: PersonaSource::Catalog {
                package: "@example/persona-notes".into(),
                version: "2.0.0".into(),
            },
        };
        let words =
            pending_persona(Some(&pending), None, &Versions::Reading, "vesper", false).unwrap();
        assert_eq!(
            words.sentence,
            "Notes 2.0.0 counts from vesper’s next refresh."
        );
        assert_eq!(words.link, None);
        assert!(
            pending_persona(None, Some(&pending), &Versions::Reading, "vesper", true).is_none()
        );
    }

    #[test]
    fn pending_private_persona_without_an_exact_version_cannot_be_applied_now() {
        let pending = Persona {
            id: "local:notes".into(),
            title: "Notes".into(),
            source: PersonaSource::Local { digest: None },
        };
        let words =
            pending_persona(Some(&pending), None, &Versions::Reading, "vesper", true).unwrap();
        assert_eq!(words.sentence, "Notes counts from vesper’s next refresh.");
        assert_eq!(words.link, None);
    }
}
