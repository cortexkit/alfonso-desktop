//! What a kind of project is called wherever one shows.

use super::Kind;

/// The kind of project that a folder holding a Git repository starts as.
pub const SOFTWARE: &str = "@cortexkit/domain-software";

/// The kind of project a personal project with no folder uses, by Agent
/// Coordination's name for it. No CortexKit offers it yet: it comes once
/// Magic Context publishes a memory pack for it and the signed
/// defaults list it.
pub const PERSONAL: &str = "@cortexkit/domain-personal";

/// A kind's built-in name, for a kind Entorhinal gives no title. Only
/// CortexKit's own kinds have one; any other shows as the domain package
/// Entorhinal names.
pub fn kind_name(domain: &str) -> String {
    match domain {
        SOFTWARE => "Software engineering".into(),
        "@cortexkit/domain-research" => "Research".into(),
        PERSONAL => "Personal".into(),
        other => other.into(),
    }
}

fn kind<'a>(domain: &str, kinds: Option<&'a [Kind]>) -> Option<&'a Kind> {
    kinds?.iter().find(|kind| kind.domain == domain)
}

/// A kind's name wherever one shows: the title the signed defaults list
/// gives it, or else its built-in name ([`kind_name`]).
pub fn kind_title(domain: &str, kinds: Option<&[Kind]>) -> String {
    kind(domain, kinds)
        .and_then(Kind::title)
        .map_or_else(|| kind_name(domain), str::to_owned)
}

/// What a kind is for, as the signed defaults list says, for the line
/// under it in the Kind menu.
pub fn kind_summary<'a>(domain: &str, kinds: Option<&'a [Kind]>) -> Option<&'a str> {
    kind(domain, kinds).and_then(Kind::summary)
}
