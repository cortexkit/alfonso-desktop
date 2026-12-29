//! Names people see and identifiers the service uses for private personas.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::wire::persona_authoring::{SLUG_MAX, Slug};

pub const DUPLICATE: &str = "Another persona on this computer has this name.";

pub fn duplicate(title: &str, existing: impl IntoIterator<Item = impl AsRef<str>>) -> bool {
    let title = title.trim().to_lowercase();
    !title.is_empty()
        && existing
            .into_iter()
            .any(|other| other.as_ref().trim().to_lowercase() == title)
}

/// A valid display name can have no letters the wire identifier accepts.
/// Keep the display name intact; use a neutral identifier in that case.
pub fn slug(title: &str, mut taken: impl FnMut(&Slug) -> bool) -> Option<Slug> {
    let title = title.trim();
    if title.is_empty() {
        return None;
    }
    let mut stem = String::new();
    let mut between_words = false;
    for ch in title.nfd().filter(|ch| !is_combining_mark(*ch)) {
        if ch.is_ascii_alphanumeric() {
            if between_words && !stem.is_empty() {
                stem.push('-');
            }
            stem.push(ch.to_ascii_lowercase());
            between_words = false;
            if stem.len() >= SLUG_MAX {
                break;
            }
        } else {
            between_words = true;
        }
    }
    if stem.is_empty() {
        stem.push_str("persona");
    }
    for number in 1.. {
        let suffix = if number == 1 {
            String::new()
        } else {
            format!("-{number}")
        };
        let prefix = &stem[..stem.len().min(SLUG_MAX - suffix.len())];
        let candidate = Slug::parse(&format!("{}{suffix}", prefix.trim_end_matches('-')))?;
        if !taken(&candidate) {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_keep_ascii_words_after_decomposing_accents() {
        assert_eq!(
            slug("Überblick: étapes 2", |_| false).unwrap().as_str(),
            "uberblick-etapes-2"
        );
        assert_eq!(slug("日本語", |_| false).unwrap().as_str(), "persona");
        assert_eq!(slug("  ", |_| false), None);
    }

    #[test]
    fn slugs_leave_room_for_the_first_available_suffix() {
        let title = format!("{} name", "a".repeat(SLUG_MAX - 2));
        let next = slug(&title, |slug| !slug.as_str().ends_with("-3")).unwrap();
        assert_eq!(next.as_str(), format!("{}-3", "a".repeat(SLUG_MAX - 2)));
        assert_eq!(next.as_str().len(), SLUG_MAX);
        assert_eq!(
            slug("東京", |slug| slug.as_str() == "persona")
                .unwrap()
                .as_str(),
            "persona-2"
        );
    }

    #[test]
    fn duplicate_names_ignore_case_and_outer_space_only() {
        assert!(duplicate(" ÜberBlick ", ["überblick"]));
        assert!(!duplicate("Team One", ["team  one", "Team-Other"]));
        assert!(!duplicate(" ", [""]));
    }
}
