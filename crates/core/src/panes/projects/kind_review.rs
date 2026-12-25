//! The review shown before an existing project's kind changes. It says what
//! the new kind means for the memory pack the project uses, from
//! Entorhinal's preview of the proposed kind. The review offers the change
//! only when that answer fits what the app held when the review opened.

use crate::wire::projects::{
    Fallback, KindPreviewReply, PackChangePreview, PackRead, PackState, SelectedBy, kinds::Kind,
};

use super::{NO_KIND, kind_title, pack::CANT_READ, pack::left_behind};

/// The review's button that makes the change.
pub const CHANGE_KIND: &str = "Change kind";
/// What the review says while the preview is out.
pub const CHECKING: &str = "Checking what this means for project memories…";
/// What the review says when the new kind has no default pack, or more than
/// one, and the project has no pack of its own.
pub const NO_SINGLE_DEFAULT: &str = "There is no single default memory pack for this kind. Fonsos won’t be able to save new project memories. Existing memories stay available.";
/// What the review says when the preview couldn't tell.
pub const UNCHECKED: &str =
    "Alfonso couldn’t check whether Fonsos will be able to save new project memories.";

/// A kind as the review names it: its title, or None for no kind.
pub fn kind_label(domain: Option<&str>, kinds: Option<&[Kind]>) -> String {
    domain.map_or_else(|| NO_KIND.into(), |domain| kind_title(domain, kinds))
}

/// What the app held when the review opened, which the preview's answer
/// must agree with before it can offer the change.
pub struct Expected<'a> {
    pub project: &'a str,
    /// The kind proposed; `None` for no kind.
    pub kind: Option<&'a str>,
    /// The project's pack as the app last read it, if it has.
    pub pack: Option<&'a PackRead>,
}

/// What the new kind means for the project's memory pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The pack the project has of its own, by name, stays: a kind's
    /// default never replaces it.
    Keeps(String),
    /// The project has no pack of its own and will use this one, the new
    /// kind's default or, for no kind, the pack bundled for projects with
    /// none. `affected` counts its memories in categories that pack lacks.
    Uses { name: String, affected: Option<u64> },
    /// The new kind has no default pack, or more than one.
    NoSingleDefault,
    /// The preview couldn't tell: this computer can't preview a kind yet, it
    /// didn't count, or the app doesn't know the project's pack.
    Unknown,
    /// The answer doesn't fit the question asked, or there was none. It
    /// offers no change.
    Unreadable,
}

impl Outcome {
    /// Whether the review offers the change.
    pub fn offers_change(&self) -> bool {
        *self != Self::Unreadable
    }
}

pub fn outcome(expected: &Expected<'_>, reply: &KindPreviewReply) -> Outcome {
    let preview = match reply {
        KindPreviewReply::Read(preview) => preview,
        KindPreviewReply::Unsupported => return Outcome::Unknown,
        KindPreviewReply::Failed => return Outcome::Unreadable,
    };
    if !fits(expected, preview) {
        return Outcome::Unreadable;
    }
    // The pack the app read for the project: `Some(None)` when it has none
    // of its own, `None` when the app can't say.
    let held = match expected.pack {
        Some(read) if read.state == PackState::Set => read.pack.as_ref().map(Some),
        Some(read) if read.state == PackState::Unset => Some(None),
        _ => None,
    };
    let Some(held) = held else {
        return Outcome::Unknown;
    };
    // The preview names the project's own pack too; one that disagrees with
    // the app's read answers for a project the app isn't showing.
    if preview.current_pack.as_ref() != held {
        return Outcome::Unreadable;
    }
    if let Some(pack) = held {
        return Outcome::Keeps(pack.name.clone());
    }
    match &preview.default {
        Some(Fallback::Chosen {
            name,
            selected_by: SelectedBy::DomainDefault | SelectedBy::BundledDefault,
            ..
        }) => Outcome::Uses {
            name: name.clone(),
            affected: preview.affected,
        },
        Some(Fallback::Unresolved | Fallback::Conflict { .. }) => Outcome::NoSingleDefault,
        // A decoded reply that names no default, such as one that wasn't
        // counted, is an answer that doesn't settle the question.
        Some(Fallback::Chosen { .. } | Fallback::Unknown) | None => Outcome::Unknown,
    }
}

/// Whether `preview` answers the question the review asked: about its
/// project, about a kind rather than a pack, with a count or the reason
/// for its absence but not both, and with a default chosen by the rule the
/// proposed kind takes.
fn fits(expected: &Expected<'_>, preview: &PackChangePreview) -> bool {
    if preview.project_id != expected.project
        || preview.target_pack.is_some()
        || (preview.affected.is_some() && preview.count_unavailable.is_some())
    {
        return false;
    }
    match &preview.default {
        Some(Fallback::Chosen { selected_by, .. }) => !matches!(
            (expected.kind, selected_by),
            (None, SelectedBy::DomainDefault) | (Some(_), SelectedBy::BundledDefault)
        ),
        _ => true,
    }
}

/// The review's words: its title, what it says, and its buttons. `outcome`
/// is `None` while the preview is out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub title: String,
    pub says: String,
    /// The button that makes the change, when the review offers it.
    pub action: Option<&'static str>,
    pub close: &'static str,
}

/// `from` and `to` are the kinds as [`kind_label`] names them.
pub fn review(from: &str, to: &str, outcome: Option<&Outcome>) -> Review {
    let title = format!("Change Kind from {from} to {to}?");
    let offered = |says: String| Review {
        title: title.clone(),
        says,
        action: Some(CHANGE_KIND),
        close: "Cancel",
    };
    match outcome {
        None => Review {
            title: title.clone(),
            says: CHECKING.into(),
            action: None,
            close: "Cancel",
        },
        Some(Outcome::Keeps(pack)) => offered(format!("This project will keep using {pack}.")),
        Some(Outcome::Uses { name, affected }) => offered(format!(
            "This project will use {name}. {}",
            left_behind(*affected)
        )),
        Some(Outcome::NoSingleDefault) => offered(NO_SINGLE_DEFAULT.into()),
        Some(Outcome::Unknown) => offered(UNCHECKED.into()),
        Some(Outcome::Unreadable) => Review {
            title: title.clone(),
            says: CANT_READ.into(),
            action: None,
            close: "Close",
        },
    }
}

#[cfg(test)]
mod tests;
