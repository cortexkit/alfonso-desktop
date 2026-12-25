//! What the app says of a private persona whose base gets an update. The
//! service takes over most updates by itself, as a new version of the persona;
//! one it can't take over waits until the person edits the persona.
//!
//! Every word here follows what the service's list or read says. The app
//! never compares versions to find an update on its own.

use super::draft::Draft;
use crate::wire::persona_authoring::private::{BaseUpdate, ListRow, WaitsBecause};
use crate::wire::persona_authoring::{Base, ExactVersion, PackageName};

/// What the app calls the Catalog persona `package`: its title in the
/// Catalog, or, for one without a title, its package name without the
/// publisher in front. The whole package id is never said.
pub fn base_name<'a>(package: &'a PackageName, title: Option<&'a str>) -> &'a str {
    let id = package.as_str();
    super::named(title)
        .filter(|title| *title != id)
        .unwrap_or_else(|| id.split_once('/').map_or(id, |(_, name)| name))
}

/// A base at one version: "Assistant 1.2.0".
pub fn base_at(package: &PackageName, title: Option<&str>, version: &ExactVersion) -> String {
    format!("{} {}", base_name(package, title), version.as_str())
}

/// The update that waits for an edit of the persona `row` is of. An edit
/// starts from the latest version, so an update on an earlier one is ignored.
pub fn waiting(row: &ListRow) -> Option<&BaseUpdate> {
    row.update().filter(|_| row.is_latest())
}

/// The line that says `update` waits, where `title` is the base's title in
/// the Catalog. Why the service couldn't take it over isn't said: the edit
/// shows that.
pub fn waiting_line(update: &BaseUpdate, title: Option<&str>) -> String {
    let base = base_at(&update.package, title, &update.to);
    match update.reason {
        WaitsBecause::MajorVersion => {
            format!("{base} is out. Edit this persona to build it on that.")
        }
        WaitsBecause::Other(_) => {
            format!("{base} doesn\u{2019}t fit this persona yet. Edit it to see why.")
        }
    }
}

/// A version's number on its persona's page: "4", or, for one the service
/// made for an update, "4 · updated with Assistant 1.3.0" once the read of
/// that version said which update (`with`).
pub fn version_words(
    version: u64,
    with: Option<(&PackageName, &ExactVersion)>,
    title: Option<&str>,
) -> String {
    match with {
        Some((package, at)) => {
            format!(
                "{version} \u{b7} updated with {}",
                base_at(package, title, at)
            )
        }
        None => version.to_string(),
    }
}

/// The button beside Builds on that builds the draft on the version that
/// waits: "Use 2.0.0".
pub fn use_words(version: &ExactVersion) -> String {
    format!("Use {}", version.as_str())
}

/// The button in the same place once that version was taken, which puts the
/// draft back on the persona's own: "Keep 1.2.0".
pub fn keep_words(version: &ExactVersion) -> String {
    format!("Keep {}", version.as_str())
}

/// What an edit says under Builds on while an update waits (`offered`) or
/// once its newer version was taken: the base with the draft's version of it.
/// None when neither holds, or the version isn't known.
pub fn builds_on_words(
    draft: &Draft,
    offered: Option<&BaseUpdate>,
    title: Option<&str>,
) -> Option<String> {
    if offered.is_none() && draft.taken_base().is_none() {
        return None;
    }
    let Some(Some(Base::Catalog(package))) = draft.builds_on() else {
        return None;
    };
    Some(base_at(package, title, draft.base_version()?))
}

#[cfg(test)]
mod tests;
