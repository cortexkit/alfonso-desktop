//! A memory that somebody else changed while a person was changing it here.
//! Its newer text stands beside the person's own words, so that they save
//! theirs knowing what they replace.

use super::category_words;
use crate::wire::memories::Memory;

pub const NOW_SAYS: &str = "This memory now says:";
/// Puts the newer text into the field.
pub const USE_THIS: &str = "Use this text";
/// At Save, once a save was refused because the memory changed and its newer
/// text stands above.
pub const PRESS_SAVE_AGAIN: &str = "This memory changed since you opened it. Its newer text stands above. Press Save again to keep yours.";
/// The most lines of the newer text in sight. The rest scrolls.
pub const LINES: usize = 8;

/// What a memory says and how it is filed, as its fields show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub text: String,
    /// Empty while it isn't set.
    pub importance: String,
    pub category: String,
}

impl Said {
    pub fn of(memory: &Memory) -> Self {
        Self {
            text: memory.content.clone(),
            importance: memory
                .importance
                .map_or_else(String::new, |n| n.to_string()),
            category: memory.category.clone(),
        }
    }
}

/// Whether two texts of a memory say the same. Magic Context leaves out
/// blanks and empty lines at either end, so they are no difference.
pub fn same_text(one: &str, other: &str) -> bool {
    one.trim() == other.trim()
}

/// What stands beside the person's own words.
#[derive(Debug, PartialEq, Eq)]
pub struct Newer<'a> {
    pub text: &'a str,
    /// The category and the importance, where they changed too.
    pub others: Option<String>,
}

/// The memory's newer text, while the person's words, `typed`, are neither it
/// nor the text they began from. `opened` is the memory they began from, and
/// `now` the memory as it was last read.
pub fn newer<'a>(typed: &str, opened: &Said, now: &'a Said) -> Option<Newer<'a>> {
    let stands = !same_text(&now.text, &opened.text)
        && !same_text(typed, &opened.text)
        && !same_text(typed, &now.text);
    if !stands {
        return None;
    }
    let category = (now.category != opened.category)
        .then(|| format!("Category: {}", category_words(&now.category)));
    let importance = (now.importance != opened.importance).then(|| {
        let set = Some(now.importance.as_str()).filter(|n| !n.is_empty());
        format!("Importance: {}", set.unwrap_or("Not set"))
    });
    let others: Vec<_> = category.into_iter().chain(importance).collect();
    Some(Newer {
        text: &now.text,
        others: (!others.is_empty()).then(|| others.join(" · ")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str, importance: &str, category: &str) -> Said {
        Said {
            text: text.into(),
            importance: importance.into(),
            category: category.into(),
        }
    }

    #[test]
    fn the_newer_text_stands_only_beside_words_of_the_persons_own() {
        let opened = said("Ask first.", "50", "swe:naming");
        let now = said("Ask twice.", "50", "swe:naming");
        let beside = |typed: &str| newer(typed, &opened, &now).map(|newer| newer.text);
        assert_eq!(beside("Ask first, always."), Some("Ask twice."));
        assert_eq!(beside("Ask first.\n"), None, "left as it was opened");
        assert_eq!(beside(" Ask twice."), None, "the newer text itself");
        assert_eq!(newer("Mine.", &opened, &opened), None, "nothing changed");
        let filed = said("Ask first.\n", "80", "swe:constraints");
        assert_eq!(newer("Mine.", &opened, &filed), None, "the same text");
    }

    #[test]
    fn a_line_names_the_category_and_the_importance_that_changed_too() {
        let opened = said("Ask first.", "50", "swe:naming");
        let others = |importance: &str, category: &str| {
            let now = said("Ask twice.", importance, category);
            newer("Mine.", &opened, &now).unwrap().others
        };
        assert_eq!(others("50", "swe:naming"), None);
        assert_eq!(
            others("80", "swe:constraints").as_deref(),
            Some("Category: Constraints · Importance: 80")
        );
        assert_eq!(
            others("80", "swe:naming").as_deref(),
            Some("Importance: 80")
        );
        assert_eq!(
            others("", "swe:naming").as_deref(),
            Some("Importance: Not set")
        );
    }
}
