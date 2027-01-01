use super::{Failure, Persona, PersonaSource, Versions, persona_computer};
use crate::panes::details_dialog::shown_source::ShownSource;

pub struct PendingPersona {
    pub sentence: String,
    pub link: Option<&'static str>,
    instructions: bool,
    persona_waits: bool,
    base_waits: bool,
}

/// A private version is not necessarily a change made for this Fonso. Only
/// an exact match to the version confirmed by its instructions editor counts.
pub fn pending_persona(
    pending: Option<&Persona>,
    base: Option<&Persona>,
    current: Option<&Persona>,
    saved_instructions: Option<&Persona>,
    versions: &Versions,
    name: &str,
    offered: bool,
) -> Option<PendingPersona> {
    let instructions = pending
        .zip(saved_instructions)
        .is_some_and(|(pending, saved)| {
            saved.id == pending.id
                && pending.digest().is_some()
                && saved.digest() == pending.digest()
        });
    let persona_name = pending.map(|pending| {
        if instructions {
            "Your new instructions".into()
        } else {
            with_version(pending, versions.title(pending))
        }
    });
    let base_name = base.map(|base| with_version(base, &base.title));
    let (what, verb) = match (persona_name, base_name) {
        (Some(persona), Some(base)) => (format!("{persona} and {base}"), "count"),
        (Some(persona), None) => (persona, if instructions { "count" } else { "counts" }),
        (None, Some(base)) => (base, "counts"),
        (None, None) => return None,
    };
    let mut words = PendingPersona {
        sentence: format!("{what} {verb} from {name}’s next refresh."),
        link: None,
        instructions,
        persona_waits: pending.is_some(),
        base_waits: base.is_some(),
    };
    words.link = (offered
        && pending
            .or(current)
            .and_then(Persona::pending_selector)
            .is_some())
    .then_some(if words.plural() {
        "Use them now…"
    } else {
        "Use it now…"
    });
    Some(words)
}

fn with_version(persona: &Persona, title: &str) -> String {
    if let PersonaSource::Catalog { version, .. } = &persona.source
        && !persona.is_private()
        && !version.is_empty()
    {
        format!("{title} {version}")
    } else {
        // A private digest is how the service identifies a version, not a
        // version name to show in the row.
        title.to_owned()
    }
}

impl PendingPersona {
    fn plural(&self) -> bool {
        self.instructions || (self.persona_waits && self.base_waits)
    }

    pub fn question(&self) -> &'static str {
        match (self.instructions, self.persona_waits, self.base_waits) {
            (true, _, true) => "Use the new instructions and Fonso base now?",
            (true, _, false) => "Use the new instructions now?",
            (false, true, true) => "Use the new persona and Fonso base now?",
            (false, _, true) => "Use the new Fonso base now?",
            (false, _, false) => "Use the new persona now?",
        }
    }

    pub fn confirm(&self) -> &'static str {
        if self.plural() {
            "Use them now"
        } else {
            "Use it now"
        }
    }

    pub fn cost(&self, name: &str) -> String {
        let when = if self.plural() {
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

    fn catalog(id: &str, title: &str, version: &str) -> Persona {
        Persona {
            id: id.into(),
            title: title.into(),
            source: PersonaSource::Catalog {
                package: id.into(),
                version: version.into(),
            },
        }
    }

    #[test]
    fn pending_persona_and_base_name_only_what_waits() {
        let current = catalog("@example/persona", "Software Head", "1.2.7");
        let next = catalog("@example/persona", "Software Head", "1.2.8");
        let base = catalog("@example/base", "Fonso base", "1.3.6");
        let instructions = Persona {
            id: "local:vesper".into(),
            title: "Assistant for vesper".into(),
            source: PersonaSource::Local {
                digest: Some("ab".repeat(32)),
            },
        };
        for (persona, base, saved, sentence, question, plural) in [
            (
                Some(&next),
                None,
                None,
                "Software Head 1.2.8 counts from vesper’s next refresh.",
                "Use the new persona now?",
                false,
            ),
            (
                None,
                Some(&base),
                None,
                "Fonso base 1.3.6 counts from vesper’s next refresh.",
                "Use the new Fonso base now?",
                false,
            ),
            (
                Some(&next),
                Some(&base),
                None,
                "Software Head 1.2.8 and Fonso base 1.3.6 count from vesper’s next refresh.",
                "Use the new persona and Fonso base now?",
                true,
            ),
            (
                Some(&instructions),
                Some(&base),
                Some(&instructions),
                "Your new instructions and Fonso base 1.3.6 count from vesper’s next refresh.",
                "Use the new instructions and Fonso base now?",
                true,
            ),
        ] {
            let words = pending_persona(
                persona,
                base,
                Some(&current),
                saved,
                &Versions::Reading,
                "vesper",
                true,
            )
            .unwrap();
            let (button, pronoun) = if plural {
                ("Use them now", "they count")
            } else {
                ("Use it now", "it counts")
            };
            assert_eq!(words.sentence, sentence);
            assert_eq!(words.question(), question);
            assert_eq!(words.confirm(), button);
            assert_eq!(words.link, Some(format!("{button}…").as_str()));
            assert!(
                words
                    .cost("vesper")
                    .contains(&format!("Otherwise {pronoun} from its next refresh"))
            );
        }

        let words = pending_persona(
            None,
            Some(&base),
            None,
            None,
            &Versions::Reading,
            "vesper",
            true,
        )
        .unwrap();
        assert_eq!(
            words.sentence,
            "Fonso base 1.3.6 counts from vesper’s next refresh."
        );
        assert_eq!(words.link, None);
    }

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
            None,
            None,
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
            None,
            None,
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
        let words = pending_persona(
            Some(&pending),
            None,
            None,
            None,
            &Versions::Reading,
            "vesper",
            false,
        )
        .unwrap();
        assert_eq!(
            words.sentence,
            "Notes 2.0.0 counts from vesper’s next refresh."
        );
        assert_eq!(words.link, None);
        assert!(
            pending_persona(
                None,
                None,
                None,
                Some(&pending),
                &Versions::Reading,
                "vesper",
                true
            )
            .is_none()
        );
    }

    #[test]
    fn pending_private_persona_without_an_exact_version_cannot_be_applied_now() {
        let pending = Persona {
            id: "local:notes".into(),
            title: "Notes".into(),
            source: PersonaSource::Local { digest: None },
        };
        let words = pending_persona(
            Some(&pending),
            None,
            None,
            None,
            &Versions::Reading,
            "vesper",
            true,
        )
        .unwrap();
        assert_eq!(words.sentence, "Notes counts from vesper’s next refresh.");
        assert_eq!(words.link, None);
    }
}
