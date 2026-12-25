//! A project's memory pack in the place: the row that says which pack the
//! project uses and where it comes from, the one change the row offers, and
//! the question asked before that change is made.

use crate::wire::projects::{Fallback, Pack, PackChangePreview, PackRead, PackState, SelectedBy};

pub struct PackRow {
    pub title: String,
    pub sub: String,
}

/// The one change a project's pack row offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Offer {
    /// The project has a pack of its own and can use its domain's default.
    Default,
    /// The project was moved to the default while the place was open, and
    /// can go back to the pack it had before.
    Back(Pack),
    /// The person picked this pack in the pack picker.
    Pick(Pack),
}

impl Offer {
    pub fn button(&self) -> String {
        match self {
            Self::Default => "Use the default…".into(),
            Self::Back(pack) => format!("Back to {}…", pack.name),
            Self::Pick(pack) => format!("Use {}…", short_name(&pack.name)),
        }
    }

    /// The pack the change sets; none for a change to the kind's default.
    pub fn target(&self) -> Option<&Pack> {
        match self {
            Self::Default => None,
            Self::Back(pack) | Self::Pick(pack) => Some(pack),
        }
    }
}

/// A pack's name without its scope: `memory-swe` of `@cortexkit/memory-swe`.
pub fn short_name(name: &str) -> &str {
    name.split_once('/').map_or(name, |(_, name)| name)
}

/// What the app knows of the project's domain: `None` when it hasn't read
/// the domain, `Some(None)` when the project has none.
pub type DomainWords<'a> = Option<Option<&'a str>>;

/// Words for the pack row. `default` is the read of the pack a project with
/// no pack of its own falls back to: `None` until it answers, `Some(None)`
/// when it gave no answer. The row waits for that read rather than saying
/// anything about a pack it doesn't know.
pub fn pack_row(
    read: &PackRead,
    default: Option<&Option<Fallback>>,
    domain: DomainWords<'_>,
) -> Option<PackRow> {
    if read.state != PackState::Unset {
        let pack = read.pack.as_ref()?;
        return Some(PackRow {
            title: pack.name.clone(),
            sub: format!("Version {}", pack.version),
        });
    }
    Some(match default? {
        Some(Fallback::Chosen {
            name,
            version,
            selected_by,
        }) => PackRow {
            title: name.clone(),
            sub: format!(
                "Version {version} · the default for {}",
                chosen_for(*selected_by, domain)
            ),
        },
        Some(Fallback::Unresolved) => PackRow {
            title: "None".into(),
            sub: no_default(domain),
        },
        Some(Fallback::Conflict { .. }) => PackRow {
            title: "None".into(),
            sub: several_defaults(domain),
        },
        None | Some(Fallback::Unknown) => PackRow {
            title: format!("The default for {}", unknown_for(domain)),
            sub: "Which pack that is can’t be read right now.".into(),
        },
    })
}

/// The change the row offers. "Use the default…" needs a pack of the
/// project's own to leave; "Back to …" needs the pack the project had
/// before the app moved it to the default, which the app keeps only while
/// the place stays open (`had`).
pub fn pack_offer(read: &PackRead, had: Option<&Pack>) -> Option<Offer> {
    match read.state {
        PackState::Set if read.pack.is_some() => Some(Offer::Default),
        PackState::Unset => had.cloned().map(Offer::Back),
        _ => None,
    }
}

/// The strip under the row that asks before the change. With no `action`,
/// the change isn't offered and `close` only closes the strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub says: Option<String>,
    pub action: Option<String>,
    pub close: &'static str,
}

/// What a change asked about must still reach when it is drawn and sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim<'a> {
    /// The row's own change to the kind's default, for a project with no
    /// kind: the pack Entorhinal's preview names is the one asked about.
    Preview,
    /// The pack picked in the picker, or offered back, which the app found
    /// still the fleet's pin for the project's kind at this very version. A
    /// change to the default must reach this pack by name.
    Pack(&'a Pack),
    /// The pack picked no longer qualifies, or the project, its kind or
    /// its own pack changed since the question opened: nothing is offered.
    Gone,
}

