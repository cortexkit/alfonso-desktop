/// The kind of persona selector reported by the computer. A malformed private
/// selector must stay visible where choices are shown, but cannot authorize use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selector<'a> {
    /// An installed Catalog package name.
    Catalog,
    /// An exact private persona selector, with its immutable version digest.
    Private { digest: &'a str },
    /// A selector beginning with `local:` that fails the private grammar.
    MalformedPrivate,
}

impl Selector<'_> {
    /// Whether a nonempty version can belong to this selector. A private
    /// version must be the exact digest; a Catalog version is a separate value.
    pub fn matches_version(self, version: &str) -> bool {
        match self {
            Self::Catalog => !version.is_empty(),
            Self::Private { digest } => version == digest,
            Self::MalformedPrivate => false,
        }
    }
}

/// Classify a selector without normalizing it or constructing a new identity.
pub fn classify_selector(selector: &str) -> Selector<'_> {
    if !selector.starts_with("local:") {
        return Selector::Catalog;
    }
    let Some((slug, digest)) = selector
        .strip_prefix("local:persona-")
        .and_then(|private| private.split_once('@'))
    else {
        return Selector::MalformedPrivate;
    };
    if (1..=114).contains(&slug.len())
        && slug.split('-').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
        && digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        Selector::Private { digest }
    } else {
        Selector::MalformedPrivate
    }
}