/// `answer` is the preview read: `None` while it is out, `Some(None)` when
/// it gave no answer. `aim` is what the change must still reach.
pub fn question(
    offer: &Offer,
    answer: Option<&Option<PackChangePreview>>,
    domain: DomainWords<'_>,
    aim: Aim<'_>,
) -> Question {
    let closed = |title: String, says: Option<String>| Question {
        title,
        says,
        action: None,
        close: "Close",
    };
    let unread = || closed(CANT_READ.into(), None);
    if aim == Aim::Gone {
        return unread();
    }
    let Some(answer) = answer else {
        return Question {
            title: "Reading what this change would do…".into(),
            says: None,
            action: None,
            close: "Cancel",
        };
    };
    let Some(preview) = answer else {
        return unread();
    };
    match offer {
        Offer::Back(pack) | Offer::Pick(pack) => {
            // The count is for the pack the read was asked about; one for
            // any other pack would answer a different question.
            if preview.target_pack.as_ref() != Some(pack)
                || matches!(aim, Aim::Pack(aimed) if aimed != pack)
            {
                return unread();
            }
            let title = match offer {
                Offer::Back(_) => format!("Use {} {} again?", pack.name, pack.version),
                _ => format!("Use {} {}?", pack.name, pack.version),
            };
            Question {
                title,
                says: Some(left_behind(preview.affected)),
                action: Some(format!("Use {}", pack.name)),
                close: "Cancel",
            }
        }
        Offer::Default => match &preview.default {
            // A default picked in the picker is asked about only while the
            // preview names that pack: a default Entorhinal resolves to
            // another pack would be a change the person didn't pick.
            Some(Fallback::Chosen { name, .. })
                if matches!(aim, Aim::Pack(aimed) if aimed.name != *name) =>
            {
                unread()
            }
            Some(Fallback::Chosen {
                name,
                version,
                selected_by,
            }) => Question {
                title: format!(
                    "Use {name} {version}, the default for {}?",
                    chosen_for(*selected_by, domain)
                ),
                says: Some(left_behind(preview.affected)),
                action: Some("Use the default".into()),
                close: "Cancel",
            },
            Some(Fallback::Unresolved) => closed(no_default(domain), Some(NO_USABLE_PACK.into())),
            Some(Fallback::Conflict { .. }) => {
                closed(several_defaults(domain), Some(NO_USABLE_PACK.into()))
            }
            // Entorhinal leaves the fallback out whenever Magic Context
            // didn't count. Without it the app can't tell whether the
            // project would keep a usable pack, and a project left with
            // none can't be put back from here, so the change isn't offered.
            None | Some(Fallback::Unknown) => closed(
                "The pack this project would use can’t be read right now.".into(),
                Some(
                    "Without knowing it, the app can’t tell whether the project would keep a usable pack, so the pack isn’t changed here."
                        .into(),
                ),
            ),
        },
    }
}

/// What a question says when the preview gave no answer it can use.
pub(super) const CANT_READ: &str = "What this change would do can’t be read right now.";

const NO_USABLE_PACK: &str = "Without a pack, this project’s memories stay stored and shown, none is maintained, and Fonsos can’t save a new project memory. So the pack isn’t changed here.";

pub(super) fn left_behind(affected: Option<u64>) -> String {
    match affected {
        None => "The number of memories this leaves behind can’t be read right now. Memories in categories that pack doesn’t have are kept, and the nightly upkeep stops maintaining them.".into(),
        Some(0) => "Every memory of this project is in a category that pack has. Nothing is left behind.".into(),
        Some(1) => "1 of this project’s memories is in a category that pack doesn’t have. It is kept and Fonsos still see it. The nightly upkeep stops maintaining it.".into(),
        Some(count) => format!(
            "{count} of this project’s memories are in categories that pack doesn’t have. They are kept and Fonsos still see them. The nightly upkeep stops maintaining them."
        ),
    }
}

/// Whose default a chosen pack is, after "the default for".
fn chosen_for(selected_by: SelectedBy, domain: DomainWords<'_>) -> String {
    match (selected_by, domain) {
        (SelectedBy::BundledDefault, _) => "projects with no domain".into(),
        (SelectedBy::DomainDefault, Some(Some(name))) => name.into(),
        (SelectedBy::DomainDefault, _) => "its domain".into(),
        (SelectedBy::Unknown, _) => unknown_for(domain),
    }
}

/// Whose default the project uses when the reply doesn't say which rule
/// chose it: a project with no domain uses the bundled pack.
fn unknown_for(domain: DomainWords<'_>) -> String {
    match domain {
        Some(Some(name)) => name.into(),
        Some(None) => "projects with no domain".into(),
        None => "its domain".into(),
    }
}

fn no_default(domain: DomainWords<'_>) -> String {
    match domain {
        Some(Some(name)) => format!("{name} has no default pack to use."),
        _ => "This project’s domain has no default pack to use.".into(),
    }
}

fn several_defaults(domain: DomainWords<'_>) -> String {
    match domain {
        Some(Some(name)) => format!("{name} has more than one default pack."),
        _ => "This project’s domain has more than one default pack.".into(),
    }
}

#[cfg(test)]
mod tests;
